//! CHARTER: Kernel — kernel-by-ruling (R86 INSTALLBARE: the boot's one phase gate, read by every starter)
//!
//! INSTALLBARE (rmbp-ledger B364, R86 under R77/R80). Peter, flight 22, at the password setter: "nothing should be
//! running! … THAT BLOCK OF MY INPUT SHOULD NOT BE HAPPENING!!!!" The wire under the setter: a shell window minted and
//! swept, the compositor's WC-D valve CLOSED for 29 027 ms with the first key landing the second it reopened, 39
//! `[net]` + 18 `[usbnet]` + bthid + wifi + `[status]` running; and at boot 2's LOGIN SCREEN `[login] installer:
//! stage=desktop`, STAT.ELF, hda, net — because the login screen was a flag (`users::BOOT2`) no starter read.
//!
//! ONE gate, [`phase`], answers for the whole boot:
//!
//! * [`Phase::Setter`] — the store is not read yet, or it says Installer (the first-user form, R100);
//! * [`Phase::LoginScreen`] — the store has users (boot 2) and no session has opened since the boot;
//! * [`Phase::Desktop`] — otherwise; LATCHED by the first session open ([`session_opened`], from
//!   `login::close_into_session`) or the installer's own `user-created` advance ([`ignite`]), so a later Log Out
//!   does not stop what the desktop started.
//!
//! [`phase`] is PURE (atomics only): `wm::create_inner` and `wm::verify_reference` ask it under the window table.
//! [`services_up`] adds the ORDER of the first login (M3): the furniture is re-minted first, and the services
//! (net, usbnet, bt, wifi, hda, status, the ring-3 probes, the WC-D valve) open when the shell window has
//! launched ([`furniture_ready`]) or [`SERVICES_BOUND_MS`] after the ignition, whichever is first.
//! [`services_gate`] is the task-context form: it prints the ONE `[boot] services up` line and the
//! `:: BOOT: login->desktop=` measurement, and counts the starters it held.
//!
//! M2 (the keyboard path): [`key_stamp`] at the EHCI decode while a secret screen is up, [`key_taken`] in
//! `login::consume_key` → `[login] key latency ms=` per key; [`hid_pass`] measures the longest gap between two
//! `service_ehci_hid` passes while a screen is up (the starvation a queue latency cannot see).
//! `tests installbare` ([`installbare_selftest`]) reports the pre-Desktop census.
//!
//! A build without `login` has no installer: [`phase`] answers Desktop from the first instruction.
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

/// The boot's phase. See the module doc.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Setter,
    LoginScreen,
    Desktop,
}

impl Phase {
    pub fn word(self) -> &'static str {
        match self {
            Phase::Setter => "setter",
            Phase::LoginScreen => "login-screen",
            Phase::Desktop => "desktop",
        }
    }
}

/// The Desktop phase is latched (a session opened / the installer advanced).
static LATCH: AtomicBool = AtomicBool::new(false);
/// When the latch was taken by a login or an advance (`arch::ms`, ≥ 1); 0 = the boot never had a pre-Desktop phase
/// that a login ended (a Desktop machine from its first stage, or a non-`login` build).
static IGNITE_MS: AtomicU64 = AtomicU64::new(0);
/// The phase the ignition ended: 0 none, 1 setter, 2 login-screen.
static FROM: AtomicU8 = AtomicU8::new(0);
/// The shell window launched after the ignition (the furniture is up).
static READY_MS: AtomicU64 = AtomicU64::new(0);
/// The `[boot] services up` line has been printed.
static SERVICES_SAID: AtomicBool = AtomicBool::new(false);
/// M3 — the services wait at most this long after the ignition for the furniture to report ready.
pub const SERVICES_BOUND_MS: u64 = 1_500;

/// **THE GATE.** Pure: atomics only, safe under any lock and in any context.
pub fn phase() -> Phase {
    #[cfg(not(feature = "login"))]
    {
        Phase::Desktop
    }
    #[cfg(feature = "login")]
    {
        use crate::fs::users;
        if LATCH.load(Ordering::Acquire) {
            return Phase::Desktop;
        }
        if !users::stage_resolved() {
            return Phase::Setter;
        }
        match users::boot_stage() {
            users::BootStage::Installer | users::BootStage::Unreadable => Phase::Setter, // BUSYACCOUNTS (SR10241): the safe stage is not the Desktop
            users::BootStage::Desktop => {
                if users::boot2_resolved() {
                    Phase::LoginScreen
                } else {
                    Phase::Desktop
                }
            }
        }
    }
}

/// Is the boot at its Desktop?
pub fn desktop() -> bool {
    phase() == Phase::Desktop
}

/// May a SERVICE start (net, usbnet, bt, wifi, hda, status, the ring-3 probes, the WC-D valve)? Pure.
pub fn services_up() -> bool {
    if phase() != Phase::Desktop {
        return false;
    }
    let ig = IGNITE_MS.load(Ordering::Acquire);
    if ig == 0 {
        return true;
    }
    READY_MS.load(Ordering::Acquire) != 0 || crate::arch::ms() >= ig.saturating_add(SERVICES_BOUND_MS)
}

/// [`services_up`] for a starter in TASK context: the first `true` prints the `[boot] services up` line and the
/// `:: BOOT: login->desktop=` measurement; a `false` is counted as a held ask (by starter name).
pub fn services_gate(who: &'static str) -> bool {
    // A store that never answers: `desktop_allowed` owns the bounded wait and its `no-store` Desktop publish. Asked only
    // from the device-service starters (never from under a controller lock: `bt`, `usbnet`), while unresolved.
    #[cfg(feature = "login")]
    if !crate::fs::users::stage_resolved() && who != "bt" && who != "usbnet" {
        let _ = crate::fs::users::desktop_allowed();
    }
    if services_up() {
        if !SERVICES_SAID.swap(true, Ordering::AcqRel) {
            services_line(who);
        }
        return true;
    }
    note_held(who);
    false
}

fn services_line(who: &'static str) {
    let now = crate::arch::ms();
    let ig = IGNITE_MS.load(Ordering::Acquire);
    let ready = READY_MS.load(Ordering::Acquire);
    serial_println!("[boot] services up first={} at={}ms held_starters={} (R86: nothing but the setter / the login dialog ran before this)", who, now, held_count());
    if ig != 0 {
        let from = match FROM.load(Ordering::Relaxed) { 1 => "setter", 2 => "login-screen", _ => "none" };
        let why = if FURN_NONE.load(Ordering::Acquire) { "furniture-none" } else if ready != 0 { "furniture-ready" } else { "bound" }; // LOGINFURN (R88): a bare desktop has no furniture to wait for
        serial_println!(
            ":: BOOT: phase=desktop from={} login->desktop={} services_after_ms={} why={} ::",
            from,
            if ready != 0 { alloc::format!("{}ms", ready.saturating_sub(ig)) } else { alloc::string::String::from("none") },
            now.saturating_sub(ig),
            why
        );
    }
    crate::perf::say(); // PERFREVIEW (B443): the budget line, once, as the session's services start
}

/// M3 — the Desktop phase begins NOW (`why`: `session` from the first login, `user-created` from the installer).
/// Idempotent: the first caller latches, prints `[boot] phase=desktop`, and starts the services clock.
pub fn ignite(why: &'static str) {
    let before = phase();
    if LATCH.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::video::wincap::witness(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::sessionwedge::arm(); // SETTERWEDGE (rmbp-ledger B553): the pump watch is spawned HERE, at the ignition, not at the render task's first lag roll after it (flight 33 boot 1 wedged before that roll: no `[render] watch armed`, so no PUMPWEDGE could exist). LINE-NEUTRAL append, code first. WINDOWCAP (B378, R90): the limit's arming line + the witness, once, at the first desktop
    if before == Phase::Desktop {
        return; // the boot was already a Desktop (no pre-Desktop phase to end): nothing to order
    }
    FROM.store(if before == Phase::LoginScreen { 2 } else { 1 }, Ordering::Relaxed);
    IGNITE_MS.store(crate::arch::ms().max(1), Ordering::Release);
    serial_println!(
        "[boot] phase=desktop from={} why={} at={}ms pre_windows={} pre_starts={} pre_valve={} (R86: the furniture first, then the services)",
        before.word(), why, crate::arch::ms(), PRE_WINDOWS.load(Ordering::Relaxed), PRE_STARTS.load(Ordering::Relaxed), PRE_VALVE.load(Ordering::Relaxed)
    );
    crate::flightring::diet_line(); // WIREDIET (B461): the wire's lines per minute, once, at the desktop
}

/// A session opened at a login screen / the create-user form (`login::close_into_session`).
pub fn session_opened() {
    session_fold_open(); ignite("session"); // CONTINUEREST (rmbp-ledger B1121): the press's line fold opens with the session (file tail); `login::session_line` closes it with ONE `[session] opened` line. LINE-NEUTRAL, code first
}

/// LOGINFURN (R88): the desktop was released with NO furniture — the services do not wait for a shell that is not coming.
static FURN_NONE: AtomicBool = AtomicBool::new(false);
pub fn furniture_none() {
    FURN_NONE.store(true, Ordering::Release);
    furniture_ready();
}

/// LOGINFURN: when the login (or the installer's advance) ignited the Desktop (`arch::ms`); 0 = no pre-Desktop phase.
pub fn ignite_ms() -> u64 {
    IGNITE_MS.load(Ordering::Acquire)
}

/// The shell window launched (`dock::app_launched`): after an ignition, the furniture is up and the services may go.
pub fn furniture_ready() {
    if IGNITE_MS.load(Ordering::Acquire) != 0 && READY_MS.load(Ordering::Acquire) == 0 {
        READY_MS.store(crate::arch::ms().max(1), Ordering::Release);
    }
}

// ── the pre-Desktop census (what `tests installbare` reads) ────────────────────────────────────────────────────

/// Windows minted (owner ≠ 0: not the login screen's own band) while the phase was not Desktop.
static PRE_WINDOWS: AtomicU32 = AtomicU32::new(0);
/// Service starts ([`note_start`]) while the phase was not Desktop.
static PRE_STARTS: AtomicU32 = AtomicU32::new(0);
/// WC-D valve episodes that closed while the phase was not Desktop.
static PRE_VALVE: AtomicU32 = AtomicU32::new(0);
/// The first pre-Desktop service start's name (for the FAIL line).
static FIRST_START: crate::sync::Mutex<&'static str> = crate::sync::Mutex::new("");
/// Distinct starters the gate held, and the total asks.
static HELD: crate::sync::Mutex<[&'static str; 16]> = crate::sync::Mutex::new([""; 16]);
static HELD_ASKS: AtomicU32 = AtomicU32::new(0);

/// `wm::create_inner`: a row is being minted. Pure apart from one atomic add.
pub fn note_window(owner: u64) {
    if owner != 0 && phase() != Phase::Desktop {
        if PRE_WINDOWS.fetch_add(1, Ordering::Relaxed) == 0 {
            PRE_FIRST_OWNER.store(owner, Ordering::Relaxed); // LOGINFURN M3: the FAIL line names the row (flight 23's was SHOTMENU's 0xffffff52, not the setter)
        }
    }
    crate::loginfurn::note_window(owner); // LOGINFURN (R88): the rows minted in the login's settle window
}
/// LOGINFURN M3: the owner of the first row minted before the Desktop (the setter / the login form are owner 0, never counted).
static PRE_FIRST_OWNER: AtomicU64 = AtomicU64::new(0);

/// A service BEGAN its work (the begin point, behind its gate): counted when the phase is not Desktop.
pub fn note_start(who: &'static str) {
    if phase() != Phase::Desktop {
        PRE_STARTS.fetch_add(1, Ordering::Relaxed);
        if let Some(mut f) = FIRST_START.try_lock() {
            if f.is_empty() {
                *f = who;
            }
        }
    }
}

/// `wm::wcdvalve_closed`: a valve episode closed.
pub fn note_valve() {
    if phase() != Phase::Desktop {
        PRE_VALVE.fetch_add(1, Ordering::Relaxed);
    }
}

fn note_held(who: &'static str) {
    HELD_ASKS.fetch_add(1, Ordering::Relaxed);
    if let Some(mut h) = HELD.try_lock() {
        if !h.iter().any(|w| *w == who) {
            if let Some(s) = h.iter_mut().find(|w| w.is_empty()) {
                *s = who;
            }
        }
    }
}

fn held_count() -> usize {
    HELD.try_lock().map(|h| h.iter().filter(|w| !w.is_empty()).count()).unwrap_or(0)
}

// ── M2: the keyboard path ──────────────────────────────────────────────────────────────────────────────────────

/// A secret screen (setter / create-user / login / alert) is on the glass (`login::open_as` / `take_down`).
static SCREEN_UP: AtomicBool = AtomicBool::new(false);
const KR: usize = 32;
static KEY_RING: [AtomicU64; KR] = [const { AtomicU64::new(0) }; KR];
static KEY_HEAD: AtomicU32 = AtomicU32::new(0);
static KEY_TAIL: AtomicU32 = AtomicU32::new(0);
static KEY_N: AtomicU32 = AtomicU32::new(0);
static KEY_MAX: AtomicU64 = AtomicU64::new(0);
/// Pre-Desktop key stats for the fixture: the first key's latency + 1 (0 = none), the max.
static PRE_FIRST_KEY: AtomicU64 = AtomicU64::new(0);
static PRE_KEY_MAX: AtomicU64 = AtomicU64::new(0);
static PRE_KEYS: AtomicU32 = AtomicU32::new(0);
static HID_LAST: AtomicU64 = AtomicU64::new(0);
static HID_GAP_MAX: AtomicU64 = AtomicU64::new(0);
/// M2 bound: the longest a key may take from the EHCI decode to the screen.
pub const KEY_BOUND_MS: u64 = 50;

/// `login`: the screen is up (`true`) / taken down (`false`). A fresh open starts a fresh key queue.
pub fn note_screen(up: bool) {
    if up {
        KEY_TAIL.store(KEY_HEAD.load(Ordering::Acquire), Ordering::Release);
    }
    SCREEN_UP.store(up, Ordering::Release);
}

/// Is a secret screen up (pure)?
pub fn screen_is_up() -> bool {
    SCREEN_UP.load(Ordering::Acquire)
}

/// The EHCI decode pushed a key press: stamp it while a screen is up.
pub fn key_stamp() {
    if !SCREEN_UP.load(Ordering::Acquire) {
        return;
    }
    let h = KEY_HEAD.fetch_add(1, Ordering::AcqRel);
    KEY_RING[h as usize % KR].store(crate::arch::ms().max(1), Ordering::Release);
    let t = KEY_TAIL.load(Ordering::Acquire);
    if h.wrapping_sub(t) >= KR as u32 {
        let _ = KEY_TAIL.compare_exchange(t, h.wrapping_sub(KR as u32 - 1), Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// `login::consume_key` took a key: pop its stamp and print `[login] key latency ms=` (unstamped keys — a fixture's,
/// the serial door's — print nothing).
pub fn key_taken() {
    let stamp = loop {
        let t = KEY_TAIL.load(Ordering::Acquire);
        if t == KEY_HEAD.load(Ordering::Acquire) {
            return;
        }
        let v = KEY_RING[t as usize % KR].load(Ordering::Acquire);
        if KEY_TAIL.compare_exchange(t, t.wrapping_add(1), Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            break v;
        }
    };
    let ms = crate::arch::ms().saturating_sub(stamp);
    let n = KEY_N.fetch_add(1, Ordering::Relaxed) + 1;
    let max = KEY_MAX.fetch_max(ms, Ordering::Relaxed).max(ms);
    if phase() != Phase::Desktop {
        PRE_KEYS.fetch_add(1, Ordering::Relaxed);
        let _ = PRE_FIRST_KEY.compare_exchange(0, ms + 1, Ordering::AcqRel, Ordering::Relaxed);
        PRE_KEY_MAX.fetch_max(ms, Ordering::Relaxed);
    }
    serial_println!(
        "[login] key latency ms={} max={} n={} hid_gap_max_ms={} hid_gap_holder={} bound={} (R86: the screen's input is never blocked; POINTERFEEL B535: the longest gap named by the pump core's holder)",
        ms, max, n, HID_GAP_MAX.load(Ordering::Relaxed), crate::pointerfeel::LoginGapHolder, KEY_BOUND_MS
    );
}

/// `service_ehci_hid` entry: the gap since the previous pass, counted while a screen is up before the Desktop.
pub fn hid_pass() {
    let now = crate::arch::ms();
    let last = HID_LAST.swap(now, Ordering::AcqRel);
    if last != 0 {
        crate::video::lag::hid_gap(now.saturating_sub(last)); // INPUTSTALL M1 (B375): every gap, every phase, on the stall line
    }
    if last != 0 && SCREEN_UP.load(Ordering::Acquire) && phase() != Phase::Desktop {
        if HID_GAP_MAX.fetch_max(now.saturating_sub(last), Ordering::Relaxed) < now.saturating_sub(last) { crate::pointerfeel::note_login_gap(last, now); } // POINTERFEEL (B535): a new longest login gap is named (holder, or the usb-pump step when unheld)
    }
}

// ── `tests installbare` ────────────────────────────────────────────────────────────────────────────────────────

/// Register `tests installbare` once (folded into `tests::ensure_shellux`).
pub fn ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("installbare", installbare_selftest);
    }
    crate::loginfurn::ensure_tests(); // LOGINFURN (R88): `tests loginfurn`
}

/// `tests installbare` — what this boot did BEFORE its Desktop: no service start, no window but the screen's,
/// no valve episode, and every key at the screen within [`KEY_BOUND_MS`].
/// `:: INSTALLBARE: phase=setter services=0 windows=0 valve=none first_key_ms=<n> … -> PASS ::`
pub fn installbare_selftest() {
    let from = match FROM.load(Ordering::Relaxed) {
        1 => "setter",
        2 => "login-screen",
        _ => {
            serial_println!(":: INSTALLBARE: phase=desktop services=- windows=- valve=- first_key_ms=- -> SKIP reason=no-pre-desktop-phase ::");
            return;
        }
    };
    let services = PRE_STARTS.load(Ordering::Relaxed);
    let windows = PRE_WINDOWS.load(Ordering::Relaxed);
    let valve = PRE_VALVE.load(Ordering::Relaxed);
    let keys = PRE_KEYS.load(Ordering::Relaxed);
    let first = PRE_FIRST_KEY.load(Ordering::Relaxed);
    let kmax = PRE_KEY_MAX.load(Ordering::Relaxed);
    let gap = HID_GAP_MAX.load(Ordering::Relaxed);
    let num = |v: u64| alloc::format!("{}", v);
    let rest = services == 0 && valve == 0 && (keys == 0 || kmax <= KEY_BOUND_MS);
    let pass = rest && windows == 0;
    if cfg!(feature = "tests-at-boot") && rest && windows != 0 {
        // The boot fixtures of a test image open windows before the Desktop: whose these are cannot be told here.
        serial_println!(":: INSTALLBARE: phase={} services=0 windows={} valve=none -> SKIP reason=boot-fixtures-open-windows ::", from, windows);
        return;
    }
    if !pass {
        serial_println!(
            ":: INSTALLBARE: reason=services={} first_start={} windows={} first_window=owner:{:#x} valve={} key_max_ms={} bound={} ::",
            services, FIRST_START.try_lock().map(|f| *f).unwrap_or("?"), windows, PRE_FIRST_OWNER.load(Ordering::Relaxed), valve, kmax, KEY_BOUND_MS
        );
    }
    serial_println!(
        ":: INSTALLBARE: phase={} services={} windows={} valve={} first_key_ms={} key_max_ms={} keys={} hid_gap_max_ms={} held={} -> {} ::",
        from,
        services,
        windows,
        if valve == 0 { alloc::string::String::from("none") } else { num(valve as u64) },
        if first == 0 { alloc::string::String::from("none") } else { num(first - 1) },
        if keys == 0 { alloc::string::String::from("none") } else { num(kmax) },
        keys,
        gap,
        held_count(),
        if pass { "PASS" } else { "FAIL" }
    );
}

// ── M4: GLASSEYES' bare scene ──────────────────────────────────────────────────────────────────────────────────

/// `shot setter` / `shot login` hold the furniture (bar, dock) while the bare scene is captured.
static SHOT_BARE: AtomicBool = AtomicBool::new(false);
pub fn shot_bare(on: bool) {
    SHOT_BARE.store(on, Ordering::Release);
}
pub fn shot_bare_held() -> bool {
    SHOT_BARE.load(Ordering::Acquire)
}

/// SETTERWEDGE (rmbp-ledger B553): the phase the ignition ended, as `[boot] phase=desktop from=` spells it (`tests setterwedge`).
/// FILE-TAIL append (nothing above moves); x86 `wc` only, the watch's own gate.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn ignite_from() -> &'static str {
    match FROM.load(Ordering::Relaxed) {
        1 => "setter",
        2 => "login-screen",
        _ => "none",
    }
}

// ── OLDEST (rmbp-ledger B682; BP-bar-1, BP-boot-15) ─────────────────────────────────────────────────────────────────
// Peter, 2026-10-19 (BP-bar-1): "locking people into hardware and software that's been given an expiration date user is
// not privileged to". Every image line names the OLDEST machine it is for, and the boot that reaches that line's desktop
// says so, with whether any network was there when it did: `:: OLDEST: board=<rmbp12|pi4|orin> year=<2012|2019|2023>
// image=<build sha> net=<absent|present> -> BOOTS ::`, once, at the boot's first `[desktop] built`
// (`desktopbuild::say`). FILE-TAIL append (nothing above moves). `login` only: every image line (image-line.env,
// image-line-pi.env, image-line-orin.env) arms UNAOS_LOGIN, and a build without it (the QEMU lanes) is byte-identical.
// The Orin's const is held for its line; its desktop is not reached yet (BP-boot-14, `tegra_early_stop`).

/// `(board, year)`: the oldest machine this build's line is for — one const per board, the cfg DEFAULT; every reader goes through [`oldest`] (ZENBOOKOLDEST Z12).
#[cfg(all(feature = "login", target_arch = "x86_64"))]
pub const OLDEST: (&str, u16) = ("rmbp12", 2012);
#[cfg(all(feature = "login", target_arch = "aarch64", feature = "tegra"))]
pub const OLDEST: (&str, u16) = ("orin", 2023);
#[cfg(all(feature = "login", target_arch = "aarch64", not(feature = "tegra")))]
pub const OLDEST: (&str, u16) = ("pi4", 2019);

/// `present` when, at the desktop's build, a NIC is registered (x86 e1000), a USB Ethernet link is up, or any stack
/// has settled an address; otherwise `absent` — the desktop was reached with no network (the services that bring it
/// up open after the desktop, BP-boot-3). Reads atomics and the e1000 registry's short lock only.
#[cfg(feature = "login")]
fn oldest_net() -> &'static str {
    #[allow(unused_mut)]
    let mut up = false;
    #[cfg(any(feature = "net4", feature = "vnet", feature = "smolnet", feature = "genet", feature = "net6"))]
    {
        up |= crate::net_phy::settled_ipv4().is_some();
    }
    #[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
    {
        up |= crate::drivers::e1000::nic_present();
    }
    #[cfg(feature = "usbnet")]
    {
        up |= crate::drivers::xhci::usbnet::link_up();
    }
    if up { "present" } else { "absent" }
}

/// The OLDEST line (`desktopbuild::say`, the boot's first build only).
#[cfg(feature = "login")]
pub fn oldest_say() {
    serial_println!(
        ":: OLDEST: board={} year={} image={} net={} -> BOOTS ::",
        oldest().0,
        oldest().1,
        crate::fs::bootdisk::BUILD_SHA,
        oldest_net()
    ); trust_say(); #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] crate::tests::bootlist::start(); // BOOTLIST (rmbp-ledger B817, R132): the boot's first [desktop] built starts the ESP list's one worker (tests.rs tail). BOOTLISTARM (B874): widened to the desktop family — the Pi's and the Orin's crystal login reaches this same first build. LINE-NEUTRAL append, code first
}

// ── TRUSTSTAGE (rmbp-ledger B836; net.md §5, BP-boot-15) ─────────────────────────────────────────────────────────────
// Every https page and LUMEN's provider open the trust bundle `/system/trust/roots.pem` (`vein_ring3::trust`); the card
// build refuses a NETRING3/LUMEN line without it (arroyo `trust_card_gate`). The boot says what the clients will find,
// ONCE, beside OLDEST at the first `[desktop] built`: `[trust] roots.pem bytes=<n> pin=<first 8 hex of its sha256> ->
// ok|absent`, so a flight record reads it without opening Aether. FILE-TAIL append (nothing above moves); `login` only,
// the OLDEST call's own gate (its call is folded onto `oldest_say`'s closing line, code first).

/// The trust line (`oldest_say`, the boot's first build only). Streams the file through the mount table in 64 KiB reads
/// into ONE crypto_core SHA-256 state, so the bundle is never held whole; a stat miss, an empty file or a short read is
/// `absent` (the client could not load it either).
#[cfg(feature = "login")]
fn trust_say() {
    const PATH: &str = "/system/trust/roots.pem";
    let mt = crate::shell::vfs_mount_table();
    let n = mt.stat(PATH).map_or(0, |st| st.size);
    let mut h = crypto_core::sha2::Sha256::new();
    let mut at: u64 = 0;
    while at < n {
        match mt.read(PATH, at, (n - at).min(64 * 1024) as usize) {
            Ok(b) if !b.is_empty() => {
                let k = b.len().min((n - at) as usize);
                h.update(&b[..k]);
                at += k as u64;
            }
            _ => break,
        }
    }
    if n != 0 && at == n {
        let d = h.finalize();
        serial_println!("[trust] roots.pem bytes={} pin={:02x}{:02x}{:02x}{:02x} -> ok", n, d[0], d[1], d[2], d[3]);
    } else {
        serial_println!("[trust] roots.pem bytes=0 pin=none -> absent");
    }
}

// ── ZENBOOKOLDEST (zenbook-ledger Z12; BP-boot-15) ───────────────────────────────────────────────────────────────────
// One image line can boot on more than one x86 machine (the Zenbook line is esp-x86 under image-line-zenbook.env), so the
// board an x86 boot names is read at run time: the cfg const above is the DEFAULT, and on x86 a positively identified
// Zenbook UM5606W (`hw::platform()`, Z1: lock-free, resolved at `pci.rs init`, long before the first `[desktop] built`)
// answers ("zenbook", 2024). The rMBP, QEMU (`platform=qemu`), an unknown or unread SMBIOS, and aarch64 keep the const.
// Every reader goes through here: the `:: OLDEST:` line (`oldest_say`) and BOOTLIST's `@<board>` key
// (`tests::bootlist_arm::board`). FILE-TAIL append (nothing above moves); `login` only, the const's own gate.

/// `(board, year)` for THIS boot: the cfg default ([`OLDEST`]), overridden on x86 by the platform the SMBIOS names.
#[cfg(feature = "login")]
pub fn oldest() -> (&'static str, u16) {
    #[cfg(target_arch = "x86_64")]
    {
        if matches!(crate::hw::platform(), crate::hw::Platform::ZenbookUm5606w) {
            return ("zenbook", 2024);
        }
    }
    OLDEST
}

// ── CONTINUEREST (rmbp-ledger B1121) — SESSION-LINE: the press's report lines folded into one ───────────────────────
// F39CONTINUEIGNITE (B1115) took the last card read off the Continue press; what the press still writes is about twenty
// report lines (`[users] stage-resolve sub=…`, `:: FIRSTBOOT:`, `:: FIRSTUSER:`, `[jobs] scan pending`, the words sheet's
// dismissal). While a session opens, a named call site that asks [`session_fold`] and gets `true` does not print: the
// line is counted, and `login::session_line` prints ONE `[session] opened user= ms= deferred= from=` at the press's end
// ([`session_fold_close`]). The scope is lock-free and bounded: it folds only on the cpu that opened it and only for
// [`SF_BOUND_MS`], so a scope a road forgets to close stops folding after 2 s. A REQUIREd line never asks; an anomaly (an
// incoherent FIRSTBOOT, a FAIL FIRSTUSER, an inline jobs scan) prints in place. Not `serial_line::fold_open`: that is a
// global prefix catch on every core's lines and is off on census builds (the QEMU lanes). Without `login` the three are
// const no-ops, so the always-compiled sites in `fs/` print as before.
#[cfg(feature = "login")]
static SF_AT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "login")]
static SF_CPU: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "login")]
static SF_N: AtomicU32 = AtomicU32::new(0);
/// CONTINUEREST: how long an open scope may fold (ms).
#[cfg(feature = "login")]
const SF_BOUND_MS: u64 = 2_000;

/// CONTINUEREST: is the scope open on THIS cpu and inside its bound? Pure (atomics).
#[cfg(feature = "login")]
fn session_fold_live() -> bool {
    let at = SF_AT.load(Ordering::Acquire);
    at != 0 && SF_CPU.load(Ordering::Relaxed) == crate::arch::percpu::this_cpu().cpu_index as u64 && crate::arch::ms().saturating_sub(at) < SF_BOUND_MS
}

/// CONTINUEREST: open the press's fold (idempotent while it is live on this cpu: the words sheet's Continue opens it
/// before `close_into_session`'s [`session_opened`] asks again).
#[cfg(feature = "login")]
pub fn session_fold_open() {
    if session_fold_live() {
        return;
    }
    SF_N.store(0, Ordering::Relaxed);
    SF_CPU.store(crate::arch::percpu::this_cpu().cpu_index as u64, Ordering::Relaxed);
    SF_AT.store(crate::arch::ms().max(1), Ordering::Release);
}

/// CONTINUEREST: `true` = the caller's line is folded (counted, not printed).
#[cfg(feature = "login")]
pub fn session_fold() -> bool {
    if !session_fold_live() {
        return false;
    }
    SF_N.fetch_add(1, Ordering::Relaxed);
    true
}

/// CONTINUEREST: close the fold: `Some((deferred, open_age_ms))` when one was open (inside its bound or not), else `None`.
#[cfg(feature = "login")]
pub fn session_fold_close() -> Option<(u32, u64)> {
    let at = SF_AT.swap(0, Ordering::AcqRel);
    if at == 0 {
        return None;
    }
    Some((SF_N.swap(0, Ordering::Relaxed), crate::arch::ms().saturating_sub(at)))
}

/// CONTINUEREST: no login screen, no fold.
#[cfg(not(feature = "login"))]
#[inline(always)]
pub const fn session_fold_open() {}

/// CONTINUEREST: no login screen, no fold.
#[cfg(not(feature = "login"))]
#[inline(always)]
pub const fn session_fold() -> bool {
    false
}

/// CONTINUEREST: no login screen, no fold.
#[cfg(not(feature = "login"))]
#[inline(always)]
pub const fn session_fold_close() -> Option<(u32, u64)> {
    None
}
