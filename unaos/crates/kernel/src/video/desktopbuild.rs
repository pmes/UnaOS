//! CHARTER: Kernel — kernel-by-ruling (R92/R93 DESKTOPBUILT: the desktop is an object built at `login ok`, torn down at logout)
//!
//! DESKTOPBUILT (rmbp-ledger B387). Peter, flight 24: "i've been talking about not loading the desktop prior to
//! login. there should not have been a problem redrawing these because drawing them should not have been done in
//! the first place. / battery did not appear in menubar until i clicked on the crystal menu" (R93).
//!
//! Before a session there is NO desktop: [`built`] is false and `strip::compose_all` paints no furniture (it
//! vacates the bar's and the dock's pixels instead). [`build`] is asked at `login ok` (`login::close_into_session`)
//! and at a store-less Desktop stage (`users::stage_publish`); the build itself runs in [`service`] — on x86 the
//! device-service pass (`desktop_uefi::desktop_app_service`, the task that already sweeps the SMC; never the
//! key/click path, never masked), elsewhere inline. It waits (bounded) for the session's stage and the battery
//! source, turns the bar on, re-arms the wallpaper and composites ONCE, then reads back that the bar and the dock
//! own pixels. While built, a change of the battery item composites (the bar's damage follows its model).
//! [`teardown`] (Log Out) unbuilds it; the next login builds fresh. Nothing is held, owed or swept.
//!
//! Lines: `[desktop] built at=<login ok|stage> bar_ms=<n> battery=<painted|absent|unpainted> dock=<painted|unpainted> pins=<n>`
//! (every build), `:: DESKTOPBUILT: prebuilt=<0|1> built_at=<login|stage> bar_first_paint_ms=<n> battery=<0|1>
//! dock=<0|1> swept=<n> -> PASS|FAIL ::` (the boot's first build), `[desktop] torn down why=<w> bar_off=<0|1>`. MEMLINE (B677): the built line ends `heap_kb= high_kb= furniture_kb= high_delta_pct=` (the tail's section).
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}}; // MEMLINE (B677): AtomicI64 for the delta. LINE-NEUTRAL append, code first

static BUILT: AtomicBool = AtomicBool::new(false);
/// `ms().max(1)` of the build's ask (`login ok`), `0` = no build owed.
static OWED_AT: AtomicU64 = AtomicU64::new(0);
/// The build ran and its first paint is being read back: the ask's stamp, `0` = nothing pending.
static PAINT_AT: AtomicU64 = AtomicU64::new(0);
static AT_LOGIN: AtomicBool = AtomicBool::new(false);
static PREBUILT: AtomicBool = AtomicBool::new(false);
static FIRST_SAID: AtomicBool = AtomicBool::new(false);
/// The battery item the bar last composited with (`u32::MAX` = not built).
static LAST_BATT: AtomicU32 = AtomicU32::new(u32::MAX);
/// The battery source gets this long to answer before the bar paints without it.
const BATT_WAIT_MS: u64 = 500;
/// The first paint's read-back bound (a composite declined by a sibling's gate is re-driven inside it).
const PAINT_WAIT_MS: u64 = 500;

/// Is there a desktop? `strip::compose_all`'s gate.
pub fn built() -> bool { #[cfg(all(target_arch = "x86_64", feature = "wc"))] steps::render_seen(); // DONGLEBOOT (B658): `strip::compose_all` asks this on every composite — the render task's liveness stamp. LINE-NEUTRAL append, code first
    BUILT.load(Acquire)
}

/// Ask for the desktop (`why` = `login ok` or `stage`). Idempotent while one is built or owed.
pub fn build(why: &'static str) {
    if !BUILT.load(Acquire) && OWED_AT.compare_exchange(0, crate::arch::ms().max(1), AcqRel, Relaxed).is_ok() {
        AT_LOGIN.store(why == "login ok", Relaxed); mem_ask(); // MEMLINE (B677): the heap's high-water window opens at the ask. LINE-NEUTRAL append, code first
        probe_reset();
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    service(); // no device-service pass carries it off x86 (and no SMC battery to wait for): build inline; a later `build` retries
}

fn batt_key() -> u32 {
    match super::status::bar_item() {
        Some(b) => ((b.percent as u32) << 1) | b.charging as u32,
        None => u32::MAX - 1,
    }
}

/// The build, its first paint's read-back, and the battery follow. Cheap when idle: three relaxed loads.
pub fn service() {
    let paint_at = PAINT_AT.load(Acquire);
    if paint_at != 0 {
        probe_pass();
        let ms = crate::arch::ms().saturating_sub(paint_at);
        if super::menubar::owns_pixels() || ms >= PAINT_WAIT_MS {
            if PAINT_AT.compare_exchange(paint_at, 0, AcqRel, Relaxed).is_ok() {
                say(ms);
            }
        } else {
            super::wm::composite(); // a pass declined by a sibling core's gate: drive another, bounded by PAINT_WAIT_MS
        }
        return;
    }
    let at = OWED_AT.load(Acquire);
    if at == 0 {
        if BUILT.load(Relaxed) {
            let k = batt_key();
            if LAST_BATT.swap(k, Relaxed) != k {
                super::wm::composite(); // the bar's model changed (battery): repaint it now, not on the next press
            }
        }
        return;
    }
    probe_pass();
    #[cfg(feature = "login")]
    if crate::fs::users::furniture_held() {
        return; // the session's stage has not published yet (flight 24 card 1's race): stay owed
    }
    let _ = HELD_AT.compare_exchange(0, crate::arch::ms().max(1), AcqRel, Relaxed); // KVMLAT2: the first pass that found the stage published
    let waited = crate::arch::ms().saturating_sub(at);
    if super::status::source() == super::status::Source::Unresolved && waited < BATT_WAIT_MS && cfg!(all(target_arch = "x86_64", feature = "wc")) {
        return; // the first SMC sweep lands ~1 ms after the services open: the bar's first paint carries the battery
    }
    if OWED_AT.compare_exchange(at, 0, AcqRel, Relaxed).is_err() {
        return;
    }
    probe_built(at); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let t_build = crate::arch::ms(); // FIRSTLOGIN (B636): the build's own body (enable, wallpaper rearm, the composite) timed for the bar's steps row. LINE-NEUTRAL append, code first
    PREBUILT.store(super::menubar::owns_pixels() || super::dock::owns_pixels(), Relaxed);
    LAST_BATT.store(batt_key(), Relaxed);
    BUILT.store(true, Release); #[cfg(feature = "login")] crate::video::deskprog::begin(); /* ELESSAR (SR10297): this session is owed its desktop program */ #[cfg(all(feature = "login", feature = "lumen"))] crate::video::crystal::login::post_keyring_words(); // MEMROOM (REVIEW 3): the keyring words a login left, on the desktop the person now sees (SAME-LINE fold)
    let _ = super::menubar::set_enabled(true);
    #[cfg(feature = "facet")]
    super::wallpaper::rearm(); // the session user's ~/Desktop/WALL.PNG, probed on this composite's flush
    PAINT_AT.store(at, Release);
    super::wm::composite(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] steps::built(t_build); // FIRSTLOGIN (B636). LINE-NEUTRAL append, code first
    if super::menubar::owns_pixels() && PAINT_AT.compare_exchange(at, 0, AcqRel, Relaxed).is_ok() {
        say(crate::arch::ms().saturating_sub(at));
    }
}

fn say(bar_ms: u64) {
    LAST_BAR_MS.store(bar_ms.saturating_add(1), Relaxed); let bar = super::menubar::owns_pixels();
    let has_batt = super::status::bar_item().is_some();
    let no_source = super::status::source() == super::status::Source::None;
    let battery = if bar && has_batt { "painted" } else if no_source { "absent" } else { "unpainted" };
    let dock = super::dock::owns_pixels();
    let at_login = AT_LOGIN.load(Relaxed); let m = mem_note(); // MEMLINE (B677): the build's memory, read at its line. LINE-NEUTRAL append, code first
    serial_println!(
        "[desktop] built at={} bar_ms={} battery={} dock={} pins={} held_ms={} batt_ms={} gap_max_ms={} heap_kb={} high_kb={} furniture_kb={} high_delta_pct={}",
        if at_login { "login ok" } else { "stage" }, bar_ms, battery, if dock { "painted" } else { "unpainted" }, super::dock::pins_pinned(),
        HELD_MS.load(Relaxed), BATT_MS.load(Relaxed), GAP_MAX_MS.load(Relaxed), m.heap_kb, m.high_kb, Kb(m.furniture_kb), m.delta_pct // KVMLAT2 (B576): where the bar's span went
    ); #[cfg(all(target_arch = "x86_64", feature = "wc"))] steps::say(bar_ms); // FIRSTLOGIN (B636): `[desktop] bar steps=…`, only past STEPS_OVER_MS. LINE-NEUTRAL append, code first
    if !FIRST_SAID.swap(true, AcqRel) { #[cfg(feature = "login")] crate::boot::oldest_say(); // OLDEST (rmbp-ledger B682, BP-bar-1): the boot's first build names the line's oldest machine and the net it had. LINE-NEUTRAL append, code first
        let prebuilt = PREBUILT.load(Relaxed);
        #[cfg(feature = "login")]
        let swept = super::crystal::login::swept_n();
        #[cfg(not(feature = "login"))]
        let swept = 0u32;
        let pass = !prebuilt && swept == 0 && bar && bar_ms <= PAINT_WAIT_MS && (battery == "painted" || no_source) && dock;
        serial_println!(
            ":: DESKTOPBUILT: prebuilt={} built_at={} bar_first_paint_ms={} battery={} dock={} swept={} -> {} ::",
            prebuilt as u8, if at_login { "login" } else { "stage" }, bar_ms, (battery == "painted") as u8, dock as u8, swept, crate::tests::boot_word(pass) // SMALLFIX7 (B501): a record at boot
        ); #[cfg(all(target_arch = "x86_64", feature = "installdemo"))] crate::install::abimage::desktop_built(pass); // ABIMAGE (B683): a PASS on the loader's trial boot promotes KERNEL.NEW -> KERNEL.ELF. LINE-NEUTRAL append, code first
    }
}

/// Log Out: the desktop object goes — the bar off, unbuilt, one composite vacates the bar's and the dock's pixels.
pub fn teardown(why: &'static str) {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] memcensus::before(why); OWED_AT.store(0, Release); #[cfg(feature = "quarry")] super::quarry::undo::clear(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] super::launcher::filesearch::icon_cache_clear(); // FSEARCHICONS (B760): the Files icons' type cache goes with the session (LINE-NEUTRAL, code before comment). crawl A 1: the undo journal goes with the session
    probe_reset();
    PAINT_AT.store(0, Release);
    LAST_BATT.store(u32::MAX, Relaxed);
    if !BUILT.swap(false, AcqRel) {
        return;
    }
    let off = super::menubar::set_enabled(false);
    super::wm::composite();
    serial_println!("[desktop] torn down why={} bar_off={}", why, off as u8);
}

// JOBSCAN (B497): the login's deferred work (the jobs scan, the owed filetypes registry) waits for the bar.
/// The last build's `bar_ms` + 1 (`0` = never said).
static LAST_BAR_MS: AtomicU64 = AtomicU64::new(0);

/// Is the desktop built and its first paint read back (nothing owed, nothing pending)?
pub fn settled() -> bool {
    BUILT.load(Acquire) && OWED_AT.load(Acquire) == 0 && PAINT_AT.load(Acquire) == 0
}

/// The last build's `bar_ms` (`None` = no build said yet).
pub fn last_bar_ms() -> Option<u64> {
    match LAST_BAR_MS.load(Relaxed) {
        0 => None,
        n => Some(n - 1),
    }
}

// KVMLAT2 (B576): THE BAR'S SPAN, SPLIT. Image 26's `[desktop] built at=login ok bar_ms=425` held a 12801 -> 12960 ms
// span the wire did not explain. The `[desktop] built` line now ends `held_ms=<ask -> the first pass that found the
// session's stage published (furniture_held)> batt_ms=<that pass -> the build (the battery source's bounded wait)>
// gap_max_ms=<the longest gap between two service passes from the ask to the line>` — bar_ms minus those two is the
// first paint's read-back; a large gap_max_ms names the pass that ran something else (the HDA walk, B576) between.
static HELD_AT: AtomicU64 = AtomicU64::new(0);
static LAST_PASS: AtomicU64 = AtomicU64::new(0);
static HELD_MS: AtomicU64 = AtomicU64::new(0);
static BATT_MS: AtomicU64 = AtomicU64::new(0);
static GAP_MAX_MS: AtomicU64 = AtomicU64::new(0);

/// A new ask (or a teardown): the span's readings start over.
fn probe_reset() { #[cfg(all(target_arch = "x86_64", feature = "wc"))] steps::reset(); // FIRSTLOGIN (B636). LINE-NEUTRAL append, code first
    for a in [&HELD_AT, &LAST_PASS, &HELD_MS, &BATT_MS, &GAP_MAX_MS] {
        a.store(0, Relaxed);
    }
}

/// A service pass while the build is owed or its paint pending: the gap since the previous one.
fn probe_pass() {
    let now = crate::arch::ms().max(1); #[cfg(all(target_arch = "x86_64", feature = "wc"))] steps::pass(); // FIRSTLOGIN (B636): the passes the span took. LINE-NEUTRAL append, code first
    let last = LAST_PASS.swap(now, Relaxed);
    if last != 0 {
        GAP_MAX_MS.fetch_max(now.saturating_sub(last), Relaxed);
    }
}

/// The build ran (ask stamp `at`): the stage wait and the battery wait, fixed.
fn probe_built(at: u64) {
    let (now, held_at) = (crate::arch::ms(), HELD_AT.load(Relaxed));
    let held_at = if held_at == 0 { now } else { held_at };
    HELD_MS.store(held_at.saturating_sub(at), Relaxed);
    BATT_MS.store(now.saturating_sub(held_at), Relaxed);
}

// FIRSTLOGIN (rmbp-ledger B636): THE BAR'S STEPS, NAMED — and the starter that ran inside them. Flight 34 boot 1 (a fresh
// card, the first login): `[desktop] built at=login ok bar_ms=341`; boot 2 (same card): `bar_ms=40`. The wire
// (f34-boot1.log 15:01:19Z) puts NO first-login work in that span: the home, the prefs, the settings, the Holocron ring
// and the KDF all print BEFORE `[login] session open` (they ran on the submit's worker), and the ask comes after
// `[filetypes] login=none … ms=11`. What sits between the ask and the paint is `[usbnet] bring-up try=0 of 3
// kind=ax88179 … ms=333 -> armed`: the dongle was plugged at boot 1 (unplugged at boot 2's login — its bring-up is
// 15:27:51Z there), its class bring-up is held by `boot::services_gate("usbnet")` until the session's ignition
// (drivers/xhci/usbnet.rs `bringup_pending`), and it then runs in the usb-pump's `xhci` step — the SAME loop whose
// `desktop-app` step runs [`service`] (main.rs, `lag::P_XHCI` before `lag::P_DESKAPP`), so the build's passes stopped
// for 333 ms and the battery's first poll (`[status] poll n=1`, the next line) came after it. KVMLAT2's HDA walk was
// the same shape (B576); this is its second tenant. So: (1) the row below says which step of the span the time went
// to and whether that step was a pump gap (another step of the loop running between two passes) rather than its own
// work; (2) [`starter_holds`] is KVMLAT2's `hda::bar_holds` made one call for every pump starter — a class bring-up
// asks it after its services gate and waits (bounded) while the desktop is owed. Row, said once per build and only
// when `bar_ms > STEPS_OVER_MS`: `[desktop] bar steps=stage:<n>,batt:<n>,build:<n>,paint:<n> bar_ms=<n>
// gap_max_ms=<n> passes=<n> worst=<step>:<ms> why=<pump-gap|own> held_starters=<a+b|none>` — stage = the ask to the
// first pass that found the session's stage published, batt = that pass to the build (the battery source's bounded
// wait), build = the build's own body (enable, wallpaper rearm, the composite), paint = the rest (the first paint's
// read-back); `why=pump-gap` when the longest gap between two passes is at least half the worst step.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
mod steps {
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed}};

    /// The row prints only past this (boot 2's bar is 40 ms; the target is within 2x of it).
    pub const STEPS_OVER_MS: u64 = 100;
    /// The starters [`super::starter_holds`] knows by name (bit i of [`HELD`] / [`SAID`]); any other is `other`.
    const STARTERS: [&str; 5] = ["usbnet", "bt", "wifi", "hda", "other"];
    /// A starter waits at most this long from the first hold (= `fs::jobs::BAR_WAIT_MS`, KVMLAT2's HDA fallback,
    /// restated here because `fs::jobs` rides `unafs`): a desktop that never settles costs the bring-up that bound.
    const STARTER_WAIT_MS: u64 = 10_000;

    static BUILD_MS: AtomicU64 = AtomicU64::new(0);
    static PASSES: AtomicU32 = AtomicU32::new(0);
    /// Starters held behind the bar since the last ask (bits of [`STARTERS`]).
    static HELD: AtomicU32 = AtomicU32::new(0);
    /// Starters whose release line was said (once per boot each).
    static SAID: AtomicU32 = AtomicU32::new(0); pub(super) fn held_or_said() -> u32 { SAID.load(Relaxed) | HELD.load(Relaxed) } pub(super) fn bit_of(who: &str) -> u32 { bit(who) } // IDLENET (B672): the held-starter census for `net_starters_held` (LINE-NEUTRAL append)
    /// The first hold's stamp (`ms().max(1)`, 0 = none yet): the bound runs from here.
    static HOLD_T0: AtomicU64 = AtomicU64::new(0);

    pub(super) fn reset() {
        BUILD_MS.store(0, Relaxed);
        PASSES.store(0, Relaxed);
        HELD.store(0, Relaxed);
    }

    pub(super) fn pass() {
        PASSES.fetch_add(1, Relaxed);
    }

    pub(super) fn built(t0: u64) {
        BUILD_MS.store(crate::arch::ms().saturating_sub(t0), Relaxed);
    }

    fn bit(who: &str) -> u32 {
        1 << STARTERS.iter().position(|s| *s == who).unwrap_or(STARTERS.len() - 1)
    }

    /// [`super::starter_holds`]'s body: `true` = hold `who` this pass.
    pub(super) fn holds(who: &'static str) -> bool {
        let now = crate::arch::ms().max(1);
        let t0 = match HOLD_T0.compare_exchange(0, now, AcqRel, Acquire) { Ok(_) => now, Err(v) => v };
        let waited = now.saturating_sub(t0);
        let settled = super::settled();
        // DONGLEBOOT (B658): the render task's quiet since the build got past its stage wait (HELD_AT) — or since
        // the hold began, whichever is later — counted only while the build is in flight (owed past its stage, or
        // its first paint pending): that is when the build is waiting on a composite.
        let held_at = super::HELD_AT.load(Relaxed);
        let in_flight = held_at != 0 && (super::OWED_AT.load(Acquire) != 0 || super::PAINT_AT.load(Acquire) != 0);
        let quiet = if in_flight { now.saturating_sub(RENDER_SEEN_MS.load(Relaxed).max(held_at).max(t0)) } else { 0 };
        let Some(why) = release_why(settled, waited, in_flight, quiet) else {
            HELD.fetch_or(bit(who), Relaxed);
            return true;
        };
        if SAID.fetch_or(bit(who), AcqRel) & bit(who) == 0 {
            if why == "render-wedged" {
                serial_println!("[desktop] starter after-bar who={} waited_ms={} why={} render_quiet_ms={} (DONGLEBOOT: the bar cannot paint while the render task is stuck; the starter does not wait out the bound)", who, waited, why, quiet);
            } else {
                serial_println!("[desktop] starter after-bar who={} waited_ms={} why={}", who, waited, why);
            }
        }
        false
    }

    /// DONGLEBOOT (B658): the render task composed this long ago (`ms().max(1)`, 0 = never seen).
    static RENDER_SEEN_MS: AtomicU64 = AtomicU64::new(0);
    /// DONGLEBOOT (B658): the build in flight and the render task silent this long = the render task is wedged; a
    /// held starter goes now. Three times the first paint's read-back bound: a healthy build composites within it.
    pub(super) const RENDER_WEDGE_MS: u64 = 3 * super::PAINT_WAIT_MS;

    /// The render task's stamp, from [`super::built`] (`strip::compose_all`'s gate). Off the render task: nothing.
    pub(super) fn render_seen() {
        if matches!(crate::arch::sched::current_name(), Some(n) if n.starts_with("render")) {
            RENDER_SEEN_MS.store(crate::arch::ms().max(1), Relaxed);
        }
    }

    /// DONGLEBOOT (B658): the starter's release rule, pure (the fixture drives it). `None` = hold.
    /// `settled` → `settled`; the build in flight with the render task quiet for [`RENDER_WEDGE_MS`] →
    /// `render-wedged`; past [`STARTER_WAIT_MS`] → `timeout`.
    pub(super) fn release_why(settled: bool, waited: u64, in_flight: bool, render_quiet_ms: u64) -> Option<&'static str> {
        if settled {
            Some("settled")
        } else if in_flight && render_quiet_ms >= RENDER_WEDGE_MS {
            Some("render-wedged")
        } else if waited >= STARTER_WAIT_MS {
            Some("timeout")
        } else {
            None
        }
    }

    /// `tests dongleboot` leg 4: the rule's table. `(cases, ok)`.
    pub(super) fn release_table() -> (u32, u32) {
        let w = RENDER_WEDGE_MS;
        let cases: [((bool, u64, bool, u64), Option<&str>); 6] = [
            ((true, 40, true, 0), Some("settled")),
            ((false, w + 10, true, w + 10), Some("render-wedged")),
            ((false, w + 10, true, 10), None),
            ((false, w + 10, false, 0), None),
            ((false, STARTER_WAIT_MS, false, 0), Some("timeout")),
            ((false, 100, true, w - 1), None),
        ];
        let ok = cases.iter().filter(|(a, want)| release_why(a.0, a.1, a.2, a.3) == *want).count() as u32;
        (cases.len() as u32, ok)
    }

    pub(super) fn say(bar_ms: u64) {
        if bar_ms <= STEPS_OVER_MS {
            return;
        }
        let (stage, batt, gap) = (super::HELD_MS.load(Relaxed), super::BATT_MS.load(Relaxed), super::GAP_MAX_MS.load(Relaxed));
        let build = BUILD_MS.load(Relaxed);
        let paint = bar_ms.saturating_sub(stage.saturating_add(batt).saturating_add(build));
        let (wn, wv) = [("stage", stage), ("batt", batt), ("build", build), ("paint", paint)].into_iter().fold(("-", 0u64), |a, p| if p.1 > a.1 { p } else { a });
        let why = if gap > 0 && gap.saturating_mul(2) >= wv { "pump-gap" } else { "own" };
        let held = HELD.load(Relaxed);
        let mut names = alloc::string::String::new();
        for (i, s) in STARTERS.iter().enumerate() {
            if held & (1 << i) != 0 {
                if !names.is_empty() {
                    names.push('+');
                }
                names.push_str(s);
            }
        }
        serial_println!(
            "[desktop] bar steps=stage:{},batt:{},build:{},paint:{} bar_ms={} gap_max_ms={} passes={} worst={}:{} why={} held_starters={}",
            stage, batt, build, paint, bar_ms, gap, PASSES.load(Relaxed), wn, wv, why, if names.is_empty() { "none" } else { names.as_str() }
        );
    }
}

/// FIRSTLOGIN (B636): **may a usb-pump starter `who` run its bring-up now?** `true` = not yet: the desktop is not
/// settled (its build owed or its first paint pending — or not asked yet: the services open at the ignition, a few ms
/// before `login::close_into_session` asks), bounded by `STARTER_WAIT_MS` from the first hold. Asked AFTER the
/// starter's `boot::services_gate`, from the pump (never under a controller lock). Said once per starter at release:
/// `[desktop] starter after-bar who=<w> waited_ms=<n> why=<settled|timeout>`; a held starter is named on the bar's
/// steps row (`held_starters=`).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn starter_holds(who: &'static str) -> bool {
    steps::holds(who)
}

/// DONGLEBOOT (rmbp-ledger B658) — `tests dongleboot`: flight 35 boot 2's wedge, leg by leg, on whatever disks this
/// machine has (QEMU: `-device usb-net` + an AHCI disk; the bench: the NIC at power-on, the macOS SSD).
///
/// 1. `prefs_stat` — the prefs delete watch's stats, run its way, after one warm call (the store's table is decided
///    once): `mounts_walked=1` and ZERO AHCI reads across the pass = `home-only`. A FAT root = `skip(fat-root)`.
/// 2. `ahci_bound` — one READ on the first AHCI disk made to miss the REAL `T_CMD_MS` (the poll ignores completion):
///    the `[ahci] cmd timeout port=N ms=<n> -> port marked` line, the port lock's whole hold within
///    `T_CMD_MS + T_PORT_MS`, the next read refused at once, then the port restarted and reading = `ok(<hold ms>)`.
/// 3. `render_spin` — the fixture holds the port lock and reads AS the render task: refused, with `<ms>` of spin
///    (0 = it never waited).
/// 4. `starter` — the usbnet starter's release rule over its six cases (settled, render-wedged, render live, no
///    build in flight, the 10 s bound, just under the wedge bound) = `released`.
///
/// `:: DONGLEBOOT: prefs_stat=<home-only|…> ahci_bound=<ok(<ms>)|…> render_spin=<ms> starter=<released|…> -> PASS|FAIL ::`
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn dongleboot_selftest() {
    use alloc::string::String;
    // ── 1. the prefs stat ──────────────────────────────────────────────────────────────────────────────────────
    let _ = crate::prefs::dongleboot_stat_probe(); // warm: the store's table decided (one full table, once)
    // a stat on a native root reads the root's own disk: that one is not counted
    #[cfg(feature = "ahciroot")]
    let root = crate::install::ahciroot::root_port().and_then(crate::drivers::block::ahci_ix_of_port);
    #[cfg(all(feature = "ahci", not(feature = "ahciroot")))]
    let root = None;
    let (walked, dev, _dom, _n, native) = crate::prefs::dongleboot_stat_probe();
    // the count is the whole machine's: another task's reads can only add to the stat's own, so the least is its bound
    #[cfg(feature = "ahci")]
    let reads = (0..16).map(|_| {
        let n = || crate::drivers::ahci::dongle::reads(root);
        let r0 = n();
        crate::prefs::dongleboot_stat_probe();
        let r = n() - r0;
        crate::arch::sched::sleep_ms(r.min(20));
        r
    }).min().unwrap_or(0);
    #[cfg(not(feature = "ahci"))]
    let reads = 0u64;
    let (prefs_word, prefs_ok): (String, bool) = if !native {
        (alloc::format!("skip(fat-root walked={})", walked), true)
    } else if walked == 1 && reads == 0 {
        (String::from("home-only"), true)
    } else {
        (alloc::format!("leaked(walked={} ahci_reads={})", walked, reads), false)
    };
    // ── 2. the AHCI bound, 3. the render task ──────────────────────────────────────────────────────────────────
    #[cfg(feature = "ahci")]
    let (bound_word, bound_ok, spin_word, spin_ok) = {
        use crate::drivers::ahci::dongle;
        let (bw, bo) = match dongle::bound_probe() {
            None => (String::from("skip(no-disk)"), true),
            Some(b) => {
                let ok = b.timed_out && b.cmd_ms <= 1000 + 2 && b.hold_ms <= dongle::HOLD_CEIL_MS && b.marked && b.refused_after && b.refused_us < 1000 && b.revived;
                if ok {
                    (alloc::format!("ok({})", b.hold_ms), true)
                } else {
                    (alloc::format!("fail(port={} timed_out={} cmd_ms={} hold_ms={} marked={} refused_after={} refused_us={} revived={})", b.port, b.timed_out as u8, b.cmd_ms, b.hold_ms, b.marked as u8, b.refused_after as u8, b.refused_us, b.revived as u8), false)
                }
            }
        };
        let (refused, spin_us) = dongle::render_probe();
        let (sw, so) = if refused { (alloc::format!("{}", spin_us / 1000), spin_us < 1000) } else { (String::from("not-refused"), false) };
        (bw, bo, sw, so)
    };
    #[cfg(not(feature = "ahci"))]
    let (bound_word, bound_ok, spin_word, spin_ok) = (String::from("skip(unbuilt)"), true, String::from("0"), true);
    // ── 4. the starter ─────────────────────────────────────────────────────────────────────────────────────────
    let (cases, ok) = steps::release_table();
    let starter_ok = cases == ok;
    let starter_word = if starter_ok { String::from("released") } else { alloc::format!("rule({}/{})", ok, cases) };
    #[cfg(feature = "ahci")]
    let census = { let (t, rr, br, mh) = crate::drivers::ahci::dongle::census(); alloc::format!("timeouts={} render_refused={} busy_refused={} max_hold_ms={}", t, rr, br, mh) };
    #[cfg(not(feature = "ahci"))]
    let census = String::from("ahci=unbuilt");
    let pass = prefs_ok && bound_ok && spin_ok && starter_ok;
    serial_println!(
        ":: DONGLEBOOT: prefs_stat={} ahci_bound={} render_spin={} starter={} -> {} :: device={} wedge_ms={} {}",
        prefs_word, bound_word, spin_word, starter_word, if pass { "PASS" } else { "FAIL" }, dev, steps::RENDER_WEDGE_MS, census
    );
}

// MEMLINE (rmbp-ledger B677; BP-bar-24 "the desktop costs what it draws … a memory line at `[desktop] built` ≤ 64 MB",
// BP-bar-9 "Log Out then log in … the heap high-water returns"). Until this arc the bar's memory half had no line: the
// kernel had a census (`allocator::heap_census`, EL0MEM) but no high-water, and the build said nothing about memory.
// THE MECHANISM: the build's ASK ([`build`], the CAS that owes it) opens a high-water window in the allocator
// ([`mem_ask`] → `allocator::heap_high_reset`); every granted allocation raises the mark under the heap lock; the
// build's LINE ([`say`]) reads three numbers — `heap_kb` = the heap's `used` at the line, `high_kb` = the most the heap
// held from the ask to the line (the kernel's whole heap, the back buffer included: the furniture's transients are
// inside it), `furniture_kb` = the bytes of panel the furniture OWNS (every present `strip::rects` tenant, w x h x the
// panel's bytes per pixel — the strips compose in a static scratch and write the scan-out, so their cost is the panel
// they draw, not a heap surface; `?` = the panel writer was busy at the line). The FIRST build's `high_kb` is the
// boot's reference; every later build (a Log Out then a log in, or the fixture's rebuild) prints `high_delta_pct` =
// (high - first) x 100 / first, signed, truncated (the first build prints 0 against itself). The bar is 64 MB
// (`BAR_KB`): `under=1` when `high_kb + furniture_kb <= BAR_KB` — reported, not enforced (QEMU's panel and heap are
// not the bench's).
// `tests memline`: a boot whose desktop was never built SKIPs; one with a second build already said (an operator's
// Log Out then log in) scores that build (`src=logout`); otherwise the fixture rebuilds the DESKTOP OBJECT — the very
// pair Log Out and login call, [`teardown`] then [`build`] — and waits (bounded) for its line (`src=rebuild`; the
// session is not ended: the fixture cannot type a password on the bench). PASS = measured (a build line read after the
// first, the panel read) and `logout_delta_pct <= 2`.
// `:: MEMLINE: heap_kb=<n> high_kb=<n> furniture_kb=<n> bar_kb=65536 under=<0|1> logout_delta_pct=<n> -> PASS|FAIL ::
// src=<logout|rebuild> builds=<n> first_high_kb=<n>`.
/// MEMLINE (B677): the bar's memory line, in KiB (BP-bar-24: kernel + furniture ≤ 64 MB at the desktop).
pub const BAR_KB: u64 = 64 * 1024;
/// MEMLINE (B677): the fixture's rebuild gets this long to say its line (the build's own bounds: battery 500 ms, first
/// paint 500 ms, plus the stage and pump gaps).
const REBUILD_WAIT_MS: u64 = 3_000;
/// The first build's high-water, bytes (`0` = no build said yet): the boot's reference.
static MEM_FIRST_HIGH: AtomicU64 = AtomicU64::new(0);
/// The last build's readings, bytes; `MEM_FURN` = `u64::MAX` when the panel writer was busy at the line.
static MEM_USED: AtomicU64 = AtomicU64::new(0);
static MEM_HIGH: AtomicU64 = AtomicU64::new(0);
static MEM_FURN: AtomicU64 = AtomicU64::new(u64::MAX);
static MEM_DELTA: AtomicI64 = AtomicI64::new(0);
/// Build lines said this boot (every [`say`]).
static MEM_BUILDS: AtomicU32 = AtomicU32::new(0);

/// One build's memory, as its line prints it.
struct MemLine {
    heap_kb: u64,
    high_kb: u64,
    furniture_kb: Option<u64>,
    delta_pct: i64,
}

/// `<n>` KiB, or `?` when the reading was refused.
struct Kb(Option<u64>);

impl core::fmt::Display for Kb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(n) => write!(f, "{}", n),
            None => f.write_str("?"),
        }
    }
}

/// The build's ask: the heap's high-water window opens here.
fn mem_ask() {
    let _ = crate::allocator::heap_high_reset(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::allocator::census::arm(); // MEMLINE2 (B821): the owner census arms at the build's ask. LINE-NEUTRAL append, code first
}

/// The panel bytes every present furniture strip owns (`None` = the panel writer busy: no geometry to ask with).
fn furniture_bytes() -> Option<u64> {
    let info = super::panel_info_nonblocking()?;
    let mut rs = [None; super::strip::STRIP_MAX];
    let _ = super::strip::rects(info.width, info.height, &mut rs);
    Some(rs.iter().flatten().map(|&(_, _, w, h)| (w as u64) * (h as u64) * (info.bytes_per_pixel as u64)).sum())
}

/// `(now - first) x 100 / first`, signed, truncated; `0` with no reference.
fn delta_pct(first: u64, now: u64) -> i64 {
    if first == 0 {
        return 0;
    }
    (now as i64 - first as i64) * 100 / first as i64
}

/// The build's line: read the heap and the furniture, fix the boot's reference on the first build, count the build.
fn mem_note() -> MemLine {
    let used = crate::allocator::heap_used() as u64;
    let high = (crate::allocator::heap_high() as u64).max(used);
    let furn = furniture_bytes(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] memcensus::at_build(); // MEMLINE2 (B821): the census at every build line (the first is the reference). LINE-NEUTRAL append, code first
    let first = MEM_FIRST_HIGH.compare_exchange(0, high.max(1), AcqRel, Acquire).err().unwrap_or(high.max(1));
    let delta = delta_pct(first, high);
    MEM_USED.store(used, Relaxed);
    MEM_HIGH.store(high, Relaxed);
    MEM_FURN.store(furn.unwrap_or(u64::MAX), Relaxed);
    MEM_DELTA.store(delta, Relaxed);
    MEM_BUILDS.fetch_add(1, Release);
    MemLine { heap_kb: used / 1024, high_kb: high / 1024, furniture_kb: furn.map(|b| b / 1024), delta_pct: delta }
}

/// MEMLINE (rmbp-ledger B677) — `tests memline`: the desktop's memory line and the Log Out round trip's high-water
/// (the section above). `:: MEMLINE: heap_kb=<n> high_kb=<n> furniture_kb=<n> bar_kb=65536 under=<0|1>
/// logout_delta_pct=<n> -> PASS|FAIL :: src=<logout|rebuild> builds=<n> first_high_kb=<n>`.
pub fn memline_selftest() {
    let builds0 = MEM_BUILDS.load(Acquire);
    let no = |v: &str| serial_println!(":: MEMLINE: -> {}", v);
    if builds0 == 0 {
        return no("SKIP :: reason=no-desktop-built");
    }
    // A boot battery's log-ins and log-outs have other fixtures between them, so there the round trip is this fixture's own.
    if memline_logout_refused(builds0) { return; }
    let src = if builds0 >= 2 && !cfg!(feature = "tests-at-boot") {
        "logout"
    } else {
        crate::allocator::heap_high_reset(); // the peak of this round trip, not of a fixture before it
        teardown("memline");
        build("memline");
        let t0 = crate::arch::ms();
        while MEM_BUILDS.load(Acquire) == builds0 {
            if crate::arch::ms() - t0 >= REBUILD_WAIT_MS {
                return no("FAIL :: reason=no-build-line"); // r44: never the numbers of a build before it
            }
            #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
            service(); // no device-service pass off x86: drive the build and its read-back from here
            crate::arch::sched::yield_now();
        }
        "rebuild"
    };
    let (builds, first) = (MEM_BUILDS.load(Acquire), MEM_FIRST_HIGH.load(Relaxed));
    let (used, high, furn, delta) = (MEM_USED.load(Relaxed), MEM_HIGH.load(Relaxed), MEM_FURN.load(Relaxed), MEM_DELTA.load(Relaxed)); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let (delta, rl) = memcensus::report(first, high, delta, src); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let src = rl.as_str(); // MEMLINE2 (B821): the census lines; the delta scored is net of the count-once growth (raw printed beside). MEMLINEREBUILD (B1009): a rebuild scored net of the session's retained set; `src=` carries `retained_kb= leaked_kb=`. LINE-NEUTRAL append, code first
    let (high_kb, furn_kb) = (high / 1024, (furn != u64::MAX).then_some(furn / 1024));
    let pass = high > 0 && furn_kb.is_some() && delta < 3;
    serial_println!(
        ":: MEMLINE: heap_kb={} high_kb={} furniture_kb={} bar_kb={} under={} logout_delta_pct={} -> {} :: src={} builds={} first_high_kb={}",
        used / 1024, high_kb, Kb(furn_kb), BAR_KB, (high_kb + furn_kb.unwrap_or(0) <= BAR_KB) as u8, delta, if pass { "PASS" } else { "FAIL" }, src, builds, first / 1024
    );
}

/// IDLENET (rmbp-ledger B672) — `tests nicabsent`'s census: how many of `names` the bar held this boot (said released
/// after a hold — the `[desktop] starter after-bar who=` line — or held now — `held_starters=`). A name the bar does not
/// know counts as the `other` starter.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn net_starters_held(names: &[&str]) -> u32 {
    let b = steps::held_or_said();
    names.iter().filter(|n| b & steps::bit_of(n) != 0).count() as u32
}

/// AGING (rmbp-ledger B695, BP-bar-9) — `tests aging`'s read of one cycle's build: `(build lines said this boot, the
/// last build's bar_ms, the last build's high-water KiB)`. The counter is stored last in [`say`] (`mem_note`, Release),
/// so a count read past the cycle's pre-login value carries that build's `bar_ms` and `high_kb`.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "login"))]
pub fn aging_reading() -> (u32, Option<u64>, u64) {
    (MEM_BUILDS.load(Acquire), last_bar_ms(), MEM_HIGH.load(Relaxed) / 1024)
}

// MEMLINE2 (rmbp-ledger B821, BP-video-18, BP-cores-22) — WHO HOLDS THE SESSION'S HEAP. Flight 37 boot 1: the first build
// `high_kb=96685`, the fixture's rebuild 37 min later `heap_kb=139000 high_kb=139000` — the rebuild added ~0, the 43 % is
// what the session accumulated and [`teardown`] does not free (it frees Quarry's undo and the Files icon cache only).
// The allocator's owner census (`allocator::census`, armed at the first build's ask by [`mem_ask`]) is read three
// times: FIRST at the boot's first build line, BEFORE at [`teardown`]'s first line, AFTER at every later build line
// ([`mem_note`]). `tests memline` prints it and scores the round trip NET of the count-once set — the bounded pools
// that are built once and reused, never a leak: `stage` (wm's STAGE, STAGE_CPUS x MAX_STAGE_BYTES), `shadow`
// (PACE_SHADOW, pooled per slot), `wallpaper` (WALL + RETIRED, two pictures by the Snap grace), `help` (the index, once
// per boot). once_bytes = their growth since FIRST; `logout_delta_pct` = delta_pct(first_high, high - once_bytes), and
// `raw_delta_pct` (the B677 number) is printed beside it. Nothing is freed here. Lines:
// `[memline] census tag=<name|task:<n>> kb=<before>-><after> first_kb=<n>` (<= 10, by |after - first|) ·
// `[memline] census untracked_kb=<first>/<before>-><after> dropped=<n>` ·
// `[memline] top <name>:<+-kb>,… once_kb=<n> once=stage,shadow,wallpaper,help raw_delta_pct=<n>`.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
mod memcensus {
    use crate::allocator::census::{self, Snapshot};
    use core::fmt::Write;

    const FIRST: usize = 0;
    const BEFORE: usize = 1;
    const AFTER: usize = 2;
    /// The count-once set (census tag names).
    const ONCE: [&str; 7] = ["stage", "shadow", "wallpaper", "help", "gen7-held", "slot-record", "login-surface"]; // SLOTRECTAG (B1030): the slot record joins the count-once set. LOGINFURNITUREONCE (B1041): the login furniture's grow-once surface joins it
    /// FIRST, BEFORE, AFTER. Each snapshot is taken (heap lock) before this lock: the two never nest.
    static SNAPS: crate::sync::Mutex<[Option<Snapshot>; 3]> = crate::sync::Mutex::new([None; 3]);
    /// MEMLINE-LOGOUT (B1032): BEFORE was taken at the Log Out's first line ([`logout_first`]); the logout's own
    /// teardown keeps it (one-shot, consumed by `before("logout")`).
    static LOGOUT_BEFORE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    /// A build line: the first is the boot's reference, every later one is AFTER.
    pub(super) fn at_build() {
        let s = census::snapshot();
        let mut g = SNAPS.lock();
        if g[FIRST].is_none() {
            g[FIRST] = Some(s);
        } else {
            g[AFTER] = Some(s); super::MEM_BEFORE_NEWER.store(false, core::sync::atomic::Ordering::Release);
        }
    }

    /// [`super::teardown`]'s first line: what the session held (a Log Out's BEFORE is its first line's, kept).
    pub(super) fn before(why: &str) {
        if why == "logout" && LOGOUT_BEFORE.swap(false, core::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let s = census::snapshot();
        SNAPS.lock()[BEFORE] = Some(s); super::MEM_BEFORE_NEWER.store(true, core::sync::atomic::Ordering::Release);
    }

    // MEMLINEREBUILD (rmbp-ledger B1009, BP-video-18). Flight 38 boot 1: `logout_delta_pct=29 -> FAIL :: src=rebuild`
    // with the round trip FLAT (census BEFORE == AFTER, three rebuilds at one heap_kb, MEMLEAK leak_rows=0) — the 29 %
    // was the session's growth between the first build and the teardown, held by non-desktop owners (the boot list's
    // fixture children, the render task, the U5x launcher), charged to the desktop by scoring against FIRST's high.
    // retained = BEFORE.used - FIRST.used (any owner, the session's growth before the teardown); leaked = AFTER.used -
    // BEFORE.used, signed (the round trip's net; negative = teardown freed session state). `src=rebuild` (the
    // fixture's own teardown just took BEFORE) scores delta_pct(first_high, high - retained - once_rt), once_rt = the
    // count-once tags' growth BEFORE -> AFTER (their FIRST -> BEFORE growth is inside retained): a round-trip leak or a
    // fatter build transient still lands in `high`. MEMLINE-LOGOUT (B1032): `src=logout` takes the same [`net_high`]; its
    // BEFORE is the Log Out's first line (login.rs, before `users::logout`; [`logout_first`]), so the per-login state
    // cancels. The second value is `<src> retained_kb=<n> leaked_kb=<n>` (`?` unread) for the `:: MEMLINE:` line.
    /// `tests memline`: print the census and return the delta net of the count-once growth (`raw` when unread), with
    /// the `src=` word carrying `retained_kb= leaked_kb=` (MEMLINEREBUILD B1009).
    pub(super) fn report(first_high: u64, high: u64, raw: i64, src: &str) -> (i64, alloc::string::String) {
        let snaps = *SNAPS.lock();
        let (Some(f), Some(a)) = (snaps[FIRST], snaps[AFTER]) else {
            serial_println!("[memline] census absent first={} after={} raw_delta_pct={}", snaps[FIRST].is_some() as u8, snaps[AFTER].is_some() as u8, raw);
            return (raw, alloc::format!("{} retained_kb=? leaked_kb=?", src));
        };
        let b = snaps[BEFORE].unwrap_or(a);
        // Every owner any of the three saw, with its growth since FIRST; largest |growth| first.
        let mut keys: [Option<(&'static str, bool, i64)>; 3 * census::ROWS] = [None; 3 * census::ROWS];
        let mut n = 0usize;
        for s in [&f, &b, &a] {
            for r in s.rows.iter().flatten() {
                if n < keys.len() && !keys[..n].iter().flatten().any(|k| k.0 == r.name && k.1 == r.tagged) {
                    keys[n] = Some((r.name, r.tagged, a.bytes_of(r.name, r.tagged) as i64 - f.bytes_of(r.name, r.tagged) as i64));
                    n += 1;
                }
            }
        }
        let keys = &mut keys[..n];
        keys.sort_unstable_by_key(|k| core::cmp::Reverse(k.map_or(0, |k| k.2.unsigned_abs())));
        for &(name, tagged, _) in keys.iter().flatten().take(10) {
            serial_println!(
                "[memline] census tag={}{} kb={}->{} first_kb={}",
                if tagged { "" } else { "task:" }, name, b.bytes_of(name, tagged) / 1024, a.bytes_of(name, tagged) / 1024, f.bytes_of(name, tagged) / 1024
            );
        }
        let untracked = |s: &Snapshot| s.used.saturating_sub(s.tracked) / 1024;
        serial_println!("[memline] census untracked_kb={}/{}->{} dropped={}", untracked(&f), untracked(&b), untracked(&a), a.dropped);
        let once: u64 = ONCE.iter().map(|t| a.bytes_of(t, true).saturating_sub(f.bytes_of(t, true))).sum();
        let mut top = alloc::string::String::new();
        for &(name, tagged, d) in keys.iter().flatten().take(5) {
            if !top.is_empty() {
                top.push(',');
            }
            let _ = write!(top, "{}{}:{:+}", if tagged { "" } else { "task:" }, name, d / 1024);
        }
        if top.is_empty() {
            top.push('-');
        }
        serial_println!("[memline] top {} once_kb={} once=stage,shadow,wallpaper,help,gen7-held,slot-record,login-surface raw_delta_pct={}", top, once / 1024, raw);
        let retained = b.used.saturating_sub(f.used); // MEMLINEREBUILD (B1009): the session's growth before the teardown
        let leaked = a.used as i64 - b.used as i64;
        let scored = if snaps[BEFORE].is_some() { net_high(&b, &a, retained, high) } else { high.saturating_sub(once) }; // MEMLINE-LOGOUT (B1032): both arms
        (super::delta_pct(first_high, scored), alloc::format!("{} retained_kb={} leaked_kb={}", src, retained / 1024, leaked / 1024))
    }

    /// MEMLINE-LOGOUT (rmbp-ledger B1032, BP-video-18): MEMLINEREBUILD's (B1009) arithmetic, ONE fn both `src=` arms
    /// take: the build's high net of the session's retained growth and the count-once tags' growth BEFORE -> AFTER.
    fn net_high(b: &Snapshot, a: &Snapshot, retained: u64, high: u64) -> u64 {
        let once_rt: u64 = ONCE.iter().map(|t| a.bytes_of(t, true).saturating_sub(b.bytes_of(t, true))).sum();
        high.saturating_sub(retained.saturating_add(once_rt))
    }

    /// MEMLINE-LOGOUT (B1032): the Log Out's first line (before `users::logout` frees the session): BEFORE is the
    /// session as held; the logout's own teardown keeps it.
    pub(super) fn logout_first() {
        let s = census::snapshot();
        SNAPS.lock()[BEFORE] = Some(s);
        LOGOUT_BEFORE.store(true, core::sync::atomic::Ordering::Release); super::MEM_BEFORE_NEWER.store(true, core::sync::atomic::Ordering::Release);
    }
}

/// MEMLINE-LOGOUT (rmbp-ledger B1032): `login::reopen_after_logout`'s first line past its refusal check, before
/// `users::logout` — the memory census's BEFORE for the Log Out round trip (`tests memline` `src=logout`).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn logout_census() {
    memcensus::logout_first();
}

// LOGINFURNITUREONCE (rmbp-ledger B1041, BP-video-18) — MEMLINE-LOGGEDOUT. `tests memline`'s logout arm (builds >= 2)
// scored whatever FIRST/BEFORE/AFTER held: run while logged out, BEFORE (the newest Log Out's first line) is NEWER
// than AFTER (the previous login's build) and the pair is not a round trip. [`MEM_BEFORE_NEWER`] is set where
// memcensus writes BEFORE (`before`, `logout_first`) and cleared where it writes AFTER (`at_build`); the arm now takes
// B1009's guard by name ([`settled`]) and refuses as a named SKIP, never a FAIL:
// `:: MEMLINE: -> SKIP :: src=logout why=<logged-out|build-in-flight> builds=<n>`.
/// BEFORE was taken after the last AFTER (x86 `wc`: memcensus's three snapshots).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static MEM_BEFORE_NEWER: AtomicBool = AtomicBool::new(false);

/// The logout arm's guard: `true` = refused (the SKIP line said). Logged out = torn down with nothing owed.
fn memline_logout_refused(builds0: u32) -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let newer = MEM_BEFORE_NEWER.load(Acquire);
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    let newer = false;
    let down = !BUILT.load(Acquire) && OWED_AT.load(Acquire) == 0;
    let why = if down {
        "logged-out"
    } else if newer || !settled() {
        "build-in-flight"
    } else {
        return false;
    };
    serial_println!(":: MEMLINE: -> SKIP :: src=logout why={} builds={}", why, builds0);
    true
}
