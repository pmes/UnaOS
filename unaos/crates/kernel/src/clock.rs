//! JD17 — the kernel WALL CLOCK: an operator-seeded, monotonically extended time-of-day service.
//!
//! The boards have NO RTC the kernel reads (§JD16 documented the consequence: every kernel-written
//! FAT entry carried an all-zero mtime). JD17 closes that gap honestly: the operator seeds the
//! clock once per boot with the `date -s` shell verb, and the free-running architectural counter
//! (aarch64 `CNTPCT_EL0` / `CNTFRQ_EL0` — the same JD3 timerless mechanism the BOT pump and the
//! JD4 screen-on-boot deadline ride) extends it forward from the moment of setting. UNSET is a
//! first-class state: `now()` is `None` and `fat_stamp()` is `(0, 0)` — exactly the all-zero
//! on-disk value §JD16's `ls -l` already renders as the dashed placeholder. The kernel never
//! fabricates a reading.
//!
//! CLOCK-X1 lights the x86_64 twin: the invariant TSC (`rdtsc`), calibrated once at boot against
//! the ACPI PM timer (`apic::calibrate` → `apic::tsc_hz`), is the free-running counter here, gated
//! on CPUID's invariant-TSC bit (`apic::tsc_invariant`, leaf 0x8000_0007 EDX[8]). CLOCKX86 (B618):
//! where the CPU does NOT advertise an invariant TSC — measured, not hypothetical: the image-26 KVM
//! vCPU reads `[clock] source=apic hz=1996137621 invariant=0` (docs/dev/evidence/qemu-image26/
//! serial.log:60) — `monotonic()` serves CLOCKCORE's calibrated 1 kHz millisecond tick
//! (`arch::ms()`, freq 1000) instead, so the civil clock advances there too. It returns `None` (a
//! set clock stays honestly FROZEN at its seed) only when neither counter is live: an invariant TSC
//! not yet calibrated, or a non-invariant machine whose APIC timer was never calibrated. The kernel
//! never serves a non-invariant TSC, nor an uncalibrated tick, as a clock.
//!
//! Range and resolution follow FAT's on-disk format (the consumer this arc serves): years
//! 1980..=2107, 2-second mtime resolution (the packing truncates the low second bit). Internally
//! the clock is whole seconds since 1980-01-01 00:00:00 (no timezone — FAT stores local wall
//! time with no offset, §JD16).

use crate::sync::Mutex;

pub mod locale; // TZLOCALE (B701): the one locale authority's reader and formatter (`fmt_time` / `fmt_date`)
pub mod tz; // TZLOCALE (B701): the compiled zone table (fixed DST rules)

/// The anchor a `date -s` plants: the seeded wall-clock second paired with the counter reading at
/// the moment of seeding. `now()` = `base_secs` + (ticks since `anchor_ticks`) / freq. One small
/// lock (set is a rare operator action; reads are a couple of loads) keeps the pair consistent.
struct Anchor {
    /// Seconds since 1980-01-01 00:00:00 at the moment of `set`.
    base_secs: u64,
    /// The architectural counter at the moment of `set` (0 where no counter is available — x86
    /// before calibration, where `monotonic()` is `None`).
    anchor_ticks: u64,
}

static ANCHOR: Mutex<Option<Anchor>> = Mutex::new(None);

/// The free-running monotonic counter and its frequency, where the architecture provides one.
/// aarch64: `CNTPCT_EL0`/`CNTFRQ_EL0` (EL-independent, never stops — the JD3 mechanism).
/// x86_64: the invariant TSC (`rdtsc`) at its boot-calibrated frequency where CPUID advertises
/// one, else the calibrated millisecond tick (CLOCKX86); `None` only when neither is live.
#[cfg(target_arch = "aarch64")]
fn monotonic() -> Option<(u64, u64)> {
    let f = crate::arch::timer::cntfrq();
    if f == 0 {
        return None; // defensive: a zero CNTFRQ would make the division meaningless
    }
    Some((crate::arch::timer::cntpct(), f))
}

/// CLOCKX86 (B618) — which counter backs the x86 civil clock this instant. Invariance is a CPUID
/// constant, so a boot is either a `Tsc` machine or an `Ms` machine for its whole life and one
/// anchor never mixes the two tick domains; the only transition is `Frozen` → live at calibration.
#[cfg(target_arch = "x86_64")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Civil {
    /// The invariant TSC at its calibrated Hz.
    Tsc(u64),
    /// No invariant TSC: CLOCKCORE's millisecond clock (`arch::ms()`), the BSP's APIC tick.
    Ms,
    /// Neither counter is live (calibration has not run, or was aborted/rejected).
    Frozen,
}

/// CLOCK-X1/CLOCKX86 — classify. The TSC is served only when the CPU advertises an INVARIANT TSC
/// (constant rate across P-/C-/T-states, never stops — CPUID leaf 0x8000_0007 EDX[8]) AND the boot
/// calibration against the ACPI PM timer stored its frequency (`apic::tsc_hz() != 0`). A
/// non-invariant TSC is never served (it drifts with the core frequency); there the clock rides
/// `arch::ms()` — `clockcore::ms()`, which on such a machine is `APIC_TICKS`, the BSP heartbeat —
/// but only once `apic::apic_timer_hz() != 0`: `calibrate` stores it before re-arming the heartbeat
/// at 1 kHz (apic.rs:301-302), and before that the tick is uncalibrated (~0.8 ms under QEMU,
/// x86_64/mod.rs:118-120), so an uncalibrated tick is `Frozen`, never a clock.
#[cfg(target_arch = "x86_64")]
fn civil() -> Civil {
    if crate::arch::apic::tsc_invariant() {
        match crate::arch::apic::tsc_hz() {
            0 => Civil::Frozen, // invariant TSC, calibration never ran or was rejected
            hz => Civil::Tsc(hz),
        }
    } else if crate::arch::apic::apic_timer_hz() != 0 {
        Civil::Ms // non-invariant TSC (the KVM vCPU above): the calibrated 1 kHz tick
    } else {
        Civil::Frozen
    }
}

/// CLOCK-X1 — the x86 twin, CLOCKX86-extended. `Tsc` → `(rdtsc, tsc_hz)`; `Ms` → `(arch::ms(), 1000)`;
/// `Frozen` → `None`, i.e. the clock stays at its seed rather than run on an untrustworthy or
/// unscaled counter. Cheap and lock-free (one CPUID + atomic loads + one counter read), so it is safe
/// on the shell-verb, FAT-stamp and log-prefix hot paths.
#[cfg(target_arch = "x86_64")]
fn monotonic() -> Option<(u64, u64)> {
    match civil() {
        Civil::Tsc(hz) => Some((crate::arch::now_cycles(), hz)),
        Civil::Ms => Some((crate::arch::ms(), 1000)),
        Civil::Frozen => None,
    }
}

/// CLOCKX86 witness word — `tsc`, `ms` or `frozen`: which counter the civil clock extends its anchor
/// by right now. For the CLOCKCORE `[clock] source=` boot line (`civil=<word>`).
#[cfg(target_arch = "x86_64")]
pub fn civil_counter() -> &'static str {
    match civil() {
        Civil::Tsc(_) => "tsc",
        Civil::Ms => "ms",
        Civil::Frozen => "frozen",
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
fn monotonic() -> Option<(u64, u64)> {
    None
}

fn is_leap(y: u32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// A broken-down wall-clock moment. Field ranges mirror the FAT on-disk format's representable
/// span (year 1980..=2107); `sec` here is full-resolution 0..=59 — the 2-second truncation
/// happens only at `fat_stamp` packing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WallTime {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

impl WallTime {
    /// Validate ranges against the calendar and the FAT-representable span.
    pub fn is_valid(&self) -> bool {
        (1980..=2107).contains(&self.year)
            && (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
            && self.hour <= 23
            && self.min <= 59
            && self.sec <= 59
    }

    /// Whole seconds since 1980-01-01 00:00:00. The loops are bounded by the 128-year span.
    fn to_secs(&self) -> u64 {
        let mut days: u64 = 0;
        for y in 1980..self.year {
            days += if is_leap(y) { 366 } else { 365 };
        }
        for m in 1..self.month {
            days += days_in_month(self.year, m) as u64;
        }
        days += (self.day - 1) as u64;
        ((days * 24 + self.hour as u64) * 60 + self.min as u64) * 60 + self.sec as u64
    }

    /// Inverse of `to_secs`, saturating at the end of 2107 (the last FAT-representable moment) so
    /// a long-running clock degrades to a pinned honest maximum rather than wrapping or panicking.
    fn from_secs(mut secs: u64) -> WallTime {
        const MAX: u64 = (2108 - 1980) as u64 * 366 * 86400; // loose upper bound, then pin below
        if secs >= MAX {
            secs = MAX;
        }
        let mut days = secs / 86400;
        let rem = secs % 86400;
        let mut year: u32 = 1980;
        loop {
            let ylen: u64 = if is_leap(year) { 366 } else { 365 };
            if days < ylen || year == 2107 {
                break;
            }
            days -= ylen;
            year += 1;
        }
        let mut month: u32 = 1;
        loop {
            let mlen = days_in_month(year, month) as u64;
            if days < mlen || month == 12 {
                break;
            }
            days -= mlen;
            month += 1;
        }
        // Pin any residual overflow (the year-2107 saturation path) to the last valid day/second.
        let day = core::cmp::min(days as u32 + 1, days_in_month(year, month));
        let hour = core::cmp::min((rem / 3600) as u32, 23);
        let min = ((rem % 3600) / 60) as u32;
        let sec = (rem % 60) as u32;
        WallTime { year, month, day, hour, min, sec }
    }
}

/// Seed the clock. Returns `Err(())` for an out-of-range moment (caller shows the honest usage
/// message). Re-seeding simply replaces the anchor — the operator's correction wins.
pub fn set(t: WallTime) -> Result<(), ()> {
    if !t.is_valid() {
        return Err(());
    }
    let base_secs = t.to_secs();
    let ticks = monotonic().map(|(p, _)| p).unwrap_or(0);
    *ANCHOR.lock() = Some(Anchor { base_secs, anchor_ticks: ticks });
    // CLOCK-1: an operator seed is also a civil-clock anchor — plant a `Manual` Unix anchor so `time`
    // (and future log/mtime readers) reflect the seed. Reads the SAME monotonic tick, so the two
    // anchors advance in lock-step. This does NOT touch the FAT anchor above, so `date`/`fat_stamp`
    // witnesses are byte-identical to JD17.
    set_anchor(base_secs.saturating_add(UNIX_1980), ticks, ClockSource::Manual);
    // RTCCLOCK (R75): write the CMOS back so the clock survives a reboot. CLOCKPAINTERS (B719): the seed is UTC
    // (`date -s` converts the typed local time through `locale::utc_of_local`), so the CMOS holds it as is.
    #[cfg(target_arch = "x86_64")]
    {
        let utc = base_secs.saturating_add(UNIX_1980);
        let (y, mo, d, h, mi, s) = civil_from_unix(utc);
        let ok = crate::arch::rtc::write(y as u32, mo, d, h, mi, s);
        serial_println!("[rtc] written y={} mo={} d={} h={} mi={} s={} ok={}", y, mo, d, h, mi, s, ok as u8);
    }
    Ok(())
}

/// Whole seconds between the Unix epoch (1970-01-01) and the FAT epoch (1980-01-01): 10 years, two of
/// them leap (1972, 1976). Bridges JD17's FAT-epoch anchor to CLOCK-1's Unix-epoch civil clock.
const UNIX_1980: u64 = 315_532_800;

/// JD18: whole seconds since boot from the free-running architectural counter, INDEPENDENT of
/// whether the wall clock has been seeded. aarch64: `CNTPCT_EL0 / CNTFRQ_EL0` (the counter resets to
/// 0 at boot and never stops — the same JD3 mechanism `now()` extends from). x86_64 (CLOCK-X1): the
/// boot-calibrated invariant TSC / `tsc_hz` → `Some` once calibrated, else `None` and the `uptime`
/// verb prints an honest "no calibrated counter on this arch". Purely additive: it reads the same `monotonic()` source but
/// touches neither the seed anchor nor the `now()`/`fat_stamp()` logic. CLOCKX86 leaves this on the TSC leg only: the
/// CLOCK-X1 boot witness (`syscall::clock_x1_witness`) gates on it and prints "TSC invariant", so the ms tick must
/// not arm it.
pub fn uptime_secs() -> Option<u64> {
    #[cfg(target_arch = "x86_64")]
    {
        if !matches!(civil(), Civil::Tsc(_)) {
            return None;
        }
    }
    monotonic().map(|(ticks, freq)| ticks / freq)
}

/// The current wall-clock moment: the seeded second plus counter-elapsed whole seconds, or `None`
/// while the clock has never been set this boot (the honest UNSET state).
pub fn now() -> Option<WallTime> {
    let guard = ANCHOR.lock();
    let a = guard.as_ref()?;
    let elapsed = match monotonic() {
        Some((p, f)) => p.wrapping_sub(a.anchor_ticks) / f,
        None => 0, // no calibrated counter (x86 pre-calibration): frozen at the seeded value, documented above
    };
    Some(WallTime::from_secs(a.base_secs.saturating_add(elapsed)))
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// CLOCK-1 — the shared kernel WALL-CLOCK SERVICE (Unix-epoch, source-tagged).
//
// JD17 above serves the FAT consumer in FAT's own epoch (whole seconds since 1980, operator-seeded).
// CLOCK-1 adds the arch-agnostic *civil* clock the rest of the kernel wants: a single Unix-second
// anchor plus the source that set it, so `time`, log timestamps, and fs mtimes can eventually all
// read one clock. It shares the SAME arch monotonic seam as JD17 (`monotonic()` above: aarch64
// CNTPCT/CNTFRQ, x86_64 the CLOCK-X1 invariant TSC or the CLOCKX86 ms tick), so it works on both arches with no new plumbing.
//
// This arc lands the SERVICE + the SNTP migration (pi/genet's PI-NET-16 wall-clock forwards here).
// Log-timestamp and fs-mtime adoption are each a named follow-up (see docs/dev/OS/02_KERNEL_CORE):
// this arc does NOT rewire `fat_stamp()`/`now()` onto the Unix anchor — the FAT anchor stays JD17's,
// so no fs-mtime behaviour changes here.

/// Where the current Unix anchor came from. `Unset` is first-class (no anchor yet — the honest state
/// the `time` verb prints as `unsynced`). `Sntp{stratum}` is a network sync (pi/genet PI-NET-16);
/// `Manual` is an operator seed (the `date -s` form also plants one, so `time` reflects it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockSource {
    Unset,
    Manual,
    Sntp { stratum: u8 },
    /// RTCCLOCK (R75): the battery-backed CMOS RTC read at boot (x86 only). Priority sntp > verb > rtc.
    Rtc,
}

/// The canonical civil-time anchor: a UTC Unix second paired with the monotonic counter reading taken
/// in the same breath, plus the source that planted it. `unix_now()` = `base_unix` + (monotonic
/// elapsed since `anchor_ticks`). One small lock (anchoring is rare; reads are a couple of loads).
struct UnixAnchor {
    /// UTC seconds since the Unix epoch (1970-01-01T00:00:00Z) at the moment of anchoring.
    base_unix: u64,
    /// The architectural monotonic counter at the moment of anchoring (from `monotonic()`; 0 where
    /// no counter is available, in which case the clock stays honestly frozen at `base_unix`).
    anchor_ticks: u64,
    /// What set this anchor.
    source: ClockSource,
}

static UNIX_ANCHOR: Mutex<Option<UnixAnchor>> = Mutex::new(None);

/// Read the shared arch monotonic counter (ticks only), for callers that want to capture the counter
/// "in the same breath" as a network/operator timestamp and pass it to `set_anchor`. `None` where the
/// arch provides no trustworthy counter (x86 before calibration, or CNTFRQ==0).
pub fn mono_ticks() -> Option<u64> {
    monotonic().map(|(ticks, _)| ticks)
}

/// CLOCK-2 — the lock-free-safe snapshot the serial log-timestamp prefix (`crate::logts`) reads on
/// every line. Returns `(monotonic milliseconds since KERNEL ENTRY, current UTC Unix seconds if
/// anchored)`. The monotonic part is fully lock-free (two atomic loads + one counter read); the
/// civil part uses `try_lock` and yields `None` if the anchor lock is momentarily contended — so
/// this NEVER blocks or panics and is safe from early boot, IRQ-masked handlers, and any core. A
/// `None` civil part simply keeps the prefix in its monotonic form for that one line.
///
/// The mono leg subtracts `bootpace::origin_cycles()` — the `entry` stamp — rather than serving the
/// raw counter: on x86 the raw TSC counts from processor RESET, so an unsubtracted prefix reads as
/// "ms since power-on, firmware included" and disagrees with every BPACE/GPACE `t=` by seconds. A
/// line printed before the origin exists (or before calibration) gets `None`, which the prefix
/// renders as an explicit unknown rather than a fabricated zero.
///
/// CLOCKX86: on an x86 `Ms` machine the ticks are `arch::ms()`, not TSC cycles, so `origin_cycles()`
/// (a TSC reading) is not theirs to subtract. The tick counts from 0 at its arming, which is after
/// the `entry` stamp, so the entry stamp's own ms is 0 and the tick IS the since-entry figure.
#[cfg(feature = "logts")]
pub fn logts_now() -> (Option<u64>, Option<u64>) {
    let mono_ms = monotonic().and_then(|(ticks, freq)| {
        let origin = crate::bootpace::origin_cycles();
        if origin == 0 {
            return None; // no `entry` stamp yet — "since entry" does not exist to measure
        }
        #[cfg(target_arch = "x86_64")]
        {
            if civil() == Civil::Ms {
                return Some(ticks); // already ms since the tick's arming (entry ms = 0)
            }
        }
        Some(ticks.wrapping_sub(origin).saturating_mul(1000) / freq)
    });
    let unix = match UNIX_ANCHOR.try_lock() {
        Some(guard) => guard.as_ref().map(|a| {
            let elapsed = match monotonic() {
                Some((ticks, freq)) => ticks.wrapping_sub(a.anchor_ticks) / freq,
                None => 0,
            };
            a.base_unix.saturating_add(elapsed)
        }),
        None => None,
    };
    (mono_ms, unix)
}

/// Anchor the civil clock to `unix_secs` (UTC), pairing it with `mono_now` (a `mono_ticks()` reading
/// captured at the same instant) and tagging it with `source`. The ONLY writer of `UNIX_ANCHOR`
/// (CONSOLEFIX M1: a fixture never calls this — it plants a [`FixtureClock`]).
/// Re-anchoring simply replaces the anchor — a fresh sync or operator correction wins.
pub fn set_anchor(unix_secs: u64, mono_now: u64, source: ClockSource) {
    *UNIX_ANCHOR.lock() = Some(UnixAnchor { base_unix: unix_secs, anchor_ticks: mono_now, source });
}

/// Current UTC Unix seconds: the anchored second plus counter-measured whole seconds elapsed since,
/// or `None` while the clock has never been anchored this boot (the honest UNSET state). Monotonic and
/// non-hanging (the arch counter is free-running); frozen at `base_unix` where no counter is available.
pub fn unix_now() -> Option<u64> {
    let guard = UNIX_ANCHOR.lock();
    let a = guard.as_ref()?;
    let elapsed = match monotonic() {
        Some((ticks, freq)) => ticks.wrapping_sub(a.anchor_ticks) / freq,
        None => 0, // no calibrated counter (x86 pre-calibration): frozen at the anchored value
    };
    Some(a.base_unix.saturating_add(elapsed))
}

/// [`unix_now`] for a caller that must NEVER block — the never-spin-in-composite rule.
///
/// The video compositor's furniture strips (`video/strip.rs`) compose at the tail of every present
/// and take every lock with `try_lock`, declining rather than spinning, so a contended pass repaints
/// on the next one. A clock read on that path must obey the same rule: `unix_now`'s `UNIX_ANCHOR.lock`
/// would spin against a concurrent `set_anchor` (an SNTP sync or a `date -s`), and a spin inside a
/// composite is exactly what that subsystem forbids.
///
/// Returns `None` for BOTH "never anchored" and "the anchor lock was momentarily contended", which
/// the one caller (the menu bar's clock) renders identically as `unsynced` — a strip that cannot read
/// the clock this pass simply draws no clock and repaints when it can, the same shape `logts_now`
/// already uses for the same lock. A `None` here is therefore never a lie: it is the absence of a
/// reading, not a fabricated time.
pub fn try_unix_now() -> Option<u64> {
    try_unix_fine().map(|(secs, ..)| secs)
}

/// The same with the nanoseconds of the second and the anchor's source, all of one reading (SR10806).
pub fn try_unix_fine() -> Option<(u64, u32, ClockSource)> {
    unix_fine_within(1).flatten()
}

/// [`try_unix_fine`] for a caller that must tell the two apart (SR10904): `None` = the anchor's lock was held at each of `tries`
/// looks, `Some(None)` = no clock is set. Bounded, so it may be asked with interrupts masked: a holder on this same core never lets go.
pub fn unix_fine_within(tries: u32) -> Option<Option<(u64, u32, ClockSource)>> {
    let guard = (0..tries).find_map(|n| {
        if n > 0 {
            core::hint::spin_loop();
        }
        UNIX_ANCHOR.try_lock()
    })?;
    let Some(a) = guard.as_ref() else { return Some(None) };
    let (secs, ns) = match monotonic() {
        Some((ticks, freq)) => {
            let t = ticks.wrapping_sub(a.anchor_ticks);
            (t / freq, (t % freq) as u128 * 1_000_000_000 / freq as u128)
        }
        None => (0, 0), // no calibrated counter (x86 pre-calibration): frozen at the anchored value
    };
    Some(Some((a.base_unix.saturating_add(secs), ns as u32, a.source)))
}

/// The source of the current anchor, or `ClockSource::Unset` while never anchored.
pub fn source() -> ClockSource {
    (*UNIX_ANCHOR.lock()).as_ref().map(|a| a.source).unwrap_or(ClockSource::Unset)
}

/// TESTFIX2 — [`source`] for the compositor path: `try_lock`, never spins; contended reads as `Unset`.
pub fn try_source() -> ClockSource {
    UNIX_ANCHOR.try_lock().and_then(|g| g.as_ref().map(|a| a.source)).unwrap_or(ClockSource::Unset)
}

/// Drop the civil (Unix) anchor, returning the clock to the honest UNSET state (`unix_now()` → `None`,
/// `source()` → `Unset`). Symmetric with `set_anchor`; used by the CLOCK-3 FAT-stamp witness to leave
/// the civil clock EXACTLY as it found it after a deterministic self-test anchor. Does NOT touch the
/// JD17 FAT anchor.
pub fn clear_anchor() {
    *UNIX_ANCHOR.lock() = None;
}

/// The raw, NON-extrapolated anchor pair `(base_unix, source)` — deterministic, does not race the
/// free-running counter. Used by the pi/genet NET16-GATE to assert an exact rendered ISO string.
pub fn raw_anchor() -> Option<(u64, ClockSource)> {
    (*UNIX_ANCHOR.lock()).as_ref().map(|a| (a.base_unix, a.source))
}

/// Civil date/time from UTC Unix seconds, no floats. Howard Hinnant's days→civil algorithm, exact for
/// the whole proleptic-Gregorian range. Returns `(year, month[1..12], day[1..31], h, m, s)`. Moved here
/// (CLOCK-1) from pi/genet PI-NET-16 so `time` and the SNTP client render civil time through one path.
pub fn civil_from_unix(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let (hh, mm, ss) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    // Shift the epoch so era math has no negative-days special case for our band (days >= 0 here).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32; // [1, 12]
    let year = y + if month <= 2 { 1 } else { 0 };
    (year, month, d, hh, mm, ss)
}

// CLOCKPAINTERS (B719): RTCCLOCK's display-offset build knob is retired. The anchor is UTC from every source (RTC,
// SNTP, `date -s`); the zone is Principia's `system.locale.tz`, applied only when a second is printed (`clock::locale`,
// BP-boot-18).

/// Inverse of [`civil_from_unix`] (Hinnant days-from-civil): UTC Unix seconds from a civil date/time.
pub fn unix_from_civil(y: i64, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> u64 {
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = if mo > 2 { mo - 3 } else { mo + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h as i64 * 3_600 + mi as i64 * 60 + s as i64;
    if secs < 0 { 0 } else { secs as u64 }
}

/// RTCCLOCK: anchor the civil clock from the CMOS RTC (`rtc_unix` = the RTC read as UTC; the anchor is UTC).
/// Lowest priority: declines (returns false) when an SNTP or operator anchor already stands.
pub fn anchor_from_rtc(rtc_unix: u64) -> bool {
    if matches!(try_source(), ClockSource::Sntp { .. } | ClockSource::Manual) {
        return false;
    }
    set_anchor(rtc_unix, mono_ticks().unwrap_or(0), ClockSource::Rtc);
    true
}

/// RTCCLOCK boot hook: x86 reads the CMOS and anchors; every other arch has no RTC and says so.
pub fn rtc_boot() {
    #[cfg(target_arch = "x86_64")]
    crate::arch::rtc::boot_anchor();
    #[cfg(not(target_arch = "x86_64"))]
    crate::census_println!(":: RTC: rtc=none -> PASS ::");
}

/// A fixed-width byte writer for the ISO renderer (no allocation, no heap).
struct IsoWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}
impl core::fmt::Write for IsoWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let end = core::cmp::min(self.buf.len(), self.len + b.len());
        let n = end - self.len;
        self.buf[self.len..end].copy_from_slice(&b[..n]);
        self.len = end;
        Ok(())
    }
}

/// Render `unix_secs` (UTC) as ISO-8601 `YYYY-MM-DDTHH:MM:SSZ` into `out`, returning its byte length
/// (20 for a 4-digit year). Fixed-width, no allocation. Moved here (CLOCK-1) from pi/genet PI-NET-16.
pub fn render_iso8601(unix_secs: u64, out: &mut [u8]) -> usize {
    use core::fmt::Write as _;
    let (y, mo, d, h, mi, s) = civil_from_unix(unix_secs);
    let mut w = IsoWriter { buf: out, len: 0 };
    let _ = write!(w, "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, mo, d, h, mi, s);
    w.len
}

/// Render "now" as ISO-8601 UTC into `out`, returning `Some(len)`, or `None` while unset (the honest
/// state the `time` verb prints as `unsynced`). The one call the shell's `time` verb makes.
pub fn iso8601_now(out: &mut [u8]) -> Option<usize> {
    unix_now().map(|secs| render_iso8601(secs, out))
}

/// Pack a `WallTime` into the two FAT on-disk words `(time @0x16, date @0x18)` — the exact layout
/// §JD16's `DirEntry::mtime()` decodes (DATE: year-1980 in bits 15..9, month in 8..5, day in 4..0;
/// TIME: hour in 15..11, min in 10..5, seconds÷2 in 4..0 — FAT's 2-second granularity, the low
/// second bit is unrepresentable). Assumes the year is already within FAT's 1980..=2107 span
/// (callers clamp); the field widths silently wrap outside it, which is why the derivation clamps first.
fn fat_pack(t: &WallTime) -> (u16, u16) {
    let date = (((t.year - 1980) as u16) << 9) | ((t.month as u16) << 5) | t.day as u16;
    let time = ((t.hour as u16) << 11) | ((t.min as u16) << 5) | (t.sec as u16 / 2);
    (time, date)
}

/// CLOCK-3: convert UTC Unix seconds to a FAT-representable `WallTime`, CLAMPING to FAT's on-disk span
/// `[1980-01-01 00:00:00 .. 2107-12-31 23:59:58]` rather than wrapping or panicking — FAT simply cannot
/// represent a moment outside that band. Witnessable rule: a pre-1980 anchor pins to the epoch FLOOR, a
/// post-2107 anchor to the last representable 2-second tick (`23:59:58`). FAT stores wall-clock time with
/// no timezone; we stamp UTC (`civil_from_unix` is UTC), documented in clock.md.
pub(crate) fn wall_from_unix_clamped(unix: u64) -> WallTime {
    if unix < UNIX_1980 {
        return WallTime { year: 1980, month: 1, day: 1, hour: 0, min: 0, sec: 0 };
    }
    let (y, mo, d, h, mi, s) = civil_from_unix(unix);
    if y > 2107 {
        return WallTime { year: 2107, month: 12, day: 31, hour: 23, min: 59, sec: 58 };
    }
    // `unix >= UNIX_1980` ⇒ `y >= 1980`, and the `y > 2107` guard above bounds the top, so the cast is safe.
    WallTime { year: y as u32, month: mo, day: d, hour: h, min: mi, sec: s }
}

/// The two packed FAT on-disk words `(time @0x16, date @0x18)` for "now".
///
/// CLOCK-3 — the UNIFIED clock is the single source of truth. When a civil (Unix) anchor exists — an
/// SNTP sync (pi/genet PI-NET-16) or a `date -s` Manual seed — the FAT stamp is DERIVED from it
/// (`unix_now()` → `civil_from_unix` → FAT packing, clamped to the FAT span), so a networked board
/// stamps REAL last-write times with zero operator action. It falls back to the legacy JD17 FAT anchor
/// (`now()`) only when no Unix anchor is set, and to `(0, 0)` when neither is — byte-identical to the
/// pre-JD17 zeroed field, which the `ls -l` renderer already shows as the dashed placeholder. (Because
/// `date -s` plants BOTH anchors in the same breath from the same monotonic tick, the derivation
/// round-trips: `date -s D` → `fat_stamp()` yields `D`.)
pub fn fat_stamp() -> (u16, u16) {
    if let Some(unix) = unix_now() {
        return fat_pack(&wall_from_unix_clamped(unix));
    }
    match now() {
        Some(t) => fat_pack(&t),
        None => (0, 0),
    }
}

/// SRCEXTRACT: milliseconds since boot from the free-running counter (`None` where the arch has no
/// calibrated counter). The ms twin of [`uptime_secs`], for a verb that reports its own elapsed time.
pub fn uptime_ms() -> Option<u64> {
    monotonic().map(|(ticks, freq)| { let f = freq.max(1); (ticks / f) * 1000 + (ticks % f) * 1000 / f }) // ARMNET: split so it never saturates (`ticks*1000` overflowed after ~4 days at 54 MHz)
}

/// ARMNET (B346) / NETCLOCK (B335): THE network-stack clock, the one millisecond source every smoltcp interface
/// on either arch is polled at. [`uptime_ms`] (aarch64: the generic timer CNTPCT/CNTFRQ; x86: the calibrated
/// invariant TSC); before calibration the raw cycle counter over the `hw_wait_budget` rate (a 2 s budget).
/// Clamped so it never steps back. Never per poll: smoltcp's ARP, DHCP and TCP timers run in real seconds.
static STACK_MS_LAST: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);
pub fn stack_ms() -> i64 {
    let raw = match uptime_ms() {
        Some(m) => m as i64,
        None => (crate::arch::now_cycles() / (crate::arch::hw_wait_budget() / 2000).max(1)) as i64,
    };
    let prev = STACK_MS_LAST.fetch_max(raw, core::sync::atomic::Ordering::Relaxed);
    raw.max(prev)
}

// =============================================================================
// CONSOLEFIX M1 (rmbp-ledger B365) — A FIXTURE NEVER SETS THE LIVE CLOCK.
//
// Flight 22: `tests sntp` planted its canned 2026-07-22T15:30:45Z on `UNIX_ANCHOR`; the RTC (R75) had
// anchored the clock first, so the old cleanup ("never destroy an anchor the fixture did not plant")
// left the CANNED value standing — the stamps jumped 05:13 -> 15:30 and the bar read "wed 22 jul". The
// live anchor is written by a real SNTP reply, `setdate`/`date -s` and the RTC, nothing else. A fixture
// plants an [`AnchorSink`] of its own: a [`FixtureClock`], the SAME `UnixAnchor` and the same
// arithmetic, living on the fixture's stack. The live SNTP client plants [`LiveClock`], so both go
// through the one path (`smolnet::sntp_apply`) and the fixture proves the code the live clock runs.
// =============================================================================

/// Where a parsed time is planted: the live clock or a fixture's.
pub trait AnchorSink {
    fn plant(&mut self, unix_secs: u64, mono_now: u64, source: ClockSource);
}

/// The live clock (`UNIX_ANCHOR`). Only a real reply, the operator and the RTC plant here.
pub struct LiveClock;

impl AnchorSink for LiveClock {
    fn plant(&mut self, unix_secs: u64, mono_now: u64, source: ClockSource) {
        set_anchor(unix_secs, mono_now, source);
    }
}

/// A fixture's clock: the live clock's anchor and arithmetic, owned by the fixture, gone with it.
pub struct FixtureClock {
    a: Option<UnixAnchor>,
}

impl FixtureClock {
    pub const fn new() -> Self {
        FixtureClock { a: None }
    }
    /// The non-extrapolated pair, as [`raw_anchor`] reads the live one.
    pub fn raw_anchor(&self) -> Option<(u64, ClockSource)> {
        self.a.as_ref().map(|a| (a.base_unix, a.source))
    }
    /// [`unix_now`]'s arithmetic over this clock's anchor.
    pub fn unix_now(&self) -> Option<u64> {
        let a = self.a.as_ref()?;
        let elapsed = match monotonic() {
            Some((ticks, freq)) => ticks.wrapping_sub(a.anchor_ticks) / freq,
            None => 0,
        };
        Some(a.base_unix.saturating_add(elapsed))
    }
    pub fn clear(&mut self) {
        self.a = None;
    }
}

impl AnchorSink for FixtureClock {
    fn plant(&mut self, unix_secs: u64, mono_now: u64, source: ClockSource) {
        self.a = Some(UnixAnchor { base_unix: unix_secs, anchor_ticks: mono_now, source });
    }
}

/// The word the wire uses for a source (`unset`, `manual`, `sntp`, `rtc`).
pub fn source_word(s: ClockSource) -> &'static str {
    match s {
        ClockSource::Unset => "unset",
        ClockSource::Manual => "manual",
        ClockSource::Sntp { .. } => "sntp",
        ClockSource::Rtc => "rtc",
    }
}
