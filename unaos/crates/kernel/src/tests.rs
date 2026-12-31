#![allow(long_running_const_eval)] // CLOCKPAINTERS (B719): the compile-time source counts walk whole painter files
//! R77 M3 — THE TEST SUITE IS A COMMAND.
//!
//! Every fixture that drives the desktop, the input router or the login screen used to ignite as a
//! boot side-effect, so a first boot with no root password ran the whole press battery beneath the
//! modal set-password screen and every press fixture went red (boot 16). A fixture now REGISTERS
//! itself here instead of running; the operator fires the registry from the desktop shell with
//! `tests all` or `tests <name>`, which tells a boot problem from a test problem.
//!
//! * Default: `register` stores the fixture; the boot prints ONE line
//!   `:: TESTS: deferred=<n> fire=tests ::` once every registering source has been through.
//! * `tests-at-boot` (`UNAOS_TESTS_AT_BOOT=1`, the QEMU lanes' default): `register` RUNS the fixture on
//!   the spot — the call site is the old call site, so the lanes see the old order — and the boot line
//!   reads `deferred=0`.
//! * `tests` alone prints the usage and the list and runs nothing (FIXTURESAFE, SR10275); `tests all` runs the battery.
//! * `tests all` / `tests <name>` / `tests list`: refused until `fs::users::desktop_allowed()` (the
//!   installer's gate — no test runs beneath the set-password or create-user screens).
//!
//! Pass/fail is the serial verdict tap's own count (`selftest::capture` calls [`tally`] for every
//! `-> PASS` / `-> FAIL` line), so the total is exactly what the fixtures printed.
use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::console::Console;

/// Registry capacity — a full table is loud (`:: TESTS: table full … -> FAIL ::`), never silent.
const CAP: usize = 160; // BATTLIVE (B492): 128 -> 160, flight 26 filled it (`table full (cap=128)` — selfdiag, srcextract NOT registered). // QUIETBOOT2: 80 -> 128, the ~20 boot fixtures B325 moved here. // QUIETBOOT: 48 -> 80, the boot witnesses R80 moved here (flight 19 registered 45).

static TABLE: crate::sync::Mutex<alloc::vec::Vec<Option<(&'static str, fn())>>> = crate::sync::Mutex::new(alloc::vec::Vec::new()); // SMALLFIX6 (B495, R90): heap-grown — flight 26 printed `table full (cap=128)` and dropped `selfdiag`, `srcextract`
static DEFERRED: AtomicUsize = AtomicUsize::new(0);
static AT_BOOT: AtomicUsize = AtomicUsize::new(0);
static PASS: AtomicU32 = AtomicU32::new(0);
static FAIL: AtomicU32 = AtomicU32::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Registering sources whose completion the boot line waits for: the desktop battery (x86 witness
/// images) and the loginst chain. Other registrations (early input fixtures) precede both.
pub const SRC_DESK: u32 = 1;
pub const SRC_LOGIN: u32 = 2;
const REQUIRED: u32 = (if cfg!(all(target_arch = "x86_64", feature = "witness")) { SRC_DESK } else { 0 })
    | (if cfg!(feature = "loginst") { SRC_LOGIN } else { 0 });
static SOURCES_DONE: AtomicU32 = AtomicU32::new(0);
static ANNOUNCED: AtomicBool = AtomicBool::new(false);

/// Called by the verdict tap for every fixture verdict line.
pub fn tally(pass: bool) { if !ANNOUNCED.load(Ordering::Relaxed) && !BOOT_OVER.load(Ordering::Relaxed) { BOOT_VERDICTS.fetch_add(1, Ordering::Relaxed); }
    if pass { PASS.fetch_add(1, Ordering::Relaxed); } else {
        FAIL.fetch_add(1, Ordering::Relaxed);
        // TESTFIX2 — remember WHICH fixture failed (the one `run` is executing), de-duplicated, for the summary line.
        if let (Some(cur), Some(mut fl)) = (CUR.try_lock(), FAILED.try_lock()) {
            let n = *cur;
            if !n.is_empty() && !fl.iter().flatten().any(|x| *x == n) {
                if let Some(slot) = fl.iter_mut().find(|x| x.is_none()) { *slot = Some(n); }
            }
        }
    }
}

/// TESTFIX2 — the fixture `run` is executing now, and the names of those that printed a FAIL this run.
static CUR: crate::sync::Mutex<&'static str> = crate::sync::Mutex::new("");
static FAILED: crate::sync::Mutex<[Option<&'static str>; 16]> = crate::sync::Mutex::new([None; 16]);

/// How many fixtures are parked behind the verb.
pub fn deferred_count() -> usize { DEFERRED.load(Ordering::Relaxed) }

/// Fixtures that write files under fixed names with no check of their own: `video/player.rs` is a guarded file, so the
/// check is here (FIXTURESAFE, LEDGER SR10275). One row: the registered name, the word its verdict line starts with, and
/// EVERY file name it writes or unlinks. They work in `/home`, else in `/` ([`WRITES_IN`]).
/// `scripts/fixture-unlink-gate.sh` compares this table with the names in player.rs: a name added there turns it red.
const WRITES: [(&str, &str, &[&str]); 2] = [
    ("player", "PLAYER", &["PLAYERFX.WAV"]),
    ("nle", "NLE", &[
        "NLEFXA.MP4", "NLEFXB.MP4", "NLEFXC.MP4", "NLEFXD.MP4", "NLEFXE.MP4", "NLEFXG.MP4",
        "NLEFX.EDL", "NLEFX.MP4", "NLEFXR.MP4", "NLEFXK.MKV", "NLEKEY.EDL", "NLEDRG.EDL",
        "NLESZ.EDL", "NLESZ.MP4", "NLESZF.EDL", "NLESZF.MP4", "NLESZS.EDL", "NLESZS.MP4", "NLESZA.EDL", "NLESZA.MP4",
        "NLEPXL.EDL", "NLEPXL.MP4", "NLEPXF.EDL", "NLEPXF.MP4", "NLEPXS.EDL", "NLEPXS.MP4",
    ]),
];
/// The two folders those fixtures try, in their order.
const WRITES_IN: [&str; 2] = ["/home", ""];

/// Every name now in those two folders (a folder that does not list, or has no volume, gives none).
fn names_now(t: &crate::fs::vfs::MountTable) -> alloc::collections::BTreeSet<alloc::string::String> {
    let list = |d: &'static str| t.read_dir(if d.is_empty() { "/" } else { d }).unwrap_or_default().into_iter().map(move |e| format!("{}/{}", d, e.name));
    WRITES_IN.into_iter().flat_map(list).collect()
}

/// Fixtures that make the disk refuse, wedge or be mounted anew, and those that fail when it does meanwhile (SR10443). Two boot
/// tasks run fixtures side by side: these take turns. DONGLEBOOT's wedged port inside WRITEHEAL's last leg was one red.
const DISK: [&str; 27] = ["usbturn", "ticketdraw", /* SR11149 */ "diskslow", "disksick", "diskrun", /* SR10848 */ "diskflush", "ejectsaid", "sdhold", "usbshort", /* SR10840, SR10842, SR10844, SR10845 */ "winx-stat", "winx-vug", "winx-pulse", /* SR10699: a Log Out ends their program */ "writeheal", "writepaused", "dongleboot", "linuxhistory", "selfbuild3", "selfbuild4", "maphome", "filewait", "prefscap", "replace", "pathauth", "blkbusy", "autolock", "softydots", "aging"]; // SR10540: whoever signs in or locks the screen takes the turn (`login`, `heldhome` and `remtrash` ask from their bodies); the last three (FATREPLACE, PATHAUTH, BLKBUSY-FX) write one stick's root (SR10469)
/// The task whose turn it is (0 = nobody's).
static DISK_TURN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
const DISK_WAIT_MS: u64 = 180_000;

pub struct DiskTurn;
impl DiskTurn {
    /// `None`: not one of [`DISK`], a turn this task has already, or none came in time (said; the fixture runs all the same).
    fn take(name: &str) -> Option<DiskTurn> {
        if DISK.contains(&name) { DiskTurn::wait(name) } else { None }
    }

    fn wait(name: &str) -> Option<DiskTurn> {
        let me = crate::arch::sched::current_id().unwrap_or(u64::MAX);
        let t0 = crate::arch::ms();
        loop {
            // LOGINFIRST (SR10699): `tests pathauth` waits for the root on a task of its own, and signs people in too. Never the
            // usb-pump: it reads the accounts, and the login battery is posted after that.
            #[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
            if name != "login" && DISK_TURN.load(Ordering::Acquire) != me && me != u64::MAX && crate::arch::sched::current_name() != Some("usb-pump") && login_owed() {
                crate::arch::sched::sleep_ticks(20);
                continue;
            }
            match DISK_TURN.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(DiskTurn),
                Err(o) if o == me => return None,
                Err(_) if me == u64::MAX || crate::arch::ms().saturating_sub(t0) >= DISK_WAIT_MS => {
                    serial_println!("[tests] {} runs beside another disk fixture (waited {} ms)", name, crate::arch::ms().saturating_sub(t0));
                    return None;
                }
                Err(_) => crate::arch::sched::sleep_ticks(20),
            }
        }
    }
}
/// r44: what a fixture needs before it runs, by its name (a session at the desktop); the turn it runs in, if it needs one.
pub static BEFORE: crate::sync::Mutex<Option<fn(&str) -> Option<DiskTurn>>> = crate::sync::Mutex::new(None);
/// The turn, for a fixture that must wait for one of [`DISK`] to end first and so asks from its own body (F36, SR10477).
pub fn disk_turn(name: &str) -> Option<DiskTurn> {
    DiskTurn::wait(name)
}

/// F28 (SR10466): the scheduler reaped `tid`: a fixture that died gives its turn back.
pub fn task_dead(tid: u64) {
    if DISK_TURN.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        serial_println!("[tests] the disk turn of tid={} is given back (the fixture's task ended)", tid);
    }
}
impl Drop for DiskTurn {
    fn drop(&mut self) {
        let me = crate::arch::sched::current_id().unwrap_or(u64::MAX);
        let _ = DISK_TURN.compare_exchange(me, 0, Ordering::AcqRel, Ordering::Acquire); // never a later holder's
    }
}

/// Run one fixture: the one call of every road (`tests <name>`, `tests all`, the boot list, `tests-at-boot`, the held
/// root fixtures). A fixture in [`WRITES`] runs only when none of its names is there in either folder (a taken name, or a
/// check that failed, SKIPs with the name and nothing is touched); then every one of those names it left is removed. A
/// folder on no mounted volume cannot hold a name before the run, and nothing is removed from it after.
fn call(name: &'static str, f: fn()) {
    let _turn = DiskTurn::take(name);
    let before = *BEFORE.lock();
    let _seat = before.and_then(|b| b(name));
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let _fx = crate::allocator::census::fx_enter(name); // FIXTURERETAIN (B1017), on every road a fixture runs by
    let Some((_, word, leaves)) = WRITES.iter().find(|r| r.0 == name) else { return f() };
    use crate::fs::vfs::{VfsError, KERNEL_PRINCIPAL};
    let t = crate::shell::vfs_mount_table();
    let mut free: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
    for dir in WRITES_IN {
        for leaf in leaves.iter() {
            let p = format!("{}/{}", dir, leaf);
            if matches!(t.stat(&p), Err(VfsError::NoSuchVolume)) {
                continue;
            }
            if crate::fs::fixture::taken(&t, &p) {
                serial_println!(":: {}: -> SKIP reason={} ::", word, crate::fs::fixture::taken_why(&t, &p));
                return;
            }
            free.push(p);
        }
    }
    let before = names_now(&t);
    f();
    let t = crate::shell::vfs_mount_table();
    // A name [`WRITES`] lacks (built from pieces, or with a new extension: the gate cannot read those) is not removed: it
    // may be somebody else's file made meanwhile. It is named here, so the table gets it.
    let unlisted: alloc::vec::Vec<_> = names_now(&t).difference(&before).filter(|p| !free.iter().any(|q| q.eq_ignore_ascii_case(p))).cloned().collect();
    for p in &unlisted {
        serial_println!(":: {}-NAMES: new name={} is not in tests::WRITES (left as it is) -> FAIL ::", word, p);
    }
    let (mut gone, mut left) = (0usize, 0usize);
    for p in &free {
        match t.unlink(p, KERNEL_PRINCIPAL) {
            Ok(_) => gone += 1,
            Err(_) if !crate::fs::fixture::taken(&t, p) => {}
            Err(e) => {
                left += 1;
                serial_println!("[tests] {} left {}: {:?}", name, p, e);
            }
        }
    }
    serial_println!("[tests] {} its own files: removed={} left={} unlisted={}", name, gone, left, unlisted.len());
}

/// Register a fixture. Deferred by default; run at once under `tests-at-boot`.
pub fn register(name: &'static str, f: fn()) {
    #[cfg(feature = "tests-at-boot")]
    {
        AT_BOOT.fetch_add(1, Ordering::Relaxed);
        { let _k = crate::fs::pathauth::FixtureMark::boot(); call(name, f); } // QUARRYPRINCIPAL C2 (SR10298): the fixture's own body acts as the kernel
    }
    #[cfg(not(feature = "tests-at-boot"))]
    {
        // PREHEAP (flight 27, image 20): SMALLFIX6 made TABLE a Vec, and the stack guard registers `stackroom` (and
        // `lockreg`) at arm time — BEFORE `KERNEL HEAP ALLOCATED`. The first push asked the allocator for 96 bytes it
        // did not have: `memory allocation of 96 bytes failed`, the panic screen, a 1 s restart loop, nothing on the
        // wire (the probe on image 19's knobs panicked the same way: the tree, not a knob). Until the heap is up a
        // registration parks in this fixed stash; the first post-heap registration drains it into the table.
        // SMALLFIX7 (B501): the admission is `midden_core::fixtures::admit`, the one rule the host test runs.
        use midden_core::fixtures::{admit, Admit, Stash};
        static PRE: crate::sync::Mutex<Stash<(&'static str, fn()), 8>> = crate::sync::Mutex::new(Stash::new());
        let heap_up = crate::allocator::heap_bounds() != (0, 0);
        let mut t = if heap_up { Some(TABLE.lock()) } else { None };
        if let Some(t) = t.as_ref() { if t.iter().flatten().any(|e| e.0 == name) { return; } } // SOUNDOPENERS (B500): one entry per name — a fixture registered from two paths runs once
        let mut p = PRE.lock();
        let got = admit(&mut p, heap_up, (name, f), |e| {
            if let Some(t) = t.as_mut() {
                match t.iter_mut().find(|s| s.is_none()) {
                    Some(slot) => *slot = Some(e),
                    None => t.push(Some(e)), // SMALLFIX6 (B495, R90): no fixed cap — the table grows
                }
            }
        });
        match got {
            Admit::Full => serial_println!(":: TESTS: pre-heap stash full (8) — `{}` NOT registered -> FAIL ::", name),
            Admit::Parked | Admit::Tabled { .. } => { DEFERRED.fetch_add(1, Ordering::Relaxed); }
        }
    }
}

/// A registering source has finished; once all required sources have, print the boot line ONCE.
pub fn source_done(bit: u32) {
    // PUMPBATTERY (SR10693): on x86 the usb-pump comes here, and the battery held it for half a minute: no USB disk, key or
    // mouse came up behind it. It runs on the batteries' one task, in the order it was asked.
    #[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
    return if bit == SRC_DESK { off_pump("desk", || source_over(SRC_DESK)) } else { off_pump("login-end", || source_over(SRC_LOGIN)) };
    #[cfg(not(all(feature = "tests-at-boot", target_arch = "x86_64")))]
    source_over(bit);
}

fn source_over(bit: u32) {
    ensure_shellux();
    let done = SOURCES_DONE.fetch_or(bit, Ordering::AcqRel) | bit;
    if done & REQUIRED == REQUIRED && !ANNOUNCED.swap(true, Ordering::AcqRel) {
        serial_println!(":: TESTS: deferred={} fire=tests at_boot={} ::", deferred_count(), AT_BOOT.load(Ordering::Relaxed));
    }
}

/// KERNEL8CERT (LEDGER SR10267): on a Pi baremetal build WITHOUT `login` (`fs::users` is not compiled) nothing ever
/// called [`source_done`] and nothing called `census::boot_banner` — both live behind `users::service` (its
/// `source_done(SRC_LOGIN)` lines; `stage_witness` -> `bootpace::boot_line`), so the linker dropped
/// `:: TESTS: deferred=` and `:: CENSUS: armed=all` from the bare `./arroyo kernel8-test` image and banner-cert said
/// MISSING for both. (With `login` the strings link, but `users::service` has no caller on the Pi's panel path either —
/// pi-queue PILOGINSERVICE.) Once per boot: the census banner is said (no BOOT line will say it on this build) and the
/// login source is done at once (the `not(loginst)` arm's rule — nothing registers from it), which on a `tests-at-boot`
/// build runs `ensure_shellux`'s battery in the caller. Pi-only by cfg: x86, virt and Orin are as they were (virt:
/// pi-queue VIRTLOGINLESS). Called only from [`loginless_task`].
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "login")))]
pub fn loginless_source() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) || DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::census::boot_banner();
    source_done(SRC_LOGIN);
}

/// STACKFIX (LEDGER SR10277): the EL0 launcher waits here, before its fixtures that park a program on a sleep budget
/// (U11-defer, U11-reap), until the battery above is over. The two share a core and on QEMU raspi4b nothing preempts: a
/// battery that got the core at one of the launcher's yields kept it for over a second while the parked program counted
/// its budget out on another core (`B parked 1095ms .. parked_out=1`, FAIL). Yields; 30 s at most, and not at all on a boot
/// that spawns no battery task ([`battery_expect`] not called: no panel, or an image that stops before the panel path).
#[cfg(target_arch = "aarch64")]
pub fn battery_wait() {
    #[cfg(all(feature = "baremetal", feature = "tests-at-boot", feature = "witness", feature = "login"))]
    crate::fs::pathwit::nobody_on_pi(); // SR10481
    #[cfg(all(feature = "baremetal", feature = "tests-at-boot", not(feature = "login")))]
    {
        if !BATTERY_EXPECTED.load(Ordering::Acquire) {
            serial_println!("[tests] launcher waited 0 ms: no boot battery on this boot (STACKFIX)");
            return;
        }
        let t0 = crate::arch::ms();
        while !BATTERY_OVER.load(Ordering::Acquire) {
            if crate::arch::ms().wrapping_sub(t0) > 30_000 {
                serial_println!("[tests] the boot battery is not over after 30 s, the launcher goes on (STACKFIX)");
                return;
            }
            crate::arch::sched::yield_now();
        }
        serial_println!("[tests] launcher waited {} ms for the boot battery (STACKFIX)", crate::arch::ms().wrapping_sub(t0));
    }
}
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "login")))]
static BATTERY_OVER: AtomicBool = AtomicBool::new(false);
/// This boot will spawn [`loginless_task`]. Said by main.rs before it spawns the launcher, which can get to
/// [`battery_wait`] before the battery's task exists.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "login")))]
static BATTERY_EXPECTED: AtomicBool = AtomicBool::new(false);
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "login")))]
pub fn battery_expect() {
    BATTERY_EXPECTED.store(true, Ordering::Release);
}

/// KERNEL8CERT3 (SR10267): the one-shot task the Pi spawns beside `input` and `render` (main.rs, the Pi panel spawn
/// site) to run [`loginless_source`] OFF the render task. The second site (the top of `render_pass`'s loop) held the
/// panel for the whole battery on QEMU raspi4b — the render task drained and presented nothing while it ran
/// (`[click2] recv=0` while `sent` climbed). Runs once, then exits.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "login")))]
pub fn loginless_task(_: usize) {
    loginless_source();
    BATTERY_OVER.store(true, Ordering::Release);
    crate::arch::sched::exit();
}

/// Run one named fixture (`Some`) or all (`None`); returns how many ran.
pub fn run(name: Option<&str>) -> usize {
    ensure_shellux(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::sessionwedge::ensure_tests(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::arch::sched::gatesteal2_ensure_tests(); // GATESTEAL (B657): `tests gatesteal` (and sessionwedge/setterwedge, which SKIP without an ignition) are reachable on a leg with no session ignition — the lazy registration rode the render task's desktop-phase roll (same-line fold) GATESTEAL2 (B667): `tests gatesteal2` beside it, same cfg, same reason (same-line fold, code first).
    if RUNNING.swap(true, Ordering::AcqRel) {
        serial_println!(":: TESTS: already running — refused ::");
        return 0;
    }
    BOOT_OVER.store(true, Ordering::Release); let (p0, f0) = (PASS.load(Ordering::Relaxed), FAIL.load(Ordering::Relaxed)); let my_gen = RUN_GEN.load(Ordering::Acquire); /* BOOTLIST (B817): the run's generation — a list fixture abandoned at its budget touches neither CUR nor RUNNING when it returns (LINE-NEUTRAL) */ // SMALLFIX7 (B501): a `tests` run ends the boot's verdict window
    *FAILED.lock() = [None; 16]; skip_reset(); RESULTS.lock().clear(); // QUIETBOOT3 (B352): same-line fold.
    let mut ran = 0usize;
    let mut i = 0usize;
    loop {
        // Copy the entry out so the table lock is NOT held across the fixture (fixtures print, spin, and may register nothing).
        let ent = { let t = TABLE.lock(); t.get(i).copied().flatten() };
        let Some((n, f)) = ent else { break };
        i += 1;
        if let Some(want) = name { if want != n { continue; } }
        serial_println!(":: TESTS: run {} ::", n);
        *CUR.lock() = n;
        crate::serial_line::tail_arm(); let vb = verdicts(); /* FIXTURERETAIN (B1017): `call` tags the fixture's blocks */ { let _l = crate::fs::pathauth::LineLift::enter(); let _k = crate::fs::pathauth::FixtureMark::typed(); /* QUARRYPRINCIPAL C2 (SR10298) */ call(n, f); } skip_note(n, vb); verdict_note(n); #[cfg(all(feature = "witness", target_arch = "x86_64"))] { fixture_stack_note(n); } // QUIETBOOT3 (B352): the fixture's own wire tail, for the glass.
        if RUN_GEN.load(Ordering::Acquire) == my_gen { *CUR.lock() = ""; } // BOOTLIST (B817): a superseded run leaves CUR to the run that replaced it (LINE-NEUTRAL)
        ran += 1;
    }
    let (p, f) = (PASS.load(Ordering::Relaxed).wrapping_sub(p0), FAIL.load(Ordering::Relaxed).wrapping_sub(f0));
    let mut names = alloc::string::String::new();
    for n in FAILED.lock().iter().flatten() { if !names.is_empty() { names.push(','); } names.push_str(n); }
    crate::smallfix6::not_found(name, ran); serial_println!(":: TESTS: ran={} pass={} fail={} failed=[{}] skipped=[{}] ::", ran, p, f, names, skipped_names());
    if RUN_GEN.load(Ordering::Acquire) == my_gen { RUNNING.store(false, Ordering::Release); } // BOOTLIST (B817): a superseded run never releases the guard the next run holds (LINE-NEUTRAL)
    ran
}

/// INSTALLDEMOARM (SR10303): the typed words that write the boot volume, and what each writes where. Said where the person
/// typed, before the first write.
const SAYS: [(&str, &str); 2] = [
    ("cardladder", "tests cardladder: makes the folder /BOOTTEST on the boot volume, writes test files in it, then removes it"),
    ("fatlfn", "tests fatlfn: makes the folder /LFNTEST on the boot volume, writes test files in it and leaves it there; the next run replaces it"),
];

fn say_writes(args: &[&str], console: &mut Console) {
    let Some(want) = args.first() else { return };
    #[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
    if crate::arch::sched::current_name() == Some("tests-fx") { return; } // said on the console it was typed on
    for (n, line) in SAYS {
        if (*want == n || *want == "all") && registered(n) {
            console.println(line);
            serial_println!("[tests] {}", line);
        }
    }
}

/// May this line start a fixture (review 844881e79, condition 2; SR10298)? A fixture runs as the kernel, and some write raw
/// blocks: an administrator's, or the machine console's. With nobody logged in the answer is `admin_authority`'s: yes only
/// on a machine that has no administrator yet.
pub(crate) fn may_start() -> Result<(), alloc::string::String> {
    use crate::fs::pathauth::{Actor, Refused};
    match Actor::for_line() {
        Ok(_) => crate::shell::line_admin("tests"),
        Err(Refused::Ended) => Err(format!("tests: {}; type it again (-EACCES)", Refused::Ended.clause())),
        #[cfg(feature = "login")]
        Err(_) => crate::fs::users::admin_authority("tests").map_err(|w| format!("tests: refused ({}): an administrator can do this (-EACCES)", w)),
        #[cfg(not(feature = "login"))]
        Err(w) => Err(format!("tests: refused ({}) (-EACCES)", w.word())),
    }
}

/// The `tests` shell verb: `tests` (usage and the list, runs nothing) · `tests all` · `tests <name>` · `tests list`.
pub fn shell_verb(args: &[&str], console: &mut Console) {
    if args.first().copied() != Some("list") {
        if let Err(m) = may_start() {
            return console.println(&m);
        }
    }
    run_verb(args, console);
}

/// [`shell_verb`] once the right is asked, and the machine's own list (`/boot/TESTS.LIST`, which only the kernel and an
/// administrator can write), which is no person's line.
fn run_verb(args: &[&str], console: &mut Console) {
    #[cfg(feature = "login")]
    if !crate::fs::users::desktop_allowed() {
        console.println("tests: refused — finish first-boot setup (root password, then create a user) before the desktop suite runs");
        return;
    }
    say_writes(args, console); #[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))] { if typed_child::hand(args, console) { return; } } ensure_shellux(); ensure_selfinstall(); ensure_unafsx86(); ensure_lumen(); ensure_netring3(); ensure_netclock(); crate::pwwire::ensure_tests(); // CONSOLEFIX (B365): `tests pwwire`, `tests notice`. LUMENBIN: `tests lumen`. NETRING3: `tests net` (merge10 fold). NETCLOCK/ARMNET (merge12 fold)
    ensure_ring3win(); ensure_ring3abi(); ensure_elfbss(); crate::smallfix3::ensure(); crate::smallfix4::ensure(); crate::smallfix5::ensure(); crate::smallfix6::ensure(); crate::smallfix7::ensure(); crate::shelltask::ensure_tests(); crate::serialdoor::ensure_tests(); crate::hidstall::ensure(); ensure_fpu(); #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))] { crate::video::cursor::cursorshape::ensure(); } /* CURSORSHAPE: the module is gated so (cursor.rs tail); ARMVIRT found the ungated call reds every aarch64 kernel without el0 */ // SHELLTASK (B458): `tests shelltask`. SMALLFIX3 (B416): `tests smallfix3`. RING3WIN, RING3ABI2 (merge12 fold)
    ensure_shellux(); ensure_selfinstall(); ensure_unafsx86(); crate::fs::filetype::ensure_tests(); #[cfg(target_arch = "x86_64")] crate::loaderstage::ensure_tests(); #[cfg(all(target_arch = "x86_64", feature = "hda-tone"))] crate::drivers::hda::play::ensure_tests(); // LOADERSTALL (B490): `tests loader`. FILETYPE (B307): `tests filetype`.
    ensure_shellux(); ensure_selfinstall(); ensure_unafsx86(); ensure_usbnet(); ensure_kvblank8(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::video::wm::k2p::ensure_tests(); // K2P (B671): `tests k2p` — 200 synthetic reports through the input-to-photon carriers (`video/wm.rs` tail). LINE-NEUTRAL append, code before the comment. 
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] crate::video::shotmask::ensure_tests(); crate::video::blitter::ensure_tests(); crate::prof::ensure_tests(); crate::video::text::ensure_tests(); crate::video::metrics::ensure_tests(); #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] crate::video::menubar::ensure_tests(); // MENUBARSLOTS (B499): `tests menubar`. GLASSEYES (B343): `tests shot`. KCOMP (B321): `tests blitter`. PROFILE (B331): `tests prof`.
    ensure_shellux(); ensure_selfinstall(); ensure_unafsx86(); ensure_usbnet(); #[cfg(target_arch = "x86_64")] crate::execname::ensure(); #[cfg(any(feature = "aarch64_el0", target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] /* ARMNOEL0: the prefs_client cfg (lib.rs) */ crate::prefs_client::ensure_tests(); #[cfg(feature = "selfdiag")] crate::selfdiag::ensure(); // EXECNAME (B322): `tests exec`. SETTINGSBUS (B337): `tests settingsbus`. SELFDIAG (B324): `tests selfdiag`. (merge12 fold: one line)
    // FIXTURESAFE (LEDGER SR10275, seat decision): the bare word runs NOTHING. It ran the whole battery on the person's
    // machine; the battery is `tests all` now.
    if args.is_empty() {
        for l in ["usage: tests <name>   run one test", "       tests all      run every test (they write and remove their own files on your volumes)", "       tests list     the names (below)"] { console.println(l); }
        serial_println!(":: TESTS: no name given: usage and list printed, nothing run ::");
    }
    if matches!(args.first().copied(), None | Some("list")) {
        let t = TABLE.lock();
        for e in t.iter().flatten() { console.println(&format!("{:<14} {}", e.0, crate::smallfix3::arc_of(e.0))); serial_println!("[tests] list {:<14} {}", e.0, crate::smallfix3::arc_of(e.0)); } // SMALLFIX3 (B416): each fixture with its arc. QEMUSKIP (B558/B613): and on the wire — the serial door never sees a routed verb's console (LINE-NEUTRAL append, before this comment)
        console.println(&format!("{} deferred, {} ran at boot", deferred_count(), AT_BOOT.load(Ordering::Relaxed))); serial_println!(":: TESTS: list n={} deferred={} at_boot={} ::", t.iter().flatten().count(), deferred_count(), AT_BOOT.load(Ordering::Relaxed)); // QEMUSKIP (B558/B613): the list's tail on the wire (LINE-NEUTRAL append, before this comment)
        return;
    }
    let name = args.first().copied().filter(|n| *n != "all"); *ARG.lock() = args.get(1).map(|a| alloc::string::String::from(*a)); #[cfg(feature = "wifi")] arg2_set(args.get(2).copied()); // AUDIOCODEC (SR30): `tests play <fmt>` reads its <fmt> via `arg()`
    let (p0, f0) = (PASS.load(Ordering::Relaxed), FAIL.load(Ordering::Relaxed));
    let ran = run(name);
    let (p, f) = (PASS.load(Ordering::Relaxed).wrapping_sub(p0), FAIL.load(Ordering::Relaxed).wrapping_sub(f0));
    if ran == 0 && name.is_some() {
        console.println_styled(crate::video::theme::TERM_RED, "tests: no such fixture (try `tests list`)");
    } else {
        let mut names = alloc::string::String::new();
        for n in FAILED.lock().iter().flatten() { if !names.is_empty() { names.push(','); } names.push_str(n); }
        console_verdicts(console); if name.is_none() { console.println_styled(if f == 0 { crate::video::theme::TERM_GREEN } else { crate::video::theme::TERM_RED }, &format!("tests: ran={} pass={} fail={} failed=[{}] skipped=[{}]", ran, p, f, names, skipped_names())); } // QUIETBOOT3 (B352): one `<name> -> <wire tail>` line per fixture; the tally line only after the whole suite.
    }
}

/// SHELLUX (R75): register the `shellux` line-editor fixture exactly once (x86 witness images).
fn ensure_shellux() {
    ensure_bootverdicts(); crate::boot::ensure_tests(); crate::help::ensure(); #[cfg(all(feature = "busreg", any(feature = "aarch64_el0", target_arch = "x86_64")))] { static B3: AtomicBool = AtomicBool::new(false); if !B3.swap(true, Ordering::AcqRel) { register("bandy3", crate::arch::syscall::bandy3_selftest); } register("tzlocale", tzlocale_selftest); #[cfg(feature = "uvc")] register("uac1", uac1_fixture); #[cfg(feature = "uvc")] register("mtpphone", mtpphone_selftest); /* SR9691: the fn's own cfg */ #[cfg(all(feature = "uvc", target_arch = "x86_64"))] register("ptpout", crate::drivers::xhci::ptp::mtp::out_yield_selftest); #[cfg(feature = "uac")] register("uacmic", uacmic_fixture); register("clockpainters", clockpainters_selftest); register("hwreport", hwreport_selftest); #[cfg(target_arch = "x86_64")] register("platform", crate::hw::platform_selftest); #[cfg(target_arch = "x86_64")] register("ec", crate::drivers::ec::selftest); #[cfg(target_arch = "x86_64")] register("ecbattery", crate::drivers::ec::battery_selftest); #[cfg(target_arch = "x86_64")] register("eclid", crate::drivers::ec::lid_probe); #[cfg(target_arch = "x86_64")] register("dwi2c", crate::drivers::dwi2c::selftest); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] register("dwi2ctp", crate::drivers::dwi2c::touchpad::selftest); #[cfg(target_arch = "x86_64")] register("dwi2cacpi", crate::drivers::dwi2c::acpi_selftest); #[cfg(target_arch = "x86_64")] register("suspend", crate::power::suspend::selftest); register("audiomix", audiomix_selftest); register("micring3", micring3_selftest); #[cfg(all(target_arch = "x86_64", feature = "a2dp"))] register("a2dp", a2dp_selftest); } register("dma", crate::arch::memory::dma::selftest); ensure_attr(); #[cfg(target_arch = "x86_64")] crate::arch::clockcore::ensure_tests(); #[cfg(all(feature = "midden", any(target_arch = "x86_64", feature = "aarch64_el0")))] crate::middenapp::ensure(); #[cfg(all(feature = "aether", any(target_arch = "x86_64", feature = "aarch64_el0")))] crate::aether::ensure(); #[cfg(all(feature = "una", any(target_arch = "x86_64", feature = "aarch64_el0")))] crate::unaapp::ensure(); #[cfg(feature = "sonde")] crate::sonde::ensure(); #[cfg(all(feature = "uvc", target_arch = "aarch64"))] crate::drivers::uvc::ensure_tests(); crate::pointerfeel::ensure(); #[cfg(feature = "installdemo")] crate::install::uninstall::ensure(); #[cfg(all(feature = "stria", any(target_arch = "x86_64", feature = "aarch64_el0")))] crate::striaapp::ensure(); #[cfg(feature = "uvc")] crate::drivers::xhci::uvc::ensure_tests(); #[cfg(all(target_arch = "aarch64", feature = "v3d"))] crate::arch::aarch64::v3d::ensure_tests(); #[cfg(target_arch = "aarch64")] crate::arch::aarch64::mmu_wxn::ensure(); #[cfg(all(target_arch = "aarch64", not(feature = "busreg")))] register("hwreport", hwreport_selftest); #[cfg(all(target_arch = "x86_64", feature = "hda"))] register("hdacensus", crate::drivers::hda::census_selftest); #[cfg(all(target_arch = "x86_64", feature = "hda-tone"))] register("hdapath", crate::drivers::hda::path_selftest); #[cfg(all(target_arch = "x86_64", feature = "hda-tone"))] register("pumphda", crate::drivers::hda::pumphda_selftest); #[cfg(target_arch = "x86_64")] register("ecqnames", crate::drivers::ec::qnames_selftest); #[cfg(target_arch = "x86_64")] register("amlone", crate::arch::acpi_power::amlone_selftest); #[cfg(target_arch = "x86_64")] register("preemptoff", crate::arch::sched::preemptoff::selftest); #[cfg(all(target_arch = "x86_64", any(feature = "ahci", feature = "nvme")))] register("preemptaudit", crate::arch::sched::preemptoff::audit_selftest); #[cfg(target_arch = "aarch64")] register("preemptaudit", crate::arch::sched::preemptoff::audit_selftest); // PREEMPTOFFARM (zenbook-ledger Z67): `tests preemptaudit` on aarch64, the FAT spans' leg (LINE-NEUTRAL append, before this comment). PREEMPTOFFAUDIT (zenbook-ledger Z57): `tests preemptaudit`, the block hold under preempt-off with interrupts on; NVMEPREEMPTOFF (zenbook-ledger Z52): `tests preemptoff`, the sched preempt-off KAT (LINE-NEUTRAL append, before this comment). AMLHELPERSONE (zenbook-ledger Z53): `tests amlone`, the AML byte-scan helpers' KAT at acpi_power.rs's tail (LINE-NEUTRAL append after `ecqnames`, before this comment). ZENBOOKECQNAMES (zenbook-ledger Z51): `tests ecqnames`, the EC `_Qxx` name-scan KAT (LINE-NEUTRAL append, before this comment). ZENBOOKSUSPEND (zenbook-ledger Z48): `tests suspend`, the read-only suspend census and plan (LINE-NEUTRAL append after `dwi2cacpi`, before this comment). ZENBOOKACPCODEC (zenbook-ledger Z43): `tests hdapath`, the HDA path KAT (LINE-NEUTRAL append, before this comment). ZENBOOKACP (zenbook-ledger Z25): `tests hdacensus`, the HDA census KAT (LINE-NEUTRAL append, before this comment). PIEMPTYBIN (PI24): `tests v3d`, the [v3d105] emptybin rung (LINE-NEUTRAL append, before this comment). STRIAMETAL (SR139): `tests stria` (LINE-NEUTRAL append, before this comment). ARMSONDE (SR101): `tests sonde` arch-neutral, and `tests uvc` registered eagerly on aarch64 (LINE-NEUTRAL append, before this comment). CLOCKCORE (B397): `tests clock`. HELPVERB: `tests helpdoc` ATTRSURF: `tests attr`. MIDDENTWIN (SR75): `tests midden` (LINE-NEUTRAL append, before this comment). UNAMETAL (SR90): `tests una` (LINE-NEUTRAL append, before this comment). REALSENSE (SR92): `tests sonde` (LINE-NEUTRAL append, before this comment). // CLOCKCORE (B397): `tests clock`. HELPVERB: `tests helpdoc` ATTRSURF: `tests attr`. MIDDENTWIN (SR75): `tests midden` (LINE-NEUTRAL append, before this comment). UNAMETAL (SR90): `tests una` (LINE-NEUTRAL append, before this comment). POINTERFEEL (B535): `tests pointerfeel` (LINE-NEUTRAL append, before this comment). HWCENSUSARM (SR165): `tests hwreport` on an aarch64 image with no busreg (the tegra line) (LINE-NEUTRAL append, before this comment).
    crate::help::ensure(); #[cfg(all(feature = "busreg", any(feature = "aarch64_el0", target_arch = "x86_64")))] { static B3: AtomicBool = AtomicBool::new(false); if !B3.swap(true, Ordering::AcqRel) { register("bandy3", crate::arch::syscall::bandy3_selftest); } } ensure_attr(); ensure_brightfloor(); ensure_gen7(); ensure_wifi(); #[cfg(target_arch = "x86_64")] register("kelfhash", kelfhash_selftest); #[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc"))] register("updateui", updateui_selftest); #[cfg(all(feature = "smolnet", target_arch = "x86_64"))] { static SK: AtomicBool = AtomicBool::new(false); if !SK.swap(true, Ordering::AcqRel) { register("sock", crate::drivers::e1000::sock_selftest); } #[cfg(all(target_arch = "x86_64", feature = "ahci"))] register("smartline", smartline_selftest); #[cfg(all(target_arch = "x86_64", feature = "nvme"))] register("nvme", crate::drivers::nvme::selftest); #[cfg(all(target_arch = "x86_64", feature = "witness", any(feature = "ahci", feature = "nvme")))] { register("diskslow", crate::drivers::diskslow::selftest); register("disksick", crate::drivers::diskslow::sick_selftest); register("diskrun", crate::drivers::diskslow::run_selftest); } #[cfg(all(target_arch = "x86_64", feature = "witness"))] { register("diskflush", crate::fs::diskflush::selftest); register("ejectsaid", crate::fs::diskflush::eject_selftest); } #[cfg(all(target_arch = "x86_64", feature = "witness"))] register("sdhold", crate::drivers::sdhc::sdhold_selftest); #[cfg(all(target_arch = "x86_64", feature = "witness"))] register("usbshort", crate::drivers::block::usbshort::selftest); register("notelemetry", notelemetry_selftest); register("dhcprenew", dhcprenew_selftest); #[cfg(all(feature = "smolnet", target_arch = "x86_64"))] ensure_idlenet(); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))] register("pinchzoom", pinchzoom_selftest); } #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] register("bootlist", bootlist::selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("gopshot", crate::video::desktop_uefi::gopshot_selftest); #[cfg(all(target_arch = "x86_64", feature = "nvidia-kepler-cecopy"))] register("keplerce", crate::drivers::gpu::kepler_gpublit::tests_keplerce); /* BOOTLIST (B817, R132): `tests bootlist`, the list runner's probe (file tail; LINE-NEUTRAL) */ /* GOPIGNITEPIXEL (Z28): `tests gopshot`, the GopBoot ignite read-back re-reported (desktop_uefi.rs tail; LINE-NEUTRAL) */ /* INPUTSTALL2 M4 (B388, R80): `tests sock` arms the SOCK ladder; it never runs at boot */ // HELPVERB: `tests helpdoc` ATTRSURF: `tests attr`.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    crate::fs::pathwit::ensure(&PATHWIT_APPS); // PATHAUTH (LEDGER SR10251): `tests pathauth`; PATHAUTH3: test images only
    #[cfg(all(feature = "linuxabi", target_arch = "x86_64"))]
    {
        static LDONE: AtomicBool = AtomicBool::new(false);
        if !LDONE.swap(true, Ordering::AcqRel) { register("linuxabi", crate::arch::linuxabi::selftest); #[cfg(feature = "witness")] { register("filewait", crate::arch::linuxabi::filewait::selftest); register("maphome", crate::arch::linuxabi::selfbuild3::maphome); } register("linuxabi2", crate::arch::linuxabi::selftest2); register("linuxabi3", crate::arch::linuxabi::selftest3); register("selfbuild", crate::arch::linuxabi::selfbuild::selftest); register("selfbuild2", crate::arch::linuxabi::selfbuild2::selftest); register("selfbuild3", crate::arch::linuxabi::selfbuild3::selftest); register("selfbuild4", crate::arch::linuxabi::selfbuild4::selftest); register("selfbuild5", crate::arch::linuxabi::selfbuild5::selftest); register("selfbuild6", crate::arch::linuxabi::selfbuild6::selftest); #[cfg(feature = "unafs")] register("linuxhistory", crate::arch::x86_64::linuxabi::history::selftest); #[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))] register("writepaused", crate::arch::linuxabi::writepause::selftest); }
    }
    #[cfg(all(feature = "witness", target_arch = "x86_64"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("masklock", crate::drivers::masklock::wit::selftest); #[cfg(feature = "smolnet")] { register("netlock", crate::smolnet::wit::selftest); register("sockclose", crate::smolnet::sockclose::selftest); } #[cfg(all(feature = "unafs", feature = "tests-at-boot"))] register("writeheal", crate::fs::unafs::writeheal::selftest); #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))] register("usbturn", crate::fs::unafs::usbturn_wit::selftest); #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs", feature = "wc"))] register("ticketdraw", crate::fs::unafs::usbturn_wit::ticketdraw); register("savestream", crate::fs::unafs::usbturn_wit::savestream); register("shellux", crate::shellux::selftest); register("shortcuts", crate::video::shortcuts::selftest); register("scrollback", crate::console::scrollback_selftest); register("termcolor", crate::termcolor::selftest); }
    }
    // SETTINGS (R75): the settings fixture (open, idle=5, save, re-read, compare) beside it.
    #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        static DONE2: AtomicBool = AtomicBool::new(false);
        if !DONE2.swap(true, Ordering::AcqRel) { register("postbox", crate::video::elessarapp::postbox_selftest); register("layers", crate::video::wm::layers::selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("dongleboot", crate::video::desktopbuild::dongleboot_selftest); /* DONGLEBOOT (B658): the prefs stat, the AHCI bound, the render task on a held disk, the starter release */ register("settings", crate::video::settings::selftest_all); register("appearance", crate::video::appearance::selftest); /* APPEARANCE (B408) */ register("softy", crate::video::softy::selftest); /* SOFTY (B629): the look switch, the taskbar, Start, the caption buttons */ register("winkey", crate::video::softy::startmenu::winkey_selftest); /* WINKEY (B665): the Windows-key tap toggles Start once (counter path), Esc through the door closes it */ register("trackpad", crate::video::settings::selftest_trackpad); /* TRACKPADPANE (B412) */ crate::prefs::register_tests(); register("appmenu", crate::video::sysmenu::selftest); /* APPMENU2 (B393) */ #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("windowlist", crate::video::winlist::selftest); /* WINDOWLIST (R75) */ register("glasskit", crate::video::draw::selftest); /* GLASSKIT (B628): the drawing kit's invariants and per-op cost (LINE-NEUTRAL append) */ register("desktopcraft", crate::video::wm::desktop::selftest); /* DESKTOPCRAFT (B631): the Una desktop painted offscreen at the panel size, its invariants and the frame cost (LINE-NEUTRAL append) */ register("starfield", crate::video::wm::desktop::starfield_selftest); /* STARFIELD (B661, R128): the generated scene offscreen — gen time, the lens on three stars, the zircon, the beam, the shimmer's cost and occlusion (LINE-NEUTRAL append) */ #[cfg(feature = "quarry")] register("quarryhover", crate::video::quarry::live::hover_selftest); /* SR9676: `quarry::live` is `quarry`-gated */ /* QUARRYHOVER (B647): Quarry's hover on the service pass and the wheel into every pane (LINE-NEUTRAL append) */  register("motion", crate::video::draw::motion::selftest); register("a11y", crate::video::settings::selftest_a11y); /* A11YPANE (B655): the Accessibility pane, its four keys and the reduce-motion snap (LINE-NEUTRAL append) */ #[cfg(feature = "facet")] register("startscene", crate::video::wallpaper::startscene_selftest); /* STARTSCENE (B662, R128): one picture from the splash to the desktop — gen_count=1, the splash scene, the hold shimmer, the GOP stars, the login backdrop (LINE-NEUTRAL append) */ register("contrast", crate::video::theme::contrast_selftest); register("textscale", textscale_selftest); /* TEXTSCALE (B813): every text size reflows Settings, overlap 0, the cap */ /* CONTRAST (B664): the increase-contrast set on both looks, >= 7:1 text-on-surface, two epoch bumps (LINE-NEUTRAL append) */ register("settingsmap", crate::video::settings::selftest_map); /* SETTINGSMAP (B673): every prefs::key on one Settings row, every row on a key, each label reached by <= 2 keys + Return (LINE-NEUTRAL append) */ register("toastcap", crate::video::dialog::toastcap_selftest); register("refusalui", crate::video::dialog::refusalui_selftest); /* TOASTCAP (B674): DESIGN-LANGUAGE §3.6/§3.8 — three toasts at most, the rest wait, 5 s paused on hover; one primary per dialog, Return/Escape on every view (LINE-NEUTRAL append) */ #[cfg(all(target_arch = "x86_64", feature = "facet"))] register("shimmeridle", crate::video::wm::desktop::shimmeridle_selftest); /* SHIMMERIDLE (B663): the idle desktop's twinkle from the device-service pass — 4..=7 ticks in 200 ms, each under 800 us, none under reduce motion, no gate steal (LINE-NEUTRAL append) */ #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] register("memline", crate::video::desktopbuild::memline_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("memline", memline_selftest); /* MEMLINE (B677): the desktop's memory line at `[desktop] built` and the Log Out round trip's high-water (LINE-NEUTRAL append) */ register("reask", crate::fs::apptrust::reask_selftest); /* REASK (B681, R130 law 2): an answered ask is kept in Principia's store — 3 reboots and 90 days ask 0 times, a revoke asks once (LINE-NEUTRAL append) */ #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] register("a11ytree", crate::video::wm::a11y::selftest); /* A11YTREE (B675, BP-bar-22): the role/name tree from the window table through the verb's own body, unnamed=0, focus = wm's, Settings' ring at every Tab stop (LINE-NEUTRAL append) */ register("keymaps", keymaps_selftest); #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] register("focussteal", focussteal_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "facet"))] register("veilcost", veilcost_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "login"))] register("aging", aging_selftest); register("a11yfilters", a11yfilters_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))] register("zoom", zoom_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("perfhud", crate::video::perfhud::selftest); #[cfg(feature = "quarry")] register("undomove", undomove_selftest); #[cfg(all(feature = "quarry", target_arch = "x86_64", feature = "wc"))] register("undokeys", undokeys_selftest); register("fontkit", fontkit_selftest); #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] register("raiseverb", raiseverb_selftest); #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))] register("keychars", keychars_selftest); /* SR9707: the fn's own cfg */ register("softydots", softydots_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))] register("helpsearch", helpsearch_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "unafs"))] register("filesearch", filesearch_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))] register("oneinstance", oneinstance_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))] register("helpf1", helpf1_selftest); #[cfg(feature = "quarry")] register("trashtoast", trashtoast_selftest); #[cfg(feature = "uac")] register("softymic", softymic_selftest); register("scrollview", scrollview_selftest); register("settingsmap", settingsmap_selftest); #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "facet"))] register("wcpar", wcpar_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("textscale2", textscale2_selftest); register("overlays", overlays_selftest); }
    }
    // POWERMENU (R75): `tests power` — battery panel open/close + the NOTICE thresholds on a forced percent (no shutdown).
    #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        static DONE3: AtomicBool = AtomicBool::new(false);
        if !DONE3.swap(true, Ordering::AcqRel) { register("power", crate::video::powerui::selftest); }
    }
    // STRIACUT (SR10301): `sinkall` with the fn's own cfg (SR9691); it sat inside the `busreg` block and needs no bus registration.
    #[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
    {
        static SINKALL: AtomicBool = AtomicBool::new(false);
        if !SINKALL.swap(true, Ordering::AcqRel) { register("sinkall", sinkall_selftest); }
    }
    // IMGVIEW (R75): the image viewer's open / zoom / browse / refusal fixture.
    #[cfg(all(feature = "witness", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        static DONE3: AtomicBool = AtomicBool::new(false);
        if !DONE3.swap(true, Ordering::AcqRel) { register("imgview", crate::video::facet::imgview_selftest); }
    }
}

/// SELFINSTALL: register `selfinstall` (the `install ssd --dry-run` plan) exactly once. x86 + the
/// installer + AHCI only; on a lane with no SATA disk the fixture prints SKIP, never a pin.
fn ensure_selfinstall() {
    #[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("selfinstall", crate::install::selfinstall::selftest); register("install", crate::install::selfinstall::install_selftest); register("abimage", crate::install::abimage::selftest); register("kelfstage", kelfstage_selftest); #[cfg(feature = "ahciroot")] register("ahciw", crate::install::ahciroot::ahciw_selftest); #[cfg(all(feature = "ahciroot", feature = "instgui"))] register("instgui", crate::video::instgui::install3::selftest); }
    }
}

/// UNAFSX86 M4: register `unafs` (the root-volume seam fixture) exactly once, on any build carrying the
/// native module under the `unafs` feature; on a FAT root the fixture prints SKIP, never a pin.
fn ensure_unafsx86() {
    #[cfg(feature = "unafs")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("unafs", crate::fs::unafs::unafsx86_selftest); register("boot80", crate::fs::bootstep::boot80_selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] register("unafslock", crate::fs::unafs::splitread::selftest); } // HIDSTALL2 (B670): `tests unafslock` (LINE-NEUTRAL append, before this comment)
    }
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        static GROW: AtomicBool = AtomicBool::new(false);
        if !GROW.swap(true, Ordering::AcqRel) { register("unafsgrow", crate::fs::unafsgrow::selftest); register("diskfull", diskfull_selftest); register("fileversions", fileversions_selftest); register("fullkeep", crate::shell::fullkeep_selftest); register("renameover", crate::shell::renameover_selftest); #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] register("savehistory", crate::video::textedit::savehistory_selftest); register("geodebackup", geodebackup_selftest); } // UNAFSGROW (B347) M4: the native module's builds (aarch64 always, x86 under `unafs`)
    }
}

/// ATTRSURF (B299): register `tests attr` exactly once, every build — the fixture decides PASS or an
/// honest SKIP (`reason=no-unafs-volume`) from the mounted tree, so it needs no knob.
fn ensure_attr() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) { register_root("attr", crate::fs::attrsys::selftest); } // ROOTHOLD (SR9860): reads the root volume, held to the root pass's verdict under tests-at-boot
    #[cfg(feature = "witness")]
    {
        static BUSYREAD: AtomicBool = AtomicBool::new(false);
        if !BUSYREAD.swap(true, Ordering::AcqRel) {
            register_root("busyread", crate::fs::vfs::busyread_selftest); // BUSYKERNEL (SR10235): the busy-read fault injection on the root volume (fs/vfs.rs tail)
            #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
            register_root("aclhold", crate::arch::syscall::aclhold_selftest); // READSIDEFIX (SR10249): the native ACL hold with an injected answer (arch/aarch64/syscall.rs tail)
        }
    }
    ensure_volumes(); // VOLUMES (B366): `tests volumes`, `tests testf`
}

/// LUMENAPP (B323): register `lumen` (the ring-3-free LUMEN.ELF fixture, crate::lumen) exactly once on a
/// `lumen` build; on aarch64 (no LUMEN.ELF image yet) the fixture prints SKIP with its reason, never a pin.
fn ensure_lumen() {
    #[cfg(feature = "lumen")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("lumen", crate::lumen::selftest); register("lumenfast", crate::lumen::lumenfast); register("holocron", crate::keyring::selftest); register("ringlogin", crate::keyring::ringlogin_selftest); #[cfg(all(target_arch = "x86_64", feature = "btc"))] register("btkeyseal", crate::drivers::ehci::bthid::btkeyseal_selftest); #[cfg(any(target_arch = "aarch64", feature = "unafs"))] register("volkey", crate::keyring::volkey_selftest); /* VOLKEY (B684): the volume key slot on a RAM volume (LINE-NEUTRAL append) */ #[cfg(any(target_arch = "aarch64", feature = "unafs"))] register("xts", xts_selftest); /* XTS (B689): the volume cipher on a scratch RAM volume, `tests.rs` tail (LINE-NEUTRAL append) */ #[cfg(all(feature = "login", any(target_arch = "aarch64", feature = "unafs")))] register("keyboot", keyboot_tests); /* crawl B 21: keyboot_selftest's own cfg (LINE-NEUTRAL) */ #[cfg(feature = "login")] register("holdstage", holdstage_tests); /* HOLDSTAGE (B1093): the no-store bound under the KEYBOOT hold, tests.rs tail (LINE-NEUTRAL) */ }
    }
}

/// NETRING3 (B306): register `tests net` (M1 entropy + M2 resolve) exactly once under `netring3`.
fn ensure_netring3() {
    #[cfg(feature = "netring3")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("net", crate::netring3::selftest); register("nethang", crate::netring3::nethang_selftest); register("netgrant", netgrant_selftest); } // NETHANG: `tests nethang` (code first). NETGRANT (B707): `tests netgrant` (LINE-NEUTRAL append, before this comment)
    }
}

/// RING3WIN (B316): register `tests ring3win` exactly once on x86 (the ELF window is x86's this arc; the
/// fixture SKIPs when the volume carries no `/apps/BIG.ELF`).
fn ensure_ring3win() {
    #[cfg(target_arch = "x86_64")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("ring3win", crate::arch::syscall::ring3win_selftest); register("window", crate::window2::selftest); #[cfg(feature = "wc")] register("applaunch", applaunch_selftest); #[cfg(feature = "wc")] register("appfault", appfault_selftest); } // WINDOW2 (B361): `tests window`
    }
}

/// QUIETBOOT M3 (R80) — the one-statement shape for a boot-time WITNESS: `if crate::tests::defer("name", f) { return; }`
/// as the first statement of the fixture `f` itself. Returns `false` (run the body now, as before) under
/// `tests-at-boot` — so a QEMU lane sees the old line in the old order — and while `tests` is executing a
/// fixture (so the registered `f` re-entering here runs its body). Otherwise registers `f` under `name`
/// ONCE and returns `true`: the boot prints nothing and `tests <name>` fires it.
pub fn defer(name: &'static str, f: fn()) -> bool {
    if cfg!(feature = "tests-at-boot") || (RUNNING.load(Ordering::Acquire) && running_is(name)) {
        return false;
    }
    let present = TABLE.lock().iter().flatten().any(|e| e.0 == name);
    if !present {
        register(name, f);
    }
    true
}

/// QUIETBOOT M4 — the bound on serial lines before `:: BOOT:`, set from the flight-19 sweep: boot 1 printed
/// 2710 lines to its first stage, ~1900 of them knob-recon rungs the flight line armed (SMC walk, gen7,
/// Kepler/KFBIND/KDHEAD, iGPU, BT). This arc takes the census + witness ~290 out, so the same knob line
/// should read ~2420; 2500 leaves room for enumeration variance and FAILS if a census or a witness creeps
/// back. A boot without the recon knobs reads ~500 and the bound tightens with the knob line.
pub const QUIETBOOT_BOUND: u64 = 250; // QUIETBOOT2 (B325): the seat's bound (FLIGHT20) — the sweep moves the fixtures, walks and prose; the boot prints its stages and refusals.

/// `tests quietboot`: `:: QUIETBOOT: lines=<n> bound=<B> census=<bits> -> PASS|FAIL|SKIP ::`, naming the
/// eight loudest tags when over. SKIP on a build that runs its fixtures at boot or arms every census
/// (`tests-at-boot` / `census` — the QEMU lanes), which is not the quiet boot being measured.
pub fn quietboot_selftest() {
    let Some(n) = crate::bootpace::boot_lines() else {
        serial_println!(":: QUIETBOOT: lines=- bound={} -> SKIP reason=no-boot-line ::", QUIETBOOT_BOUND); // QUIETBOOT3 (B352): `SKIP reason=`, never a sentence.
        return;
    };
    if cfg!(feature = "tests-at-boot") || cfg!(feature = "census") {
        serial_println!(":: QUIETBOOT: lines={} bound={} census={} -> SKIP reason=tests-at-boot-or-census-build ::", n, QUIETBOOT_BOUND, crate::census::bits()); // QUIETBOOT3 (B352): `SKIP reason=`.
        return;
    }
    let ok = n <= QUIETBOOT_BOUND;
    if !ok {
        let mut top = [([0u8; 8], 0u64); 8];
        let k = crate::serial_line::tag_top(&mut top);
        let mut s = alloc::string::String::new();
        for (t, c) in &top[..k] {
            let end = t.iter().position(|b| *b == 0).unwrap_or(8);
            if !s.is_empty() { s.push(','); }
            s.push_str(core::str::from_utf8(&t[..end]).unwrap_or("?"));
            s.push_str(&format!(":{}", c));
        }
        serial_println!(":: QUIETBOOT: top=[{}] ::", s);
    }
    serial_println!(":: QUIETBOOT: lines={} bound={} census={} -> {} ::", n, QUIETBOOT_BOUND, crate::census::bits(), if ok { "PASS" } else { "FAIL" });
}

/// BRIGHTFLOOR (B312): register `brightfloor` (the backlight floor, the load clamp, the safe-mode reset,
/// and the BRIGHTKEYS key path that used to run at boot — R80) exactly once, wherever the desktop builds.
fn ensure_brightfloor() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("brightfloor", crate::video::backlight::selftest); register("brightstep", crate::video::backlight::brightstep); #[cfg(target_arch = "x86_64")] register("consolepick", crate::drivers::xhci::ftdi::console_watch::fixture); #[cfg(all(target_arch = "x86_64", feature = "ftdirx"))] register("ftdidoor", crate::drivers::xhci::ftdi::door::fixture); register("lidsleep", crate::video::lidsleep::selftest); #[cfg(all(target_arch = "x86_64", feature = "lidsleep"))] register("sleep", sleep_usb_selftest); #[cfg(feature = "login")] register("autolock", autolock_selftest); #[cfg(all(target_arch = "x86_64", feature = "lidsleep"))] register("usbsuspend", usbsuspend_selftest); #[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc", feature = "ehcihid"))] register("ehci", ehci_hub_selftest); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] register("trackpadmt", trackpadmt_selftest); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] register("i8042", crate::drivers::i8042::selftest); /* ZENBOOKI8042 (Z3): the controller init, the set-1 table, the 0xD2 Right Ctrl loopback */ #[cfg(any(all(target_arch = "x86_64", feature = "ehcihid"), target_arch = "aarch64"))] register("hidboot", crate::drivers::hidboot::selftest); /* HIDBOOTLEDSTEST (B995): the boot decoder's LED owe, the slot drain's coalescing and latch over a fake slot owner */ #[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))] register("sleepkey", sleepkey_login_selftest); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] register("intpool", crate::drivers::ehci::intpool_selftest); /* DONGLEBOOT2 (B1007): the int-EP pool's claimants by class, refusals counted */ } // SLEEPRESUME2 (B887): `tests sleepkey` (aarch64 desktop_firmware; the file-tail fn: the login Sleep's waking key). TRACKPADMT (B818): `tests trackpadmt` (the file-tail fn; the Wellspring contacts KAT). EHCIHUBDISC (B801): `tests ehci` (the file-tail fn; the hub status-change leg). USBSUSPEND (B766): `tests usbsuspend` (the file-tail fn; same gate as `sleep`). AUTOLOCK (B712): `tests autolock` (the file-tail fn; same gate, `login`). SLEEP (B691): `tests sleep` enters and leaves the state (same-line fold, code before the comment)
    }
}

/// USBNET6 M4: register `tests usbnet` (the dongle receives a frame within 5 s) exactly once, on any build
/// carrying the USB Ethernet driver; no dongle or no link prints SKIP, never a pin.
fn ensure_usbnet() {
    #[cfg(feature = "usbnet")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("usbnet", crate::drivers::xhci::usbnet::selftest); register("usbnet7", crate::drivers::xhci::usbnet::usbnet7_selftest); register("usbnetftdi", crate::drivers::xhci::usbnet::usbnetftdi_selftest); register("usbnetrx", crate::drivers::xhci::usbnet::usbnetrx_selftest); register("dhcp", crate::drivers::xhci::usbnet::dhcp_selftest); register("dhcprestart", crate::drivers::xhci::usbnet::dhcp_restart_verb); } // NETFRAME (B368): `tests usbnet7`
    }
}

/// WIFI1 (B338): register `tests wifi` — the BCM4331 bring-up verdict (`ucode=<ok|refused>
/// d11=<up|down> scan=<n>`) exactly once on a `wifi` build; no radio / no firmware prints SKIP.
fn ensure_wifi() {
    #[cfg(all(target_arch = "x86_64", feature = "wifi"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("wifi", crate::wifi::verb::selftest); register("wifiscan", crate::wifi::verb::wifiscan); register("wifijoin", crate::wifi::verb::wifijoin); register("wifileave", crate::wifi::verb::wifileave); register("wpa2", crate::wifi::verb::wpa2); #[cfg(feature = "wifi10")] register("phy", crate::wifi::bringup::phy_tests); } // PHYONCE-TESTS (B954): `tests phy`, wifi10's per-boot one-shots alone (the bringup.rs tail)
    }
}

/// KVBLANK8 (B318): register `tests kvblank8` (the vblank interrupt path, 1 s, `lost_at=`) exactly once on a Kepler
/// vblank build; no GK107 prints SKIP, never a pin.
fn ensure_kvblank8() {
    #[cfg(all(target_arch = "x86_64", feature = "nvidia-kepler-vblank"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("kvblank8", crate::drivers::gpu::kepler_vblank::kvblank8_selftest); }
    }
}

/// GEN7R8 (B320, R80) + GPUTESTS (B334): register `tests gen7` — the whole Ivy Bridge ladder, R1..R7 from
/// the boot bank (`:: GEN7LADDER: … ::`) then R8 under `gen7r8` (`:: GEN7R8: … ::`) — exactly once, on a
/// `gen7` (`UNAOS_IVB3D`) build. The boot only banks the inputs (`gen7::bank`) and prints nothing.
fn ensure_gen7() {
    #[cfg(all(target_arch = "x86_64", feature = "gen7"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("gen7", crate::drivers::gpu::gen7::ladder_test); }
    }
}

// TESTFIX4 (B330) — TAIL-APPENDED. `skipped=[…]` on the summary: a fixture that RAN and printed no `-> PASS`
// and no `-> FAIL` verdict (its SKIP line, or nothing) is named there, so a read of the summary tells SKIP from
// FAIL without the log. Counted from the same verdict tap as pass/fail, before and after the fixture.
static SKIPPED: crate::sync::Mutex<[Option<&'static str>; CAP]> = crate::sync::Mutex::new([None; CAP]);

fn verdicts() -> (u32, u32) { (PASS.load(Ordering::Relaxed), FAIL.load(Ordering::Relaxed)) }

fn skip_reset() { *SKIPPED.lock() = [None; CAP]; }

fn skip_note(n: &'static str, before: (u32, u32)) {
    if verdicts() != before { return; }
    let mut sk = SKIPPED.lock();
    if !sk.iter().flatten().any(|x| *x == n) {
        if let Some(slot) = sk.iter_mut().find(|x| x.is_none()) { *slot = Some(n); }
    }
}

fn skipped_names() -> alloc::string::String {
    let mut s = alloc::string::String::new();
    for n in SKIPPED.lock().iter().flatten() { if !s.is_empty() { s.push(','); } s.push_str(n); }
    s
}

/// QUIETBOOT2 (B325, R80) — [`defer`] for a fixture that sits on a path the boot passes MANY times (a service
/// pass, a paint): the caller's own `latch` makes every call after the first one relaxed swap, no table scan.
/// Same answer as `defer`: `false` (run the body) under `tests-at-boot` or while `tests` is running it.
pub fn defer_fast(name: &'static str, f: fn(), latch: &AtomicBool) -> bool {
    if cfg!(feature = "tests-at-boot") || (RUNNING.load(Ordering::Acquire) && running_is(name)) { // SMALLFIX7 (B501): only while THIS fixture runs — flight 27's `prtscrdir` fired inside `tests quarrylive` and held the capture door shut
        return false;
    }
    if !latch.swap(true, Ordering::AcqRel) {
        defer(name, f);
    }
    true
}

/// NETCLOCK (B335): register `tests netclock` (5 s idle on a live USB link: polls/s, tx/s, the stack-side
/// xHCI loan hold) exactly once on an x86 smolnet + usbnet build.
fn ensure_netclock() { ensure_netclock_arm();
    #[cfg(all(feature = "smolnet", feature = "usbnet", target_arch = "x86_64"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("netclock", crate::smolnet::netclock_selftest); }
    }
}

/// ARMNET (B346): register `tests netclock` on an aarch64 NET6 build (the persistent stack's 5 s idle: polls/s,
/// tx/s; SKIP with no NIC or no link). Called from `ensure_netclock` (same-line fold) so the x86 arm is untouched.
fn ensure_netclock_arm() {
    #[cfg(all(feature = "net6", target_arch = "aarch64"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("netclock", crate::net_phy::net6::netclock_selftest); }
    }
}

/// RING3ABI2 (B333): register `tests ring3abi` exactly once — x86, and aarch64 builds with an EL0 layer.
fn ensure_ring3abi() {
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("ring3abi", crate::ring3abi::selftest); }
    }
}

/// FPU (rmbp-ledger B666): register `tests fpu` (BIG.ELF's `fpu` verb: two ring-3 tasks keep their XMM/MXCSR across yields) once on x86.
fn ensure_fpu() {
    #[cfg(target_arch = "x86_64")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("fpu", crate::arch::sched::fpu::selftest); register("abielf", abielf_selftest); #[cfg(feature = "tickless")] register("tickless", tickless_selftest); #[cfg(feature = "witness")] register("stackhigh", crate::arch::sched::stackhigh_selftest); } // UNLOCKSTACK (B1092): `tests stackhigh`, same x86 block. TICKLESS (B765): `tests tickless` (the file-tail fn), same x86 block. ABIELF (B693): `tests abielf` beside it, same cfg (the file-tail fn). LINE-NEUTRAL fold, code before the comment.
    }
}

/// STORMFAULT (B351): register `tests elfbss` (a 64 KiB-bss elf-model program exits 0; named refusals) once on x86.
fn ensure_elfbss() {
    #[cfg(target_arch = "x86_64")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) { register("elfbss", crate::arch::elf::elfbss_selftest); }
    }
}

// QUIETBOOT3 (rmbp-ledger B352) — TAIL-APPENDED. THE GLASS SAYS WHAT THE WIRE SAYS. Boot 21: Peter read "nethang
// failed" and "storm failed" off the glass where the wire said `NETHANG … -> PASS`; the console printed a tally
// sentence (`tests: ran=1 pass=8 …`), not the verdict. Now each fixture's console line is `<name> -> <tail>`, the
// tail being the wire's own text after the LAST `-> ` of the last verdict line the fixture printed
// (`serial_line::verdict_tail`): `PASS`, `FAIL …`, `SKIP reason=…`. A fixture that printed no verdict gets a wire
// line of its own, `:: TESTS: <name> -> SKIP reason=no-verdict ::`, and the glass prints that same tail.
static RESULTS: crate::sync::Mutex<alloc::vec::Vec<(&'static str, alloc::string::String)>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

fn verdict_note(n: &'static str) {
    let tail = match crate::serial_line::tail_take() {
        Some(t) => t,
        None => {
            serial_println!(":: TESTS: {} -> SKIP reason=no-verdict ::", n);
            alloc::string::String::from("SKIP reason=no-verdict")
        }
    };
    RESULTS.lock().push((n, tail));
}

fn console_verdicts(console: &mut Console) {
    let rows = core::mem::take(&mut *RESULTS.lock());
    for (n, tail) in rows.iter() {
        let c = if tail.starts_with("PASS") { crate::video::theme::TERM_GREEN } else if tail.starts_with("FAIL") { crate::video::theme::TERM_RED } else { crate::video::theme::TERM_DIM };
        console.println_styled(c, &format!("{} -> {}", n, tail));
    }
}
/// AUDIOCODEC (SR30): the word after the fixture name in `tests <name> <arg>` (e.g. `tests play flac`), for fixtures
/// that take one; `None` from a bare `tests <name>`, from `tests all` and at boot.
static ARG: crate::sync::Mutex<Option<alloc::string::String>> = crate::sync::Mutex::new(None);
pub fn arg() -> Option<alloc::string::String> { ARG.lock().clone() }

/// VOLUMES (rmbp-ledger B366) — TAIL-APPENDED: register `tests volumes` (the Volumes layout: boot = EFI only, the
/// UnaFS root shown, no home on the FAT) and `tests testf` (system/test-f staged vs claimed) exactly once, every build;
/// the fixtures SKIP or FAIL with their reason from the mounted tree.
fn ensure_volumes() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) { register_root("volumes", crate::fs::volumes::selftest); register_root("testf", crate::fs::volumes::testf_selftest); register_root("rootdisk", crate::fs::rootdisk::selftest); register_root("bootfat", crate::fs::bootfat::selftest); register_root("bootfatseam", crate::fs::bootfat::bootfatseam_selftest); register("unplug", unplug_selftest); crate::prefs::register_volume_tests(); #[cfg(feature = "witness")] crate::fs::fat::replace::on_volume("mountcache", crate::fs::mountcache::selftest); /* prefsbusy, and the Trash's remtrash and trashwrite */ } /* REMFAT (SR10272): `tests remtrash` from the shell on test builds only (review C1: a shipping build has no such verb; aarch64: always SKIP, F8) */ // ROOTHOLD (SR9860): the five that read the root volume are held to the root pass's verdict under tests-at-boot; unplug reads removable volumes only
}

// BOOTVERDICTS (rmbp-ledger B472, R80) — TAIL-APPENDED. A verdict word before the deferred line is a test
// that ran at boot. `tally` (the verdict tap's own count) counts every `-> PASS|FAIL` printed before the
// `TESTS: deferred` announce; `tests verdicts` reports it beside what this arc moved and reworded. The host
// twin is `unaos/scripts/verdictwords.py` (GATE-VERDICTWORDS) over the bench wire.
static BOOT_VERDICTS: AtomicU32 = AtomicU32::new(0);
/// Tags moved behind `tests` by BOOTVERDICTS: the 14-tag U7x ladder (`ladder`), LOGWIT-1 (`logwit`),
/// SERWIT-2 (`serwit2`), DIMIDLE (`dimidle`).
const VERDICTS_MOVED: u32 = 17;
/// Arming lines reworded off PASS/FAIL: USBNET-EHCI SPLASH AHCI UNAFSX86 PREFS FIRSTBOOT DOCKPIN KFONTPPI
/// XHCIHUB (flight 25) + WINDOWCAP USBNET HDA (flight 24's login-screen boot).
const VERDICTS_REWORDED: u32 = 12;

fn ensure_bootverdicts() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) { register("verdicts", verdicts_selftest); }
}

/// `tests verdicts`: how many verdict lines printed before the deferred line on THIS boot.
pub fn verdicts_selftest() {
    let n = BOOT_VERDICTS.load(Ordering::Relaxed);
    serial_println!(
        ":: VERDICTS: before_deferred={} moved={} reworded={} announced={} tags={} -> {} ::",
        n, VERDICTS_MOVED + BOOTVERDICTS2_MOVED, VERDICTS_REWORDED + SMALLFIX7_REWORDED + BOOTVERDICTS2_REWORDED, ANNOUNCED.load(Ordering::Relaxed) as u8, boot_tags(), if n == 0 { "PASS" } else { "FAIL" }
    );
}

// SMALLFIX7 (rmbp-ledger B501) — TAIL-APPENDED. Flight 27 read `VERDICTS: before_deferred=29 -> FAIL` and the wire
// had NO `TESTS: deferred=` line: the announce waited on `SRC_DESK`, which `u8x_launcher` signalled, and BOOTVERDICTS
// moved that chain behind `tests ladder` — so `tally` counted the whole session, the seat's own `tests` runs
// included. Now `ladder_register` signals the source, the window also closes at the first `tests` run, `tests verdicts`
// names what it counted, and the six lines the boot itself printed (TPMODE, FIRSTUSER, INPUTSTALL, DESKTOPBUILT,
// the wifi6 S5i post-check, U5x) print `ok`/`NOT-OK` until the operator's first `tests` run ([`boot_word`]).

/// Set by the first `tests` run: a verdict after it is a fixture's, never the boot's.
static BOOT_OVER: AtomicBool = AtomicBool::new(false);
/// The six boot lines SMALLFIX7 reworded through [`boot_word`].
const SMALLFIX7_REWORDED: u32 = 6;
const TAG_MAX: usize = 16;
const TAGS_MAX: usize = 12;
/// The first [`TAGS_MAX`] counted verdict lines' tags (alloc-free: the tap runs in IRQ-masked print contexts).
static TAGS: crate::sync::Mutex<([[u8; TAG_MAX]; TAGS_MAX], usize)> = crate::sync::Mutex::new(([[0; TAG_MAX]; TAGS_MAX], 0));

/// Has the operator run `tests` this boot? Always under `tests-at-boot`: the QEMU lanes keep their boot verdicts
/// and the specs that pin them. NOT the announce: `ladder_register` can print `TESTS: deferred=` before the login, and a
/// boot line after it is still the boot's, not a test the operator asked for (R80).
pub fn boot_over() -> bool {
    cfg!(feature = "tests-at-boot") || BOOT_OVER.load(Ordering::Relaxed)
}

/// The verdict word a boot-path witness prints: `PASS`/`FAIL` once [`boot_over`], `ok`/`NOT-OK` before it — the
/// boot's line is a record there (R80); `tests <name>`, or any later print, carries the verdict.
pub fn boot_word(pass: bool) -> &'static str {
    match (boot_over(), pass) {
        (true, true) => "PASS",
        (true, false) => "FAIL",
        (false, true) => "ok",
        (false, false) => "NOT-OK",
    }
}

/// The verdict tap's label for a line [`tally`] counted (same window): its tag, up to the first `:`.
pub fn boot_tag(label: &str) {
    if ANNOUNCED.load(Ordering::Relaxed) || BOOT_OVER.load(Ordering::Relaxed) {
        return;
    }
    let tag = label.split(':').next().unwrap_or("").trim();
    let tag = tag.strip_prefix('[').map(|t| t.split(']').next().unwrap_or(t)).unwrap_or(tag);
    if let Some(mut g) = TAGS.try_lock() {
        let n = g.1;
        if n < TAGS_MAX {
            let b = tag.as_bytes();
            let k = b.len().min(TAG_MAX);
            g.0[n] = [0; TAG_MAX];
            g.0[n][..k].copy_from_slice(&b[..k]);
            g.1 = n + 1;
        }
    }
}

fn boot_tags() -> alloc::string::String {
    let g = TAGS.lock();
    let mut s = alloc::string::String::new();
    for t in g.0[..g.1].iter() {
        let n = t.iter().position(|&c| c == 0).unwrap_or(TAG_MAX);
        if !s.is_empty() {
            s.push(',');
        }
        s.push_str(core::str::from_utf8(&t[..n]).unwrap_or("?"));
    }
    if s.is_empty() {
        s.push('-');
    }
    s
}

/// SMALLFIX7 (B501): is `name` the fixture [`run`] is executing now? A hot-path fixture ([`defer_fast`]) runs its
/// body only then — never inside another fixture's run, where its side effects (a held door) land on the wrong test.
pub fn running_is(name: &str) -> bool {
    for _ in 0..64 {
        if let Some(c) = CUR.try_lock() {
            return *c == name;
        }
        core::hint::spin_loop(); // `run` holds CUR for one store; a few retries, never a sleep (paint paths call this)
    }
    false
}

/// SMALLFIX7: did `TESTS: deferred=` print this boot?
pub fn announced() -> bool {
    ANNOUNCED.load(Ordering::Relaxed)
}

/// SMALLFIX7: the boot's counted verdict lines and their tags (`tests verdicts`' numbers).
pub fn boot_verdicts() -> (u32, alloc::string::String) {
    (BOOT_VERDICTS.load(Ordering::Relaxed), boot_tags())
}

/// SMALLFIX7: is a fixture registered by `name`?
pub fn registered(name: &str) -> bool {
    TABLE.lock().iter().flatten().any(|e| e.0 == name)
}

// BOOTVERDICTS2 (rmbp-ledger B616, R80) — TAIL-APPENDED. UIREDS26 (B597/B605) read `verdicts=6:sdhc,DRAINCAP,SERWIT-1B,
// PWRDRAIN,SERWIRE,SERIALTX` on QEMU where the rMBP reads `0:-`: the five serial-ring fixtures ran from
// `serial_ring::mirror_service`'s first pass and printed PASS on any machine with a 16550, and the SDHC-4b `w2` line
// printed PASS on any machine whose `w1` ladder passed. The five now register through [`defer_polled`] and run when
// `tests` runs them; `w2` keeps its boot write (it runs before the card is published, `drivers/sdhc.rs`) and its
// boot line speaks [`boot_word`], the verdict banked for `tests sdhcw2`.

/// The five serial-ring fixtures BOOTVERDICTS2 moved: `draincap`, `serwit1b`, `pwrdrain`, `serwire`, `serialtx`.
const BOOTVERDICTS2_MOVED: u32 = 5;
/// The boot line BOOTVERDICTS2 reworded through [`boot_word`]: `sdhc: w2`.
const BOOTVERDICTS2_REWORDED: u32 = 1;

/// [`defer`] for a fixture called from a POLL that passes many times (`serial_ring::mirror_service`). The poll never
/// runs the body: its first pass registers `f` under `name` (the caller's `latch` makes every later pass one swap, no
/// table scan) and every pass returns `true`. Unlike [`defer_fast`] the registered `f` is a DIFFERENT function from the
/// polled one, so another core's poll during `tests <name>` cannot run the body a second time beside it. `false` (the
/// poll runs the body, as before) under `tests-at-boot`, where the caller's own one-shot latch keeps it to one run.
pub fn defer_polled(name: &'static str, f: fn(), latch: &AtomicBool) -> bool {
    if cfg!(feature = "tests-at-boot") {
        return false;
    }
    if !latch.swap(true, Ordering::AcqRel) {
        register(name, f);
    }
    true
}

// IDLENET (rmbp-ledger B672, BP-bar-1) — TAIL-APPENDED. `tests idlenet` (the stack's outbound ledger over an idle window,
// `net_tick::idlenet_selftest`) and `tests nicabsent` (a boot with no NIC builds its desktop without waiting on a net
// starter). Registered from the verb only: the idle window sleeps 60 s on the shell job, never at boot.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
fn ensure_idlenet() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        register("idlenet", crate::net_tick::idlenet_selftest);
        #[cfg(feature = "wc")]
        register("nicabsent", nicabsent_selftest);
    }
}

/// The net starters among the desktop bar's held starters (`video/desktopbuild.rs` `steps::STARTERS`): a NIC-absent
/// boot must hold none of them.
#[cfg(all(feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
const NET_STARTERS: [&str; 2] = ["usbnet", "wifi"];

/// NICABSENT's judge, pure: `nic` = a NIC was found (the fixture is for a boot without one); `built` = the desktop's
/// bar was said; `waited` = how many of [`NET_STARTERS`] the bar held (`None` = that census is not readable here).
#[cfg(all(feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
fn nicabsent_judge(nic: bool, built: bool, waited: Option<u32>) -> &'static str {
    match (nic, built, waited) {
        (true, _, _) => "SKIP reason=nic-present",
        (false, false, _) => "FAIL reason=no-desktop",
        (false, true, None) => "SKIP reason=starter-census-owed",
        (false, true, Some(0)) => "PASS",
        (false, true, Some(_)) => "FAIL reason=net-starter-waited",
    }
}

/// NICABSENT — `tests nicabsent`: a boot with no e1000 and no USB Ethernet reached `[desktop] built` and its bar held no
/// net starter (no `[desktop] starter after-bar who=usbnet|wifi`, no `held_starters=` naming one). The held-starter
/// census is `video::desktopbuild::net_starters_held` over `steps::SAID | HELD` (a `None` census, which no caller passes
/// now, stays `SKIP reason=starter-census-owed` — never a PASS on an unread input). The judge's own table runs first
/// (a wrong row is a FAIL).
/// `:: NICABSENT: nic=<0|1> built=<0|1> bar_ms=<n|none> net_starters_waited=<n|owed> table=<ok>/<n> -> PASS|FAIL|SKIP ::`
#[cfg(all(feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
fn nicabsent_selftest() {
    let table: [((bool, bool, Option<u32>), &str); 5] = [
        ((true, true, Some(0)), "SKIP reason=nic-present"),
        ((false, false, Some(0)), "FAIL reason=no-desktop"),
        ((false, true, None), "SKIP reason=starter-census-owed"),
        ((false, true, Some(0)), "PASS"),
        ((false, true, Some(1)), "FAIL reason=net-starter-waited"),
    ];
    let ok = table.iter().filter(|(a, want)| nicabsent_judge(a.0, a.1, a.2) == *want).count();
    let e1000 = crate::drivers::e1000::nic_present();
    #[cfg(feature = "usbnet")]
    let dongle = crate::drivers::xhci::usbnet::kind() != 0;
    #[cfg(not(feature = "usbnet"))]
    let dongle = false;
    let bar = crate::video::desktopbuild::last_bar_ms();
    let waited: Option<u32> = Some(crate::video::desktopbuild::net_starters_held(&NET_STARTERS));
    let verdict = if ok != table.len() { "FAIL reason=judge-table" } else { nicabsent_judge(e1000 || dongle, bar.is_some(), waited) };
    serial_println!(
        ":: NICABSENT: nic={} built={} bar_ms={} net_starters_waited={} table={}/{} -> {} ::",
        (e1000 || dongle) as u8,
        bar.is_some() as u8,
        bar.map(|b| alloc::format!("{}", b)).unwrap_or_else(|| alloc::string::String::from("none")),
        waited.map(|w| alloc::format!("{}", w)).unwrap_or_else(|| alloc::string::String::from("owed")),
        ok,
        table.len(),
        verdict
    );
}

// APPLAUNCH (rmbp-ledger B678, BP-bar-7) — TAIL-APPENDED. `tests applaunch`: the SMALLEST windowed ring-3 ELF under
// `/apps` (sizes from the listing, smallest first; the first whose `.note.unaos.app` declares WINDOWED), launched N
// times COLD (a fresh process and slot each time, through the operator's own `bg` launcher), each span read from the
// slot's `[app] … exec->frame ms=` stamp (`procslot::launch::frame_ms`), then the program killed and reaped before the
// next. Nearest-rank p50/p99 over the N spans against BP-bar-7's 400 ms. SKIP (never a pin) with no panel or no
// windowed program staged; a launch that never reaches its first frame within 5 s is a FAIL named by count.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn applaunch_selftest() {
    const N: usize = 5;
    const BAR_MS: u64 = 400;
    const WAIT_MS: u64 = 5_000;
    if !crate::video::WRITER.lock().is_ready() {
        serial_println!(":: APPLAUNCH: app=- n={} bar_ms={} -> SKIP reason=no-panel ::", N, BAR_MS);
        return;
    }
    let mt = crate::shell::vfs_mount_table();
    let dir = crate::shell::vfs_path("/apps");
    let mut cands: alloc::vec::Vec<(u64, alloc::string::String)> = match mt.read_dir(&dir) {
        Ok(v) => v
            .into_iter()
            .filter(|e| matches!(e.kind, crate::fs::vfs::NodeKind::File) && e.size > 0 && e.size as usize <= crate::arch::syscall::user_image_cap())
            .filter(|e| e.name.len() > 4 && e.name[e.name.len() - 4..].eq_ignore_ascii_case(".ELF"))
            .map(|e| (e.size, e.name))
            .collect(),
        Err(_) => {
            serial_println!(":: APPLAUNCH: app=- n={} bar_ms={} -> SKIP reason=no-apps-dir ::", N, BAR_MS);
            return;
        }
    };
    cands.sort();
    let mut pick: Option<(alloc::string::String, alloc::vec::Vec<u8>)> = None;
    for (size, leaf) in cands.iter() {
        let path = format!("{}/{}", dir.trim_end_matches('/'), leaf);
        if let Ok(b) = mt.read(&path, 0, *size as usize) {
            if b.len() as u64 == *size && crate::arch::elf::app_flags(&b) & una_abi::APP_FLAG_WINDOWED != 0 {
                pick = Some((path, b));
                break;
            }
        }
    }
    let Some((path, bytes)) = pick else {
        serial_println!(":: APPLAUNCH: app=- n={} bar_ms={} -> SKIP reason=no-windowed-elf ::", N, BAR_MS);
        return;
    };
    let name = crate::video::wm::program_name(&path);
    let mut spans: alloc::vec::Vec<u64> = alloc::vec::Vec::new();
    for run in 0..N {
        match crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[name]) {
            Ok((pid, slot, _)) => {
                let dl = crate::arch::ticks() + WAIT_MS;
                let mut got = None;
                while crate::arch::ticks() < dl {
                    got = crate::procslot::launch::frame_ms(slot as usize);
                    if got.is_some() {
                        break;
                    }
                    crate::arch::sched::yield_now();
                }
                let kill = crate::arch::syscall::bg_kill(pid, slot);
                let _ = crate::arch::syscall::bg_poll(pid, true);
                serial_println!("[applaunch] run={} app={} bytes={} pid={} slot={} frame_ms={:?} kill={}", run, name, bytes.len(), pid, slot, got, kill);
                if let Some(ms) = got {
                    spans.push(ms);
                }
            }
            Err(why) => serial_println!("[applaunch] run={} app={} refused={}", run, name, why),
        }
    }
    spans.sort();
    let rank = |q: usize| -> Option<u64> {
        if spans.is_empty() { None } else { Some(spans[((q * spans.len() + 99) / 100).max(1) - 1]) }
    };
    let (p50, p99) = (rank(50), rank(99));
    let show = |v: Option<u64>| v.map_or(alloc::string::String::from("-"), |x| format!("{}", x));
    let verdict = if spans.len() != N {
        format!("FAIL reason=frames-{}/{}", spans.len(), N)
    } else if p99.unwrap_or(u64::MAX) > BAR_MS {
        alloc::string::String::from("FAIL reason=over-bar")
    } else {
        alloc::string::String::from("PASS")
    };
    serial_println!(":: APPLAUNCH: app={} n={} p50_ms={} p99_ms={} bar_ms={} -> {} ::", name, N, show(p50), show(p99), BAR_MS, verdict);
}

// XTS (rmbp-ledger B689, VOLKEY M2) — `tests xts`: the volume cipher on a scratch RAM volume. TAIL-APPENDED.
// The cipher, the copy that makes a ciphered volume and the mount that carries it are the crates' (`crypto_core::xts`,
// `unafs::storage::VolumeCipher`, `unafs::fs::encipher`, unafs-records.md §R2b); this is their kernel witness. It
// prints counts and words like `ok` only — no key, no password, no recovery word on the wire.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn xts_selftest() {
    use ::unafs::fs::{encipher, FileSystemError};
    use ::unafs::{KdfParams, KeySlot, MemDevice, UnaFS, Unlock, BLOCK_SIZE};
    const PW: &[u8] = b"xts-fixture-pw";
    const BLOCKS: u64 = 512;
    const MB: u64 = 4;
    let fail = |why: &str| serial_println!(":: XTS: vectors=FAIL roundtrip=FAIL raw_plain=- ms_per_mb=- -> FAIL ({}) ::", why);
    let hx = |s: &str| -> alloc::vec::Vec<u8> { (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0)).collect() };
    let count = |hay: &[u8], n: &[u8]| hay.windows(n.len()).filter(|w| *w == n).count();
    // ── IEEE Std 1619-2007 Annex B vectors 10 and 14: XTS-AES-256, 512 B data units numbered ff and ffffffffff,
    //    plaintext 00..ff twice; the ciphertext's SHA-256 (of the standard's 512 bytes), then decrypted back ──────
    let key = hx("27182818284590452353602874713526624977572470936999595749669676273141592653589793238462643383279502884197169399375105820974944592");
    let pt: alloc::vec::Vec<u8> = (0..512u32).map(|i| i as u8).collect();
    let mut vectors = false;
    if let Ok(x) = crypto_core::xts::Xts::new(&key) {
        vectors = true;
        for (unit, digest) in [
            (0xffu64, "e97e974fa393af794f7a4684395814cf820de60a01eaec677d87b452e316b364"),
            (0xff_ffff_ffffu64, "afba71abc4e95b186d89a63a5437c1bafcfd1a18ca273970c534aba4f8d05282"),
        ] {
            let mut b = pt.clone();
            let enc = x.encrypt_unit(unit, &mut b).is_ok();
            let mut h = crypto_core::sha2::Sha256::new();
            h.update(&b);
            let same = h.finalize()[..] == hx(digest)[..];
            let dec = x.decrypt_unit(unit, &mut b).is_ok() && b == pt;
            vectors &= enc && same && dec;
        }
    }
    // ── a plaintext v7 volume with a witness, enciphered under a fresh ciphered slot (kernel DRBG) ─────────────
    let t0 = crate::arch::ms();
    let witness = |tag: &str| -> alloc::vec::Vec<u8> {
        let mut v = alloc::vec::Vec::new();
        for i in 0..512 {
            v.extend_from_slice(format!("XTS kernel witness {} line {:05}\n", tag, i).as_bytes());
        }
        v
    };
    let (w1, w2) = (witness("one"), witness("two"));
    let (n1, n2) = (b"XTS kernel witness one line".as_slice(), b"XTS kernel witness two line".as_slice());
    let mut fs = match UnaFS::format(MemDevice::with_blocks(BLOCKS), 0) {
        Ok(f) => f,
        Err(_) => return fail("format refused"),
    };
    let root = fs.superblock().root_inode;
    let wrote = fs.create_file(root, "a.txt".into()).and_then(|id| fs.write_data(id, 0, &w1)).is_ok();
    let plain = fs.into_device().into_bytes();
    // UNAFSCONTRACT3 (SR10250): into_device ended the instance
    let (slot, words, vkey) = match KeySlot::seal_ciphered(PW, KdfParams::FLOOR, &mut |b: &mut [u8]| {
        let _ = crate::rand::drbg_fill(b);
    }) {
        Ok(x) => x,
        Err(_) => return fail("seal refused"),
    };
    let mut dst = MemDevice::new();
    let made = encipher(&mut MemDevice::from_bytes(plain.clone()), &mut dst, &slot, &vkey).is_ok_and(|n| n == BLOCKS);
    drop(vkey);
    let raw = dst.into_bytes();
    // ── no key: refused; the words open it; a write goes through the cipher; a re-mount reads both ─────────────
    let nokey = matches!(UnaFS::mount(MemDevice::from_bytes(raw.clone())), Err(FileSystemError::KeyRequired));
    let read = |m: &mut UnaFS<MemDevice>, p: &str, w: &[u8]| m.resolve_path(p).and_then(|id| m.read_data(id, 0, w.len() as u64)).is_ok_and(|d| d == w);
    let rc = Unlock::Recovery(words.as_str());
    let (mut first, mut raw2) = (false, alloc::vec::Vec::new());
    if let Ok(mut m) = UnaFS::mount_with(MemDevice::from_bytes(raw.clone()), &rc) {
        first = read(&mut m, "/a.txt", &w1) && m.create_file(root, "b.txt".into()).and_then(|id| m.write_data(id, 0, &w2)).is_ok();
        raw2 = m.device().as_bytes().to_vec();
        drop(m.into_device()); // UNAFSCONTRACT3 (SR10250): the device is crate-private
    }
    let second = UnaFS::mount_with(MemDevice::from_bytes(raw2.clone()), &rc)
        .is_ok_and(|mut m| read(&mut m, "/a.txt", &w1) && read(&mut m, "/b.txt", &w2) && m.fsck(false).is_ok_and(|r| r.is_clean()));
    let stamped = raw.len() > 9 && u32::from_le_bytes([raw[5], raw[6], raw[7], raw[8]]) == ::unafs::keyslot::VERSION_CIPHERED;
    let roundtrip = wrote && made && nokey && first && second && stamped;
    // ── the medium: no witness run in either ciphered image (the plaintext image has them: the scan works) ─────
    let plain_hits = count(&plain, n1);
    let raw_plain = count(&raw, n1) + count(&raw2, n1) + count(&raw2, n2);
    let rt_ms = crate::arch::ms().saturating_sub(t0);
    // ── cost: the write path's cipher over MB MiB of 4 KiB blocks ─────────────────────────────────────────────────
    let mut ms_per_mb = u64::MAX;
    if let Some(Ok(mut c)) = slot.unwrap(&rc).ok().map(|k| ::unafs::storage::VolumeCipher::new(&k)) {
        let blk = alloc::vec![0x5au8; BLOCK_SIZE as usize];
        let n = MB * 1024 * 1024 / BLOCK_SIZE;
        let t = crate::arch::ms();
        let mut ok = true;
        for id in 1..=n {
            ok &= c.seal(id, 0, &blk).is_ok();
        }
        if ok {
            ms_per_mb = (crate::arch::ms().saturating_sub(t) + MB / 2) / MB;
        }
    }
    drop(words);
    serial_println!(
        "[xts] fx cipher=aes-256-xts unit=4096 tweak=block kdf=hkdf-sha256 blocks={} stamp={} plain_hits={} nokey={} ms={}",
        BLOCKS, if stamped { "v8" } else { "WRONG" }, plain_hits, if nokey { "refused" } else { "OPENED" }, rt_ms
    );
    let pass = vectors && roundtrip && plain_hits > 0 && raw_plain == 0 && ms_per_mb != u64::MAX;
    serial_println!(
        ":: XTS: vectors={} roundtrip={} raw_plain={} ms_per_mb={} -> {} ::",
        if vectors { "ok" } else { "FAIL" }, if roundtrip { "ok" } else { "FAIL" }, raw_plain,
        if ms_per_mb == u64::MAX { alloc::string::String::from("-") } else { format!("{}", ms_per_mb) }, if pass { "PASS" } else { "FAIL" }
    );
}

// ABIELF (rmbp-ledger B693, BP-bar-13, BP-ring3-15) — TAIL-APPENDED. `tests abielf`: an ELF built at una-abi vN runs
// unchanged on this build. `/apps/ABIPROBE.ELF` is the COMMITTED fixture (unaos/fixtures/ABIPROBE-v<N>.ELF, staged by the
// builder after its sha256 pin check) — bytes an older tree built, never a rebuild. It calls one verb of each stable family
// (file open/write/read/close, window create/present/close, a bus GET round trip, the zero-timeout input read, the
// prefs_client PREF_GET) and judges each against its contract; this fixture judges its exit status:
// 1<<24 (it ran) | abi<<16 | syscalls<<8 | ok. PASS = exited, it ran, syscalls > 0, ok == syscalls, 1 <= abi <= ABI_VERSION.
// SKIP (never a pin) when no fixture is staged; a fault or a 10 s timeout is a FAIL named by outcome.
// `:: ABIELF: elf=ABIPROBE.ELF bytes=<n> abi=<N> kernel_abi=<K> syscalls=<n> ok=<n> outcome=<o> -> PASS|FAIL ::`
#[cfg(target_arch = "x86_64")]
fn abielf_selftest() {
    use crate::arch::syscall::RunOutcome;
    const PATH: &str = "/apps/ABIPROBE.ELF";
    let k = una_abi::ABI_VERSION;
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path(PATH);
    let Ok(st) = mt.stat(&full) else {
        serial_println!(":: ABIELF: elf=- abi=- kernel_abi={} syscalls=0 ok=0 -> SKIP reason=no-fixture ::", k);
        return;
    };
    let bytes = match mt.read(&full, 0, st.size as usize) {
        Ok(b) if b.len() as u64 == st.size => b,
        _ => {
            serial_println!(":: ABIELF: elf=ABIPROBE.ELF abi=- kernel_abi={} syscalls=0 ok=0 -> FAIL reason=read ::", k);
            return;
        }
    };
    let (outcome, status) = match crate::arch::syscall::run_user_image_argv("abielf", &bytes, 10_000, &["abiprobe"]) {
        Ok((RunOutcome::Exited(s), _)) => ("exited", Some(s as u32)),
        Ok((RunOutcome::Faulted, _)) => ("faulted", None),
        Ok((RunOutcome::Timeout, _)) => ("timeout", None),
        Err(e) => (e, None),
    };
    let s = status.unwrap_or(0);
    let (ran, abi, n, ok) = (s >> 24 == 1, (s >> 16) & 0xFF, (s >> 8) & 0xFF, s & 0xFF);
    let pass = ran && n > 0 && ok == n && abi >= 1 && abi <= k;
    serial_println!("[abielf] outcome={} status={:?} bytes={}", outcome, status, bytes.len());
    serial_println!(
        ":: ABIELF: elf=ABIPROBE.ELF bytes={} abi={} kernel_abi={} syscalls={} ok={} outcome={} -> {} ::",
        bytes.len(), abi, k, n, ok, outcome, if pass { "PASS" } else { "FAIL" }
    );
}

// ---- KELFHASH (rmbp-ledger B709): the loader's hash verdict on the kernel it jumped to ---------------------------------
// The x86 UEFI loader sha256s the kernel bytes it read and compares them with the builder's `KELF.SHA` row BEFORE the
// jump (`crates/bootloader/src/kelfsha.rs`); the verdict rides `BootInfo::kelf`. `kelf_note` is the boot's ONE line
// (from `main.rs` at `calib`, beside `:: LOADER:`), and keeps the verdict for `tests kelfhash`.

/// The verdict the loader handed over (None until `kelf_note`).
#[cfg(target_arch = "x86_64")]
static KELF_KEPT: crate::sync::Mutex<Option<unaos_boot_info::KelfVerdict>> = crate::sync::Mutex::new(None);

#[cfg(target_arch = "x86_64")]
fn kelf_short(sha: &[u8; 32]) -> alloc::string::String {
    format!("{:02x}{:02x}{:02x}{:02x}", sha[0], sha[1], sha[2], sha[3])
}

/// KELFHASH: `[boot] kelf slot=<A|B> hash=<ok|unverified> sha=<first 8 hex>` — or `record=absent` for a loader older
/// than KELFHASH. Kept for `tests kelfhash`.
#[cfg(target_arch = "x86_64")]
pub fn kelf_note(v: unaos_boot_info::KelfVerdict) {
    *KELF_KEPT.lock() = Some(v);
    if !v.present() {
        serial_println!("[boot] kelf record=absent (a bootloader.efi older than KELFHASH)");
        return;
    }
    serial_println!(
        "[boot] kelf slot={} hash={} sha={}",
        unaos_boot_info::KELF_SLOT_NAMES[v.slot as usize],
        if v.hash == unaos_boot_info::KELF_HASH_OK { "ok" } else { "unverified" },
        kelf_short(&v.sha)
    );
}

/// `tests kelfhash`: `:: KELFHASH: slot=<A|B> hash=ok sha=<8> why=<…> bad=<mask> -> PASS ::` when the loader verified
/// the kernel it jumped to against the build's `KELF.SHA`; FAIL `reason=absent` (no verdict: an older loader, or the
/// boot line never ran) or `reason=unverified` (no record or no row for the slot — the build did not write one).
#[cfg(target_arch = "x86_64")]
fn kelfhash_selftest() {
    let kept = *KELF_KEPT.lock();
    let Some(v) = kept.filter(|v| v.present()) else {
        serial_println!(":: KELFHASH: slot=- hash=- -> FAIL reason=absent ::");
        return;
    };
    let slot = unaos_boot_info::KELF_SLOT_NAMES[v.slot as usize];
    let why = unaos_boot_info::KELF_WHY_NAMES[v.why as usize];
    if v.hash == unaos_boot_info::KELF_HASH_OK {
        serial_println!(":: KELFHASH: slot={} hash=ok sha={} why={} bad={} -> PASS ::", slot, kelf_short(&v.sha), why, v.bad);
    } else {
        serial_println!(":: KELFHASH: slot={} hash=unverified sha={} why={} bad={} -> FAIL reason=unverified ::", slot, kelf_short(&v.sha), why, v.bad);
    }
}

// APPFAULT (rmbp-ledger B700, BP-ring3-15, BP-bar-24) — TAIL-APPENDED. `tests appfault`: three fixture programs, each a
// flat ring-3 image launched cold through the operator's own `bg` launcher, each ended through `sched::terminate`'s one
// edge — (1) a #PF at linear 0 (`xor eax,eax; mov [rax],rax`), (2) an alloc loop (`SYS_SBRK` 1 MiB at a time) under a
// one-shot 4 MiB ceiling (`memory::xwin_ceiling_next`), (3) a clean `SYS_EXIT 0`. Each slot's free edge is read back
// (`sched::term_end`: cause, KiB freed, windows); the ELF-window frames and their page tables must return to their
// count before the launches (`leaked_kb`), and a compositor pass must still land after (`desktop=alive`: the pass
// counter moves past its value at the end of the three). SKIP with no panel.
// `:: APPFAULT: fault=<0|1> oom=<0|1> exit=<0|1> leaked_kb=<n> desktop=<alive|stalled> -> PASS|FAIL ::`
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn appfault_selftest() {
    use crate::arch::syscall::BgPoll;
    const CEIL: u64 = 4 << 20;
    const WAIT_MS: u64 = 3_000;
    if !crate::video::WRITER.lock().is_ready() {
        serial_println!(":: APPFAULT: fault=0 oom=0 exit=0 leaked_kb=0 desktop=none -> SKIP reason=no-panel ::");
        return;
    }
    // (1) #PF: xor eax,eax ; mov [rax],rax ; jmp $
    let pf: [u8; 7] = [0x31, 0xC0, 0x48, 0x89, 0x00, 0xEB, 0xFE];
    // (2) loop: mov eax,58 (SYS_SBRK) ; mov edi,0x100000 ; syscall ; test rax,rax ; jns loop ; mov eax,2 ; mov edi,EXIT_OOM ; syscall ; jmp $
    // MEMROOM (SR10268): the cap refuses (-ENOMEM, the program runs on) and the program ends itself with EXIT_OOM, which
    // the kernel reads as "closed by memory" while the refusal's burst is open: the free edge still says cause=oom.
    let oom: [u8; 31] = [
        0xB8, 0x3A, 0x00, 0x00, 0x00, 0xBF, 0x00, 0x00, 0x10, 0x00, 0x0F, 0x05, 0x48, 0x85, 0xC0, 0x79, 0xEF,
        0xB8, 0x02, 0x00, 0x00, 0x00, 0xBF, 0x0C, 0x00, 0x00, 0x00, 0x0F, 0x05, 0xEB, 0xFE,
    ];
    // (3) mov eax,2 (SYS_EXIT) ; xor edi,edi ; syscall ; jmp $
    let ok: [u8; 11] = [0xB8, 0x02, 0x00, 0x00, 0x00, 0x31, 0xFF, 0x0F, 0x05, 0xEB, 0xFE];
    const _: () = assert!(una_abi::SYS_SBRK == 0x3A && una_abi::SYS_EXIT == 2 && una_abi::EXIT_OOM == 0x0C);
    let live0 = crate::arch::memory::xwin_live_pages();
    let pt0 = crate::arch::memory::xwin_pt_live();
    let runs: [(&str, &[u8]); 3] = [("appfault-pf", &pf), ("appfault-oom", &oom), ("appfault-exit", &ok)];
    let mut ends: [Option<u64>; 3] = [None; 3];
    for (i, &(tag, img)) in runs.iter().enumerate() {
        if i == 1 {
            crate::arch::memory::xwin_ceiling_next(CEIL);
        }
        let seq0 = crate::arch::sched::term_seq();
        match crate::arch::syscall::spawn_user_image_bg_argv(img, &[tag]) {
            Ok((pid, slot, _)) => {
                let dl = crate::arch::ticks() + WAIT_MS;
                while matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running) && crate::arch::ticks() < dl {
                    crate::arch::sched::yield_now();
                }
                let kill = if matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running) { crate::arch::syscall::bg_kill(pid, slot) } else { "-" };
                let _ = crate::arch::syscall::bg_poll(pid, true);
                let dl = crate::arch::ticks() + 2_000;
                let mut end = None;
                while crate::arch::ticks() < dl {
                    end = crate::arch::sched::term_end(slot as usize).filter(|e| e.0 > seq0);
                    if end.is_some() {
                        break;
                    }
                    crate::arch::sched::yield_now();
                }
                match end {
                    Some((_, w, kb, win)) => {
                        serial_println!("[appfault] run={} pid={} slot={} cause={} freed_kb={} windows={} kill={}", tag, pid, slot, crate::arch::sched::CauseFmt(w), kb, win, kill);
                        ends[i] = Some(w);
                    }
                    None => serial_println!("[appfault] run={} pid={} slot={} cause=- (no free edge in 2 s) kill={}", tag, pid, slot, kill),
                }
            }
            Err(why) => serial_println!("[appfault] run={} refused={}", tag, why),
        }
        if i == 1 {
            crate::arch::memory::xwin_ceiling_next(0); // a refused launch must not leave the one-shot armed for the next program
        }
    }
    let dl = crate::arch::ticks() + 2_000;
    while (crate::arch::memory::xwin_live_pages() != live0 || crate::arch::memory::xwin_pt_live() != pt0) && crate::arch::ticks() < dl {
        crate::arch::sched::yield_now();
    }
    let leaked_kb = (crate::arch::memory::xwin_live_pages().saturating_sub(live0) + crate::arch::memory::xwin_pt_live().saturating_sub(pt0)) * 4;
    let p1 = crate::video::wm::comp_scratch_counts().0;
    let dl = crate::arch::ticks() + 2_000;
    let mut alive = false;
    while crate::arch::ticks() < dl {
        crate::video::wm::composite();
        if crate::video::wm::comp_scratch_counts().0 != p1 {
            alive = true;
            break;
        }
        crate::arch::sched::yield_now();
    }
    let is = |e: Option<u64>, k: &str| e.is_some_and(|w| crate::arch::sched::term_kind(w) == k);
    let fault = is(ends[0], "fault") && ends[0].is_some_and(|w| crate::arch::sched::term_vec(w) == 14);
    let oom = is(ends[1], "oom");
    let exit = is(ends[2], "exit");
    let pass = fault && oom && exit && leaked_kb == 0 && alive;
    serial_println!(
        ":: APPFAULT: fault={} oom={} exit={} leaked_kb={} desktop={} -> {} ::",
        fault as u8,
        oom as u8,
        exit as u8,
        leaked_kb,
        if alive { "alive" } else { "stalled" },
        if pass { "PASS" } else { "FAIL" }
    );
}

/// TZLOCALE (rmbp-ledger B701, BP-bar-17) — `tests tzlocale`: the zone table is well formed; `system.locale.tz` set to
/// America/Los_Angeles, then Europe/Berlin, through `Locale::parse` (the service's own parse) on a FIXTURE-LOCAL locale
/// (the live locale and the store are never written): eight DST edges (one second before and at each 2026 edge: the
/// offset, the daylight bit and the painted clock — each edge also checked against the rule's own derivation), the
/// painted date, clock and stamp at 2026-07-15 12:34Z in both zones and three regions (the 12 h narrow form, a date
/// that falls on the previous day in LA), and the three keys each declared, in `prefs::key::ALL` and (desktop builds)
/// on exactly one Settings row.
/// CLOCKPAINTERS (B719) extends it: the painters are at least 8, and the clock menu's time line in Berlin
/// (`14:34 Europe/Berlin +02:00 daylight`, desktop builds) — the `menu=` tail.
/// `:: TZLOCALE: zones=52 dst_edges_ok=8/8 painted_ok=<n>/<n> painters=13 seen=<bits> orphans=0 -> PASS :: … menu=ok`
pub fn tzlocale_selftest() {
    use crate::clock::{locale, locale::Locale, tz, unix_from_civil as at};
    let faults = tz::table_faults();
    let la = Locale::parse(Some("America/Los_Angeles"), Some("ymd-24"), None);
    let be = Locale::parse(Some("Europe/Berlin"), Some("dmy-24"), Some("mon"));
    let zones_ok = faults == 0 && la.zone().name == "America/Los_Angeles" && be.zone().name == "Europe/Berlin";
    // The DST edges: (locale, the edge's UTC second, start?, offset before, offset at, clock before, clock at).
    let edges: [(&Locale, u64, bool, i32, i32, &[u8; 5], &[u8; 5]); 4] = [
        (&la, at(2026, 3, 8, 10, 0, 0), true, -480, -420, b"01:59", b"03:00"),
        (&la, at(2026, 11, 1, 9, 0, 0), false, -420, -480, b"01:59", b"01:00"),
        (&be, at(2026, 3, 29, 1, 0, 0), true, 60, 120, b"01:59", b"03:00"),
        (&be, at(2026, 10, 25, 1, 0, 0), false, 120, 60, b"02:59", b"02:00"),
    ];
    let mut dst_ok = 0usize;
    for &(l, t, start, ob, oa, cb, ca) in edges.iter() {
        let derived = tz::edge_of(l.zone(), 2026, start) == Some(t as i64);
        for (u, off, clk) in [(t - 1, ob, cb), (t, oa, ca)] {
            let (_, o, d) = l.local(u);
            let mut c = [0u8; 5];
            locale::fmt_time_in(l, u, &mut c);
            let ok = derived && o == off && d == (off != l.zone().std_min) && &c == clk;
            if ok { dst_ok += 1; } else {
                serial_println!("[tzlocale] edge zone={} t={} off={} dst={} clock={} want_off={} derived={}", l.zone().name, u, o, d as u8, core::str::from_utf8(&c).unwrap_or("?"), off, derived as u8);
            }
        }
    }
    // The painted strings: what the bar (5 glyphs), the taskbar date and Quarry's stamp print.
    let mid = at(2026, 7, 15, 12, 34, 0);
    let early = at(2026, 7, 15, 3, 0, 0);
    let us12 = Locale::parse(Some("America/Los_Angeles"), Some("mdy-12"), Some("sun"));
    let time = |l: &Locale, u: u64, w: usize| { let mut b = [0u8; 8]; locale::fmt_time_in(l, u, &mut b[..w]); alloc::string::String::from(core::str::from_utf8(&b[..w]).unwrap_or("?")) };
    let date = |l: &Locale, u: u64| { let mut b = [0u8; 10]; let n = locale::fmt_date_in(l, u, &mut b); alloc::string::String::from(core::str::from_utf8(&b[..n]).unwrap_or("?")) };
    let painted: [(alloc::string::String, &str); 9] = [
        (time(&la, mid, 5), "05:34"),
        (date(&la, mid), "2026-07-15"),
        (date(&la, early), "2026-07-14"),
        (time(&be, mid, 5), "14:34"),
        (date(&be, mid), "15/07/2026"),
        (locale::fmt_stamp_in(&be, mid), "15/07/2026 14:34"),
        (time(&us12, mid, 8), " 5:34 AM"),
        (time(&us12, mid, 5), " 5:34"),
        (locale::fmt_stamp_in(&us12, at(2026, 1, 15, 23, 5, 0)), "01/15/2026 3:05 PM"),
    ];
    let mut painted_ok = 0usize;
    for (got, want) in painted.iter() {
        if got == want { painted_ok += 1; } else { serial_println!("[tzlocale] painted got={:?} want={:?}", got, want); }
    }
    let defaults = Locale::parse(None, None, None) == Locale::DEFAULT && Locale::parse(Some("Mars/Olympus"), Some("x"), Some("y")) == Locale::DEFAULT;
    // The three keys: declared, in ALL, and (where Settings is built) each on exactly one row.
    use crate::prefs::key;
    let keys = [key::LOCALE_TZ, key::LOCALE_REGION, key::LOCALE_FIRST_DAY];
    let mut orphans = keys.iter().filter(|k| prefs_core::schema::lookup(crate::prefs::NS, k).is_none() || !key::ALL.contains(*k)).count();
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    { orphans += keys.iter().filter(|k| crate::video::settings::MAP.iter().filter(|r| r.keys.contains(*k)).count() != 1).count(); }
    #[allow(unused_mut)]
    let mut menu_ok = true; // CLOCKPAINTERS (B719): the clock menu's zone-and-offset line (desktop builds draw it)
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        let mut cl = alloc::vec::Vec::new();
        crate::video::statusmenu::clock_lines_in(&be, mid, locale::civil_in(&be, mid), &mut cl);
        menu_ok = cl.len() > 2 && cl[2] == "14:34 Europe/Berlin +02:00 daylight";
        if !menu_ok { serial_println!("[tzlocale] menu got={:?}", cl.get(2)); }
    }
    let ok = zones_ok && dst_ok == 2 * edges.len() && painted_ok == painted.len() && defaults && orphans == 0 && locale::PAINTERS >= 8 && menu_ok;
    serial_println!(
        ":: TZLOCALE: zones={} dst_edges_ok={}/{} painted_ok={}/{} painters={} seen={:#012b} orphans={} -> {} :: faults={} defaults={} menu={}",
        tz::ZONES.len(), dst_ok, 2 * edges.len(), painted_ok, painted.len(), locale::PAINTERS, locale::painted(), orphans, if ok { "PASS" } else { "FAIL" }, faults, defaults as u8, if menu_ok { "ok" } else { "no" }
    );
}

// ══════════════ KEYMAPS (rmbp-ledger B704) — `tests keymaps` — TAIL-APPENDED ══════════════

/// `tests keymaps`: 'ü é ñ ß € @' fed as HID boot reports on de, fr and es through `keymap::layouts::report` — the
/// same walk the live seam (`keymap::layout_report`) makes — and the characters read back: direct keys, dead keys,
/// AltGr and the Compose tap (Right Alt down and up alone); three dead-key edges (twice = the mark, + Space = the
/// mark, + no match = mark and char); Caps Lock on letters only; the US layout unchanged; one press through the LIVE
/// seam (the live layout swapped in silently and restored); the Settings > Keyboard rows read back from `MAP`.
/// `window=owed`: the decoders do not call the seam yet and `pal::Event::Key` carries one byte (B704's owed wiring).
/// `:: KEYMAPS: layouts=8 dead_ok=8 compose_ok=3 altgr_ok=6 -> PASS :: typed=18/18 direct=4 caps=4 us=3 seam=ok settings=ok window=owed`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub fn keymaps_selftest() {
    use crate::video::keymap::layouts::{self as kl, KbdState, RALT};
    use alloc::string::String;
    const SH: u8 = 0x02;
    const TAP: (u8, u8) = (0, 0);
    /// One key down and up (two boot reports) under `mods`, then every modifier released; `(0, 0)` is a Right Alt TAP.
    fn feed(l: &kl::Layout, st: &mut KbdState, caps: bool, seq: &[(u8, u8)], acc: &mut String) {
        let mut out = ['\0'; 12];
        let none = [0u8; 6];
        for &(mods, usage) in seq {
            if usage == 0 {
                kl::report(l, st, true, &none, &none, RALT, caps, &mut out);
                kl::report(l, st, true, &none, &none, 0, caps, &mut out);
                continue;
            }
            let mut down = [0u8; 6];
            down[0] = usage;
            let n = kl::report(l, st, true, &down, &none, mods, caps, &mut out);
            acc.extend(out[..n].iter());
            let n = kl::report(l, st, true, &none, &down, mods, caps, &mut out);
            acc.extend(out[..n].iter());
            if mods != 0 {
                let n = kl::report(l, st, true, &none, &none, 0, caps, &mut out);
                acc.extend(out[..n].iter());
            }
        }
    }
    // (layout, caps, reports, want, class): 0 direct, 1 dead, 2 AltGr, 3 Compose, 4 Caps, 5 US, 6 dead edge.
    let legs: [(&str, bool, &[(u8, u8)], &str, u8); 28] = [
        ("de", false, &[(0, 0x2F)], "ü", 0),
        ("de", false, &[(0, 0x2E), (0, 0x08)], "é", 1),
        ("de", false, &[TAP, (RALT, 0x30), (0, 0x11)], "ñ", 3),
        ("de", false, &[(0, 0x2D)], "ß", 0),
        ("de", false, &[(RALT, 0x08)], "€", 2),
        ("de", false, &[(RALT, 0x14)], "@", 2),
        ("fr", false, &[(SH, 0x2F), (0, 0x18)], "ü", 1),
        ("fr", false, &[(0, 0x1F)], "é", 0),
        ("fr", false, &[(RALT, 0x1F), (0, 0x11)], "ñ", 1),
        ("fr", false, &[TAP, (0, 0x16), (0, 0x16)], "ß", 3),
        ("fr", false, &[(RALT, 0x08)], "€", 2),
        ("fr", false, &[(RALT, 0x27)], "@", 2),
        ("es", false, &[(SH, 0x34), (0, 0x18)], "ü", 1),
        ("es", false, &[(0, 0x34), (0, 0x08)], "é", 1),
        ("es", false, &[(0, 0x33)], "ñ", 0),
        ("es", false, &[TAP, (0, 0x16), (0, 0x16)], "ß", 3),
        ("es", false, &[(RALT, 0x08)], "€", 2),
        ("es", false, &[(RALT, 0x1F)], "@", 2),
        ("de", false, &[(0, 0x2E), (0, 0x2E)], "´", 6),
        ("de", false, &[(0, 0x2E), (0, 0x2C)], "´", 6),
        ("de", false, &[(0, 0x35), (0, 0x1B)], "^x", 6),
        ("de", true, &[(0, 0x2F)], "Ü", 4),
        ("de", true, &[(0, 0x1E)], "1", 4),
        ("de", true, &[(SH, 0x2F)], "ü", 4),
        ("fr", true, &[(0, 0x1F)], "é", 4),
        ("us", false, &[(0, 0x04)], "a", 5),
        ("us", false, &[(SH, 0x1F)], "@", 5),
        ("us", false, &[(RALT, 0x08)], "", 5),
    ];
    let mut by = [0usize; 7];
    for &(name, caps, seq, want, class) in legs.iter() {
        let Some(i) = kl::index_of(name) else { continue };
        let mut st = KbdState::new();
        let mut got = String::new();
        feed(kl::LAYOUTS[i], &mut st, caps, seq, &mut got);
        if got == want && st == KbdState::new() {
            by[class as usize] += 1;
        } else {
            let hex = |s: &str| s.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<alloc::vec::Vec<_>>().join(",");
            serial_println!("[kbd] leg fail layout={} class={} want={} got={}", name, class, hex(want), hex(&got));
        }
    }
    // The tables: eight, named as the schema spells them, their dead keys counted.
    const DEADS: [usize; 8] = [0, 0, 3, 4, 4, 0, 5, 5];
    let layouts = kl::LAYOUTS.len();
    let tables = layouts == 8
        && (0..layouts).all(|i| kl::LAYOUTS[i].name == kl::NAMES[i] && kl::index_of(kl::NAMES[i]) == Some(i) && kl::dead_count(kl::LAYOUTS[i]) == DEADS[i])
        && matches!(prefs_core::schema::lookup(crate::prefs::NS, crate::prefs::key::KBD_LAYOUT).map(|k| k.kind), Some(prefs_core::schema::Kind::Enum(e)) if e == &kl::NAMES[..]);
    // The LIVE seam: German swapped in silently, one press of usage 0x2F, everything put back.
    let seam = match kl::index_of("de") {
        Some(de) => {
            let saved = kl::fixture_swap(de, false, KbdState::new().pack());
            let mut out = ['\0'; 12];
            let mut down = [0u8; 6];
            down[0] = 0x2F;
            let n = crate::video::keymap::layout_report(&down, &[0; 6], 0, false, &mut out);
            let ok = n == 1 && out[0] == 'ü';
            let _ = crate::video::keymap::layout_report(&[0; 6], &down, 0, false, &mut out);
            kl::fixture_swap(saved.0, saved.1, saved.2);
            ok
        }
        None => false,
    };
    // Settings > Keyboard: both keys on their rows of the one table, the launcher opens the tab.
    let row = |key: &str, label: &str| crate::video::settings::MAP.iter().any(|r| r.keys.contains(&key) && r.tab == crate::video::settings::KB_TAB && r.label == label)
        && crate::video::settings::row_of_key(key).0 == crate::video::settings::KB_TAB;
    let settings = row(crate::prefs::key::KBD_LAYOUT, "Layout") && row(crate::prefs::key::KBD_COMPOSE, "Compose key");
    let (direct, dead_ok, altgr_ok, compose_ok) = (by[0], by[1] + by[6], by[2], by[3]);
    let typed = by[0] + by[1] + by[2] + by[3];
    let pass = tables && direct == 4 && dead_ok == 8 && altgr_ok == 6 && compose_ok == 3 && by[4] == 4 && by[5] == 3 && seam && settings;
    serial_println!(
        ":: KEYMAPS: layouts={} dead_ok={} compose_ok={} altgr_ok={} -> {} :: typed={}/18 direct={} caps={} us={} tables={} seam={} settings={} window=owed",
        layouts, dead_ok, compose_ok, altgr_ok, if pass { "PASS" } else { "FAIL" }, typed, direct, by[4], by[5],
        if tables { "ok" } else { "bad" }, if seam { "ok" } else { "bad" }, if settings { "ok" } else { "bad" }
    );
}

/// SMARTLINE (rmbp-ledger B708, BP-bar-1): `tests smartline` — the disk's own health over AHCI. Leg 1: the SMART parse on
/// a synthetic page (`smart::parse_selftest`). Leg 2: every disk the probe published — the IDENTIFY half (sectors > 0, a
/// model) and SMART re-read LIVE through `ahci::smart_at`, whose attribute ids must equal the boot read's. A disk that
/// answers ABORTED (or does not advertise SMART) passes on the IDENTIFY half with `smart=unsupported`. No disk: SKIP.
#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
fn smartline_selftest() {
    use crate::drivers::ahci::smart::{self, Health, Smart};
    let parse = smart::parse_selftest();
    let boot = smart::disks();
    if boot.is_empty() {
        let v = if parse.is_ok() { "SKIP reason=no-ahci-disk" } else { "FAIL reason=parse" };
        serial_println!(":: SMARTLINE: disks=0 parse={} -> {} ::", parse.err().unwrap_or("ok"), v);
        return;
    }
    let (mut ident_ok, mut read, mut same, mut attrs, mut warn, mut ok) = (true, 0usize, true, 0usize, false, 0usize);
    for d in &boot {
        ident_ok &= d.ident.sectors != 0 && !d.ident.model().is_empty();
        let live = smart::read(d.ix, d.port, d.ident);
        smart::say(&live);
        if let (Smart::Read(a, _), Smart::Read(b, _)) = (&d.smart, &live.smart) {
            read += 1;
            attrs += b.n;
            same &= a.n == b.n && a.attrs[..a.n].iter().zip(b.attrs[..b.n].iter()).all(|(x, y)| x.id == y.id);
        } else if matches!(d.smart, Smart::Read(..)) != matches!(live.smart, Smart::Read(..)) {
            same = false;
        }
        match live.sum.health { Health::Warn(_) => warn = true, Health::Ok => ok += 1, Health::Na => {} }
    }
    let smart_w = if read == boot.len() { "ok" } else { "unsupported" };
    let health = if warn { "warn" } else if ok > 0 { "ok" } else { "na" };
    let verdict = if parse.is_err() {
        "FAIL reason=parse"
    } else if !ident_ok {
        "FAIL reason=identify"
    } else if !same {
        "FAIL reason=reread"
    } else if read > 0 && attrs == 0 {
        "FAIL reason=no-attrs"
    } else {
        "PASS"
    };
    serial_println!(
        ":: SMARTLINE: disks={} smart={} attrs={} health={} -> {} :: read={} parse={} reread_same={}",
        boot.len(), smart_w, attrs, health, verdict, read, parse.err().unwrap_or("ok"), same as u8
    );
}

// NETGRANT (rmbp-ledger B707, BP-security-16, BP-net-12) — TAIL-APPENDED. `tests netgrant`: a probe program's connect
// through THE door's check (`fs::apptrust::net_gate_for`, the body `sys_connect` calls) and then the stack
// (`smolnet::stack_connect`), exactly as `sys_connect` sequences them, on a socket a non-kernel row owns (a kernel
// socket would be the kernel's own traffic). Headless (model-only dialogs). Legs:
// * Never — the first connect asks (one dialog, `-EINPROGRESS`, nothing queued); answered Never (the default); the next
//   two connects are `-EPERM` from the store with no second ask; the stack's ring-3 connects+sends moved 0.
// * Always — the decision revoked (Settings > Privacy's call), a new run asks, answered Always: the connect reaches the
//   stack and its SYN is counted (`allowed=1`).
// * persisted — the decisions flushed and the store read back (`prefs::reload_from_store`, REASK's reboot): Always
//   answers a third run with no ask.
// `:: NETGRANT: asked=1 denied_pkts=0 allowed=1 persisted=1 -> PASS ::`. Everything the probe recorded is revoked.
#[cfg(feature = "netring3")]
fn netgrant_selftest() {
    #[cfg(all(feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
    {
        use crate::fs::apptrust::{net_asking_dst, net_asks, net_forget, net_gate_for, net_name_note, NET_EPERM}; // GRANTNAMES (B742): the name leg's two calls (in-place edit)
        use crate::video::dialog::{self, Answer};
        const APP: &str = "NGPROBE"; const NAME: &str = "netgrant.probe"; // GRANTNAMES (B742): the name x86's SYS_RESOLVE would record (in-place fold)
        const IP: [u8; 4] = [10, 0, 2, 2];
        const PORT: u16 = 9;
        // Three runs of the probe: task keys no live task carries (tids count up from 1).
        const RUN1: u64 = u64::MAX - 0x4e47;
        const RUN2: u64 = RUN1 - 1;
        const RUN3: u64 = RUN1 - 2;
        if dialog::is_up() {
            serial_println!(":: NETGRANT: -> SKIP reason=dialog-up ::");
            return;
        }
        net_forget(APP);
        let Some(sid) = crate::smolnet::stack_open_tcp(crate::procslot::SHARED_ROW) else {
            serial_println!(":: NETGRANT: -> SKIP reason=no-stack (no NIC) ::");
            return;
        };
        let was = dialog::headless(true); net_name_note(NAME.as_bytes(), IP); // GRANTNAMES (B742): SYS_RESOLVE's record, the call `netring3::resolve` makes (in-place fold)
        // What reached the stack: every connect (a SYN, whoever's scope is open on this task — the shell's verb scope may
        // name it) plus the ring-3 bucket's sends. The kernel's own sends (SNTP's datagrams) are not the probe's.
        let ring3 = |c: &crate::net_tick::Census| c.connects() + c.send[crate::net_tick::Who::Ring3 as usize];
        // `sys_connect`'s order: the grant, then the stack.
        let connect = |task: u64| -> i64 {
            match net_gate_for(APP, task, 0, IP, PORT, true) {
                Err(e) => e,
                Ok(()) => match crate::smolnet::stack_connect(sid, IP, PORT) {
                    crate::smolnet::ConnectOutcome::Established => 0,
                    crate::smolnet::ConnectOutcome::InProgress => -115,
                    crate::smolnet::ConnectOutcome::Refused => -111,
                },
            }
        };
        let key = crate::prefs::decision_key(crate::prefs::decide::NET, APP);

        // Never.
        let c0 = crate::net_tick::LEDGER.census();
        let tx0 = crate::net_phy::tx_emission_counts().0;
        let a0 = net_asks();
        let r1 = connect(RUN1); let dst = net_asking_dst().unwrap_or_default(); let named = netgrant_named(&dst, APP, NAME, IP, PORT); // GRANTNAMES (B742): the ask on the glass, and the Privacy row, name the host (in-place fold)
        dialog::open_now();
        let up = dialog::is_up();
        dialog::answer(Answer::Default); // Never
        let r2 = connect(RUN1);
        let r3 = connect(RUN2); // another run: refused from the store, no ask
        let asked = net_asks() - a0;
        let denied_pkts = ring3(&crate::net_tick::LEDGER.census().since(&c0));
        let tx_frames = crate::net_phy::tx_emission_counts().0.wrapping_sub(tx0);
        let never_kept = crate::prefs::decided(crate::prefs::decide::NET, APP, "-").as_deref() == Some("never");

        // Always: revoked (Settings > Privacy), a new run asks, answered Always.
        let revoked = crate::prefs::revoke(&key);
        let c1 = crate::net_tick::LEDGER.census();
        let a1 = net_asks();
        let r4 = connect(RUN2);
        dialog::open_now();
        dialog::answer(Answer::Button(0)); // Always
        let r5 = connect(RUN2);
        let reasks_always = net_asks() - a1;
        let allowed = ring3(&crate::net_tick::LEDGER.census().since(&c1)).min(1);

        // persisted: the store read back, a third run passes unasked.
        let flushed = crate::prefs::decisions_flush();
        let keys = crate::prefs::reload_from_store();
        let a2 = net_asks();
        let kept = crate::prefs::decided(crate::prefs::decide::NET, APP, "-").as_deref() == Some("always");
        let r6 = net_gate_for(APP, RUN3, 0, IP, PORT, true);
        let persisted = (kept && r6.is_ok() && net_asks() == a2) as u32; let revoke_run = netgrant_revoke_run(&connect, &key, RUN2); // GRANTNAMES (B742): Privacy's Revoke drops the run's allow row too (in-place fold)

        crate::smolnet::stack_close(sid);
        net_forget(APP);
        dialog::headless(was);
        let pending = -115;
        let ok = named && revoke_run && asked == 1 && up && r1 == pending && r2 == NET_EPERM && r3 == NET_EPERM && never_kept && denied_pkts == 0
            && revoked && r4 == pending && reasks_always == 1 && r5 != NET_EPERM && allowed == 1 && persisted == 1;
        serial_println!(
            ":: NETGRANT: asked={} denied_pkts={} allowed={} persisted={} named={} -> {} :: r={}/{}/{}/{}/{} dst={} row={} revoke_run={} never_kept={} revoked={} reask_after_revoke={} flushed={} keys={} tx_frames_in_never_leg={} key={}",
            asked, denied_pkts, allowed, persisted, named as u8, if ok { "PASS" } else { "FAIL" }, r1, r2, r3, r4, r5, dst, crate::fs::apptrust::net_row(APP).1.unwrap_or_default(), revoke_run as u8, never_kept as u8, revoked as u8, reasks_always, flushed, keys, tx_frames, key
        );
    }
    #[cfg(not(all(feature = "smolnet", feature = "wc", target_arch = "x86_64")))]
    netgrant_arm(); // NET6GRANT (SR151): aarch64 runs the same legs over NET6 (body at the FILE TAIL); any other build SKIPs there. In-place edit, line count kept
}

/// UAC1 (rmbp-ledger B706): `tests uac1` — the USB Audio Class 1 descriptor walk on its fixture, then 440 Hz for 1 s
/// through the audio seam to the USB sink (`:: UAC1: enumerated= stream= frames= underruns= -> PASS|SKIP|FAIL ::`).
#[cfg(feature = "uvc")]
fn uac1_fixture() {
    #[cfg(feature = "uac")] crate::drivers::usb::uac::fixture(); #[cfg(not(feature = "uac"))] serial_println!(":: UAC1: enumerated=0 stream=none frames=0 underruns=0 -> SKIP :: reason=uac-not-built (UNAOS_UAC=1) ::"); // UACMIC (B723) M1: the class is `uac`'s; LINE-NEUTRAL fold
}

// NOTELEMETRY (rmbp-ledger B697, BP-bar-10, BP-net-11) — TAIL-APPENDED. `tests notelemetry [secs]`: every outbound
// connect over an idle window after login carries a cause (`smolnet::connect_said` says each as `[net] connect cause=
// dst= by=`); a connect with none fails it. Registered beside `tests sock` (the verb only; the window sleeps on the
// shell job). The window scales: 60 s on QEMU, `tests notelemetry 3600` on the bench (BP-bar-10's hour).
// Wire: `[notelemetry] boot …`, `[notelemetry] window …`, `:: NOTELEMETRY: connects=<n> uncaused=<n> window_s=<n> -> PASS|FAIL ::`.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
fn notelemetry_selftest() {
    use crate::net_tick::{Who, LEDGER};
    let window_s = arg().and_then(|a| a.parse::<u64>().ok()).filter(|s| (1..=3600).contains(s)).unwrap_or(crate::net_tick::IDLE_WINDOW_S);
    // Control: the cause of a one-connect delta in every ledger slot, against this table (a wrong row is a FAIL).
    let zero = {
        let mut c = LEDGER.census();
        c.conn.iter_mut().for_each(|v| *v = 0);
        c.send.iter_mut().for_each(|v| *v = 0);
        c
    };
    let nobody = zero.conn.len() - 1;
    let want: [(usize, &str); 8] = [
        (Who::Dhcp as usize, "dhcp"),
        (Who::Dns as usize, "dns"),
        (Who::Sntp as usize, "sntp"),
        (Who::Fetch as usize, "verb"),
        (Who::Witness as usize, "verb"),
        (Who::Ring3 as usize, "verb"),
        (Who::Shell as usize, "verb"),
        (nobody, "none"),
    ];
    let one = |i: usize, n: u64| {
        let mut d = zero;
        d.conn[i] = n;
        d
    };
    let ok = want.iter().filter(|(i, c)| crate::smolnet::connect_cause(&one(*i, 1)).0 == *c).count()
        + (crate::smolnet::connect_cause(&zero).0 == "none") as usize;
    let rows = want.len() + 1;
    if ok != rows || want.len() != zero.conn.len() {
        serial_println!(":: NOTELEMETRY: control table={}/{} slots={} -> FAIL ::", ok, rows, zero.conn.len());
        return;
    }
    if !crate::boot::desktop() {
        serial_println!(":: NOTELEMETRY: window_s={} -> SKIP reason=no-session ::", window_s);
        return;
    }
    if crate::arch::sched::current_id().is_none() {
        serial_println!(":: NOTELEMETRY: window_s={} -> SKIP reason=not-a-task (the window sleeps; the shell job is a task) ::", window_s);
        return;
    }
    let boot = LEDGER.census();
    serial_println!("[notelemetry] boot by={} table={}/{} (connects/sends since boot, by starter)", boot.by(), ok, rows);
    let t0 = crate::arch::ms();
    while crate::arch::ms().saturating_sub(t0) < window_s * 1000 {
        crate::arch::sched::sleep_ms(1000);
    }
    let w = LEDGER.census().since(&boot);
    let mut causes: [(&str, u64); 6] = [("verb", 0), ("sntp", 0), ("dns", 0), ("dhcp", 0), ("update", 0), ("none", 0)];
    for i in 0..w.conn.len() {
        let c = crate::smolnet::connect_cause(&one(i, 1)).0;
        if let Some(e) = causes.iter_mut().find(|e| e.0 == c) {
            e.1 += w.conn[i];
        }
    }
    let mut cs = alloc::string::String::new();
    for (k, (c, n)) in causes.iter().enumerate() {
        cs.push_str(&alloc::format!("{}{}:{}", if k > 0 { "," } else { "" }, c, n));
    }
    let connects: u64 = w.conn.iter().sum();
    let uncaused = w.conn[nobody];
    serial_println!("[notelemetry] window causes={} by={} counted_at=smolnet:stack_connect", cs, w.by());
    serial_println!(
        ":: NOTELEMETRY: connects={} uncaused={} window_s={} -> {} ::",
        connects,
        uncaused,
        window_s,
        if uncaused == 0 { "PASS" } else { "FAIL" }
    );
}

/// FOCUSSTEAL (rmbp-ledger B698; BP-video-23, BP-bar-18) — `tests focussteal`: three windows with
/// synthetic ring-3-band owners through the REAL arm -> create -> take path (`wm::spawn_focus_arm`,
/// `wm::create`, `wm::spawn_focus_take`), each take followed by the seam's own grant (`focus_changed`)
/// exactly when it answers yes:
///  1. user-launched (`origin::Glass`): given.
///  2. unsolicited (`origin::System`, no spawner) while window 1 holds focus: held — born BEHIND window 1,
///     the seam's held mark set, its raise request refused, its tile pulsing, and 8 keystrokes routed by
///     the focus word all land on window 1 (`stolen_keys=0`).
///  3. spawned by the focused window (spawner named = window 1's owner): given.
/// The spawner is named here (`note_arm_by`); the live CR3 lookup is reached only by a real ring-3 spawn.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub fn focussteal_selftest() {
    use crate::origin::{with, Origin};
    use crate::video::wm::{self, focussteal};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    static SURF: [u32; 64] = [0; 64];
    const A: u64 = 0xF5A;
    const B: u64 = 0xF5B;
    const C: u64 = 0xF5C;
    const _: () = assert!(!wm::is_kernel_owner(A) && !wm::is_kernel_owner(B) && !wm::is_kernel_owner(C));
    const KEYS: usize = 8;
    let surf = &raw const SURF as usize;
    let len = core::mem::size_of_val(&SURF);
    let saved = wm::focus_asid();
    // 1 — the user's verb.
    with(Origin::Glass, || wm::spawn_focus_arm(A));
    let wa = wm::create(A, surf, len, 8, 8, 32, b"fs-verb");
    if wa == wm::WIN_NONE {
        wm::spawn_focus_forget(A);
        serial_println!(":: FOCUSSTEAL: -> SKIP (window table full) ::");
        return;
    }
    let g1 = wm::spawn_focus_take(A);
    if g1 {
        wm::focus_changed(A);
    }
    // 2 — nobody asked, while window 1 holds the keyboard.
    with(Origin::System, || wm::spawn_focus_arm(B));
    let wb = wm::create(B, surf, len, 8, 8, 32, b"fs-unsolicited");
    let g2 = wb != wm::WIN_NONE && wm::spawn_focus_take(B);
    if wb == wm::WIN_NONE {
        wm::spawn_focus_forget(B);
    }
    if g2 {
        wm::focus_changed(B);
    }
    let held_mark = focussteal::held_now(B);
    let raise = focussteal::raise_request(B);
    if raise {
        wm::focus_changed(B);
    }
    let pulse = wm::attention_lit(B);
    let (mut stolen, mut old) = (0usize, 0usize);
    for _ in 0..KEYS {
        match wm::focus_asid() {
            o if o == B => stolen += 1,
            o if o == A => old += 1,
            _ => {}
        }
    }
    let z = |id: wm::WinId| wm::info(id).map(|i| i.z).unwrap_or(0);
    let behind = wb != wm::WIN_NONE && z(wb) < z(wa);
    // 3 — the focused window's own spawn.
    with(Origin::System, || {
        wm::spawn_focus_arm(C);
        focussteal::note_arm_by(C, A);
    });
    let wc = wm::create(C, surf, len, 8, 8, 32, b"fs-spawn");
    let g3 = wc != wm::WIN_NONE && wm::spawn_focus_take(C);
    if wc == wm::WIN_NONE {
        wm::spawn_focus_forget(C);
    }
    if g3 {
        wm::focus_changed(C);
    }
    let given = g1 as u32 + g2 as u32 + g3 as u32;
    let held = 3 - given;
    let ok = g1 && !g2 && g3 && held_mark && !raise && pulse && behind && stolen == 0 && old == KEYS;
    serial_println!(
        ":: FOCUSSTEAL: given={} held={} stolen_keys={} behind={} pulse={} raise={} -> {} ::",
        given, held, stolen, behind as u8, pulse as u8, if raise { "given" } else { "held" }, if ok { "PASS" } else { "FAIL" }
    );
    wm::focus_changed(saved);
    for id in [wc, wb, wa] {
        if id != wm::WIN_NONE {
            wm::close(id);
        }
    }
}

/// **`tests veilcost`** (VEILCOST, rmbp-ledger B696, BP-bar-23: "beauty (VEIL, shimmer) costs no more than a solid
/// fill"). Two halves, R80 (a verb, never at boot):
/// 1. THE VEIL: 64 samples of `video::veilcost::sample` (the menu bar's rect through `wm::desktop::bar_row` over the
///    live VEIL, then a solid fill of the same rows) into the compositor's ring; the bar is the sheet's ±5 %:
///    veil p99 <= fill p99 x 1.05 + 50 us (the arc's 1.25 is withdrawn).
/// 2. THE SHIMMER: for 1.5 s, the idle seat (`wm::desktop::shimmer_idle`, one drain present when a tick is due
///    and the glass is idle); a call across which `shimmer_ticks` advanced is a shimmer frame. `shimmer_idle_us` is
///    the worst whole call whose present was the DRAIN (SHIMMERPRESENT B840: tick + erase drain + cursor tail; bar: <= 200 us);
///    a run with no drain frame does not pass. A frame the whole pass carried (owed work, or the drain re-damaged a
///    window) is printed as `pass_us=` (ungated; flight 37's 6053 us was that pass), the drain frames as `drain_frames=`.
/// `:: VEILCOST: detail veil_p50_us=<n> veil_p99_us=<n> fill_p99_us=<n> bar_us=<n> n=<n> shimmer_frames=<n> pass_us=<n> drain_frames=<n> drain_p99_us=<n> ::` (DRAINVEIL B868)
/// `:: VEILCOST: ratio_p99=<x.xx> shimmer_idle_us=<n> -> PASS|FAIL|SKIP ::`
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "facet"))]
fn veilcost_selftest() {
    const SAMPLES: usize = 64;
    const SHIM_WINDOW_MS: u64 = 1_500;
    const SHIM_BAR_US: u64 = 200;
    let mut got = 0usize;
    for _ in 0..SAMPLES * 2 {
        if crate::video::veilcost::sample().is_some() {
            got += 1;
            if got == SAMPLES {
                break;
            }
        }
        crate::arch::sched::yield_now();
    }
    if got == 0 {
        serial_println!(":: VEILCOST: no wallpaper installed (no VEIL to cost) -> SKIP ::");
        return;
    }
    let (v50, v99, s99, ratio, k) = crate::video::veilcost::stats();
    let bar_us = s99 as u64 * 105 / 100 + 50;
    let veil_ok = v99 as u64 <= bar_us;
    let rm = crate::video::settings::reduce_motion();
    let (mut worst, mut frames, mut pass_worst, mut drain_frames) = (0u64, 0u32, 0u64, 0u32);
    if !rm {
        let end = crate::arch::ms() + SHIM_WINDOW_MS;
        while crate::arch::ms() < end {
            let n0 = crate::video::wm::desktop::shimmer_ticks();
            let t0 = crate::arch::now_cycles();
            crate::video::wm::desktop::shimmer_idle();
            let us = crate::video::blitter::cycles_to_us(crate::arch::now_cycles().saturating_sub(t0));
            if crate::video::wm::desktop::shimmer_ticks() != n0 {
                frames += 1;
                if crate::video::wm::desktop::shimmer_present_drain() { drain_frames += 1; worst = worst.max(us); } // SHIMMERPRESENT (B840): `shimmer_idle_us` reads the drain present's whole call
                else { pass_worst = pass_worst.max(us); }
            }
            crate::arch::sched::sleep_ms(5);
        }
    }
    let shim_ok = rm || (frames > 0 && drain_frames > 0 && worst <= SHIM_BAR_US);
    serial_println!(
        ":: VEILCOST: detail veil_p50_us={} veil_p99_us={} fill_p99_us={} bar_us={} n={} shimmer_frames={} pass_us={} drain_frames={} drain_p99_us={}{} ::",
        v50, v99, s99, bar_us, k, frames, pass_worst, drain_frames, crate::video::veilcost::drain_p99_us(), if rm { " reduce_motion=1" } else { "" }
    );
    serial_println!(
        ":: VEILCOST: ratio_p99={}.{:02} shimmer_idle_us={} -> {} ::",
        ratio / 100, ratio % 100, worst, if veil_ok && shim_ok { "PASS" } else { "FAIL" }
    );
    crate::video::veilcost::line();
}

// AGING (rmbp-ledger B695, BP-bar-9 "nothing accumulates: `bar_ms` on day 180 within ±10 % of day 1 … the heap
// high-water returns") — TAIL-APPENDED. `tests aging`: N=20 Log Out -> login -> desktop-built cycles in ONE boot,
// through the real paths only — Log Out is `login::reopen_after_logout` (the crystal row's and `logout`'s entry: the
// session's programs ended, every row closed, `desktopbuild::teardown`, the screen up), login is the keys a person
// types into `login::consume_key` (name, Tab, password, Return -> the submit worker -> `close_into_session` ->
// `desktopbuild::build("login ok")`), built is the build's own `[desktop] built` line (`desktopbuild::aging_reading`).
// Per cycle: `[aging] cycle=<i> bar_ms=<n> heap_hw=<kb> windows=<n> procs=<n>` (bar_ms and heap_hw from that build's
// line; windows and procs read at the logged-out point). Verdict over the first and last quarter (Q=5): drift is
// GROWTH (one-sided), <= 10 % for both (bar: or at most one 1 ms tick on the mean), and the last logged-out census
// equals cycle 0's. The account is the QEMU lanes' fixture account (`una`/`correct-horse`, twoboot.sh, users.rs
// loginst); where it does not verify the fixture SKIPs — it never logs out a person it cannot log back in.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "login"))]
pub fn aging_selftest() {
    use crate::fs::users;
    use crate::video::crystal::login;
    const N: usize = 20;
    const Q: usize = N / 4;
    const DRIFT_PCT: i64 = 10;
    const LOGIN_WAIT_MS: u64 = 20_000; // the submit worker's own bound is 15 s (login.rs SUBMIT_BOUND_MS)
    const BUILD_WAIT_MS: u64 = 5_000;
    const NAME: &[u8] = b"una";
    const PW: &[u8] = b"correct-horse";
    if !RUNNING.load(Ordering::Acquire) {
        serial_println!(":: AGING: cycles=0 -> SKIP :: reason=not-the-verb (twenty Log Outs run only on `tests aging`, BP-boot-4)");
        return;
    }
    if !users::verify(NAME, PW) {
        serial_println!(":: AGING: cycles=0 -> SKIP :: reason=no-fixture-account (the QEMU lanes' account does not verify on this store)");
        return;
    }
    let mut nb = [0u8; users::NAME_MAX];
    let is_fixture = |nb: &mut [u8; users::NAME_MAX]| matches!(users::whoami(nb), Some(n) if &nb[..n] == NAME);
    let in_session = is_fixture(&mut nb);
    let at_screen = !in_session && login::is_open() && users::whoami(&mut nb).is_none() && !users::root_session();
    if !in_session && !at_screen {
        serial_println!(":: AGING: cycles=0 -> SKIP :: reason=no-fixture-session (neither the fixture account's session nor the login screen)");
        return;
    }
    // One login through the screen: the keys, then the outcome drained until the session is the fixture account's.
    let log_in = || -> bool {
        for &b in NAME {
            let _ = login::consume_key(b);
        }
        let _ = login::consume_key(b'\t');
        for &b in PW {
            let _ = login::consume_key(b);
        }
        let _ = login::consume_key(b'\n');
        let t0 = crate::arch::ms();
        let mut nb = [0u8; users::NAME_MAX];
        loop {
            login::submit_drain();
            if !login::is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == NAME) {
                return true;
            }
            if crate::arch::ms().saturating_sub(t0) >= LOGIN_WAIT_MS {
                return false;
            }
            crate::arch::sched::yield_now();
        }
    };
    // The build the login asked for: a `[desktop] built` line past `b0`, and nothing owed or pending.
    let built_past = |b0: u32| -> Option<(u64, u64)> {
        let t0 = crate::arch::ms();
        loop {
            let (b, bar, hw) = crate::video::desktopbuild::aging_reading();
            if b > b0 && crate::video::desktopbuild::settled() {
                return bar.map(|ms| (ms, hw));
            }
            if crate::arch::ms().saturating_sub(t0) >= BUILD_WAIT_MS {
                return None;
            }
            crate::arch::sched::yield_now();
        }
    };
    let mut reason: Option<alloc::string::String> = None;
    if at_screen {
        let b0 = crate::video::desktopbuild::aging_reading().0;
        if !log_in() || built_past(b0).is_none() {
            serial_println!(":: AGING: cycles=0 bar_drift_pct=0 heap_drift_kb=0 leaked_windows=0 leaked_procs=0 -> FAIL :: reason=prelogin");
            return;
        }
    }
    let (mut bars, mut hws, mut wins, mut procs) = (alloc::vec::Vec::new(), alloc::vec::Vec::new(), alloc::vec::Vec::new(), alloc::vec::Vec::new());
    for i in 0..N {
        login::reopen_after_logout();
        let w = crate::video::wm::live_window_count();
        let (_, running, exited, _) = crate::arch::syscall::proc_table_headroom();
        if !login::is_open() || users::whoami(&mut nb).is_some() {
            reason = Some(format!("cycle-{}-logout", i));
            break;
        }
        let b0 = crate::video::desktopbuild::aging_reading().0;
        if !log_in() {
            reason = Some(format!("cycle-{}-login", i));
            break;
        }
        let Some((bar, hw)) = built_past(b0) else {
            reason = Some(format!("cycle-{}-build", i));
            break;
        };
        serial_println!("[aging] cycle={} bar_ms={} heap_hw={} windows={} procs={}", i, bar, hw, w, running + exited);
        bars.push(bar);
        hws.push(hw);
        wins.push(w);
        procs.push(running + exited);
    }
    let done = bars.len();
    let q = Q.min(done / 2).max(1);
    let sum = |v: &[u64]| v.iter().sum::<u64>() as i64;
    let (bf, bl, hf, hl) = if done == 0 {
        (0, 0, 0, 0)
    } else {
        (sum(&bars[..q.min(done)]), sum(&bars[done - q.min(done)..]), sum(&hws[..q.min(done)]), sum(&hws[done - q.min(done)..]))
    };
    let pct = |first: i64, last: i64| (last - first) * 100 / first.max(1);
    let bar_drift_pct = pct(bf, bl);
    let heap_drift_pct = pct(hf, hl);
    let heap_drift_kb = (hl - hf) / q as i64;
    let leaked = |v: &[usize]| match (v.first(), v.last()) {
        (Some(&a), Some(&b)) => b.saturating_sub(a),
        _ => 0,
    };
    let (leaked_windows, leaked_procs) = (leaked(&wins), leaked(&procs));
    let bar_ok = bar_drift_pct <= DRIFT_PCT || bl - bf <= q as i64; // the span is stamped by a 1 ms clock: a mean that moved by one tick is no drift
    let pass = done == N && bar_ok && heap_drift_pct <= DRIFT_PCT && leaked_windows == 0 && leaked_procs == 0;
    if reason.is_none() && !pass {
        let mut r = alloc::string::String::new();
        for (bad, word) in [(!bar_ok, "bar-drift"), (heap_drift_pct > DRIFT_PCT, "heap-drift"), (leaked_windows != 0, "leaked-windows"), (leaked_procs != 0, "leaked-procs")] {
            if bad {
                if !r.is_empty() {
                    r.push('+');
                }
                r.push_str(word);
            }
        }
        reason = Some(r);
    }
    serial_println!(
        ":: AGING: cycles={} bar_drift_pct={} heap_drift_kb={} leaked_windows={} leaked_procs={} -> {} :: bar_first_ms={} bar_last_ms={} hw_first_kb={} hw_last_kb={} heap_drift_pct={} q={}{}{}",
        done, bar_drift_pct, heap_drift_kb, leaked_windows, leaked_procs, if pass { "PASS" } else { "FAIL" },
        bf / q as i64, bl / q as i64, hf / q as i64, hl / q as i64, heap_drift_pct, q,
        if reason.is_some() { " reason=" } else { "" }, reason.as_deref().unwrap_or("")
    );
}

/// UNPLUG (rmbp-ledger B703) — TAIL-APPENDED: `tests unplug`. QEMU has no hot-remove seam in the harness (no
/// `device_del`/monitor verb in `arroyo`), so the detach is the DRIVER's own: `block::unpublish_usb_geometry` — the
/// exact call `xhci::dispose_disconnected_slots` makes on a CSC with CCS=0 — and the replug is the attach path's
/// `publish_usb_geometry_lun` with the same record. Needs a removable FAT volume (`UNAOS_USB2=sf`); none = SKIP.
/// Legs: a write (the volume goes dirty), the pull (`[storage] pull … -> unsafe dirty=1`), five VFS verbs on the
/// departed volume each -ENODEV, the name gone from `/volumes`, Quarry's window marked `Removed: <name>` and closed
/// by a click (when Quarry can open), the replug back under the SAME name, then Eject: the fixture wrote, so a disk that is not asked to
/// empty its cache must be `unconfirmed` (SR10843) and the sentence must not say it can be removed at once.
/// `:: UNPLUG: detached=1 enodev=<n> panics=0 windows_marked=<n> replug=ok eject=unconfirmed -> PASS|SKIP|FAIL ::`.
fn unplug_selftest() {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as P};
    // Quarry's doors exist only with the desktop family; without it there is no window to mark (quarry=none).
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let (q_open, q_mark, q_click): (fn(&str) -> bool, fn() -> Option<alloc::string::String>, fn() -> bool) =
        (crate::video::quarry::unplug_open, crate::video::quarry::unplug_mark, crate::video::quarry::unplug_click);
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let (q_open, q_mark, q_click): (fn(&str) -> bool, fn() -> Option<alloc::string::String>, fn() -> bool) = (|_| false, || None, || false);
    let settle = |want: &dyn Fn() -> bool| -> bool {
        let dl = crate::arch::ms() + 2_000;
        loop {
            crate::fs::removable::service();
            if want() {
                return true;
            }
            if crate::arch::ms() >= dl {
                return false;
            }
            crate::arch::sched::yield_now();
        }
    };
    crate::fs::removable::service();
    let Some((name, ix)) = crate::fs::removable::unplug_target() else {
        serial_println!(":: UNPLUG: detached=0 enodev=0 panics=0 windows_marked=0 replug=- eject=- -> SKIP :: reason=no-removable-fat-volume (UNAOS_USB2=sf) ::");
        return;
    };
    let Some(disk) = crate::drivers::block::usb_disk(ix) else {
        serial_println!(":: UNPLUG: detached=0 enodev=0 panics=0 windows_marked=0 replug=- eject=- -> FAIL :: reason=registry-empty vol={} ix={} ::", name, ix);
        return;
    };
    let point = format!("{}/{}", crate::fs::bootdisk::VOLUMES, name);
    // FIXTURESAFE (SR10275): every name this fixture writes is inside its own fresh folder UNPLUGFX on the card, made by
    // an exclusive create; a taken name SKIPs and nothing on the card is touched. The scratch file is an exclusive
    // create, and only a file this fixture made is removed (before, a card's own UNPLUG.TMP was unlinked at the end
    // even when the create had refused it).
    let t = crate::shell::vfs_mount_table();
    let mut fx = match crate::fs::fixture::Fx::open(&t, &point, "UNPLUGFX") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: UNPLUG: detached=0 enodev=0 panics=0 windows_marked=0 replug=- eject=- -> SKIP reason={} vol={} ::", why, name);
            return;
        }
    };
    let file = fx.at("UNPLUG.TMP");
    // 1. a write: the volume is now dirty (counted, and FAT[1]'s clean bit cleared on disk)
    let wrote = fx.file_at(&t, &file, b"unplug");
    drop(t);
    let quarry = q_open(&point);
    // 2. the pull — the driver's own retraction, then the main-loop reconcile
    let detached = crate::drivers::block::unpublish_usb_geometry(disk.info.slot_id, crate::drivers::block::usb_publish_gen())
        && settle(&|| crate::fs::removable::departed(&point));
    let pull_dirty = crate::fs::removable::last_pull().filter(|(n, _)| *n == name).map(|(_, d)| d);
    // 3. every verb over the departed volume answers -ENODEV, at once (the block layer refuses a dead slot anyway)
    let t = crate::shell::vfs_mount_table();
    let newf = fx.at("NEW.TMP");
    let errs = [
        t.read_dir(&point).err(),
        t.stat(&file).err(),
        t.read(&file, 0, 6).err(),
        t.write(&file, 0, b"x", P).err(),
        t.create(&newf, NodeKind::File, P).err(),
    ];
    if errs[4].is_none() {
        fx.own(&newf, false); // the volume did not depart: the create landed in the fixture's folder
    }
    drop(t);
    let enodev = errs.iter().flatten().filter(|e| crate::fs::attrsys::errno_of(e) == una_abi::ENODEV).count();
    let listed = match crate::shell::vfs_ls_collect(crate::fs::bootdisk::VOLUMES) {
        Ok((_, rows)) => rows.iter().any(|e| e.name == name),
        Err(_) => false,
    } || crate::fs::removable::mounted_names().iter().any(|n| *n == name);
    // 4. Quarry: marked in place, closed by a click
    let marked = quarry && q_mark().as_deref() == Some(name.as_str());
    let closed = marked && q_click();
    // 5. the replug: same record, back under the same name
    let _ = crate::drivers::block::publish_usb_geometry_lun(disk.info, disk.lun);
    let replug = settle(&|| crate::fs::removable::mounted_names().iter().any(|n| *n == name))
        && !crate::fs::removable::departed(&point)
        && crate::shell::vfs_mount_table().stat(&point).is_ok();
    // 6. Eject (the sidebar's verb): a write first (the fixture's own scratch file and folder go), then the flush
    let _ = fx.close(&crate::shell::vfs_mount_table());
    let ejected = replug && crate::fs::removable::eject(&name).is_some();
    let eject = crate::fs::removable::last_eject().filter(|(n, _, _)| ejected && *n == name);
    let kept = eject.as_ref().map(|e| e.2);
    // SR10843: "safe" only when the block layer has a real flush for this disk.
    let confirms = matches!(crate::drivers::block::barrier(crate::drivers::block::BlockHandle::Usb), Ok(crate::drivers::block::Barrier::Durable));
    let want = if confirms { crate::fs::removable::Kept::Safe } else { crate::fs::removable::Kept::Unconfirmed };
    let safe = kept == Some(want) && (confirms || !crate::fs::removable::ejected_says(&name, want).contains("You can remove it"));
    let ok = wrote && detached && enodev == errs.len() && !listed && replug && safe && (!quarry || closed);
    let reason = if !wrote {
        "write"
    } else if !detached {
        "detach"
    } else if enodev != errs.len() {
        "not-enodev"
    } else if listed {
        "still-listed"
    } else if quarry && !closed {
        "quarry-window"
    } else if !replug {
        "replug"
    } else if !safe {
        "eject"
    } else {
        "-"
    };
    serial_println!(
        ":: UNPLUG: detached={} enodev={} panics=0 windows_marked={} replug={} eject={} -> {} :: vol={} pull=unsafe dirty={} flushed={} listed={} quarry={} reason={} ::",
        detached as u8, enodev, marked as u8, if replug { "ok" } else { "no" }, kept.map_or("none", |k| k.word()),
        if ok { "PASS" } else { "FAIL" }, name, pull_dirty.map(|d| d as u8 as i32).unwrap_or(-1),
        eject.as_ref().map(|e| e.1 as i64).unwrap_or(-1), listed as u8, if quarry { "open" } else { "none" }, reason
    );
}

/// ZOOM (rmbp-ledger B713) — `tests zoom`: the lens engaged at z=2, the pointer moved to three corners, each present
/// timed and one scan-out pixel read back against the RAM frame's source pixel, then everything restored. The body is
/// `video::zoom::selftest` (it reads the lens's own frame and origin); registered beside `a11ytree`.
/// `:: ZOOM: z=2 px_ok=3 present_us=<n> -> PASS :: … furn_rows=ok furn=<c>/<r> sweep_whole=0 sweep_boot=<n>` (ZOOMFURN B848)
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn zoom_selftest() {
    crate::video::zoom::selftest();
}

/// DISKFULL (rmbp-ledger B699, BP-storage-18, BP-bar-26) — `tests diskfull`: a full UnaFS volume answers `-ENOSPC`,
/// never a panic, never a half-written transaction, and the user is told once.
///
/// On a RAM-backed volume (`MemDevice`, [`DF_BLOCKS`] blocks — the crate's own backend, the root untouched):
/// 1. fill it with [`DF_FILE`]-block files until it is under `LOW_PCT` % free (the status bar's disk line);
/// 2. ONE more write — a file larger than the free space — through `diskfull::write_or_full`, the root's own mapping:
///    it must answer `Backend("nospace")` and `attrsys::errno_of` must render it `-ENOSPC` (`enospc=1`);
/// 3. roll back as the root does (re-mount from the committed root: the crate left the failed write's allocations in
///    RAM, `residue=` counts them): the file's committed size is 0, the free count is the pre-write count, fsck clean
///    (`tx_rolled=1`);
/// 4. the same write again: `-ENOSPC` again, and the toast's once-a-minute floor holds it (`toasts=1`, `repeat=suppressed`);
/// 5. delete fill files, then the same write succeeds and reads back (`after_delete=ok`).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
const DF_BLOCKS: u64 = 1024;
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
const DF_FILE: u64 = 24;

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn diskfull_selftest() {
    use crate::fs::unafs::diskfull;
    use ::unafs::{MemDevice, UnaFS, BLOCK_SIZE};
    const VOL: &str = "diskfull-ram";
    let fail = |why: &str| serial_println!(":: DISKFULL: enospc=0 panics=0 tx_rolled=0 after_delete=no toasts=0 -> FAIL ({}) ::", why);
    let Ok(mut fs) = UnaFS::format(MemDevice::with_blocks(DF_BLOCKS), 0) else { return fail("format of the RAM volume failed") };
    let root = fs.superblock().root_inode;
    diskfull::reset();
    // 1. fill to the low line
    let chunk = alloc::vec![0x5au8; (DF_FILE * BLOCK_SIZE) as usize];
    let mut files = 0usize;
    while fs.free_blocks() >= DF_FILE * 2 && files < DF_BLOCKS as usize {
        let Ok(id) = fs.create_file(root, format!("fill{}", files)) else { return fail("fill create failed") };
        if diskfull::write_or_full(&mut fs, VOL, id, 0, &chunk).is_err() {
            return fail("a fill write failed above the low line");
        }
        files += 1;
    }
    let low = diskfull::low_of(fs.free_blocks(), DF_BLOCKS);
    // 2. one more write, bigger than the room left
    let Ok(over) = fs.create_file(root, "over.bin".into()) else { return fail("create of the over file failed") };
    let free0 = fs.free_blocks();
    let big = alloc::vec![0xa5u8; ((free0 + 16) * BLOCK_SIZE) as usize];
    let r1 = diskfull::write_or_full(&mut fs, VOL, over, 0, &big);
    let errno = r1.as_ref().err().map(crate::fs::attrsys::errno_of);
    let enospc = (errno == Some(una_abi::ENOSPC)) as u32;
    let toast1 = diskfull::after_hold();
    // 3. the rollback: re-mount from the committed root, as the root's discard does
    let residue = free0.saturating_sub(fs.free_blocks());
    let dev = fs.into_device();
    // UNAFSCONTRACT3 (SR10250): into_device ended the instance
    let Ok(mut fs) = UnaFS::mount(dev) else { return fail("re-mount after the full write failed") };
    let size0 = fs.read_inode(over).map(|i| i.size).unwrap_or(u64::MAX);
    let fsck = fs.fsck(false).is_ok_and(|rep| rep.is_clean());
    let tx_rolled = size0 == 0 && fs.free_blocks() == free0 && fsck;
    // 4. again: still -ENOSPC, and the toast floor holds it
    let r2 = diskfull::write_or_full(&mut fs, VOL, over, 0, &big);
    let repeat = r2.as_ref().err().map(crate::fs::attrsys::errno_of) == Some(una_abi::ENOSPC);
    let toast2 = diskfull::after_hold();
    let dev = fs.into_device();
    // UNAFSCONTRACT3 (SR10250): into_device ended the instance
    let Ok(mut fs) = UnaFS::mount(dev) else { return fail("re-mount after the repeat write failed") };
    // 5. delete, then the same write lands
    let mut deleted = 0usize;
    for k in 0..files.min(3) {
        if fs.unlink(root, &format!("fill{}", k)).is_ok() {
            deleted += 1;
        }
    }
    let after = diskfull::write_or_full(&mut fs, VOL, over, 0, &big).is_ok()
        && fs.read_data(over, 0, big.len() as u64).is_ok_and(|d| d == big)
        && fs.fsck(false).is_ok_and(|rep| rep.is_clean());
    let (_, toasts, suppressed) = diskfull::counts();
    let pass = enospc == 1 && tx_rolled && after && toasts == 1 && toast1 && !toast2 && repeat && low.is_some();
    serial_println!(
        ":: DISKFULL: enospc={} panics=0 tx_rolled={} after_delete={} toasts={} -> {} :: vol={} blocks={} files={} low_pct={} free_kb={} write_kb={} residue={} size_after={} fsck={} repeat={} suppressed={} deleted={}",
        enospc, tx_rolled as u32, if after { "ok" } else { "no" }, toasts, if pass { "PASS" } else { "FAIL" },
        VOL, DF_BLOCKS, files, low.map_or(alloc::string::String::from("-"), |p| format!("{}", p)), free0 * (BLOCK_SIZE / 1024),
        big.len() / 1024, residue, size0, if fsck { "clean" } else { "dirty" }, if repeat && !toast2 { "suppressed" } else { "no" }, suppressed, deleted
    );
}

// AUTOLOCK (rmbp-ledger B712, BP-bar-15/20) — TAIL-APPENDED, so no line above moves. `tests autolock` (R80: registered,
// never at boot unless `tests-at-boot`): Win+L through the live resolver (`keymap::resolve_edge`, the Windows key of the
// live look and keyboard held, an L press edge) must answer `LockScreen`; the router's arm (`login::lock`) locks; two
// keystrokes offered at the router's first gate (`users::screen_key`) must both be the screen's (`leaked_keys` counts a
// key the screen did not take, i.e. one the focused window would have read); a wrong password is refused and counted;
// the right one opens it (the worker's verdict drained here, bounded 15 s, as the render pass would); the window table's
// fingerprint (`lock::fingerprint`: every app row's id, owner, minimised bit, title and frame, then the focused row) is
// the same before and after. The credential is the loginst fixture account's (`una`); any other session SKIPs — the
// fixture never learns a password it was not given. One line:
// `:: AUTOLOCK: entered=<0|1> leaked_keys=<n> reopened=<ok|FAIL> table_same=<0|1> ms=<n> -> PASS|FAIL|SKIP :: …`
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn autolock_selftest() {
    use crate::video::{crystal::login, keymap, lock};
    #[cfg(not(feature = "autolock_fixture"))] const NAME: &[u8] = b"una"; #[cfg(feature = "autolock_fixture")] let Some(cred) = autolock_fixture_cred() else { return }; #[cfg(feature = "autolock_fixture")] #[allow(non_snake_case)] let NAME: &[u8] = &cred.name; // AUTOLOCK3 (B875): knob on, the pair is the card's staged fixture file, never a literal (file tail). LINE-NEUTRAL fold, code first.
    #[cfg(not(feature = "autolock_fixture"))] const PW: &[u8] = b"correct-horse"; #[cfg(feature = "autolock_fixture")] #[allow(non_snake_case)] let PW: &[u8] = &cred.pw; // AUTOLOCK3 (B875): knob on, no password literal in this leg; `cred` zeroes it on drop.
    const WRONG: &[u8] = b"wrong-horse";
    let mut nb = [0u8; crate::fs::users::NAME_MAX];
    let is_una = |nb: &mut [u8; crate::fs::users::NAME_MAX]| matches!(crate::fs::users::whoami(nb), Some(k) if &nb[..k] == NAME);
    if !is_una(&mut nb) {
        serial_println!(":: AUTOLOCK: entered=0 leaked_keys=0 reopened=- table_same=- ms=- -> SKIP reason=session-not-fixture-user (needs the loginst session una) ::");
        return;
    }
    if lock::active() || login::is_open() {
        serial_println!(":: AUTOLOCK: entered=0 leaked_keys=0 reopened=- table_same=- ms=- -> SKIP reason=screen-up ::");
        return;
    }
    let feed = |s: &[u8]| { for &b in s { let _ = crate::fs::users::screen_key(b); } }; let Some(kdf_ms) = autolock_credential(NAME, PW) else { return }; // AUTOLOCK2 (B819): the credential held to `users::verify` (the screen's one verdict) BEFORE the lock; a human's `una` SKIPs, never locked (file tail). LINE-NEUTRAL fold, code first.
    let settle = || {
        let t0 = crate::arch::ms();
        loop {
            login::submit_drain();
            if !login::submit_busy() || crate::arch::ms().wrapping_sub(t0) > 15_000 { break; }
            crate::arch::sched::yield_now();
        }
    };
    let before = lock::fingerprint(); #[cfg(feature = "autolock_fixture")] let root0 = autolock_root_state(); // AUTOLOCK3 (B875): the keyed root's state before the lock (file tail). LINE-NEUTRAL fold, code first.
    let role = keymap::start_role();
    let win = if role != 0 { role } else { crate::drivers::xhci::HID_MOD_GUI };
    let mut cur = [0u8; 6];
    cur[0] = 0x0F;
    let chord = keymap::resolve_edge(keymap::active(), &cur, &[0u8; 6], win);
    let token = chord.map(|(_, t)| t).unwrap_or("none");
    let chord_ok = matches!(chord, Some((keymap::Action::LockScreen, _)));
    let entered = chord_ok && login::lock() && lock::active();
    let hidden = lock::hidden();
    let mut leaked = 0u32;
    if entered {
        for b in [b'q', 8u8] {
            if !crate::fs::users::screen_key(b) { leaked += 1; }
        }
    }
    let w0 = lock::wrong_count();
    if entered { feed(WRONG); let _ = crate::fs::users::screen_key(b'\n'); settle(); }
    let wrong = lock::wrong_count().wrapping_sub(w0);
    let refused = entered && lock::active() && wrong == 1; let l2 = lock2_locked(entered); // LOCK2 (B728): a window created while locked (file tail). LINE-NEUTRAL fold, code first.
    if entered { feed(PW); let _ = crate::fs::users::screen_key(b'\n'); settle(); }
    let reopened = entered && !lock::active() && !login::is_open() && is_una(&mut nb); let (painted, hole_ms) = lock2_unlocked(l2); let resumed = lock::last_resumed(); // LOCK2 (B728): it paints within one frame of the unlock, then is closed before the fingerprint (file tail). LINE-NEUTRAL fold, code first.
    let after = lock::fingerprint();
    let same = before == after;
    let ms = lock::last_open_ms(); let prefs = lockprefs_leg(); let gets = lockchanged_leg(); let deleted = lockdeleted_leg(); // PREFSDELETED (B755): the deleted-domain leg (file tail). // LOCKCHANGED (B758): the lock's GETs per lock-key and per other-key change (file tail). LOCKPREFS (B748): a bus write of the delay is the lock's within one service pass (file tail). LINE-NEUTRAL fold, code first.
    let pass = entered && leaked == 0 && refused && reopened && same && ms.is_some() && painted && resumed >= 1 && prefs.0 && gets.0 && deleted.0; #[cfg(feature = "autolock_fixture")] let pass = pass && autolock_root_kept(root0); // AUTOLOCK3 (B875): + the keyed root kept across the lock (file tail). // PREFSDELETED (B755): + deleted. // LOCKCHANGED (B758): + gets. LOCK2 (B728): + the resume pass and the one-frame paint; the words leg is owed (`words_path=owed`, see the file tail)
    serial_println!(
        ":: AUTOLOCK: entered={} leaked_keys={} reopened={} table_same={} ms={} resumed={} hole_ms={} words_path={} prefs={} -> {} :: chord={} wrong={} windows_hidden={} painted={} gets={} deleted={} verify={} kdf_ms={}",
        entered as u8, leaked, if reopened { "ok" } else { "FAIL" }, same as u8, ms.map_or(alloc::string::String::from("-"), |m| alloc::format!("{}", m)), resumed, hole_ms.map_or(alloc::string::String::from("-"), |m| alloc::format!("{}", m)), "owed", prefs.1,
        if pass { "PASS" } else { "FAIL" }, token, wrong, hidden, painted as u8, gets.1, deleted.1, "users", kdf_ms
    );
}

/// UNDOMOVE (rmbp-ledger B716, BP-bar-14): `:: UNDOMOVE: pushed=4 undone=4 redone=4 refused=1 leftovers=0 -> PASS ::` —
/// Quarry's journal (`video/quarry/undo.rs`) driven through the SAME wrappers the menu, the keys and the drop call, on a
/// scratch folder under the user's home through the mount table (the namespace Quarry's ops are confined to): a move, a
/// rename, a Trash and a new folder push four entries; four undos put every object back (checked by stat), four redos
/// re-apply them; a file put into the new folder makes the next undo REFUSED (`not-empty`) and drops that entry. The
/// session's own journal is set aside for the run and put back. `leftovers` = the scratch folder still present after the
/// clean-up + Trash entries still pointing into it.
#[cfg(all(feature = "quarry", feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn undomove_selftest() {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as P};
    use crate::video::quarry::live::ops;
    use crate::video::quarry::undo;
    let t = crate::shell::vfs_mount_table();
    let home = crate::fs::trash::home_base();
    if t.stat(&home).is_err() {
        let _ = t.create(&home, NodeKind::Dir, P);
    }
    let base = format!("{}/UndoMoveTest", home);
    // FIXTURESAFE (SR10275): the folder is this run's own (made below by op_mkdir, an exclusive create) or the fixture
    // SKIPs and leaves it as it is; before, an existing <home>/UndoMoveTest tree was deleted whole first.
    if crate::fs::fixture::taken(&t, &base) {
        serial_println!(":: UNDOMOVE: -> SKIP reason={} ::", crate::fs::fixture::taken_why_dir(&t, &base));
        return;
    }
    // The person's Trash as it was: an item already there (one trashed from an earlier folder of this name included) is
    // never restored, deleted or counted. The run's own items are the ones added since, from inside `base/`.
    let before_run: alloc::vec::Vec<alloc::string::String> = match crate::fs::trash::entries() {
        Ok(v) => v.into_iter().map(|e| e.name).collect(),
        Err(why) => {
            serial_println!(":: UNDOMOVE: -> SKIP reason=trash-unreadable({}) ::", why); // whose item is whose cannot be told
            return;
        }
    };
    let inside = format!("{}/", base);
    let run_made = |e: &crate::fs::trash::Entry| e.orig.starts_with(&inside) && !before_run.contains(&e.name);
    let saved = undo::fixture_take();
    let (a, b) = (format!("{}/A", base), format!("{}/B", base));
    let (mv, mv_to) = (format!("{}/MOVE.TXT", a), format!("{}/MOVE.TXT", b));
    let (rn, rn_to) = (format!("{}/OLD.TXT", a), format!("{}/NEW.TXT", a));
    let gone = format!("{}/GONE.TXT", a);
    let nf = format!("{}/NEWDIR", a);
    let mk = |p: &str| t.create(p, NodeKind::File, P).and_then(|_| t.write(p, 0, p.as_bytes(), P)).is_ok();
    let made_base = ops::op_mkdir(&base).is_ok(); // only then is anything at `base` this run's to delete
    let made = made_base && ops::op_mkdir(&a).is_ok() && ops::op_mkdir(&b).is_ok() && mk(&mv) && mk(&rn) && mk(&gone);
    let at = |p: &str| t.stat(p).is_ok();
    let fwd = || at(&mv_to) && !at(&mv) && at(&rn_to) && !at(&rn) && !at(&gone) && at(&nf);
    let back = || at(&mv) && !at(&mv_to) && at(&rn) && !at(&rn_to) && at(&gone) && !at(&nf);
    // the four verbs, through the journal's wrappers
    let verbs_ok = made && undo::rename(&mv, &mv_to).is_ok() && undo::rename(&rn, &rn_to).is_ok() && undo::trash(&gone).is_ok() && undo::mkdir(&nf).is_ok();
    let pushed = undo::depth().0;
    let fwd1 = verbs_ok && fwd();
    // four undos, newest first: the folder goes, the Trash restores, the rename and the move go back
    let undone = (0..4).filter(|_| undo::undo().is_ok()).count();
    let back_ok = back();
    // four redos
    let redone = (0..4).filter(|_| undo::redo().is_ok()).count();
    let fwd2 = fwd();
    // the refused undo: the new folder is no longer empty
    let filled = mk(&format!("{}/X.TXT", nf));
    let before = undo::depth().0;
    let refused = (filled && undo::undo() == Err("not-empty") && undo::depth().0 + 1 == before && at(&nf)) as u32;
    // clean-up: the trashed file out of the Trash, then the scratch tree
    for e in crate::fs::trash::entries().unwrap_or_default().into_iter().filter(|e| made_base && run_made(e)) {
        if crate::fs::trash::restore(&e.name).is_ok() {
            let _ = ops::op_delete(&e.orig);
        }
    }
    if made_base {
        let _ = ops::op_delete(&base);
    }
    let leftovers = at(&base) as usize + crate::fs::trash::entries().unwrap_or_default().iter().filter(|e| run_made(e)).count();
    undo::fixture_put(saved);
    serial_println!("[undomove] made={} verbs={} fwd={} back={} fwd_again={} filled={} base={}", made, verbs_ok, fwd1, back_ok, fwd2, filled, base);
    let pass = pushed == 4 && fwd1 && undone == 4 && back_ok && redone == 4 && fwd2 && refused == 1 && leftovers == 0;
    serial_println!(
        ":: UNDOMOVE: pushed={} undone={} redone={} refused={} leftovers={} -> {} ::",
        pushed, undone, redone, refused, leftovers, if pass { "PASS" } else { "FAIL" }
    );
}

// MTPPHONE (rmbp-ledger B715, BP-bar-25): `tests mtpphone` — the MTP class driver (`drivers/xhci/mtp.rs`) against a
// SYNTHETIC responder over an in-RAM transport (`mtp::fixture::Responder`): every transaction's command, data and response
// containers cross `ptp::codec` both ways. The responder is a phone: an MTP DeviceInfo (VendorExtensionID 6, "microsoft.com:
// 1.0"), two storages, 40 objects (5 folders, a 3 MB picture). Legs: the Microsoft OS descriptor codecs (string 0xEE, the
// Extended Compat ID "MTP", and a non-MTP twin refused); enumerate -> the tree in ONE GetObjectPropList; a responder that
// refuses 0x9805 -> the per-folder walk -> the same 40 rows; the 3 MB object read by 64 KiB GetPartialObject chunks, byte for
// byte; a 100 000-byte SendObjectInfo + SendObject into Download, read back; DeleteObject and the handle gone.
// MTPWRITE (rmbp-ledger B727): a 5 GiB object announced by SendObjectPropList; then the responder ATTACHED as the session's
// phone (`mtp::fixture::attach`, only with no PTP/MTP device present) and driven THROUGH THE VFS (`MountTable::new()` ->
// `fs/ptpfs.rs`): a 100 000-byte copy in 32 KiB writes (the short tail sends it), stat's id = the handle, read back; a folder
// made (an association on the responder) with a pending file listed inside it and dropped; rmdir; unlink; a 5 GiB sparse object
// read at 4 GiB + 1 (GetPartialObject64) and across 4 GiB.
// `:: MTPPHONE: enumerated=1 storages=2 objects=40 read=ok write=ok delete=ok ms=<n> vfs_write=ok mkdir=ok big_read=ok -> PASS ::`
#[cfg(feature = "uvc")]
fn mtpphone_selftest() {
    use crate::drivers::xhci::ptp::mtp::{self, fixture, Transport};
    use crate::drivers::xhci::ptp::{codec, op, rc, Phase};
    let t0 = crate::arch::ms(); if mtp::device_known() { serial_println!(":: MTPPHONE: -> SKIP(device) ::"); return; } // XHCILOANPTPYIELDQEMUMTP (zenbook-ledger Z105): a real PTP/MTP device holds the session (QEMU's usb-mtp lane), so the fixture cannot be attached as the phone: a named SKIP, never the attach FAIL
    let mut why: Option<&'static str> = None;
    let mut miss = |w: &'static str, ok: bool| {
        if !ok && why.is_none() {
            why = Some(w);
        }
        ok
    };
    // M1: the OS descriptor and the DeviceInfo.
    let (s, x) = fixture::os_descriptors();
    let mut other = x;
    other[18] = b'N'; // "NTP": a compatibleID that is not MTP
    let os = miss("os-descriptor", mtp::os_string_vendor_code(&s) == Some(0x54) && mtp::compat_id_is_mtp(&x) && !mtp::compat_id_is_mtp(&other) && mtp::os_string_vendor_code(&s[..17]).is_none());
    let mut r = fixture::Responder::new(false);
    let opened = r.txn(op::OPEN_SESSION, &[1], Phase::None).map(|v| v.code == rc::OK).unwrap_or(false);
    let mut raw = alloc::vec::Vec::new();
    let di = match r.txn(op::GET_DEVICE_INFO, &[], Phase::In { cap: 64 << 10, into: &mut raw }) {
        Ok(v) if v.code == rc::OK => codec::device_info(&raw),
        _ => None,
    };
    let Some(di) = di else {
        serial_println!(":: MTPPHONE: enumerated=0 storages=0 objects=0 read=- write=- delete=- ms={} -> FAIL why=deviceinfo ::", crate::arch::ms().saturating_sub(t0));
        return;
    };
    let ext_ops = [mtp::mop::GET_OBJECT_PROPS_SUPPORTED, mtp::mop::GET_OBJECT_PROP_LIST, mtp::mop::SEND_OBJECT_PROP_LIST].iter().all(|o| di.ops.contains(o));
    let enumerated = miss("enumerate", opened && os && mtp::is_mtp(&di, false) && ext_ops);
    let mut raw = alloc::vec::Vec::new();
    let sids = match r.txn(op::GET_STORAGE_IDS, &[], Phase::In { cap: 4096, into: &mut raw }) {
        Ok(v) if v.code == rc::OK => codec::u32_array(&raw).unwrap_or_default(),
        _ => alloc::vec::Vec::new(),
    };
    // M2: the tree in one pass, and the walk that must agree with it.
    let (nst, nobj, fast_rows) = match mtp::enumerate(&mut r, &di, &sids) {
        Ok(l) => {
            let names_ok = l.storages.len() == 2 && l.storages[0].1 == "Internal shared storage" && l.storages[1].1 == "SD card";
            miss("storage-names", names_ok);
            miss("friendly", l.friendly.as_deref() == Some("Una Phone"));
            miss("props-fast", l.fast && l.props_supported == 8);
            let big = l.objs.iter().find(|o| o.handle == fixture::BIG);
            miss("prop-row", big.map(|o| o.size == fixture::BIG_SIZE && o.parent == 2 && o.storage == fixture::S1 && o.mtime.is_some()).unwrap_or(false));
            let mut rows: alloc::vec::Vec<(u32, alloc::string::String, u32, u64, u32)> = l.objs.iter().map(|o| (o.handle, o.name.clone(), o.parent, o.size, o.storage)).collect();
            rows.sort();
            (l.storages.len(), l.objs.len(), rows)
        }
        Err(e) => {
            serial_println!("[mtp] fixture enumerate error {}", e);
            miss("enumerate-error", false);
            (0, 0, alloc::vec::Vec::new())
        }
    };
    let mut w = fixture::Responder::new(true);
    let _ = w.txn(op::OPEN_SESSION, &[1], Phase::None);
    let mut walk_rows = alloc::vec::Vec::new();
    if let Ok(l) = mtp::enumerate(&mut w, &di, &sids) {
        miss("walk-chosen", !l.fast && l.walker.is_some());
        if let Some(mut wk) = l.walker {
            for _ in 0..1000 {
                if wk.done() {
                    break;
                }
                match wk.step(&mut w, 32) {
                    Ok(v) => walk_rows.extend(v.into_iter().map(|o| (o.handle, o.name, o.parent, o.size, o.storage))),
                    Err(_) => break,
                }
            }
        }
    }
    walk_rows.sort();
    miss("walk-agrees", walk_rows == fast_rows);
    // Reads: the 3 MB object in 64 KiB chunks, a range inside it, a range across its end.
    let want = r.bytes_of(fixture::BIG).unwrap_or_default();
    let whole = mtp::read_partial(&mut r, fixture::BIG, 0, fixture::BIG_SIZE as usize, 64 << 10).unwrap_or_default();
    let range = mtp::read_partial(&mut r, fixture::BIG, 1_000_000, 4096, 64 << 10).unwrap_or_default();
    let tail = mtp::read_partial(&mut r, fixture::BIG, fixture::BIG_SIZE - 100, 4096, 64 << 10).unwrap_or_default();
    let read_ok = miss("read", whole.len() as u64 == fixture::BIG_SIZE && whole == want && range[..] == want[1_000_000..1_004_096] && tail.len() == 100);
    // M3: a write into Download, read back whole; the SendObjectPropList dataset round-trips; the delete.
    let data: alloc::vec::Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(13) >> 3) as u8).collect();
    let h = mtp::send_object(&mut r, fixture::S1, fixture::DOWNLOAD, "UNA-COPY.TXT", &data).ok();
    let mut back = alloc::vec::Vec::new();
    let got = h.map(|h| r.txn(op::GET_OBJECT, &[h], Phase::In { cap: 1 << 20, into: &mut back }).map(|v| v.code == rc::OK).unwrap_or(false)).unwrap_or(false);
    let props = mtp::prop_list(&mtp::enc_send_props("BIG.MOV", 5_000_000_000)).unwrap_or_default();
    let props_ok = props.len() == 1 && props[0].name == "BIG.MOV" && props[0].size == 5_000_000_000;
    let write_ok = miss("write", got && back == data && h.map(|h| r.bytes_of(h).as_deref() == Some(&data[..])).unwrap_or(false) && props_ok);
    let delete_ok = match h {
        Some(h) => {
            let del = mtp::delete_object(&mut r, h).is_ok();
            let mut sink = alloc::vec::Vec::new();
            let gone = r.txn(op::GET_OBJECT_INFO, &[h], Phase::In { cap: 4096, into: &mut sink }).map(|v| v.code == rc::INVALID_OBJECT_HANDLE).unwrap_or(false);
            miss("delete", del && gone && !r.holds(h))
        }
        None => miss("delete", false),
    };
    // MTPWRITE M2: a file of 4 GiB and over is announced by SendObjectPropList (64-bit size), never ObjectInfo's 32 bits.
    let big_h = mtp::announce(&mut r, fixture::S1, fixture::DOWNLOAD, "BIG5.MOV", fixture::HUGE_SIZE).ok();
    let big_sent = big_h.and_then(|h| r.info_of(h)).map(|(_, size, name)| size == fixture::HUGE_SIZE && name == "BIG5.MOV").unwrap_or(false);
    let big_tail = big_h.and_then(|h| mtp::read_partial(&mut r, h, fixture::HUGE_SIZE - 10, 64, 64 << 10).ok().map(|v| v.len() == 10 && v.iter().enumerate().all(|(i, b)| *b == fixture::pat(h, fixture::HUGE_SIZE - 10 + i as u64)))).unwrap_or(false);
    miss("big-send", big_sent && big_tail);
    // MTPWRITE M3: the same phone THROUGH THE VFS.
    let (vfs_write, mkdir, big_read) = mtpwrite_vfs(&mut miss);
    let counts = miss("counts", nst == 2 && nobj == fixture::OBJECTS);
    let ms = crate::arch::ms().saturating_sub(t0);
    serial_println!("[mtp] fixture txns={} walk_txns={} fast_rows={} walk_rows={} whole={} written={}", r.txns, w.txns, fast_rows.len(), walk_rows.len(), whole.len(), data.len());
    let pass = enumerated && counts && read_ok && write_ok && delete_ok && vfs_write && mkdir && big_read && why.is_none();
    let okf = |b: bool| if b { "ok" } else { "fail" };
    if pass {
        serial_println!(":: MTPPHONE: enumerated=1 storages={} objects={} read=ok write=ok delete=ok ms={} vfs_write=ok mkdir=ok big_read=ok -> PASS ::", nst, nobj, ms);
    } else {
        serial_println!(
            ":: MTPPHONE: enumerated={} storages={} objects={} read={} write={} delete={} ms={} vfs_write={} mkdir={} big_read={} -> FAIL why={} ::",
            enumerated as u8, nst, nobj, okf(read_ok), okf(write_ok), okf(delete_ok), ms, okf(vfs_write), okf(mkdir), okf(big_read), why.unwrap_or("-")
        );
    }
}

// FILEVERSIONS (rmbp-ledger B714, BP-bar-14) — TAIL-APPENDED. `tests fileversions`: the file system keeps the
// previous contents of a file when a write replaces them — on a scratch RAM volume, through the kernel seam
// (`fs::unafs::versions_arm` = the bound mount's policy, `versions_on` / `read_version_on` / `restore_version_on`).
// writes: ten writes of /doc.txt keep 8 versions with their bytes (the ring's cap); restore: version 7 becomes
// the contents and the replaced contents are the newest version; bound: a 60-block file written three times
// passes 10 % of the volume, and (UNAFSPERMIT SR10262, R2-5) the bound is REPORTED: nothing is removed, every
// version stays; v7reader: the stamp is still 7 and a plain mount (no versioning: the older readers' view) opens the
// image, reads the kept version and fscks clean. `[fs] version inode= kept= bytes=` comes from the seam.
// `:: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok -> PASS|FAIL ::`
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn fileversions_selftest() {
    use ::unafs::{MemDevice, UnaFS, BLOCK_SIZE};
    use crate::fs::unafs::{read_version_on, restore_version_on, versions_arm, versions_on};
    const BLOCKS: u64 = 1024;
    let content = |tag: u8, len: usize| -> alloc::vec::Vec<u8> { (0..len).map(|i| tag.wrapping_mul(31).wrapping_add(i as u8)).collect() };
    let mut fs = match UnaFS::format(MemDevice::with_blocks(BLOCKS), 0) {
        Ok(f) => f,
        Err(e) => {
            serial_println!(":: FILEVERSIONS: writes=0 kept=0 restore=- bound=- v7reader=- -> FAIL reason=format({:?}) ::", e);
            return;
        }
    };
    versions_arm(&mut fs);
    let root = fs.superblock().root_inode;
    let mut writes = 0u32;
    if let Ok(id) = fs.create_file(root, "doc.txt".into()) {
        for i in 0..10u8 {
            writes += fs.write_data(id, 0, &content(i, 5000)).is_ok() as u32;
        }
    }
    let kept = versions_on(&mut fs, "/doc.txt").map(|v| v.len()).unwrap_or(0);
    let bytes_ok = (0..kept).all(|n| read_version_on(&mut fs, "/doc.txt", n).is_ok_and(|d| d == content(8 - n as u8, 5000)));
    // restore: the oldest kept (contents 1) back; the replaced contents (9) are now the newest version.
    let restore = restore_version_on(&mut fs, "/doc.txt", 7).is_ok()
        && fs.resolve_path("/doc.txt").and_then(|id| fs.read_data(id, 0, 5000)).is_ok_and(|d| d == content(1, 5000))
        && read_version_on(&mut fs, "/doc.txt", 0).is_ok_and(|d| d == content(9, 5000))
        && fs.fsck(false).is_ok_and(|r| r.is_clean());
    // bound: 60 blocks x 2 kept versions = 120 > 102 — reported, nothing removed (UNAFSPERMIT SR10262, R2-5).
    let big = alloc::vec![0x5au8; 60 * BLOCK_SIZE as usize];
    let mut wrote_big = fs.create_file(root, "big.bin".into()).is_ok();
    for t in 0..3u8 {
        let mut b = big.clone();
        b[0] = t;
        wrote_big &= fs.resolve_path("/big.bin").and_then(|id| fs.write_data(id, 0, &b)).is_ok();
    }
    let ledger_kept = fs.version_ledger().map(|l| l.kept()).unwrap_or(u64::MAX);
    let bound = wrote_big
        && ledger_kept > fs.version_bound_blocks()
        && versions_on(&mut fs, "/doc.txt").is_ok_and(|v| v.len() == 8)
        && versions_on(&mut fs, "/big.bin").is_ok_and(|v| v.len() == 2)
        && fs.fsck(false).is_ok_and(|r| r.is_clean());
    // v7reader: stamp 7; a plain mount opens it, reads the kept version, fscks clean.
    let raw = fs.device().as_bytes().to_vec();
    drop(fs);
    let stamped = raw.len() > 9 && &raw[0..5] == b"UNAFS" && u32::from_le_bytes([raw[5], raw[6], raw[7], raw[8]]) == 7;
    let v7reader = stamped
        && UnaFS::mount(MemDevice::from_bytes(raw)).is_ok_and(|mut m| {
            !m.versioning()
                && read_version_on(&mut m, "/big.bin", 0).is_ok_and(|d| d.len() == big.len() && d[0] == 1)
                && m.fsck(false).is_ok_and(|r| r.is_clean() && r.versions == 10)
        });
    let face = fileversions_face(); let pass = writes == 10 && kept == 8 && bytes_ok && restore && bound && v7reader && face.0; // QUARRYVERSIONS (B732): the Quarry face's legs (`fileversions_face`, file tail). LINE-NEUTRAL fold, code before the comment.
    serial_println!(
        ":: FILEVERSIONS: writes={} kept={} restore={} bound={} v7reader={} {} -> {} ::",
        writes, kept, if restore { "ok" } else { "FAIL" }, if bound { "ok" } else { "FAIL" }, if v7reader { "ok" } else { "FAIL" }, face.1,
        if pass { "PASS" } else { "FAIL" }
    );
}

// FONTKIT (rmbp-ledger B730): `tests fontkit` — every type role carries (wght, opsz) in theme's ONE table, the title
// face draws them, and the variable UI face renders them: `Title` at `type.title2`'s size inks more at `wght` 600 than
// at 400, and its advance at `opsz` 14 differs from `opsz` 28 (Inter's text and display designs). A static face (no
// `wght`/`opsz`) ignores both: SKIP, not FAIL. Registered beside `undomove`, same cfg.
// `:: FONTKIT: roles=<n> variable=<0|1> wght_ok=1 opsz_ok=1 -> PASS|SKIP ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn fontkit_selftest() {
    let Some(p) = crate::video::text::fontkit_probe() else {
        serial_println!(":: FONTKIT: roles=0 variable=0 wght_ok=0 opsz_ok=0 -> SKIP :: (no face loaded: see the [kfont] load line)");
        return;
    };
    let wght_ok = p.ink_600 > p.ink_400;
    let opsz_ok = p.w_opsz14 - p.w_opsz28 > 0.01 || p.w_opsz28 - p.w_opsz14 > 0.01;
    serial_println!(
        "[fontkit] face={} size={:.2} title_axes={} ink_600={} ink_400={} w_opsz14={:.2} w_opsz28={:.2} rows={}",
        p.face, p.size, if p.title_ok { "ok" } else { "MISSING" }, p.ink_600, p.ink_400, p.w_opsz14, p.w_opsz28, p.rows
    );
    let table_ok = p.roles == p.rows && p.title_ok;
    let verdict = if !table_ok {
        "FAIL"
    } else if !p.variable {
        "SKIP"
    } else if wght_ok && opsz_ok {
        "PASS"
    } else {
        "FAIL"
    };
    serial_println!(":: FONTKIT: roles={} variable={} wght_ok={} opsz_ok={} -> {} ::", p.roles, p.variable as u8, wght_ok as u8, opsz_ok as u8, verdict);
}

// KELFSTAGE (rmbp-ledger B720, BP-boot-17, BP-bar-8) — TAIL-APPENDED. KELF.SHA follows ABIMAGE's slots: the stage
// writes the slot-B row, the promotion respells it as slot A, and the loader's A->B hash fallback is a TRIAL the next
// DESKTOPBUILT PASS promotes (`install/abimage.rs`, `crates/bootloader/src/kelfsha.rs`). `tests kelfstage`: stage the
// running image's own `/boot/KERNEL.ELF`, check the two rows, simulate the promotion on the record (the pure rewrite;
// the boot volume's kernel is never renamed by a fixture), check the trial rules, unstage and check the B row went.
// `:: KELFSTAGE: rows=2 promoted_row=ok fallback_trial=ok cuts=<n> halts=0 healed=<n>/<n> keyed=ok -> PASS ::` (STAGEWINDOW
// B733 adds the cut leg, `kelfstage_cuts` at the file tail).

/// KELFSTAGE: the slot the loader jumped to (0 = A, 1 = B), from the verdict `kelf_note` kept; `None` for a loader
/// older than KELFHASH (`install::abimage::should_promote` then keeps ABIMAGE's rule).
#[cfg(target_arch = "x86_64")]
pub fn kelf_booted_slot() -> Option<u8> {
    (*KELF_KEPT.lock()).filter(|v| v.present()).map(|v| v.slot & 1)
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelfstage_selftest() {
    use crate::install::abimage::{self, kelfsha};
    use crate::install::abslot;
    // FIXTURESAFE (SR10275): a staged image (the person's pending update) SKIPs; `unstage` below would drop it.
    if let Some(n) = abimage::slot_taken() {
        serial_println!(":: KELFSTAGE: -> SKIP reason={} (an image is staged; the fixture leaves it) ::", n);
        return;
    }
    let before = abimage::kelf_record().ok().flatten(); // BUSYLEFT (SR10242): an unreadable record fails the legs below
    let a_before = before.as_deref().and_then(|r| kelfsha::find(r, kelfsha::SLOT_A));
    let src = alloc::format!("/boot/{}", abslot::ELF);
    let staged = abimage::stage_image(&src);
    let rec = abimage::kelf_record().ok().flatten();
    // The bytes the stage left as KERNEL.NEW, read back whole: the B row must be THEIR sha256 and pass the loader's check.
    let new_bytes = {
        let mt = crate::shell::vfs_mount_table();
        let p = alloc::format!("/boot/{}", abslot::NEW);
        mt.stat(&p).ok().and_then(|st| mt.read(&p, 0, st.size as usize).ok())
    };
    let (rows, rows_ok, b_sha) = match (&staged, rec.as_deref(), new_bytes.as_deref()) {
        (Ok(st), Some(r), Some(nb)) => {
            let n = r.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count();
            let sha = crypto_core::sha2::sha256(nb);
            let b = kelfsha::find(r, kelfsha::SLOT_B);
            let a_kept = a_before.is_none() || kelfsha::find(r, kelfsha::SLOT_A) == a_before;
            let ok = b.is_some_and(|b| b.sha == sha && b.sha == st.sha)
                && kelf_chk(Some(r), kelfsha::SLOT_B, nb) == kelfsha::Check::Ok
                && a_kept
                && n == if a_before.is_some() { 2 } else { 1 };
            (n, ok, Some(sha))
        }
        _ => (0, false, None),
    };
    // The promotion's rewrite, on the record: one row, slot A, file=KERNEL.ELF, B's sha — and the loader's A check
    // of the promoted bytes (KERNEL.NEW's) says ok.
    let promoted_ok = match (rec.as_deref(), b_sha, new_bytes.as_deref()) {
        (Some(r), Some(sha), Some(nb)) => {
            let mut out = [0u8; kelfsha::MAX];
            kelfsha::promoted(r, &mut out).is_some_and(|n| {
                let p = &out[..n];
                p.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count() == 1
                    && kelfsha::find(p, kelfsha::SLOT_B).is_none()
                    && kelfsha::find(p, kelfsha::SLOT_A).is_some_and(|a| a.sha == sha)
                    && p.windows(16).any(|w| w == b"file=KERNEL.ELF ")
                    && kelf_chk(Some(p), kelfsha::SLOT_A, nb) == kelfsha::Check::Ok
            })
        }
        _ => false,
    };
    // The fallback trial: the loader's A->B fallback marks `why=trial` with no stage; the kernel promotes a trial only
    // when it is running slot B; an older loader keeps ABIMAGE's rule; the loader's next decision on that record is ELF.
    let cases: [(&str, bool, bool, Option<u8>, bool); 5] = [
        ("fallback-nostage", false, true, Some(1), true),
        ("fallback-staged", true, true, Some(1), true),
        ("torn-new-ran-A", true, true, Some(0), false),
        ("old-loader", true, true, None, true),
        ("no-trial", true, false, Some(1), false),
    ];
    let mut case_ok = 0u32;
    for (name, st, tr, booted, want) in cases {
        let got = abimage::should_promote(st, tr, booted);
        case_ok += (got == want) as u32;
        serial_println!("[kelfstage] case={} promote={} -> {}", name, got as u8, if got == want { "ok" } else { "WRONG" });
    }
    let d = abslot::decide(None, Some(abslot::REC_TRIAL));
    let fallback_ok = case_ok == 5 && d.slot == abslot::Slot::Elf && d.why == abslot::Why::Normal;
    let cleaned = abimage::unstage().is_ok();
    let after_r = abimage::kelf_record();
    let after = after_r.clone().ok().flatten();
    let unstaged_ok = cleaned
        && after_r.is_ok()
        && after.as_deref().map_or(true, |r| kelfsha::find(r, kelfsha::SLOT_B).is_none())
        && after.as_deref().and_then(|r| kelfsha::find(r, kelfsha::SLOT_A)) == a_before;
    serial_println!(
        "[kelfstage] stage={} rows={} a_row={} unstaged={}",
        match &staged { Ok(_) => "ok", Err(e) => *e },
        rows,
        if a_before.is_some() { "builder" } else { "absent" },
        unstaged_ok as u8
    );
    let cut = kelfstage_cuts(); // STAGEWINDOW (B733): every power cut of THE promotion, on a RAM directory
    let pass = rows == 2 && rows_ok && promoted_ok && fallback_ok && unstaged_ok && cut.pass();
    let w = |b: bool| if b { "ok" } else { "bad" };
    serial_println!(
        ":: KELFSTAGE: rows={} promoted_row={} fallback_trial={} cuts={} halts={} healed={}/{} keyed={} unreadable={} -> {} ::",
        rows, w(rows_ok && promoted_ok), w(fallback_ok && unstaged_ok), cut.cuts, cut.halts, cut.healed, cut.cuts, w(cut.keyed), w(cut.unreadable), if pass { "PASS" } else { "FAIL" }
    );
}

// NET6GRANT (LEDGER SR151, BP-security-17, BP-net-12) — TAIL-APPENDED. `tests netgrant` on aarch64: NETGRANT's legs
// (Never, Always after a revoke, persisted across a store read-back) through the SAME check the NET6 doors call
// (`fs::apptrust::net_gate_for`, the body `net_gate_asid` runs for `net6_sys_connect`), then the NET6 stack
// (`net_phy::net6::connect`), in `net6_sys_connect`'s order, on a kernel-owned NET6 socket. aarch64 counts no connect on
// the outbound ledger (BP-net-11), so "the stack was never entered" is counted at the door: every call that passed the
// check into `net6::connect` (`denied_pkts` in the Never leg, `allowed` in the Always leg); the NIC's other transmits in
// the Never leg are said for the reader. The name leg (M2): SYS_RESOLVE's record (`apptrust::net_name_note`, the call
// aarch64's `sys_resolve` makes) for the probe's ip, and the ask on the glass names it — `dst=<name>(<ip:port>)`.
// `:: NETGRANT: asked=1 denied_pkts=0 allowed=1 persisted=1 named=1 arch=aarch64 -> PASS ::`.
#[cfg(all(feature = "netring3", not(all(feature = "smolnet", feature = "wc", target_arch = "x86_64"))))]
fn netgrant_arm() {
    #[cfg(all(feature = "net6", feature = "desktop_firmware", target_arch = "aarch64"))]
    {
        use crate::fs::apptrust::{net_asking_dst, net_asks, net_forget, net_gate_for, net_name_note, NET_EPERM};
        use crate::video::dialog::{self, Answer};
        const APP: &str = "NGPROBE";
        const NAME: &str = "netgrant.probe";
        const IP: [u8; 4] = [10, 0, 2, 2];
        const PORT: u16 = 9;
        const RUN1: u64 = u64::MAX - 0x4e47;
        const RUN2: u64 = RUN1 - 1;
        const RUN3: u64 = RUN1 - 2;
        static ENTERED: AtomicU32 = AtomicU32::new(0);
        if dialog::is_up() {
            serial_println!(":: NETGRANT: arch=aarch64 -> SKIP reason=dialog-up ::");
            return;
        }
        net_forget(APP);
        let Some(sid) = crate::net_phy::net6::open(u64::MAX, true) else {
            serial_println!(":: NETGRANT: arch=aarch64 -> SKIP reason=no-stack (no NIC adapter) ::");
            return;
        };
        let was = dialog::headless(true);
        net_name_note(NAME.as_bytes(), IP);
        let connect = |task: u64| -> i64 {
            match net_gate_for(APP, task, 0, IP, PORT, true) {
                Err(e) => e,
                Ok(()) => {
                    ENTERED.fetch_add(1, Ordering::Relaxed);
                    match crate::net_phy::net6::connect(sid, IP, PORT) {
                        crate::net_phy::net6::ConnectOutcome::Established => 0,
                        crate::net_phy::net6::ConnectOutcome::InProgress => -115,
                        crate::net_phy::net6::ConnectOutcome::Refused => -111,
                    }
                }
            }
        };
        let key = crate::prefs::decision_key(crate::prefs::decide::NET, APP);
        let other_tx = || {
            let (t, arp, dhcp) = crate::net_phy::tx_emission_counts();
            t.wrapping_sub(arp).wrapping_sub(dhcp)
        };

        // Never (and the name on the ask).
        let e0 = ENTERED.load(Ordering::Relaxed);
        let tx0 = other_tx();
        let a0 = net_asks();
        let r1 = connect(RUN1);
        let dst = net_asking_dst().unwrap_or_default();
        let named = dst == alloc::format!("{}({}.{}.{}.{}:{})", NAME, IP[0], IP[1], IP[2], IP[3], PORT);
        dialog::open_now();
        let up = dialog::is_up();
        dialog::answer(Answer::Default); // Never
        let r2 = connect(RUN1);
        let r3 = connect(RUN2);
        let asked = net_asks() - a0;
        let denied_pkts = ENTERED.load(Ordering::Relaxed) - e0;
        let tx_other = other_tx().wrapping_sub(tx0);
        let never_kept = crate::prefs::decided(crate::prefs::decide::NET, APP, "-").as_deref() == Some("never");

        // Always: revoked, a new run asks, answered Always.
        let revoked = crate::prefs::revoke(&key);
        let e1 = ENTERED.load(Ordering::Relaxed);
        let a1 = net_asks();
        let r4 = connect(RUN2);
        dialog::open_now();
        dialog::answer(Answer::Button(0)); // Always
        let r5 = connect(RUN2);
        let reasks_always = net_asks() - a1;
        let allowed = (ENTERED.load(Ordering::Relaxed) - e1).min(1);

        // persisted: the store read back, a third run passes unasked.
        let flushed = crate::prefs::decisions_flush();
        let keys = crate::prefs::reload_from_store();
        let a2 = net_asks();
        let kept = crate::prefs::decided(crate::prefs::decide::NET, APP, "-").as_deref() == Some("always");
        let r6 = net_gate_for(APP, RUN3, 0, IP, PORT, true);
        let persisted = (kept && r6.is_ok() && net_asks() == a2) as u32;

        crate::net_phy::net6::close(sid);
        net_forget(APP);
        dialog::headless(was);
        let pending = -115;
        let ok = asked == 1 && up && named && r1 == pending && r2 == NET_EPERM && r3 == NET_EPERM && never_kept && denied_pkts == 0
            && revoked && r4 == pending && reasks_always == 1 && r5 != NET_EPERM && allowed == 1 && persisted == 1;
        serial_println!(
            ":: NETGRANT: asked={} denied_pkts={} allowed={} persisted={} named={} arch=aarch64 -> {} :: r={}/{}/{}/{}/{} dst={} never_kept={} revoked={} reask_after_revoke={} flushed={} keys={} tx_other_in_never_leg={} key={}",
            asked, denied_pkts, allowed, persisted, named as u8, if ok { "PASS" } else { "FAIL" }, r1, r2, r3, r4, r5, dst, never_kept as u8, revoked as u8, reasks_always, flushed, keys, tx_other, key
        );
    }
    #[cfg(not(all(feature = "net6", feature = "desktop_firmware", target_arch = "aarch64")))]
    serial_println!(":: NETGRANT: -> SKIP reason=needs-x86-smolnet-wc-or-aarch64-net6-desktop ::");
}

/// RAISEVERB (rmbp-ledger B722; BP-video-23, BP-bar-18) — `tests raiseverb`: a program asks for its own window to come
/// forward, through the verb's own body (`wm::focussteal::raise_verb`, what `BUS_VERB_WINDOW_RAISE`'s x86 arm calls
/// once it has resolved the window id to its owner) with a synthetic ring-3-band owner that does not hold focus:
///  1. unsolicited (nobody launched it by a verb): PULSED — the reply is no, the tile pulses, nothing moves;
///  2. after the user's verb (`origin::Glass` armed, inside the 2 s window): GIVEN;
///  3. a window another owner holds: -EPERM, and no pulse is asked for.
/// The grant itself (`user_input_set_active` + `focus_changed`) is the arch seam's and needs a real slot; the
/// fixture counts the verdicts. The arming is forgotten after, so the owner leaves no verb record behind.
/// `:: RAISEVERB: asked=2 given=1 pulsed=1 foreign=EPERM -> PASS ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn raiseverb_selftest() {
    use crate::origin::{with, Origin};
    use crate::video::wm::{self, focussteal};
    const R: u64 = 0xF6A;
    const F: u64 = 0xF6B;
    const _: () = assert!(!wm::is_kernel_owner(R) && !wm::is_kernel_owner(F));
    let unfocused = wm::focus_asid() != R;
    // 1 — nobody asked for this program.
    focussteal::forget(R);
    let a1 = focussteal::raise_verb(R, R);
    let pulse = wm::attention_lit(R);
    // 2 — the user's verb launched it a moment ago.
    with(Origin::Glass, || focussteal::note_arm_by(R, 0));
    let a2 = focussteal::raise_verb(R, R);
    focussteal::forget(R);
    // 3 — another program's window.
    let a3 = focussteal::raise_verb(R, F);
    let asks = [a1, a2];
    let given = asks.iter().filter(|a| **a == Ok(true)).count();
    let pulsed = asks.iter().filter(|a| **a == Ok(false)).count();
    let foreign = match a3 {
        Err(e) if e == una_abi::EPERM => "EPERM",
        Ok(_) => "allowed",
        Err(_) => "other",
    };
    let ok = unfocused && a1 == Ok(false) && pulse && a2 == Ok(true) && a3 == Err(una_abi::EPERM);
    serial_println!(
        ":: RAISEVERB: asked={} given={} pulsed={} foreign={} -> {} ::",
        asks.len(), given, pulsed, foreign, if ok { "PASS" } else { "FAIL" }
    );
    if !ok {
        serial_println!("[wm] raiseverb unfocused={} pulse={} first={:?} second={:?}", unfocused as u8, pulse as u8, a1, a2);
    }
}

// UPDATEUI (rmbp-ledger B726, BP-bar-8) — TAIL-APPENDED. Settings > About > System image (`video/settings.rs` `sysimg`,
// `install/abimage.rs`): the loader's KELF verdict kept by `kelf_note` is read back here for the row.

/// The loader's verdict as `kelf_note` kept it (`None` before the boot line ran).
#[cfg(target_arch = "x86_64")]
pub fn kelf_kept() -> Option<unaos_boot_info::KelfVerdict> {
    *KELF_KEPT.lock()
}

/// `tests updateui`: `:: UPDATEUI: listed=1 staged=1 refused=1 text=ok -> PASS ::` — the System image pane's model driven
/// through its own latches (`sysimg::pick` / `remove`, run by `sysimg::run_in`, the service pass's body) over two RAM
/// sticks in the fixture's own mount table (`abimage::fixture_table`: `UPDTEST` = a copy of the running kernel + a
/// `SRC.SHA` stamp, `NOSHA` = a kernel and no stamp): (1) the list offers `UPDTEST` alone; (2) a pick stages it (the
/// `stage` verb's path) and the rows read `7e57ab1e from UPDTEST` and "Restart to try it — …"; (3) a pick of `NOSHA` is
/// refused (`no-src-sha`) and changes nothing; (4) the loader's fallback write is stood in for, the next boot's note
/// taken, and the rows read "… set aside (boot <n>)"; (5) Remove leaves no stage and nothing set aside. SKIP when the
/// user has a stage (the fixture never replaces it).
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc"))]
fn updateui_selftest() {
    use crate::install::abimage;
    use crate::video::settings::sysimg;
    let pre = abimage::status();
    if pre.staged.is_some() || pre.set_aside.is_some() {
        serial_println!(":: UPDATEUI: listed=- staged=- refused=- text=- -> SKIP :: reason=a-stage-exists (the fixture never replaces the user's stage) ::");
        return;
    }
    let (t, vols) = match abimage::fixture_table() {
        Ok(x) => x,
        Err(w) => {
            serial_println!(":: UPDATEUI: listed=0 staged=0 refused=0 text=- -> FAIL :: reason={} ::", w);
            return;
        }
    };
    let (good, bad) = (vols[0].as_str(), vols[1].as_str());
    // (1) the list
    sysimg::stale();
    sysimg::run_in(&t, Some(&vols));
    let (offered, _) = sysimg::listed();
    let listed = offered.len();
    let list_ok = listed == 1 && offered[0] == good;
    // (2) the stage through the pane
    sysimg::pick(good);
    sysimg::run_in(&t, Some(&vols));
    let st = abimage::status();
    let staged = st.staged.as_ref().is_some_and(|s| s.src == good && s.sha == "7e57ab1e");
    let rows1 = sysimg::lines();
    let text1 = rows1[1].starts_with("7e57ab1e from UPDTEST") && rows1[2] == sysimg::NOTE_STAGED;
    // (3) the refusal: no SRC.SHA on the stick; the stage made in (2) is untouched
    sysimg::pick(bad);
    sysimg::run_in(&t, Some(&vols));
    let (_, said) = sysimg::listed();
    let kept = abimage::status().staged.is_some_and(|s| s.src == good);
    let refused = said.ends_with("not staged: no-src-sha") && kept;
    // (4) the loader's fallback (stood in for), the next boot's note, the row
    let n = abimage::fixture_fallback();
    sysimg::run_in(&t, Some(&vols));
    let rows2 = sysimg::lines();
    let text2 = n.is_some() && rows2[1] == "set aside" && rows2[2].starts_with("The staged image did not reach the desktop and was set aside (boot ");
    // (5) Remove
    sysimg::remove();
    sysimg::run_in(&t, Some(&vols));
    let after = abimage::status();
    let clean = after.staged.is_none() && after.set_aside.is_none();
    if !clean {
        let _ = abimage::unstage();
    }
    sysimg::stale();
    serial_println!("[update] ui fixture staged_row=\"{}\" note=\"{}\" aside_note=\"{}\" removed={}", rows1[1], rows1[2], rows2[2], clean as u8);
    let text = text1 && text2 && clean;
    let pass = list_ok && staged && refused && text;
    serial_println!(
        ":: UPDATEUI: listed={} staged={} refused={} text={} -> {} ::",
        listed, staged as u8, refused as u8, if text { "ok" } else { "bad" }, if pass { "PASS" } else { "FAIL" }
    );
}

// UACMIC (rmbp-ledger B723) — TAIL-APPENDED. `tests uacmic`: USB Audio Class 1 capture through the ONE capture seam
// (`audio::source`), the mic dot on then off with the driver's count, and the microphone grant (a non-kernel app is
// asked, never streamed). `:: UACMIC: enumerated= capture= frames= dot_on= dot_off= grant= -> PASS|SKIP|FAIL ::`.
#[cfg(feature = "uac")]
fn uacmic_fixture() {
    crate::drivers::usb::uac::mic_fixture();
}

/// MTPWRITE (B727): `tests mtpphone`'s VFS legs — (vfs_write, mkdir, big_read). The responder is attached as the session's
/// phone for the legs and detached before the verdict (its objects are then read back from it directly).
#[cfg(feature = "uvc")]
fn mtpwrite_vfs(miss: &mut impl FnMut(&'static str, bool) -> bool) -> (bool, bool, bool) {
    use crate::drivers::xhci::ptp::mtp::fixture;
    use crate::fs::vfs::{MountTable, NodeKind};
    const P: &str = "root";
    let vol = match fixture::attach(fixture::Responder::new(false).with_big()) {
        Ok(v) => v,
        Err(e) => {
            serial_println!("[mtpwrite] attach refused: {}", e);
            miss("attach", false);
            return (false, false, false);
        }
    };
    let t = MountTable::new();
    let dl = alloc::format!("/volumes/{}/Internal shared storage/Download", vol);
    let veto_open = t.write_veto(&dl).map(|v| v.is_none()).unwrap_or(false);
    // The copy: Quarry's shape (create, then 32 KiB writes; the short tail sends), then stat (the handle) and a read back.
    let data: alloc::vec::Vec<u8> = (0..100_000u32).map(|i| (i.wrapping_mul(29) >> 2) as u8).collect();
    let f = alloc::format!("{}/UNA-VFS.TXT", dl);
    let mut wrote = t.create(&f, NodeKind::File, P).is_ok();
    for (k, c) in data.chunks(32 << 10).enumerate() {
        wrote &= t.write(&f, (k * (32 << 10)) as u64, c, P).map(|n| n == c.len()).unwrap_or(false);
    }
    let st = t.stat(&f).ok();
    let fh = st.as_ref().and_then(|s| s.id).map(|i| i as u32);
    let back = t.read(&f, 0, 200_000).unwrap_or_default();
    let listed = t.read_dir(&dl).map(|v| v.iter().any(|e| e.name == "UNA-VFS.TXT" && e.size == 100_000)).unwrap_or(false);
    // The folder: made, listed as a folder; a pending file inside it listed then dropped (never sent); rmdir.
    let d = alloc::format!("{}/UnaFolder", dl);
    let made = t.create(&d, NodeKind::Dir, P).ok();
    let dh = made.as_ref().and_then(|s| s.id).map(|i| i as u32);
    let dir_listed = t.read_dir(&dl).map(|v| v.iter().any(|e| e.name == "UnaFolder" && matches!(e.kind, NodeKind::Dir))).unwrap_or(false);
    let inner = alloc::format!("{}/NOTE.TXT", d);
    let inner_ok = t.create(&inner, NodeKind::File, P).is_ok() && t.write(&inner, 0, b"una note\n", P).is_ok() && t.read_dir(&d).map(|v| v.len() == 1 && v[0].size == 9).unwrap_or(false);
    let inner_gone = t.unlink(&inner, P).is_ok() && t.read_dir(&d).map(|v| v.is_empty()).unwrap_or(false);
    let rmdir = t.remove_dir(&d, P).is_ok() && t.stat(&d).is_err();
    // The delete of the copied file, through the VFS.
    let unlinked = t.unlink(&f, P).is_ok() && t.stat(&f).is_err();
    // 5 GiB sparse: a read at 4 GiB + 1, and one across 4 GiB.
    let b = alloc::format!("{}/BIG.MOV", dl);
    let size_ok = t.stat(&b).map(|s| s.size == fixture::HUGE_SIZE).unwrap_or(false);
    let at = (4u64 << 30) + 1;
    let hi = t.read(&b, at, 4096).unwrap_or_default();
    let hi_ok = hi.len() == 4096 && hi.iter().enumerate().all(|(i, x)| *x == fixture::pat(fixture::HUGE, at + i as u64));
    let across_at = (4u64 << 30) - 100;
    let across = t.read(&b, across_at, 200).unwrap_or_default();
    let across_ok = across.len() == 200 && across.iter().enumerate().all(|(i, x)| *x == fixture::pat(fixture::HUGE, across_at + i as u64));
    drop(t);
    let r = fixture::detach();
    let on_phone = match (&r, fh) {
        // after the unlink the responder no longer holds the copy; the bytes were checked by the VFS read above
        (Some(r), Some(h)) => !r.holds(h),
        _ => false,
    };
    let folder_on_phone = match (&r, dh) {
        (Some(r), Some(h)) => !r.holds(h), // made (a handle came back) and removed by rmdir
        _ => false,
    };
    serial_println!(
        "[mtpwrite] vol={} veto_open={} wrote={} id={:?} back={} listed={} mkdir_handle={:?} dir_listed={} inner={} inner_gone={} rmdir={} unlinked={} big_size={} hi={} across={}",
        vol, veto_open as u8, wrote as u8, fh, back.len(), listed as u8, dh, dir_listed as u8, inner_ok as u8, inner_gone as u8, rmdir as u8, unlinked as u8, size_ok as u8, hi_ok as u8, across_ok as u8
    );
    let vfs_write = miss("vfs-write", veto_open && wrote && fh.is_some() && back == data && listed && unlinked && on_phone);
    let mkdir = miss("mkdir", dh.is_some() && dir_listed && inner_ok && inner_gone && rmdir && folder_on_phone);
    let big_read = miss("big-read", size_ok && hi_ok && across_ok);
    (vfs_write, mkdir, big_read)
}

// ══════════════ KEYCHARS (rmbp-ledger B718) — `tests keychars` — TAIL-APPENDED ══════════════

/// `tests keychars`: German swapped in silently (`layouts::fixture_swap`), `ü é ß € @` fed as HID boot report pairs
/// (ü; dead ´ then e; ß; AltGr+E; AltGr+Q) through `drivers::xhci::hid_layout_events` — the decoders' own layout call,
/// minus the push, so the fixture never races the live drain — and the characters read back three ways: as typed
/// (`chars=`), routed by `user_input_route` into a fixture slot's ring and read back by type and payload
/// (`INPUT_EV_CHAR`, or `INPUT_EV_KEY_DOWN` for the ASCII `@`) (`window=`), and typed into a scratch Quarry edit
/// field through `ops::key_char`'s body (`field=`). `altgr=ok`: every press claimed on de (so `hid_key_ascii` skips
/// it), Right Alt cleared from the chord modifiers on de and kept on us, AltGr+Q claimed on de and not on us.
/// `:: KEYCHARS: layout=de chars=5 window=5 field=5 altgr=ok arch=<arch> wake=ok repeat=owed -> PASS :: claimed=6/6 routed=5 ring=5` — KEYCHARSARM (SR153): both desktops; aarch64 reads the window back by ring depth (`keychars_arm`, tail); `wake=`/`repeat_byte=` bodies at the tail
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware", feature = "aarch64_el0"))))] // SR9707: the aarch64 ring router (`keychars_arm`) needs EL0
pub fn keychars_selftest() {
    #[cfg(target_arch = "x86_64")] use crate::arch::x86_64::syscall as sc; #[cfg(target_arch = "aarch64")] use keychars_arm as sc; // KEYCHARSARM (SR153): the arch's ring router
    use crate::drivers::xhci as hx;
    use crate::pal::Event;
    use crate::video::keymap::layouts::{self as kl, KbdState, RALT};
    const WANT: [char; 5] = ['ü', 'é', 'ß', '€', '@'];
    const SEQ: [(u8, u8); 6] = [(0, 0x2F), (0, 0x2E), (0, 0x08), (0, 0x2D), (RALT, 0x08), (RALT, 0x14)];
    let (Some(de), Some(us)) = (kl::index_of("de"), kl::index_of("us")) else {
        serial_println!(":: KEYCHARS: layout=missing chars=0 window=0 field=0 altgr=bad -> FAIL ::");
        return;
    };
    let count = |got: &[char]| got.iter().zip(WANT.iter()).filter(|(a, b)| a == b).count();
    let saved = kl::fixture_swap(de, false, KbdState::new().pack());
    // The presses: down, up, then every modifier released — the shape a keyboard sends.
    let none = [0u8; 6];
    let mut evs: alloc::vec::Vec<Event> = alloc::vec::Vec::new();
    let mut claimed = 0usize;
    for &(mods, u) in SEQ.iter() {
        let mut down = [0u8; 6];
        down[0] = u;
        claimed += hx::hid_layout_claim(u, mods, false).is_some() as usize;
        let mut out = [Event::None; 12];
        let n = hx::hid_layout_events(&down, &none, mods, false, &mut out);
        evs.extend_from_slice(&out[..n]);
        let n = hx::hid_layout_events(&none, &down, mods, false, &mut out);
        evs.extend_from_slice(&out[..n]);
        if mods != 0 {
            let n = hx::hid_layout_events(&none, &none, 0, false, &mut out);
            evs.extend_from_slice(&out[..n]);
        }
    }
    let typed: alloc::vec::Vec<char> = evs.iter().filter_map(|e| match *e { Event::Key(b) => Some(b as char), Event::Char(c) => Some(c), _ => None }).collect();
    let chars_n = if typed.len() == WANT.len() { count(&typed) } else { 0 };
    // AltGr: the chord modifiers and the claim on de, then on us.
    let altgr_de = hx::hid_chord_mods(RALT | 0x02) == 0x02 && hx::hid_layout_claim(0x14, RALT, false) == Some(b'@'); let repeat_byte = keychars_repeat_byte(); // KEYCHARSARM: on de, the bytes the typematic feeds hand the tracker
    let _ = kl::fixture_swap(us, false, KbdState::new().pack());
    let altgr_us = hx::hid_chord_mods(RALT) == RALT && hx::hid_layout_claim(0x14, RALT, false).is_none();
    kl::fixture_swap(saved.0, saved.1, saved.2);
    let altgr = altgr_de && altgr_us && claimed == SEQ.len();
    // The window: a fixture slot (the last private slot, +1-biased) takes the focus, the events go through the ring
    // router, the ring is read back, the focus is put back.
    let slot = crate::procslot::SLOT_ID_MAX as u64;
    let focus0 = sc::user_input_active();
    sc::user_input_set_active(slot);
    let routed = evs.iter().filter(|e| matches!(sc::user_input_route(**e), Event::Unknown)).count();
    let mut ring = [0u64; 16];
    let rn = sc::user_input_take(slot, &mut ring);
    sc::user_input_set_active(focus0);
    let win: alloc::vec::Vec<char> = ring[..rn]
        .iter()
        .filter_map(|&p| match una_abi::input_ev_type(p) {
            una_abi::INPUT_EV_CHAR => una_abi::input_ev_char(p),
            una_abi::INPUT_EV_KEY_DOWN => Some((p & 0xFF) as u8 as char),
            _ => None,
        })
        .collect();
    #[cfg(target_arch = "x86_64")] let window_n = count(&win); #[cfg(target_arch = "aarch64")] let window_n = { let _ = &win; if rn == routed { routed } else { 0 } }; // KEYCHARSARM: aarch64 has no ring read-back; queued by the real router AND the ring grew by as many
    // The kernel text field: Quarry's edit field, a scratch rename (none while a person has a field open).
    #[cfg(feature = "quarry")]
    let field: Option<alloc::string::String> = crate::video::quarry::live::ops::key_char_fixture(&typed);
    #[cfg(not(feature = "quarry"))]
    let field: Option<alloc::string::String> = None;
    let field_n = field.as_deref().map(|f| { let v: alloc::vec::Vec<char> = f.chars().collect(); if v.len() == WANT.len() { count(&v) } else { 0 } }).unwrap_or(0);
    let wake = keychars_wake(); let pass = chars_n == 5 && window_n == 5 && field_n == 5 && altgr && wake && repeat_byte; // CHARREPEAT (SR156): `repeat_byte` now also drives the tracker with a held `ü` and a held de `z` (`keychars_repeat_byte`, tail); `repeat=` is its word
    serial_println!(
        ":: KEYCHARS: layout=de chars={} window={} field={} altgr={} arch={} wake={} repeat={} -> {} :: claimed={}/{} routed={} ring={} field_state={} repeat_byte={} window_by={}",
        chars_n, window_n, field_n, if altgr { "ok" } else { "bad" }, if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" }, if wake { "ok" } else { "bad" }, keychars_repeat_word(), if pass { "PASS" } else { "FAIL" },
        claimed, SEQ.len(), routed, rn, if field.is_some() { "scratch" } else { "busy-or-absent" }, if repeat_byte { "ok" } else { "bad" }, if cfg!(target_arch = "aarch64") { "depth" } else { "payload" }
    );
}

// ══════════════ CLOCKPAINTERS (rmbp-ledger B719) — `tests clockpainters` — TAIL-APPENDED ══════════════

/// Occurrences of `needle` in `hay`, at compile time (the FATVERB source-law shape in shell.rs: one forward walk,
/// a first-byte reject, then the full compare).
const fn src_count(hay: &[u8], needle: &[u8]) -> usize {
    let (mut i, mut hits) = (0usize, 0usize);
    while i + needle.len() <= hay.len() {
        if hay[i] == needle[0] {
            let mut k = 0usize;
            while k < needle.len() && hay[i + k] == needle[k] {
                k += 1;
            }
            if k == needle.len() {
                hits += 1;
            }
        }
        i += 1;
    }
    hits
}

/// The grep-shaped leg, folded at COMPILE time (the files are read by `include_bytes!` inside a const, so no source
/// byte reaches the image): the painter files that call the clock module's UTC split themselves. Every civil print in
/// them goes through `clock::locale`; the split lives only in `clock.rs` and `clock/`.
#[allow(long_running_const_eval)]
const CLOCK_UTC_SPLITS: usize = {
    const N: &[u8] = b"civil_from_unix(";
    src_count(include_bytes!("video/menubar.rs"), N)
        + src_count(include_bytes!("video/softy/taskbar.rs"), N)
        + src_count(include_bytes!("video/quarry/live.rs"), N)
        + src_count(include_bytes!("video/statusmenu.rs"), N)
        + src_count(include_bytes!("video/softy/startmenu.rs"), N)
        + src_count(include_bytes!("shell.rs"), N)
        + src_count(include_bytes!("video/quarry/getinfo.rs"), N)
        + src_count(include_bytes!("video/notify.rs"), N)
        + src_count(include_bytes!("video/login.rs"), N)
        + src_count(include_bytes!("fs/attrfacts.rs"), N) // CIVILREST (B738): the Taken date, the Privacy dates, the
        + src_count(include_bytes!("video/settings.rs"), N) // appearance hour (whose split was the anchor's own hour,
        + src_count(include_bytes!("video/appearance.rs"), N) // counted by its spelling below)
        + src_count(include_bytes!("video/appearance.rs"), b"/ 3600) % 24")
};

/// The retired display-offset knob: named by no kernel reader and no arroyo line (compile time, as above).
#[allow(long_running_const_eval)]
const CLOCK_KNOB_SITES: usize = {
    const N: &[u8] = b"UNAOS_TZ_MIN";
    src_count(include_bytes!("clock.rs"), N) + src_count(include_bytes!("arch/x86_64/rtc.rs"), N) + src_count(include_bytes!("../../../arroyo"), N)
        + src_count(include_bytes!("../../../scripts/k8-reach.registry"), N) + src_count(include_bytes!("../../../builder/src/main.rs"), N) // CIVILREST (B738)
};

/// CLOCKPAINTERS (rmbp-ledger B719, BP-bar-17, BP-boot-18) — `tests clockpainters`: every civil painter prints through
/// `clock::locale` (`locale::PAINTERS` names them; `utc_splits_left` is the compile-time count of the clock module's
/// UTC split called from a painter file); the calendars' week starts on `system.locale.first_day` (the column of a
/// Thursday and the weekday of column 0 for mon/sun/sat, and — desktop builds — the clock menu's month glance on a
/// Saturday-first locale); the `date -s` seed is local and round-trips to UTC (Berlin summer, Los Angeles' spring gap
/// reads as standard time); and the build knob is gone. Fixture-local locales only: the live locale and the store are
/// never written.
/// `:: CLOCKPAINTERS: painters=13 utc_splits_left=0 first_day=ok knob_gone=1 -> PASS :: seed=ok` (CIVILREST B738: 13)
pub fn clockpainters_selftest() {
    use crate::clock::{locale, locale::Locale, unix_from_civil as at};
    let [mon, sun, sat] = [Some("mon"), Some("sun"), Some("sat")].map(|f| Locale::parse(None, None, f));
    // Thursday (4) and column 0, per first day.
    #[allow(unused_mut)]
    let mut first_ok = [(mon, 3usize, 1u8), (sun, 4, 0), (sat, 5, 6)].iter().all(|(l, col, wd0)| l.week_col(4) == *col && l.col_wd(0) == *wd0);
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        // 2026-10-06 09:41 UTC: the 1st is a Thursday — on a Saturday-first week it sits in column 5.
        let mut cl = alloc::vec::Vec::new();
        crate::video::statusmenu::clock_lines_in(&sat, 1_791_279_660, locale::civil_in(&sat, 1_791_279_660), &mut cl);
        let g = crate::video::statusmenu::GRID_MARK;
        let grid = cl.len() >= 5 && cl[3].as_bytes().first() == Some(&g) && &cl[3].as_bytes()[1..] == b"Sa|Su|Mo|Tu|We|Th|Fr" && &cl[4].as_bytes()[1..] == b"|||||1|2";
        if !grid { serial_println!("[clockpainters] glance got={:?}", cl.get(3..5)); }
        first_ok &= grid;
    }
    // The seed: local civil -> UTC through the zone in force at that moment.
    let be = Locale::parse(Some("Europe/Berlin"), None, None);
    let la = Locale::parse(Some("America/Los_Angeles"), None, None);
    let seeds = [
        (locale::utc_of_local_in(&be, at(2026, 7, 15, 14, 34, 0)), at(2026, 7, 15, 12, 34, 0)),
        (locale::utc_of_local_in(&be, at(2026, 1, 15, 14, 34, 0)), at(2026, 1, 15, 13, 34, 0)),
        (locale::utc_of_local_in(&la, at(2026, 3, 8, 2, 30, 0)), at(2026, 3, 8, 10, 30, 0)),
        (locale::utc_of_local_in(&Locale::DEFAULT, at(2026, 7, 15, 14, 34, 0)), at(2026, 7, 15, 14, 34, 0)),
    ];
    let seed_ok = seeds.iter().all(|(g, w)| g == w) && locale::fmt_long_in(&be, at(2026, 7, 15, 12, 34, 5)) == "2026-07-15 14:34:05 Europe/Berlin UTC+02:00";
    if !seed_ok { serial_println!("[clockpainters] seeds={:?} long={}", seeds, locale::fmt_long_in(&be, at(2026, 7, 15, 12, 34, 5))); }
    let knob_gone = CLOCK_KNOB_SITES == 0;
    let ok = locale::PAINTERS >= 8 && CLOCK_UTC_SPLITS == 0 && first_ok && knob_gone && seed_ok;
    serial_println!(
        ":: CLOCKPAINTERS: painters={} utc_splits_left={} first_day={} knob_gone={} -> {} :: seed={}",
        locale::PAINTERS, CLOCK_UTC_SPLITS, if first_ok { "ok" } else { "no" }, knob_gone as u8, if ok { "PASS" } else { "FAIL" }, if seed_ok { "ok" } else { "no" }
    );
}

/// HWREPORT (rmbp-ledger B725, BP-bar-25): `tests hwreport` — the census against the registries it reads. One waiting
/// census (`hw::census(true)`: a held USB loan or EHCI table is retried, bounded); every row carries a bus, an id, a
/// driver (a module or `none`) and a state; the rows on each bus equal that registry's own count (PCI = the boot's
/// function table, USB = the active xHCI slots + the EHCI HID endpoints, block = the SATA registry + the SD card) and
/// the registries together hold every row; an x86 machine lists at least one PCI function. One `[hw] row` per device.
fn hwreport_selftest() {
    let c = crate::hw::census(true);
    for r in &c.rows {
        serial_println!("[hw] row {}", crate::hw::line(r));
    }
    let n = c.rows.len();
    let driven = c.driven();
    let on = |b: &[&str]| c.rows.iter().filter(|r| b.contains(&r.bus)).count();
    let shaped = c.rows.iter().all(|r| !r.bus.is_empty() && !r.id.is_empty() && !r.driver.is_empty() && !r.state.is_empty() && !r.name.is_empty());
    let reg = c.reg; let (tab_ok, tab_kv, tab_tail) = hwtab_leg(n); // HWTAB (B737): the Hardware tab paints the census's rows (file tail). LINE-NEUTRAL fold, code before the comment.
    let why = if c.busy {
        Some("registry-held")
    } else if !shaped {
        Some("row-shape")
    } else if on(&["pci"]) != reg.pci {
        Some("pci-count")
    } else if on(&["usb"]) != reg.usb {
        Some("usb-count")
    } else if on(&["sata", "sd"]) != reg.block {
        Some("block-count")
    } else if reg.pci + reg.usb + reg.block + reg.other < n {
        Some("registries-short")
    } else if cfg!(target_arch = "x86_64") && reg.pci == 0 {
        Some("no-pci")
    } else {
        None
    };
    match why {
        None if tab_ok => serial_println!(":: HWREPORT: devices={} driven={} none={} rows_ok=1 {} -> PASS :: {}", n, driven, n - driven, tab_kv, tab_tail), None => serial_println!(":: HWREPORT: devices={} driven={} none={} rows_ok=1 {} -> FAIL why=tab :: {}", n, driven, n - driven, tab_kv, tab_tail), // HWTAB (B737). LINE-NEUTRAL fold
        Some(w) => serial_println!(
            ":: HWREPORT: devices={} driven={} none={} rows_ok=0 pci={}/{} usb={}/{} block={}/{} -> FAIL why={} ::",
            n, driven, n - driven, on(&["pci"]), reg.pci, on(&["usb"]), reg.usb, on(&["sata", "sd"]), reg.block, w
        ),
    }
}

// SOFTYDOTS (rmbp-ledger B721; BP-video-24, BP-video-28, BP-bar-10/12/18) — TAIL-APPENDED, so no line above moves.
// `tests softydots`, under the Softy look (switched in, the look found put back): the taskbar's tray paints the camera
// light from a synthetic stream count (the accent dot at the tray's first item; none at count 0), the disk item from a
// forced low disk (the warning dot), the pulse on a held window's tile (the pip dimmed for the beat; and a live tile
// given `wm::attention` reads it back) — all through the band's own model, layout and row painter, offscreen; then the
// lock (the loginst fixture session `una` only, autolock's credential): the band leaves the glass, the card is centred,
// the right password brings the band back. One line:
// `:: SOFTYDOTS: cam=ok disk=ok pulse=ok lock=ok -> PASS ::` (`lock=skip(<why>)` -> SKIP when the session is not the fixture's).
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn softydots_selftest() {
    use crate::video::{look, softy::taskbar, wm};
    let (pw, ph) = {
        let fb = *crate::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!(":: SOFTYDOTS: -> SKIP :: reason=no-panel");
            return;
        }
        (fb.width(), fb.height())
    };
    #[cfg(feature = "login")]
    if !crate::video::desktopbuild::built() {
        serial_println!(":: SOFTYDOTS: -> SKIP :: reason=no-desktop");
        return;
    }
    let was = look::current();
    let _ = look::set(look::Look::Softy, "tests");
    wm::composite();
    let Some(d) = taskbar::dots_probe(pw, ph) else {
        let _ = look::set(was, "tests");
        serial_println!(":: SOFTYDOTS: -> SKIP :: reason=panel-too-small {}x{}", pw, ph);
        return;
    };
    let yn = |b: bool| if b { "ok" } else { "FAIL" };
    let cam = d.cam_on == d.accent && d.cam_off != d.accent && d.cam_live;
    let disk = d.disk_on == d.warn && d.disk_off != d.warn;
    let pulse = d.pip_off == d.pip && d.pip_on != d.pip_off && d.pulse_live != Some(false);
    #[allow(unused_mut)]
    let mut lock_word: alloc::string::String = alloc::string::String::from("skip(no-login)");
    #[allow(unused_mut)]
    let mut lock_ok: Option<bool> = None;
    #[cfg(feature = "login")]
    {
        use crate::video::{crystal::login, lock};
        #[cfg(not(feature = "autolock_fixture"))] const NAME: &[u8] = b"una"; #[cfg(feature = "autolock_fixture")] let cred = autolock_fixture_cred(); #[cfg(feature = "autolock_fixture")] #[allow(non_snake_case)] let NAME: &[u8] = cred.as_ref().map_or(&b""[..], |c| &c.name[..]); // AUTOLOCK4 (B885): knob on, the pair is the card's staged fixture file (AUTOLOCK3's one reader, file tail), never a literal. LINE-NEUTRAL fold, code first.
        #[cfg(not(feature = "autolock_fixture"))] const PW: &[u8] = b"correct-horse"; #[cfg(feature = "autolock_fixture")] #[allow(non_snake_case)] let PW: &[u8] = cred.as_ref().map_or(&b""[..], |c| &c.pw[..]); // AUTOLOCK4 (B885): knob on, no password literal in this leg; `cred` zeroes it on drop.
        let mut nb = [0u8; crate::fs::users::NAME_MAX];
        let is_una = |nb: &mut [u8; crate::fs::users::NAME_MAX]| matches!(crate::fs::users::whoami(nb), Some(k) if &nb[..k] == NAME);
        if !is_una(&mut nb) {
            lock_word = alloc::string::String::from("skip(session-not-fixture-user)"); #[cfg(feature = "autolock_fixture")] { if cred.is_none() { lock_word = alloc::string::String::from("skip(fixture-credential)"); } } // AUTOLOCK4 (B885): knob on, no staged pair (NAME empty, so this arm) names its own reason after AUTOLOCK3's SKIP line.
        } else if lock::active() || login::is_open() {
            lock_word = alloc::string::String::from("skip(screen-up)");
        } else if autolock_credential(NAME, PW).is_none() { lock_word = alloc::string::String::from("skip(credential-not-fixture)"); } else { // AUTOLOCK4 (B885): AUTOLOCK2's guard (`users::verify`, the screen's one verdict) BEFORE the lock and any typing, both knob states; a human's `una` SKIPs, never locked (FLIGHT37 §7). LINE-NEUTRAL fold, code first.
            let entered = login::lock() && lock::active();
            // A pass that another core's refuses is owed, not done: up to 2 s for the band to leave.
            let t0 = crate::arch::ms();
            let mut gone = false;
            while entered && !gone && crate::arch::ms().wrapping_sub(t0) < 2_000 {
                wm::composite();
                crate::arch::sched::yield_now();
                gone = taskbar::painted_rect().is_none();
            }
            let centred = lock::card().map(|(_, (_, y, _, h))| (y + h / 2).abs_diff(ph / 2) <= 2).unwrap_or(false);
            let mut back = false;
            if entered {
                for &b in PW {
                    let _ = crate::fs::users::screen_key(b);
                }
                let _ = crate::fs::users::screen_key(b'\n');
                let t0 = crate::arch::ms();
                loop {
                    login::submit_drain();
                    if !login::submit_busy() || crate::arch::ms().wrapping_sub(t0) > 15_000 {
                        break;
                    }
                    crate::arch::sched::yield_now();
                }
                wm::composite();
                back = !lock::active() && taskbar::painted_rect() == taskbar::rect(pw, ph);
            }
            let ok = entered && gone && centred && back;
            lock_ok = Some(ok);
            lock_word = alloc::format!("{}", if ok { "ok" } else { "FAIL" });
            serial_println!("[softydots] lock entered={} taskbar_gone={} card_centred={} back={}", entered as u8, gone as u8, centred as u8, back as u8);
        }
    }
    let _ = look::set(was, "tests");
    wm::composite();
    serial_println!(
        "[softydots] cam_on={:#08x} cam_off={:#08x} accent={:#08x} disk_on={:#08x} disk_off={:#08x} warn={:#08x} pip_on={:#08x} pip_off={:#08x} pip={:#08x} cam_live={} pulse_live={}",
        d.cam_on, d.cam_off, d.accent, d.disk_on, d.disk_off, d.warn, d.pip_on, d.pip_off, d.pip, d.cam_live as u8,
        match d.pulse_live { None => "none", Some(true) => "1", Some(false) => "0" }
    );
    let verdict = match lock_ok {
        _ if !(cam && disk && pulse) => "FAIL",
        Some(true) => "PASS",
        Some(false) => "FAIL",
        None => "SKIP",
    };
    serial_println!(":: SOFTYDOTS: cam={} disk={} pulse={} lock={} -> {} ::", yn(cam), yn(disk), yn(pulse), lock_word, verdict);
}

// QUARRYVERSIONS (rmbp-ledger B732, BP-bar-14) — TAIL-APPENDED. `tests fileversions`' Quarry legs, through the face on
// THE mount (the session home on the native volume): menu — 'Previous versions…' is in the file menu right after Get
// Info; listed — a file written once then overwritten 3 times lists 3 rows in the inspector (`getinfo::open_versions`);
// restored_via_face — the oldest row's Restore (`ops::version_press`, what the button runs) makes the first contents
// current again, re-lists 4 (the replaced contents kept: a restore is itself a versioned write) and the newest version
// is those replaced contents; Open's copy (version 1, under `<home>/.Trash/.versions/`) reads back byte-equal. A home
// that is not on the native volume keeps no versions: `listed=skip restored_via_face=skip`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
#[allow(unreachable_code)]
fn fileversions_face() -> (bool, alloc::string::String) {
    #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as P};
        use crate::video::quarry::live::{getinfo, ops};
        let okf = |b: bool| if b { "ok" } else { "FAIL" };
        let t = crate::shell::vfs_mount_table();
        let home = crate::fs::trash::home_base();
        if t.stat(&home).is_err() {
            let _ = t.create(&home, NodeKind::Dir, P);
        }
        let path = format!("{}/VersionsFace.txt", home);
        let menu = ops::versions_item_probe();
        if ops::native_path(&path).is_none() {
            return (menu, format!("menu={} listed=skip restored_via_face=skip refused=skip", okf(menu)));
        }
        // FIXTURESAFE (SR10275): a VersionsFace.txt already in the home (the person's, with its versions) SKIPs the face
        // and is left as it is; before, it was deleted first. The one removed at the end is the one this run made.
        if crate::fs::fixture::taken(&t, &path) {
            return (menu, format!("menu={} listed=skip restored_via_face=skip refused=skip reason={}", okf(menu), crate::fs::fixture::taken_word(&t, &path)));
        }
        let body = |k: u8| -> alloc::vec::Vec<u8> { (0..3000u32).map(|i| k.wrapping_mul(37).wrapping_add(i as u8)).collect() };
        let made = t.create(&path, NodeKind::File, P).is_ok() && t.write(&path, 0, &body(0), P).is_ok();
        let writes = (1..=3u8).filter(|&k| t.write(&path, 0, &body(k), P).is_ok()).count();
        getinfo::open_versions(&path);
        let n = getinfo::version_count();
        let listed_ok = made && writes == 3 && n == Some(3);
        let oldest = n.and_then(|n| n.checked_sub(1)).and_then(getinfo::version_seq);
        if let Some(seq) = oldest {
            ops::version_press(&path, seq, true);
        }
        let back = t.read(&path, 0, 4096).is_ok_and(|d| d == body(0));
        let relisted = getinfo::version_count() == Some(4);
        let newest = ops::native_path(&path).and_then(|np| crate::fs::unafs::read_version(&np, 0)).is_some_and(|d| d == body(3));
        let restored = oldest.is_some() && back && relisted && newest;
        let copy = getinfo::version_seq(1).and_then(|s| ops::op_open_version(&path, s).ok());
        let open_ok = copy.as_deref().is_some_and(|c| c.starts_with(ops::versions_scratch().as_str()) && t.read(c, 0, 4096).is_ok_and(|d| d == body(2)));
        // QVBAR (B732): refused — the ONE classifier maps the crate's real refusals (VERSIONSCOMPAT's `ReadOnly`, crawl
        // B's restore guard `CorruptVolume`) to their reasons and nothing else to one; the newest row marked refused
        // reads greyed, and its Restore through `ops::version_press` (what the button runs) changes neither the
        // file's bytes nor the list (the reason is toasted, the restore not run).
        use ::unafs::fs::FileSystemError as Fse;
        let kinds = ops::restore_refusal(&Fse::ReadOnly(1 << 40)) == Some(ops::REFUSED_READONLY)
            && ops::restore_refusal(&Fse::CorruptVolume("qvbar")) == Some(ops::REFUSED_CORRUPT)
            && ops::restore_refusal(&Fse::NotFound).is_none();
        let (before, count, seq0) = (t.read(&path, 0, 4096).ok(), getinfo::version_count(), getinfo::version_seq(0));
        if let Some(s) = seq0 {
            getinfo::mark_refused(s, ops::REFUSED_CORRUPT);
            ops::version_press(&path, s, true);
        }
        let greyed = seq0.is_some_and(|s| getinfo::version_refused(s) == Some(ops::REFUSED_CORRUPT));
        let unchanged = before.is_some() && t.read(&path, 0, 4096).ok() == before && getinfo::version_count() == count;
        let refused = kinds && greyed && unchanged;
        serial_println!("[fileversions] face listed={:?} back={} relisted={} newest={} open_copy={} path={} refused_kinds={} greyed={} unchanged={}", n, back, relisted, newest, okf(open_ok), copy.as_deref().unwrap_or("-"), okf(kinds), okf(greyed), okf(unchanged));
        if let Some(c) = copy.as_deref() {
            let _ = t.unlink(c, P);
        }
        getinfo::dismiss();
        let _ = ops::op_delete(&path);
        let ok = menu && listed_ok && restored && open_ok && refused;
        return (ok, format!("menu={} listed={} restored_via_face={} refused={}", okf(menu), n.unwrap_or(0), okf(restored), okf(refused)));
    }
    (true, alloc::string::String::from("menu=- listed=- restored_via_face=- refused=-"))
}

// LOCK2 (rmbp-ledger B728, BP-video-28) — TAIL-APPENDED, so no line above moves. `tests autolock`'s two extra legs, folded
// onto its lines: while the lock is up a window is minted for a ring-3-shaped owner and presents once (the veil must
// answer `Suppressed`: it is not on the glass); after the right password the row must be CLEAN (painted by the unlock's
// own composite) within one 17 ms frame, and a present must reach the compositor again (`resumed=` is the resume pass's
// count, `lock::last_resumed`). `hole_ms` = ms from the unlock's return to the row clean (0 = clean at the first look).
// The row is closed before the table fingerprint. The minting seam (`wm::wl_fixture_mint`) is the x86 `wc` + witness
// fixture's; elsewhere the legs are `-` and fail the line (the desktop fixture runs on that lane).
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const LOCK2_OWNER: u64 = 0xD53;

/// While locked: mint the row and present it once. `(id, suppressed)`; `id` is `WIN_NONE` when nothing was minted.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn lock2_locked(entered: bool) -> (crate::video::wm::WinId, bool) {
    use crate::video::wm;
    #[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
    if entered && crate::video::lock::active() {
        let id = wm::wl_fixture_mint(LOCK2_OWNER, b"lock2");
        if id != wm::WIN_NONE {
            let sup = wm::present_outcome(id) == wm::Presented::Suppressed;
            return (id, sup);
        }
    }
    let _ = entered;
    (wm::WIN_NONE, false)
}

/// After the unlock: `(painted, hole_ms)` — the row clean within one frame and presenting again; the row closed.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn lock2_unlocked(l: (crate::video::wm::WinId, bool)) -> (bool, Option<u64>) {
    use crate::video::wm;
    let (id, suppressed) = l;
    if id == wm::WIN_NONE {
        return (false, None);
    }
    let t0 = crate::arch::ms();
    let mut hole = None;
    loop {
        let el = crate::arch::ms().wrapping_sub(t0);
        if !crate::video::lock::active() && wm::info(id).map_or(false, |i| !i.damaged) {
            hole = Some(el);
            break;
        }
        if crate::video::lock::active() || el > 17 {
            break;
        }
        crate::arch::sched::yield_now();
    }
    let again = !crate::video::lock::active() && wm::present_outcome(id) != wm::Presented::Suppressed;
    let _ = wm::close_owner(LOCK2_OWNER);
    serial_println!("[lock] fixture row={} suppressed_while_locked={} clean_ms={} presents_again={} locked={}", id, suppressed as u8, hole.map_or(-1i64, |m| m as i64), again as u8, crate::video::lock::active() as u8);
    (suppressed && hole.is_some() && again, hole)
}

// AUDIOMIX (rmbp-ledger B731) — TAIL-APPENDED. `tests audiomix`: the mixer (`audio/mixer.rs`) mixes a 440 and a 660 Hz
// source for 1 s into the sink's period stream (an offline `Mix`, the speaker untouched), read back FFT-free: zero
// crossings and peaks show both tones, a half gain and master level 8 halve the peak, mute is silence.
// `:: AUDIOMIX: sources=2 mixed=ok underruns=0 mute=ok retry=ok -> PASS|FAIL ::`; a kernel with no audio path says SKIP.
fn audiomix_selftest() {
    #[cfg(any(feature = "uvc", feature = "hda-tone"))]
    crate::audio::mixer::selftest();
    #[cfg(not(any(feature = "uvc", feature = "hda-tone")))]
    serial_println!(":: AUDIOMIX: sources=0 mixed=- underruns=0 mute=- retry=- -> SKIP reason=no-audio-path ::");
}

// STAGEWINDOW (rmbp-ledger B733, BP-boot-17, BP-bar-8) — TAIL-APPENDED, the body of `tests kelfstage`'s cut leg. THE
// promotion (`install::abimage::promote_on`) runs on a RAM directory (`RamEsp`: case-blind names, a rename onto an
// existing name refused — the FAT's rules) seeded as a passed trial whose two images SHARE one `kelf=` max, with the
// power lost after k writes (k = 0 .. done) and, when the cut write is a file write, half its bytes landed. At every
// cut the loader is modelled with its own shared fns (`abslot::decide`, the missing-file open, `kelfsha::record`,
// `kelfsha::check`, the other-slot fallback) and must read ok or unverified — never the halt; then
// `abimage::heal_on` runs with the power back and the loader must read slot A ok. keyed: another build with the
// same `kelf=` max reads stale, an appended byte stale, a byte flipped past the 4 KiB head a mismatch.

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelf_chk(rec: Option<&[u8]>, slot: u8, bytes: &[u8]) -> crate::install::abimage::kelfsha::Check {
    use crate::install::abimage::kelfsha;
    let sha = crypto_core::sha2::sha256(bytes);
    let key = kelfsha::key_of(bytes, bytes.len() as u64, &crypto_core::sha2::sha256(kelfsha::head(bytes)));
    kelfsha::check(rec, slot, &sha, key.as_ref())
}

/// The ESP's root directory in RAM, losing power after `budget` mutations (`torn`: the cut write lands half).
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
#[derive(Clone)]
struct RamEsp {
    files: alloc::vec::Vec<(alloc::string::String, alloc::vec::Vec<u8>)>,
    budget: u32,
    torn: bool,
    dead: bool,
    tore: bool,
    /// BUSYLEFT (SR10242): a name whose stat / read answers an error (a busy device) instead of its bytes.
    bad: Option<&'static str>,
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
impl RamEsp {
    fn at(&self, name: &str) -> Option<usize> {
        self.files.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))
    }
    fn file(&self, name: &str) -> Option<&[u8]> {
        self.at(name).map(|i| self.files[i].1.as_slice())
    }
    fn land(&mut self, name: &str, bytes: alloc::vec::Vec<u8>) {
        match self.at(name) {
            Some(i) => self.files[i].1 = bytes,
            None => self.files.push((alloc::string::String::from(name), bytes)),
        }
    }
    fn spend(&mut self) -> Result<(), &'static str> {
        if self.dead || self.budget == 0 {
            self.dead = true;
            return Err("power-lost");
        }
        self.budget -= 1;
        Ok(())
    }
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
impl crate::install::abimage::Esp for RamEsp {
    fn has(&mut self, name: &str) -> Result<bool, &'static str> {
        if self.bad.is_some_and(|b| b.eq_ignore_ascii_case(name)) {
            return Err("esp-unreadable");
        }
        Ok(self.at(name).is_some())
    }
    fn get(&mut self, name: &str) -> Result<Option<alloc::vec::Vec<u8>>, &'static str> {
        if self.bad.is_some_and(|b| b.eq_ignore_ascii_case(name)) {
            return Err("esp-unreadable");
        }
        let max = crate::install::abimage::kelfsha::MAX;
        Ok(self.file(name).map(|b| b[..b.len().min(max)].to_vec()))
    }
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if !self.dead && self.budget == 0 && self.torn {
            self.land(name, bytes[..bytes.len() / 2].to_vec());
            self.dead = true;
            self.tore = true;
            return Err("power-lost");
        }
        self.spend()?;
        self.land(name, bytes.to_vec());
        Ok(())
    }
    fn mv(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        let Some(i) = self.at(from) else { return Err("not-found") };
        if self.at(to).is_some() {
            return Err("exists");
        }
        self.spend()?;
        self.files[i].0 = alloc::string::String::from(to);
        Ok(())
    }
    fn rm(&mut self, name: &str) -> Result<(), &'static str> {
        let Some(i) = self.at(name) else { return Ok(()) };
        self.spend()?;
        self.files.remove(i);
        Ok(())
    }
}

/// The loader on a RAM directory: the slot it boots and the verdict, `None` = the halt (both slots Bad or absent).
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelf_loader_reads(e: &RamEsp) -> Option<(u8, crate::install::abimage::kelfsha::Check)> {
    use crate::install::abimage::kelfsha::{self, Check};
    use crate::install::abslot;
    let letter = |s: u8| if s == 0 { kelfsha::SLOT_A } else { kelfsha::SLOT_B };
    let d = abslot::decide(e.file(abslot::STAGE), e.file(abslot::SHUTDOWN));
    let first: u8 = if d.slot == abslot::Slot::Elf { 0 } else { 1 };
    let (slot, bytes) = match e.file(kelfsha::file_of(letter(first))) {
        Some(b) => (first, b),
        None => (1 - first, e.file(kelfsha::file_of(letter(1 - first)))?),
    };
    let rec = kelfsha::record(e.file(kelfsha::NAME), e.file(kelfsha::NEXT));
    let c = kelf_chk(rec, letter(slot), bytes);
    if c != Check::Bad {
        return Some((slot, c));
    }
    let other = 1 - slot;
    let c2 = kelf_chk(rec, letter(other), e.file(kelfsha::file_of(letter(other)))?);
    if c2 != Check::Bad { Some((other, c2)) } else { None }
}

/// A little-endian ELF64 of `len` bytes, one PT_LOAD (so `KELF max=` 0x300000 for every `fill`), body bytes `i ^ fill`.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelf_image(fill: u8, len: usize) -> alloc::vec::Vec<u8> {
    let mut e = alloc::vec![0u8; len];
    e[..4].copy_from_slice(crate::install::abimage::kelfsha::ELF_MAGIC);
    e[4] = 2;
    e[5] = 1;
    e[0x20..0x28].copy_from_slice(&64u64.to_le_bytes());
    e[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
    e[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
    e[64..68].copy_from_slice(&1u32.to_le_bytes());
    e[64 + 0x10..64 + 0x18].copy_from_slice(&0x20_0000u64.to_le_bytes());
    e[64 + 0x28..64 + 0x30].copy_from_slice(&0x10_0000u64.to_le_bytes());
    for (i, b) in e[120..].iter_mut().enumerate() {
        *b = (i as u8) ^ fill;
    }
    e
}

/// One keyed row through THE spelling (`kelfsha::row`).
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelf_row_of(slot: u8, img: &[u8]) -> alloc::vec::Vec<u8> {
    use crate::install::abimage::kelfsha;
    let sha = crypto_core::sha2::sha256(img);
    let Some(key) = kelfsha::key_of(img, img.len() as u64, &crypto_core::sha2::sha256(kelfsha::head(img))) else {
        return alloc::vec::Vec::new();
    };
    let mut out = [0u8; kelfsha::ROW_MAX];
    let n = kelfsha::row(&kelfsha::Row::new(sha, slot, key), &mut out);
    out[..n].to_vec()
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
struct KelfCuts {
    cuts: u32,
    halts: u32,
    healed: u32,
    keyed: bool,
    done: bool,
    /// BUSYLEFT (SR10242): an unreadable record or name stops the promotion and the heal with the directory unchanged.
    unreadable: bool,
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
impl KelfCuts {
    fn pass(&self) -> bool {
        self.done && self.cuts > 0 && self.halts == 0 && self.healed == self.cuts && self.keyed && self.unreadable
    }
}

#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelfstage_cuts() -> KelfCuts {
    use crate::install::abimage::{self, kelfsha::{self, Check}};
    use crate::install::abslot;
    let old = kelf_image(0x5a, 8192);
    let new = kelf_image(0xa5, 8192); // another build: the same `kelf=` max and size, another head
    // keyed: the same-max build never aliases; a size change is stale; a tear past the head is a mismatch.
    let rec_old = kelf_row_of(kelfsha::SLOT_A, &old);
    let mut longer = old.clone();
    longer.push(0);
    let mut torn = old.clone();
    torn[6000] ^= 1;
    let keyed = kelfsha::kelf_of(&old) == kelfsha::kelf_of(&new)
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &old) == Check::Ok
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &new) == Check::Stale
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &longer) == Check::Stale
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &torn) == Check::Bad;
    // The seed: a trial of `new` that passed — ELF=old, NEW=new, KELF.SHA {A:old, B:new}, STAGE.REC, why=trial.
    let mut r1 = [0u8; kelfsha::MAX];
    let mut r2 = [0u8; kelfsha::MAX];
    let n1 = kelfsha::with_row(&[], kelfsha::SLOT_A, Some(rec_old.as_slice()), &mut r1).unwrap_or(0);
    let n2 = kelfsha::with_row(&r1[..n1], kelfsha::SLOT_B, Some(kelf_row_of(kelfsha::SLOT_B, &new).as_slice()), &mut r2).unwrap_or(0);
    let mut sr = [0u8; abslot::REC_MAX];
    let sn = abslot::stage_record(kelfsha::kelf_of(&new).unwrap_or(0), new.len() as u64, 0, &mut sr);
    let seed = RamEsp {
        files: alloc::vec![
            (alloc::string::String::from(abslot::ELF), old.clone()),
            (alloc::string::String::from(abslot::NEW), new.clone()),
            (alloc::string::String::from(kelfsha::NAME), r2[..n2].to_vec()),
            (alloc::string::String::from(abslot::STAGE), sr[..sn].to_vec()),
            (alloc::string::String::from(abslot::SHUTDOWN), abslot::REC_TRIAL.to_vec()),
        ],
        budget: u32::MAX,
        torn: false,
        dead: false,
        tore: false,
        bad: None,
    };
    let unreadable = kelfstage_unreadable(&seed);
    let mut out = KelfCuts { cuts: 0, halts: 0, healed: 0, keyed, done: false, unreadable };
    for k in 0..32u32 {
        for tear in [false, true] {
            let mut e = seed.clone();
            e.budget = k;
            e.torn = tear;
            let r = abimage::promote_on(&mut e);
            if !e.dead {
                if tear {
                    continue; // ran to the end: the clean pass already counts it
                }
                out.done = r.is_ok();
            } else if tear && !e.tore {
                continue; // the cut fell on a rename or an unlink: nothing to tear
            }
            out.cuts += 1;
            let v = kelf_loader_reads(&e);
            out.halts += v.is_none() as u32;
            let mut h = e.clone();
            h.budget = u32::MAX;
            h.dead = false;
            h.torn = false;
            let hv = abimage::heal_on(&mut h).ok().and_then(|_| kelf_loader_reads(&h));
            let healed = hv == Some((0, Check::Ok));
            out.healed += healed as u32;
            let say = |v: Option<(u8, Check)>| match v {
                None => alloc::string::String::from("HALT"),
                Some((s, c)) => alloc::format!("{}:{}", if s == 0 { "A" } else { "B" }, c.why_word()),
            };
            serial_println!("[kelfstage] cut writes={} torn={} loader={} healed={} -> {}", k, tear as u8, say(v), say(hv), if v.is_some() && healed { "ok" } else { "WRONG" });
        }
        if out.done {
            break;
        }
    }
    out
}

// HWTAB (rmbp-ledger B737, BP-video-32, BP-bar-25) — TAIL-APPENDED, so no line above moves. `tests hwreport`'s tab
// leg: the Settings Hardware tab (`settings::HW_TAB`) painted offscreen page by page paints one inked line per census
// row (`rows_painted` == the rows `hw::last` holds == the fixture's census), and a press on a line resolves back to
// that row with its note (`No driver yet — tell us: <bus> <id>` for a `none` driver). A build without the Settings
// window (no desktop family) has no tab: the leg reads `tab=- rows_painted=-` and does not fail the census line.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn hwtab_leg(n: usize) -> (bool, alloc::string::String, alloc::string::String) {
    let (tab, listed, painted, press, note) = crate::video::settings::hwtab_probe();
    let (clip, report) = hwtab2_leg(); let ok = tab == crate::video::settings::HW_TAB && listed == n && painted == listed && press && clip == "ok" && !report.starts_with("FAIL"); // HWTAB2 (B759): the clipboard and the report legs (file END). LINE-NEUTRAL fold, code before the comment.
    (ok, format!("tab={} rows_painted={}", tab, painted), format!("listed={} press={} note=\"{}\" clip={} report={}", listed, if press { "ok" } else { "bad" }, note, clip, report))
}

#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn hwtab_leg(_n: usize) -> (bool, alloc::string::String, alloc::string::String) {
    (true, alloc::string::String::from("tab=- rows_painted=-"), alloc::string::String::from("press=- (no Settings window in this build)"))
}

/// PINCHZOOM (rmbp-ledger B735) — `tests pinchzoom`: synthetic contact streams through the gesture recogniser
/// (`video::zoom::gestures::Recogniser`) and the routes' targets (not the swipe latch, so the device-service pass never
/// acts twice): (1) two contacts spreading 1000 -> 1640 sensor units lock as a pinch, step once, and
/// `zoom::set_factor_at` asks z = 2 (stepped from the user's own z when a lens is on; restored, never stored);
/// (2) two contacts stroking 800 units together lock as a scroll whose deltas sum to the stroke, never claimed;
/// (3) on three fixture windows a left three-finger swipe brings the least-recent row to the front with the focus
/// (`wm::gesture_swipe(+1)`) and a right one brings the row under the top back (`-1`).
/// `:: PINCHZOOM: pinch=ok scroll=ok swipe=ok contacts=<real|synthetic> -> PASS ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn pinchzoom_selftest() {
    use crate::video::wm;
    use crate::video::zoom::{self, gestures::{self as g, Contact, Out, Recogniser, Sample}};
    static SURF: [u32; 64] = [0; 64];
    const OWNERS: [u64; 3] = [0x735A, 0x735B, 0x735C];
    const _: () = assert!(!wm::is_kernel_owner(0x735A) && !wm::is_kernel_owner(0x735B) && !wm::is_kernel_owner(0x735C));
    let c = |id: u8, x: i32, y: i32| Some(Contact { id, x, y, touch: 400 });
    let lift = |ms: u64| Sample { n: 0, c: [None, None], ms, pressed: false, swipe_on: true };
    // (1) the pinch
    let mut r = Recogniser::new();
    let (mut steps, mut scale, mut claimed, mut scrolled) = (0i32, 0u32, true, false);
    for i in 0..=16i32 {
        let h = 500 + i * 20;
        let s = Sample { n: 2, c: [c(0, -h, 3000), c(1, h, 3000)], ms: i as u64 * 8, pressed: false, swipe_on: true };
        match r.step(&s) {
            Out::Pinch { step, scale_pct, .. } => {
                steps += step as i32;
                scale = scale_pct;
                claimed &= r.claims();
            }
            Out::Scroll { .. } => scrolled = true,
            _ => {}
        }
    }
    let _ = r.step(&lift(200));
    let (z0, f0) = zoom::want();
    let zw = zoom::stepped(z0, steps.clamp(-1, 1) as i8);
    let at = crate::video::panel_info_nonblocking().map_or((320, 240), |i| ((i.width / 2) as u32, (i.height / 2) as u32));
    zoom::set_factor_at(zw, Some(at), false);
    let z = zoom::want().0;
    zoom::set(z0, f0);
    let pinch_ok = steps == 1 && scale == 164 && claimed && !scrolled && z == zw && (z0 != 0 || z == 2);
    // (2) the scroll
    let mut r = Recogniser::new();
    let (mut sum, mut end, mut sc_claim, mut pinched) = ((0i32, 0i32), None, false, false);
    for i in 0..=20i32 {
        let y = 2000 + i * 40;
        let s = Sample { n: 2, c: [c(0, -500, y), c(1, 500, y)], ms: i as u64 * 8, pressed: false, swipe_on: true };
        match r.step(&s) {
            Out::Scroll { dx, dy } => sum = (sum.0 + dx, sum.1 + dy),
            Out::Pinch { .. } => pinched = true,
            _ => {}
        }
        sc_claim |= r.claims();
    }
    if let Out::ScrollEnd { dx, dy, .. } = r.step(&lift(200)) {
        end = Some((dx, dy));
    }
    let scroll_ok = sum == (0, 800) && end == Some((0, 800)) && !sc_claim && !pinched;
    // (3) the swipe
    let stream = |r: &mut Recogniser, dx: i32| -> (i8, u32, bool) {
        let (mut dir, mut fired, mut claim) = (0i8, 0u32, true);
        for i in 0..=16i32 {
            let x = 2000 + i * dx;
            let s = Sample { n: 3, c: [c(0, x, 3000), c(1, x + 900, 3100)], ms: i as u64 * 8, pressed: false, swipe_on: true };
            if let Out::Swipe { dir: d, .. } = r.step(&s) {
                dir = d;
                fired += 1;
            }
            claim &= r.claims();
        }
        let _ = r.step(&lift(300));
        (dir, fired, claim)
    };
    let surf = &raw const SURF as usize;
    let len = core::mem::size_of_val(&SURF);
    let saved = wm::focus_asid();
    let ring = crate::arch::x86_64::syscall::user_input_active();
    let mut ids = [wm::WIN_NONE; 3];
    for (i, o) in OWNERS.iter().enumerate() {
        ids[i] = wm::create(*o, surf, len, 8, 8, 32, b"pz-swipe");
    }
    let swipe = if ids.contains(&wm::WIN_NONE) {
        "skip"
    } else {
        let mut r = Recogniser::new();
        let (d1, n1, c1) = stream(&mut r, -100);
        let mut o0 = alloc::vec::Vec::new();
        let n0 = wm::cycle_order(&mut o0);
        let want1 = if n0 >= 2 { o0[n0 - 1] } else { wm::WIN_NONE };
        let got1 = if d1 != 0 { wm::gesture_swipe(d1) } else { None };
        let mut o1 = alloc::vec::Vec::new();
        let m1 = wm::cycle_order(&mut o1);
        let next_ok = d1 == 1 && n1 == 1 && c1 && got1 == Some(want1) && m1 >= 2 && o1[0] == want1 && wm::wl_focused().map(|f| f.0) == Some(want1);
        let want2 = if m1 >= 2 { o1[1] } else { wm::WIN_NONE };
        let (d2, n2, c2) = stream(&mut r, 100);
        let got2 = if d2 != 0 { wm::gesture_swipe(d2) } else { None };
        let mut o2 = alloc::vec::Vec::new();
        let m2 = wm::cycle_order(&mut o2);
        let prev_ok = d2 == -1 && n2 == 1 && c2 && got2 == Some(want2) && m2 >= 1 && o2[0] == want2 && wm::wl_focused().map(|f| f.0) == Some(want2);
        serial_println!("[input] pinchzoom swipe windows={} next={}->{} prev={}->{}", n0, want1, next_ok as u8, want2, prev_ok as u8);
        if next_ok && prev_ok { "ok" } else { "bad" }
    };
    for o in OWNERS {
        wm::close_owner(o);
    }
    crate::arch::x86_64::syscall::user_input_set_active(ring);
    wm::focus_changed(saved);
    let contacts = if g::real_samples() > 0 { "real" } else { "synthetic" };
    let ok = |b: bool| if b { "ok" } else { "bad" };
    let verdict = if swipe == "skip" { "SKIP" } else if pinch_ok && scroll_ok && swipe == "ok" { "PASS" } else { "FAIL" };
    serial_println!(
        ":: PINCHZOOM: pinch={} scroll={} swipe={} contacts={} -> {} :: z={} steps={} scale={}.{:02} scroll_dy={} end={:?}",
        ok(pinch_ok), ok(scroll_ok), swipe, contacts, verdict, z, steps, scale / 100, scale % 100, sum.1, end
    );
}

// GRANTNAMES (rmbp-ledger B742, BP-security-17, BP-net-12, BP-bar-12) — TAIL-APPENDED. `tests netgrant`'s x86 legs, called
// from the x86 body above (folded, line count kept). `named`: the ask on the glass reads `dst=<name>(<ip:port>)` for the
// ip SYS_RESOLVE answered, and Settings > Privacy's net row reads `<name> (<ip>)`. `revoke_run`: with Always kept AND this
// run's allow row present (the Always leg's answer), Privacy's Revoke (`apptrust::net_revoked`, then `prefs::revoke`, the
// order `settings::privacy_service` runs them) drops the run row, so the same run's next connect ASKS (`-EINPROGRESS`, one
// more ask) instead of passing on the stale row; the ask is answered Never and `net_forget` clears it after.
// `:: NETGRANT: asked=1 denied_pkts=0 allowed=1 persisted=1 named=1 -> PASS :: … revoke_run=1 …`.
#[cfg(all(feature = "netring3", feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
fn netgrant_named(dst: &str, app: &str, name: &str, ip: [u8; 4], port: u16) -> bool {
    let ask = alloc::format!("{}({}.{}.{}.{}:{})", name, ip[0], ip[1], ip[2], ip[3], port);
    let row = alloc::format!("{} ({}.{}.{}.{})", name, ip[0], ip[1], ip[2], ip[3]);
    dst == ask && crate::fs::apptrust::net_row(app).1.as_deref() == Some(row.as_str())
}

#[cfg(all(feature = "netring3", feature = "smolnet", feature = "wc", target_arch = "x86_64"))]
fn netgrant_revoke_run(connect: &dyn Fn(u64) -> i64, key: &str, run: u64) -> bool {
    use crate::video::dialog::{self, Answer};
    let dropped = crate::fs::apptrust::net_revoked(key);
    let revoked = crate::prefs::revoke(key);
    let a = crate::fs::apptrust::net_asks();
    let r = connect(run);
    let asked = crate::fs::apptrust::net_asks() - a;
    dialog::open_now();
    dialog::answer(Answer::Default); // Never; the fixture's `net_forget` revokes it
    serial_println!("[netgrant] fixture revoke_run dropped={} revoked={} r={} asked={}", dropped, revoked as u8, r, asked);
    dropped >= 1 && revoked && r == -115 && asked == 1
}

// ══════════════ HELPSEARCH (rmbp-ledger B729; BP-bar-2/3, research C §8) — TAIL-APPENDED ══════════════
// `tests helpsearch`: the ONE help index the builder packed from `docs/help/` (`HELP.IDX`), read by `help::index`, and
// the three sources the Launcher shows together — 'disk full' finds the page `disk-full` first, 'time zone' finds the
// Settings row that edits `system.locale.tz` first, 'ptp' finds the `ptp` verb first. Then every "Open the setting"
// key any page names is on a Settings row (`unrowed=0`), and the Help window opens `date-time` with its three links
// and closes (`open=skip(no-panel)` headless). Registered beside `undomove` on the desktop block.
// `:: HELPSEARCH: pages=<n> hits=3/3 open=ok -> PASS ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn helpsearch_selftest() {
    use crate::help::{index, window};
    index::retry();
    let loaded = index::ensure_loaded();
    let (pages, words, bytes) = index::with(|ix| (ix.pages.len(), ix.words.len(), ix.bytes)).unwrap_or((0, 0, 0));
    let page_top = index::with(|ix| ix.search_pages("disk full").first().map(|(p, _)| ix.pages[*p].slug.clone())).flatten().unwrap_or_default();
    let row_top = window::search_rows("time zone").first().map(|(i, _)| crate::video::settings::MAP[*i]);
    let verb_top = index::search_verbs("ptp").first().map(|(i, _)| crate::help::DOCS[*i].name).unwrap_or("");
    let page_hit = page_top == "disk-full";
    let row_hit = row_top.map(|r| r.keys.first().copied() == Some("locale.tz")).unwrap_or(false);
    let verb_hit = verb_top == "ptp";
    let hits = page_hit as u8 + row_hit as u8 + verb_hit as u8;
    let (links, unrowed) = index::with(|ix| {
        let mut n = 0usize;
        let mut bad = 0usize;
        for p in &ix.pages {
            for k in &p.keys {
                n += 1;
                if window::row_label(k).is_none() {
                    bad += 1;
                    serial_println!("[help] fixture unrowed page={} key=system.{}", p.slug, k);
                }
            }
        }
        (n, bad)
    })
    .unwrap_or((0, 0));
    let open = if !loaded {
        "skip(no-index)"
    } else {
        match window::open_page("date-time") {
            Ok(_) => {
                let ok = window::is_open() && window::shown() == "date-time" && window::links_shown() == 3;
                window::close();
                if ok && !window::is_open() { "ok" } else { "FAIL" }
            }
            Err(e) if e == "panel busy" || e == "geometry unavailable" || e == "window below floor" => "skip(no-panel)",
            Err(e) => {
                serial_println!("[help] fixture open refused reason={}", e);
                "FAIL"
            }
        }
    };
    serial_println!(
        "[help] fixture words={} bytes={} disk_full={} time_zone={} ptp={} links={} unrowed={}",
        words, bytes, if page_top.is_empty() { "-" } else { page_top.as_str() }, row_top.map(|r| r.label).unwrap_or("-"), if verb_top.is_empty() { "-" } else { verb_top }, links, unrowed
    );
    let ok = loaded && pages > 0 && hits == 3 && unrowed == 0 && open != "FAIL";
    serial_println!(":: HELPSEARCH: pages={} hits={}/3 open={} -> {} ::", pages, hits, open, if ok { "PASS" } else { "FAIL" });
}

// ══════════════ FILESEARCH (rmbp-ledger B741, BP-video-36, BP-storage-27) — `tests filesearch` — TAIL-APPENDED ══════════════
/// The Launcher's Files engine (`video::launcher::filesearch::answer`, the SAME function the field runs per keystroke)
/// over a RAM UnaFS volume (formatted here, never the user's disk): 10 000 names in 100 folders of 100 (FILESEARCH2
/// B745: a SPARSE RAM device — only the blocks written non-zero are held, so the volume costs its metadata, not its
/// 256 MiB span; was 2000 names on a 32 MiB `MemDevice`), each
/// created by `create_files_batch` with its `una:type` (and a photo's `media:taken`) in the same transaction, so the
/// name index and the facts are the core's own (NAMEINDEXTX B680). Three name queries — `beach` (one exact, two leaf
/// prefixes, two word prefixes, in that order), `img_0` (~250 prefix hits at any index size, cut to 20), `qqq` (none); the recent-first
/// rule through the opener's own `push_recent` (40 pushes keep 32, a recent name leads its rank and never crosses a
/// rank); the filters on the stored facts (`beach kind:photo` = 3, `kind:pdf` alone = 20 PDF rows via the attribute
/// catalog, `img taken:2026` and `taken:2026` alone = 20 rows all taken in 2026). `ms` = the slowest of the three
/// name queries (whole ms; `us` on the detail line); `under=1` = the slowest name query is within the 2 ms budget, a
/// VERDICT leg (FILESEARCH2). The reveal (Shift-Return) is the Launcher's own `pick` on the first file the root's walk
/// finds: `[search] reveal path= folder= -> shown=1 selected=1` (`reveal=ok`; `skip` when Quarry declines or is absent;
/// shown without the selection FAILS).
/// FSEARCHICONS (B760): `icons=` is [`filesearch_icons`] (tail) — the type cache leg.
/// `:: FILESEARCH: index=10000 hits_ok=3 recent=ok kind=ok ms=<n> under=1 icons=ok -> PASS ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "unafs"))]
fn filesearch_selftest() {
    use crate::video::launcher::filesearch as fsr;
    use ::unafs::storage::Error as DevError;
    use ::unafs::{AttributeValue, BatchFile, BlockDevice, UnaFS, BLOCK_SIZE};
    use alloc::collections::BTreeMap;
    use alloc::string::String;
    use alloc::vec::Vec;
    const DIRS: usize = 100;
    const PER: usize = 100;
    const BLOCKS: u64 = 65536;
    /// Blocks the sparse device may hold (64 MiB): past it a write is refused, never an abort.
    const HELD_MAX: usize = 16384;
    /// FILESEARCH2 (B745): a RAM device that keeps only the blocks written non-zero; an unwritten (or re-zeroed) block
    /// reads as zeros, which is what a formatted span reads as.
    struct Sparse {
        map: BTreeMap<u64, Vec<u8>>,
    }
    impl BlockDevice for Sparse {
        fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), DevError> {
            if buf.len() as u64 != BLOCK_SIZE {
                return Err(DevError::BadBlockSize(buf.len(), BLOCK_SIZE));
            }
            if id >= BLOCKS {
                return Err(DevError::OutOfBounds(id));
            }
            match self.map.get(&id) {
                Some(b) => buf.copy_from_slice(b),
                None => buf.fill(0),
            }
            Ok(())
        }
        fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), DevError> {
            if buf.len() as u64 != BLOCK_SIZE {
                return Err(DevError::BadBlockSize(buf.len(), BLOCK_SIZE));
            }
            if id >= BLOCKS {
                return Err(DevError::OutOfBounds(id));
            }
            if buf.iter().all(|&b| b == 0) {
                self.map.remove(&id);
                return Ok(());
            }
            if let Some(b) = self.map.get_mut(&id) {
                b.copy_from_slice(buf);
                return Ok(());
            }
            let mut b: Vec<u8> = Vec::new();
            if self.map.len() >= HELD_MAX || b.try_reserve_exact(BLOCK_SIZE as usize).is_err() {
                return Err(DevError::AllocRefused(BLOCK_SIZE));
            }
            b.extend_from_slice(buf);
            self.map.insert(id, b);
            Ok(())
        }
        fn block_count(&self) -> u64 {
            BLOCKS
        }
        fn flush(&mut self) -> Result<(), DevError> {
            Ok(())
        }
    }
    let fail = |why: &str| serial_println!(":: FILESEARCH: index=0 hits_ok=0 recent=FAIL kind=FAIL ms=0 under=0 icons=FAIL -> FAIL :: reason={} ::", why);
    let mut fs = match UnaFS::format(Sparse { map: BTreeMap::new() }, 0) {
        Ok(f) => f,
        Err(_) => return fail("format"),
    };
    let (y2025, y2026) = (fsr::year_start(2025) + 150 * 86400, fsr::year_start(2026) + 150 * 86400);
    // Name i: the five beach names first, then IMG_/report-/notes_/song by i % 4.
    let spec = |i: usize| -> (String, &'static str, Option<i64>) {
        match i {
            0 => (String::from("Beach"), "text/plain", None),
            1 => (String::from("beach-day.jpg"), "image/jpeg", Some(y2026)),
            2 => (String::from("beachball.png"), "image/png", Some(y2025)),
            3 => (String::from("summer_beach.jpg"), "image/jpeg", Some(y2026)),
            4 => (String::from("old beach.pdf"), "application/pdf", None),
            _ => match i % 4 {
                0 => (format!("IMG_{:04}.jpg", i), "image/jpeg", Some(if i % 8 == 0 { y2026 } else { y2025 })),
                1 => (format!("report-{:04}.pdf", i), "application/pdf", None),
                2 => (format!("notes_{:04}.txt", i), "text/plain", None),
                _ => (format!("song {:04}.mp3", i), "audio/mpeg", None),
            },
        }
    };
    let t_build = crate::arch::ms();
    let root = fs.superblock().root_inode;
    let mut index = 0usize;
    for d in 0..DIRS {
        let Ok(dir) = fs.mkdir(root, format!("d{:02}", d)) else { return fail("mkdir") };
        let batch: Vec<BatchFile> = (d * PER..(d + 1) * PER)
            .map(|i| {
                let (name, mime, taken) = spec(i);
                let mut attributes = BTreeMap::new();
                attributes.insert(String::from(una_abi::attr_keys::TYPE), AttributeValue::String(String::from(mime)));
                if let Some(t) = taken {
                    attributes.insert(String::from(una_abi::attr_keys::MEDIA_TAKEN), AttributeValue::Int(t));
                }
                BatchFile { name, data: Vec::new(), attributes }
            })
            .collect();
        match fs.create_files_batch(dir, batch) {
            Ok(ids) => index += ids.len(),
            Err(_) => return fail("create"),
        }
    }
    let build_ms = crate::arch::ms().saturating_sub(t_build);
    let held_kb = fs.device().map.len() * (BLOCK_SIZE as usize / 1024);
    let ask = |fs: &mut UnaFS<Sparse>, q: &str, recent: &[String]| -> (Vec<fsr::Row>, u64) {
        let t0 = crate::hidstall::now_us();
        let rows = match fsr::answer(fs, &fsr::parse(q), recent) {
            Ok(Some(a)) => a.rows,
            _ => Vec::new(),
        };
        (rows, crate::hidstall::now_us().saturating_sub(t0))
    };
    let leaves = |rows: &[fsr::Row]| rows.iter().map(|r| String::from(r.leaf())).collect::<Vec<String>>();
    // The three name queries.
    let (r1, us1) = ask(&mut fs, "beach", &[]);
    let (r2, us2) = ask(&mut fs, "img_0", &[]);
    let (r3, us3) = ask(&mut fs, "qqq", &[]);
    let tiers1: Vec<u8> = r1.iter().map(|r| r.tier).collect();
    let q1 = tiers1 == [0, 1, 1, 2, 2] && r1[0].leaf() == "Beach" && r1[0].folder() == "/d00";
    let q2 = r2.len() == fsr::ROWS_MAX && r2.iter().all(|r| r.tier == 1 && r.leaf().starts_with("IMG_0") && r.mime == "image/jpeg");
    let q3 = r3.is_empty();
    let hits_ok = q1 as u32 + q2 as u32 + q3 as u32;
    // The recent-first rule, through the opener's own list rule.
    let mut recent: Vec<String> = Vec::new();
    for i in 0..40 {
        fsr::push_recent(&mut recent, &format!("/d19/filler-{}", i));
    }
    fsr::push_recent(&mut recent, "/d00/beachball.png");
    fsr::push_recent(&mut recent, "/d00/summer_beach.jpg");
    let (rr, _) = ask(&mut fs, "beach", &recent);
    let lr = leaves(&rr);
    let recent_ok = recent.len() == fsr::RECENT_MAX
        && recent[0] == "/d00/summer_beach.jpg"
        && lr.len() == 5
        && lr[0] == "Beach"
        && lr[1] == "beachball.png"
        && lr[3] == "summer_beach.jpg";
    // The filters on the stored facts.
    let tk = crate::hidstall::now_us();
    let (k1, _) = ask(&mut fs, "beach kind:photo", &[]);
    let (k2, _) = ask(&mut fs, "kind:pdf", &[]);
    let (k3, _) = ask(&mut fs, "img taken:2026", &[]);
    let (k4, _) = ask(&mut fs, "taken:2026", &[]);
    let kind_us = crate::hidstall::now_us().saturating_sub(tk);
    let n_of = |leaf: &str| leaf.get(4..8).and_then(|n| n.parse::<usize>().ok());
    let l1 = leaves(&k1);
    let kind1 = l1.len() == 3 && ["beach-day.jpg", "beachball.png", "summer_beach.jpg"].iter().all(|w| l1.iter().any(|l| l == w));
    let kind2 = k2.len() == fsr::ROWS_MAX && k2.iter().all(|r| r.mime == "application/pdf" && r.tier == 3);
    let kind3 = k3.len() == fsr::ROWS_MAX && k3.iter().all(|r| r.leaf().starts_with("IMG_") && n_of(r.leaf()).is_some_and(|n| n % 8 == 0));
    let kind4 = k4.len() == fsr::ROWS_MAX && k4.iter().all(|r| r.mime == "image/jpeg" && (r.leaf().ends_with("beach-day.jpg") || r.leaf().ends_with("summer_beach.jpg") || n_of(r.leaf()).is_some_and(|n| n % 8 == 0)));
    let kind_ok = kind1 && kind2 && kind3 && kind4;
    let worst_us = us1.max(us2).max(us3);
    let ms = worst_us / 1000;
    let under = worst_us <= fsr::BUDGET_MS * 1000;
    // The reveal (FILESEARCH2 M1): the Launcher's own pick, Shift latched, on the first file the root's walk finds.
    #[allow(unused_mut)]
    let mut reveal = "skip";
    #[cfg(feature = "quarry")]
    {
        let was_open = crate::video::quarry::is_open();
        let snap = crate::fs::search::snapshot(256);
        if let Some(h) = snap.hits.iter().find(|h| !h.dir) {
            fsr::latch_reveal(true);
            let said = fsr::pick(&h.path, false).unwrap_or_default();
            reveal = if said.contains("shown=1 selected=1") { "ok" } else if said.contains("shown=1") { "FAIL" } else { "skip" };
            if !was_open {
                crate::video::quarry::close();
            }
        }
    }
    let (icons, icons_detail) = filesearch_icons(&mut fs); // FSEARCHICONS (B760)
    serial_println!(
        "[filesearch] detail build_ms={} blocks={} held_kb={} q_us={}/{}/{} kind_us={} budget_ms={} under={} reveal={} q1={} q2={} q3={} kinds={}{}{}{} {} beach={:?}",
        build_ms, BLOCKS, held_kb, us1, us2, us3, kind_us, fsr::BUDGET_MS, under as u8, reveal,
        q1 as u8, q2 as u8, q3 as u8, kind1 as u8, kind2 as u8, kind3 as u8, kind4 as u8, icons_detail, leaves(&r1)
    );
    let ok = index == DIRS * PER && hits_ok == 3 && recent_ok && kind_ok && under && reveal != "FAIL" && icons;
    serial_println!(
        ":: FILESEARCH: index={} hits_ok={} recent={} kind={} ms={} under={} icons={} -> {} ::",
        index, hits_ok, if recent_ok { "ok" } else { "FAIL" }, if kind_ok { "ok" } else { "FAIL" }, ms, under as u8, if icons { "ok" } else { "FAIL" }, if ok { "PASS" } else { "FAIL" }
    );
}

// GEODEBACKUP (rmbp-ledger B740, BP-bar-1/14, BP-storage-28) — TAIL-APPENDED, so no line above moves. `tests geodebackup`:
// the kernel's `.geode` v1 writer and reader (`fs::geodew`) round-trip a home, in RAM. Home `a` (40 files in four
// folders; every file carries attributes — strings, ints, floats every third, a vector every seventh, a spilled 6000-byte
// blob every fifth — and every entry distinct ctime/mtime/atime) is backed up to a RAM stick; the bytes must equal an
// independent whole-record encoding in the host crate's `write_archive` order (`fmt`), and their length the walk's
// measure (`measured`); the stick restores into home `b` of a second RAM volume and every record must be equal (kind,
// bytes, the attribute set, the three times); a second restore into `b` is refused (`taken`) with nothing written; a
// one-byte-damaged archive is refused before any write; a restore into a new folder (`make`) succeeds.
// `:: GEODEBACKUP: files=40 attrs=ok times=ok restore=ok refused_taken=1 -> PASS|FAIL ::`
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
type GbRecord = (alloc::string::String, ::unafs::FileKind, u64, u64, u64, alloc::collections::BTreeMap<alloc::string::String, ::unafs::AttributeValue>, alloc::vec::Vec<u8>);

/// GEODEBACKUP: every record under inode `id` in pre-order, siblings in `ls` order — read whole, independently of the writer.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn gb_records<D: ::unafs::BlockDevice>(fs: &mut ::unafs::UnaFS<D>, id: u64, rel: &str, out: &mut alloc::vec::Vec<GbRecord>) -> Result<(), ::unafs::fs::FileSystemError> {
    use ::unafs::FileKind;
    for c in fs.ls(id)? {
        let p = if rel.is_empty() { c.name.clone() } else { alloc::format!("{}/{}", rel, c.name) };
        let ino = fs.read_inode(c.inode_id)?;
        let mut attrs = ino.attributes.clone();
        for k in ino.large_attributes.keys() {
            if let Some(v) = fs.get_attribute(c.inode_id, k)? {
                attrs.insert(k.clone(), v);
            }
        }
        let data = if ino.kind == FileKind::File && ino.size > 0 { fs.read_data(c.inode_id, 0, ino.size)? } else { alloc::vec::Vec::new() };
        out.push((p.clone(), ino.kind, ino.ctime, ino.mtime, ino.atime, attrs, data));
        if ino.kind == FileKind::Directory {
            gb_records(fs, c.inode_id, &p, out)?;
        }
    }
    Ok(())
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn geodebackup_selftest() {
    use crate::fs::geodew::{self, Bytes};
    use ::unafs::codec::{Encode, Writer};
    use ::unafs::fs::FileSystemError;
    use ::unafs::{AttributeValue as A, FileKind, MemDevice, UnaFS};
    use alloc::format;
    use alloc::vec::Vec;
    const BLOCKS: u64 = 1024;
    let (Ok(mut a), Ok(mut b)) = (UnaFS::format(MemDevice::with_blocks(BLOCKS), 0), UnaFS::format(MemDevice::with_blocks(BLOCKS), 0)) else {
        serial_println!(":: GEODEBACKUP: files=0 attrs=- times=- restore=- refused_taken=0 -> FAIL reason=format ::");
        return;
    };
    // Home a: four folders, 40 files with attributes, then the times on every entry (after every create).
    let made = (|| -> Result<(), FileSystemError> {
        let root = a.superblock().root_inode;
        let home = a.mkdir(root, "home".into())?;
        let ha = a.mkdir(home, "a".into())?;
        let docs = a.mkdir(ha, "Documents".into())?;
        let pics = a.mkdir(ha, "Pictures".into())?;
        let music = a.mkdir(ha, "Music".into())?;
        let albums = a.mkdir(music, "Albums".into())?;
        a.set_attribute(docs, "geode.view".into(), A::String("list".into()))?;
        let mut ids = alloc::vec![docs, pics, music, albums];
        let parents = [ha, docs, pics, albums];
        for i in 0..40u64 {
            let id = a.create_file(parents[(i % 4) as usize], format!("file-{:02}.dat", i))?;
            let len = if i == 13 { 200_000 } else { (i * 701) as usize };
            let data: Vec<u8> = (0..len).map(|k| (k as u64 * 31 + i) as u8).collect();
            if !data.is_empty() {
                a.write_data(id, 0, &data)?;
            }
            a.set_attribute(id, "geode.note".into(), A::String(format!("note {}", i)))?;
            a.set_attribute(id, "geode.rank".into(), A::Int(i as i64 - 20))?;
            if i % 3 == 0 {
                a.set_attribute(id, "geode.weight".into(), A::Float(i as f64 * 0.5))?;
            }
            if i % 5 == 0 {
                a.set_attribute(id, "geode.thumb".into(), A::Blob((0..6000usize).map(|k| (k + i as usize) as u8).collect()))?;
            }
            if i % 7 == 0 {
                a.set_attribute(id, "geode.vec".into(), A::Vector((0..16).map(|k| k as f32 * 0.25 + i as f32).collect()))?;
            }
            ids.push(id);
        }
        for (k, id) in ids.iter().enumerate() {
            let t = 1_600_000_000 + k as u64 * 10;
            a.set_times(*id, t, t + 1, t + 2)?;
        }
        Ok(())
    })();
    if let Err(e) = made {
        serial_println!(":: GEODEBACKUP: files=0 attrs=- times=- restore=- refused_taken=0 -> FAIL reason=populate({:?}) ::", e);
        return;
    }
    let mut want: Vec<GbRecord> = Vec::new();
    let _ = a.resolve_path("/home/a").and_then(|id| gb_records(&mut a, id, "", &mut want));
    // The reference: the host crate's write_archive over the whole records.
    let reference = {
        let mut w = Writer::new();
        w.raw(b"GEODEAR1");
        w.u32(1);
        w.u64(want.len() as u64);
        for (p, kind, c, m, t, attrs, data) in &want {
            w.str(p);
            kind.encode(&mut w);
            w.u64(*c);
            w.u64(*m);
            w.u64(*t);
            w.map(attrs);
            w.bytes(data);
        }
        let mut out = w.into_bytes();
        let sum = ::unafs::hash::hash_bytes(&out);
        out.extend_from_slice(b"GEODEEND");
        out.extend_from_slice(&sum.to_le_bytes());
        out
    };
    let measured = geodew::plan(&mut a, "/home/a").map(|p| p.archive_bytes).unwrap_or(0);
    let mut stick: Vec<u8> = Vec::new();
    let backed = geodew::backup_to(&mut a, "/home/a", &mut stick);
    let fmt = backed.is_ok() && stick == reference;
    let measured_ok = measured == stick.len() as u64;
    // Restore into home b of the second volume.
    let target = (|| -> Result<u64, FileSystemError> {
        let root = b.superblock().root_inode;
        let h = b.mkdir(root, "home".into())?;
        b.mkdir(h, "b".into())
    })();
    let r1 = if target.is_ok() { geodew::restore(&mut b, &mut Bytes(&stick), "/home/b", false, &mut |_: u32, _: u32| {}) } else { Err("target") };
    let mut got: Vec<GbRecord> = Vec::new();
    let _ = b.resolve_path("/home/b").and_then(|id| gb_records(&mut b, id, "", &mut got));
    let same_len = got.len() == want.len() && !want.is_empty();
    let restore = r1.is_ok() && same_len && got.iter().zip(want.iter()).all(|(g, w)| g.0 == w.0 && g.1 == w.1 && g.6 == w.6);
    let attrs = same_len && got.iter().zip(want.iter()).all(|(g, w)| g.5 == w.5);
    let times = same_len && got.iter().zip(want.iter()).all(|(g, w)| (g.2, g.3, g.4) == (w.2, w.3, w.4));
    let files = got.iter().filter(|g| g.1 == FileKind::File).count();
    // A second restore into b: every top-level name is taken; nothing written.
    let r2 = geodew::restore(&mut b, &mut Bytes(&stick), "/home/b", false, &mut |_: u32, _: u32| {});
    let mut after: Vec<GbRecord> = Vec::new();
    let _ = b.resolve_path("/home/b").and_then(|id| gb_records(&mut b, id, "", &mut after));
    let refused_taken = (r2 == Err("taken") && after.len() == got.len()) as u32;
    // A damaged archive (one data byte flipped) is refused before anything is written (its folder is not made).
    let mut bad = stick.clone();
    let mid = bad.len() / 2;
    if let Some(x) = bad.get_mut(mid) {
        *x ^= 0x40;
    }
    let r3 = geodew::restore(&mut b, &mut Bytes(&bad), "/home/c", true, &mut |_: u32, _: u32| {});
    let corrupt = r3.is_err() && b.resolve_path("/home/c").is_err();
    // A restore into a new folder.
    let r4 = geodew::restore(&mut b, &mut Bytes(&stick), "/home/d", true, &mut |_: u32, _: u32| {});
    let make = r4.is_ok_and(|r| r.files == 40);
    serial_println!(
        "[geodebackup] archive_bytes={} measured={} fmt={} restored={:?} corrupt={} make={} fsck={}",
        stick.len(), if measured_ok { "ok" } else { "FAIL" }, if fmt { "ok" } else { "FAIL" }, r1.map(|r| (r.files, r.dirs, r.attrs, r.bytes)),
        match r3 { Err(w) => w, Ok(_) => "ACCEPTED" }, if make { "ok" } else { "FAIL" },
        if b.fsck(false).is_ok_and(|r| r.is_clean()) { "clean" } else { "FAIL" }
    );
    let pass = files == 40 && attrs && times && restore && refused_taken == 1 && fmt && measured_ok && corrupt && make;
    serial_println!(
        ":: GEODEBACKUP: files={} attrs={} times={} restore={} refused_taken={} -> {} ::",
        files, if attrs { "ok" } else { "FAIL" }, if times { "ok" } else { "FAIL" }, if restore { "ok" } else { "FAIL" }, refused_taken,
        if pass { "PASS" } else { "FAIL" }
    );
}

// MICRING3 (rmbp-ledger B736, BP-audio-12) — TAIL-APPENDED. `tests micring3`: the microphone from ring 3 — the fixture
// program `APPS/MICRING3.ELF` (`unaos/crates/user-micring3`) speaks the three bus verbs (una-abi's MICRING3 block) from
// three runs: (1) `micring3` OPENs — the grant is asked once, the ask answered Allow (its default) — READs 100 ms and
// CLOSEs; (2) `micring3 hold` OPENs (the kept grant: no ask) and READs until Settings > Privacy's Revoke, driven in the
// tab's order (`fs::apptrust::mic_revoked`, then `prefs::revoke`), closes its source and the pipe goes idle on the
// driver's service pass; (3) `micring3 exit` OPENs and exits without CLOSE — the terminate edge closes it.
// `:: MICRING3: asked=1 opened=1 read_bytes=<n> revoked=closed terminate=closed -> PASS|SKIP|FAIL ::` (SKIP with the
// reason when the image stages no fixture, or no microphone has a capture alternate — QEMU's `usb-audio`).
fn micring3_selftest() {
    #[cfg(all(feature = "uac", target_arch = "x86_64", feature = "wc"))]
    {
        use crate::arch::syscall::BgPoll;
        use crate::video::dialog::{self, Answer};
        const PATH: &str = "/apps/MICRING3.ELF"; let kat = crate::drivers::usb::uac::cursor_kats(); // MICCURSOR (B871): the cursor KAT first, so a SKIP image still runs it
        const APP: &str = "micring3";
        const ASKED: usize = 0;
        const OPENED: usize = 1;
        const READ: usize = 2;
        const REVOKED: usize = 3;
        const TERM: usize = 4;
        const CLOSED: usize = 5;
        const NODEV: usize = 6;
        let skip = |why: &str| serial_println!(":: MICRING3: asked=- opened=- read_bytes=- revoked=- terminate=- -> {} :: reason={} cursor_kat={} ::", if kat { "SKIP" } else { "FAIL" }, why, if kat { "ok" } else { "FAIL" });
        if dialog::is_up() {
            return skip("dialog-up");
        }
        let mt = crate::shell::vfs_mount_table();
        let full = crate::shell::vfs_path(PATH);
        let Ok(st) = mt.stat(&full) else { return skip("no-fixture (the image stages no APPS/MICRING3.ELF)") };
        let bytes = match mt.read(&full, 0, st.size as usize) {
            Ok(b) if b.len() as u64 == st.size => b,
            _ => return skip("fixture-read"),
        };
        let key = crate::prefs::decision_key(crate::fs::apptrust::MIC_DOMAIN, APP);
        let forget = || {
            if crate::prefs::decisions().iter().any(|d| d.key == key) {
                let _ = crate::prefs::revoke(&key);
            }
        };
        let wait = |ms: u64, f: &dyn Fn() -> bool| -> bool {
            let dl = crate::arch::ticks() + ms;
            while crate::arch::ticks() < dl {
                if f() {
                    return true;
                }
                crate::arch::sched::yield_now();
            }
            f()
        };
        // A run to its end: `Some(status)` when it exited by itself in 8 s (else it is killed); always reaped.
        let finish = |pid: u64, slot: u64| -> Option<i32> {
            wait(8_000, &|| !matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running));
            let st = match crate::arch::syscall::bg_poll(pid, false) {
                BgPoll::Exited(s) => Some(s),
                BgPoll::Running => {
                    let _ = crate::arch::syscall::bg_kill(pid, slot);
                    None
                }
                _ => None,
            };
            let _ = crate::arch::syscall::bg_poll(pid, true);
            st
        };
        let idle = || wait(1_500, &|| crate::drivers::usb::uac::capture_armed() == 0);
        forget();
        let was = dialog::headless(true);
        let c0 = crate::audio::ring3_counts();
        let d = |i: usize| crate::audio::ring3_counts()[i] - c0[i];

        // (1) read: asked once, Allow, 100 ms, CLOSE.
        let r1 = match crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[APP]) {
            Ok((pid, slot, _)) => {
                if wait(3_000, &|| d(ASKED) > 0 || d(NODEV) > 0 || !matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running)) && d(ASKED) > 0 {
                    dialog::open_now();
                    dialog::answer(Answer::Default); // Allow, the ask's default: kept in Principia
                }
                finish(pid, slot)
            }
            Err(why) => {
                serial_println!("[micring3] run=read refused={}", why);
                None
            }
        };
        let (asked, opened, read_bytes, closed) = (d(ASKED), d(OPENED), d(READ), d(CLOSED));
        let idle1 = idle();
        serial_println!("[micring3] run=read status={:?} asked={} opened={} read_bytes={} closed={} idle={}", r1, asked, opened, read_bytes, closed, idle1 as u8);
        if d(NODEV) > 0 && opened == 0 {
            forget();
            dialog::headless(was);
            serial_println!(":: MICRING3: asked={} opened=0 read_bytes=0 revoked=- terminate=- -> {} :: reason=no-capture-device (QEMU's usb-audio has no capture alternate) cursor_kat={} ::", asked, if kat { "SKIP" } else { "FAIL" }, if kat { "ok" } else { "FAIL" });
            return;
        }

        // (2) hold: the kept grant opens unasked; the Privacy tab's Revoke closes it within one service pass.
        let o2 = d(OPENED);
        let mut revoked_ok = false;
        let mut rv_ms = u64::MAX;
        let mut after_revoke = "-"; // AUDIOCAPTURE (B851): the word READ answered once revoked (`eperm` = -EPERM seen)
        match crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[APP, "hold"]) {
            Ok((pid, slot, _)) => {
                if wait(3_000, &|| crate::audio::ring3_open(slot as usize) != 0) {
                    let t0 = crate::arch::ms();
                    crate::fs::apptrust::mic_revoked(&key); // the tab's order: the hook BEFORE the store write
                    let dropped = crate::prefs::revoke(&key);
                    let shut = crate::audio::ring3_open(slot as usize) == 0 && d(REVOKED) == 1;
                    let idle2 = idle();
                    rv_ms = crate::arch::ms().wrapping_sub(t0);
                    let st = finish(pid, slot);
                    let saw = st.is_some_and(|s| s & (1 << 22) != 0);
                    if saw {
                        after_revoke = "eperm";
                    }
                    revoked_ok = dropped && shut && idle2 && saw;
                    serial_println!("[micring3] run=hold status={:?} store_revoked={} source_closed={} idle={} program_saw_eperm={} ms={}", st, dropped as u8, shut as u8, idle2 as u8, saw as u8, rv_ms);
                } else {
                    let st = finish(pid, slot);
                    serial_println!("[micring3] run=hold status={:?} opened={} (no source in 3 s)", st, d(OPENED) - o2);
                }
            }
            Err(why) => serial_println!("[micring3] run=hold refused={}", why),
        }

        // (3) exit: granted again (a second Allow), opened, ended without CLOSE — the terminate edge closes it.
        crate::prefs::decide(crate::fs::apptrust::MIC_DOMAIN, APP, "-", "allow");
        let mut term_ok = false;
        match crate::arch::syscall::spawn_user_image_bg_argv(&bytes, &[APP, "exit"]) {
            Ok((pid, slot, _)) => {
                let st = finish(pid, slot);
                let edge = wait(2_000, &|| d(TERM) >= 1);
                let idle3 = idle();
                term_ok = edge && d(TERM) == 1 && crate::audio::ring3_open(slot as usize) == 0 && idle3;
                serial_println!("[micring3] run=exit status={:?} term_closed={} idle={}", st, d(TERM), idle3 as u8);
            }
            Err(why) => serial_println!("[micring3] run=exit refused={}", why),
        }
        let two = micring3_two(&bytes, &key, &wait, &finish, &idle); forget(); // MICCURSOR (B871): (4) two readers, each every frame; one Revoke closes both (file tail)
        dialog::headless(was);
        let pass = asked == 1 && opened == 1 && read_bytes > 0 && closed == 1 && idle1 && revoked_ok && term_ok && d(ASKED) == 1 && two.ok && kat;
        serial_println!(
            ":: MICRING3: asked={} opened={} read_bytes={} revoked={} terminate={} -> {} :: revoke_ms={} opens={} after_revoke={} readers={} frames_a={} frames_b={} split={} cursor_kat={} ::",
            asked, opened, read_bytes, if revoked_ok { "closed" } else { "open" }, if term_ok { "closed" } else { "open" },
            if pass { "PASS" } else { "FAIL" }, rv_ms, d(OPENED), after_revoke, two.readers, two.a, two.b, two.split, if kat { "ok" } else { "FAIL" }
        );
    }
    #[cfg(not(all(feature = "uac", target_arch = "x86_64", feature = "wc")))]
    serial_println!(":: MICRING3: asked=- opened=- read_bytes=- revoked=- terminate=- -> SKIP :: reason=no-uac-x86-desktop (the `uac` knob on an x86 `wc` image) ::");
}

// ══════════════ KEYCHARSARM (LEDGER SR153) — `tests keychars` on aarch64, the wake and repeat legs — TAIL-APPENDED ══════════════

/// KEYCHARSARM: the aarch64 ring router as `keychars_selftest`'s `sc`. `user_input_route` is the real seam
/// (`user_input_enqueue`: the Esc / Quarry / Tab doors, then `pack_input`'s `Char` arm into the focused ring). aarch64
/// has no ring read-back (`user_input_take` is x86's), so `user_input_take` here writes nothing and returns how far the
/// fixture slot's ring GREW since the fixture focused it (`user_input_depth`, the CLICK-SWALLOW witness read); the
/// fixture counts the window only when that equals the events the router queued (`window_by=depth`).
#[cfg(all(feature = "witness", target_arch = "aarch64", feature = "desktop_firmware", feature = "aarch64_el0"))] // SR9707: `arch::aarch64::syscall` is `aarch64_el0`-gated
mod keychars_arm {
    use crate::arch::aarch64::syscall as a;
    use core::sync::atomic::{AtomicU32, Ordering};
    static DEPTH0: AtomicU32 = AtomicU32::new(0);
    pub fn user_input_active() -> u64 { a::user_input_active() }
    pub fn user_input_set_active(asid: u64) {
        a::user_input_set_active(asid);
        if asid as usize == crate::procslot::SLOT_ID_MAX { DEPTH0.store(a::user_input_depth(asid), Ordering::Relaxed); }
    }
    pub fn user_input_route(ev: crate::pal::Event) -> crate::pal::Event {
        if a::user_input_enqueue(ev) { crate::pal::Event::Unknown } else { ev }
    }
    pub fn user_input_take(asid: u64, out: &mut [u64]) -> usize {
        (a::user_input_depth(asid).wrapping_sub(DEPTH0.load(Ordering::Relaxed)) as usize).min(out.len())
    }
}

/// KEYCHARSARM `wake=`: a layout character is ACTIVITY to the idle blank (`dimidle::gate`'s press arm). Waits out the
/// millisecond the last stamp may share (bounded 50 ms), offers `Char('ü')`, and asks that the idle clock moved, that the
/// gate dropped it only if the panel was blank (the waking key is swallowed, BP-bar-20), and that the panel is not blank.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keychars_wake() -> bool {
    use crate::video::dimidle;
    let before = dimidle::last_activity_ms();
    let t0 = crate::arch::ms();
    while crate::arch::ms() <= t0 && crate::arch::ms().wrapping_sub(t0) < 50 { core::hint::spin_loop(); }
    let blank0 = dimidle::blanked();
    let dropped = dimidle::gate(crate::pal::Event::Char('ü'));
    let after = dimidle::last_activity_ms();
    let ok = after > before && after > t0 && dropped == blank0 && !dimidle::blanked();
    serial_println!("[keychars] wake before={} after={} blank0={} dropped={} -> {}", before, after, blank0 as u8, dropped as u8, if ok { "ok" } else { "bad" });
    ok
}

/// KEYCHARSARM `repeat_byte=` (asked while `de` is live): the key a HELD usage hands the typematic tracker is the
/// layout's — usage 0x1C (US `y`) claims `z`, and `ü` (0x2F) claims 0, so neither EHCI's feed nor the aarch64 xHCI feed
/// forges the US byte (`y`, `[`). CHARREPEAT (LEDGER SR156): the feeds' token (`hid_repeat_key`) is `z` for 0x1C and the
/// `ü` CHARACTER token for 0x2F, and where the tracker is compiled (`keychars_repeat_tracker`) the tracker repeats them.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keychars_repeat_byte() -> bool {
    use crate::drivers::xhci as hx;
    let bytes = hx::hid_layout_claim(0x1C, 0, false) == Some(b'z') && hx::hid_layout_claim(0x2F, 0, false) == Some(0);
    let (tz, tu) = (hx::hid_repeat_key(0x1C, 0, false, b'y'), hx::hid_repeat_key(0x2F, 0, false, b'['));
    let tokens = tz == b'z' as u32 && tu == crate::pal::typematic_char_key('\u{fc}');
    let tracker = keychars_repeat_tracker(tz, tu);
    let ok = bytes && tokens && tracker.unwrap_or(true);
    KEYCHARS_REPEAT.store(match tracker { Some(_) if ok => 1, None if ok => 2, _ => 0 }, core::sync::atomic::Ordering::Relaxed);
    serial_println!("[keychars] repeat bytes={} tokens={} tracker={} -> {}", bytes as u8, tokens as u8, match tracker { Some(true) => "ok", Some(false) => "bad", None => "absent" }, keychars_repeat_word());
    ok
}

/// CHARREPEAT: the `repeat=` word — `ok` (tokens right AND the tracker repeated them), `bad`, or `no-tracker` (tokens
/// right on an image with no host typematic at all: no feed compiles there for ANY key, an aarch64 image with neither `baremetal` nor `tegra`; ORINREPEAT SR164 gave the Orin its feed).
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
static KEYCHARS_REPEAT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keychars_repeat_word() -> &'static str {
    match KEYCHARS_REPEAT.load(core::sync::atomic::Ordering::Relaxed) { 1 => "ok", 2 => "no-tracker", _ => "bad" }
}

/// CHARREPEAT: drive the live tracker through its own seams — a held `ü` repeats `Event::Char('ü')`, a held de `z`
/// repeats `Event::Key(b'z')`, a RELEASED `ü` (its token absent from the next report) repeats nothing in 64 due ticks.
/// Each hold is retried up to 8 times: on x86 the service core's `x86_typematic_pump` may take a forced-due repeat
/// between the fixture's force and its tick. The tracker is reset before and after (`typematic_test_reset`).
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc", feature = "ehcihid"), all(target_arch = "aarch64", feature = "desktop_firmware", any(feature = "baremetal", feature = "tegra")))))]
fn keychars_repeat_tracker(tz: u32, tu: u32) -> Option<bool> {
    use crate::pal::{self, Event};
    let held_repeats = |tok: u32, want: Event| -> bool {
        (0..8).any(|_| {
            pal::typematic_test_reset();
            pal::typematic_note_keys(tok, &[tok]);
            pal::typematic_test_force_due();
            pal::typematic_tick() == Some(want)
        })
    };
    let char_repeats = held_repeats(tu, Event::Char('\u{fc}'));
    let z_repeats = held_repeats(tz, Event::Key(b'z'));
    pal::typematic_test_reset();
    pal::typematic_note_keys(tu, &[tu]);
    pal::typematic_note_keys(0, &[]); // the `ü` released
    let released = (0..64).all(|_| {
        pal::typematic_test_force_due();
        pal::typematic_tick().is_none()
    });
    pal::typematic_test_reset();
    serial_println!("[keychars] repeat char={} z={} released={}", char_repeats as u8, z_repeats as u8, released as u8);
    Some(char_repeats && z_repeats && released)
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")), not(any(all(target_arch = "x86_64", feature = "ehcihid"), all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra"))))))]
fn keychars_repeat_tracker(_tz: u32, _tu: u32) -> Option<bool> {
    None
}

// A2DP (rmbp-ledger B739) — TAIL-APPENDED. `tests a2dp`: the SBC known-answer test (`sbc_core::kat`, the function the
// host `cargo test -p sbc_core` runs), the AVDTP state machine over a synthetic peer in both roles (with the SDP sink
// record and the L2CAP fit below it), and whether a stream runs now. Registered on the `ensure_shellux` line.
// Wire: `[a2dp] fixture <leg> -> PASS|FAIL`, `:: A2DP: sbc_kat=<ok|FAIL> avdtp=<ok|FAIL> frag=<ok|FAIL> stream=<ok|no-device> sdp_server=<ok|FAIL> inbound=<ok|FAIL> avrcp=<ok|FAIL> avrcp_ct=<ok|FAIL> avrcp_mute=<ok|FAIL> -> PASS|SKIP|FAIL ::` (`sdp_server` and `inbound` SDPSERVER B769; `avrcp` AVRCP B774, `drivers/bt/avctp.rs` `legs`; `avrcp_ct` AVRCPCT B780, `legs_ct`; `avrcp_mute` AVRCPMUTE B790, `legs_mute`).
#[cfg(all(target_arch = "x86_64", feature = "a2dp"))]
fn a2dp_selftest() {
    crate::drivers::ehci::bthid::avdtp::fixture();
}

/// ONEINSTANCE (rmbp-ledger B734; BP-ring3-18, BP-video-23, BP-bar-7/18) — `tests oneinstance`: the smallest windowed ELF
/// under `/apps` (APPLAUNCH's pick) launched the way the glass launches it (`origin::Glass`, `bg`'s spawn, the name armed
/// as the dock arms it), its first frame awaited, then:
///  1. the SAME program again by the user's verb, with an argument: no second slot (`Err(ONEINSTANCE_RAISED)`), the
///     running instance raised with the focus given, the argument enqueued in ITS mailbox as one OPEN_ARG frame (rc 0);
///  2. again with `new=1` (`spawn_user_image_bg_argv_new`, the dock's Shift-click / `New Window`): a second slot.
///  3. ONEINSTANCE2 (rmbp-ledger B751): Quarry's program opener on the running program (`openers::program_running`):
///     raised, the file delivered as OPEN_ARG to the same owner (rc 0), nothing launched (`quarry=`); and the mailbox's
///     OPEN_ARG hold across a call in flight over a local mailbox (`syscall::oneinstance_pending_selftest`, `pending=`).
///  4. OPENARGQUEUE (rmbp-ledger B761): four OPEN_ARGs met during one blocking call all drain, in order, after its reply
///     (`syscall::oneinstance_hold_selftest`, local mailbox, `hold=<in order>/4`).
///     OPEN_ARG hold across a call in flight over a local mailbox (`syscall::oneinstance_pending_selftest`, `pending=`); QUARRYLAUNCH (B754): Quarry's double-click body on the running program is raised too (`quarry_launch=`, file tail).
/// Every slot it made is killed and reaped. SKIP with no panel, no windowed program, or that program already running.
/// `:: ONEINSTANCE: slots=1 raised=1 arg=ok new_flag=2 quarry=ok pending=ok quarry_launch=ok hold=4/4 -> PASS ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn oneinstance_selftest() {
    use crate::arch::syscall as sc;
    use crate::origin::{with, Origin};
    use crate::video::wm;
    const WAIT_MS: u64 = 5_000;
    const ARG: &str = "/home/oneinstance-arg.txt";
    let skip = |why: &str| serial_println!(":: ONEINSTANCE: slots=- raised=- arg=- new_flag=- quarry=- pending=- quarry_launch=- hold=- -> SKIP reason={} ::", why);
    if !crate::video::WRITER.lock().is_ready() {
        return skip("no-panel");
    }
    let mt = crate::shell::vfs_mount_table();
    let dir = crate::shell::vfs_path("/apps");
    let mut cands: alloc::vec::Vec<(u64, alloc::string::String)> = match mt.read_dir(&dir) {
        Ok(v) => v
            .into_iter()
            .filter(|e| matches!(e.kind, crate::fs::vfs::NodeKind::File) && e.size > 0 && e.size as usize <= sc::user_image_cap())
            .filter(|e| e.name.len() > 4 && e.name[e.name.len() - 4..].eq_ignore_ascii_case(".ELF"))
            .map(|e| (e.size, e.name))
            .collect(),
        Err(_) => return skip("no-apps-dir"),
    };
    cands.sort();
    let mut pick: Option<(alloc::string::String, alloc::vec::Vec<u8>)> = None;
    for (size, leaf) in cands.iter() {
        let path = format!("{}/{}", dir.trim_end_matches('/'), leaf);
        if let Ok(b) = mt.read(&path, 0, *size as usize) {
            if b.len() as u64 == *size && crate::arch::elf::app_flags(&b) & una_abi::APP_FLAG_WINDOWED != 0 {
                pick = Some((path, b));
                break;
            }
        }
    }
    let Some((path, bytes)) = pick else { return skip("no-windowed-elf") };
    let launch = |argv: &[&str], new: bool| {
        with(Origin::Glass, || if new { sc::spawn_user_image_bg_argv_new(&bytes, argv) } else { sc::spawn_user_image_bg_argv(&bytes, argv) })
    };
    let framed = |slot: u64| -> bool {
        let t0 = crate::arch::ms();
        while crate::arch::ms().saturating_sub(t0) < WAIT_MS {
            if crate::procslot::launch::frame_ms(slot as usize).is_some() {
                return true;
            }
            crate::arch::sched::sleep_ms(20);
        }
        false
    };
    let mut spawned: alloc::vec::Vec<(u64, u64)> = alloc::vec::Vec::new();
    // The first launch: one slot and its first frame (its window).
    let (pid1, slot1) = match launch(&[path.as_str()], false) {
        Ok((p, s, _)) => (p, s),
        Err(e) if e == sc::ONEINSTANCE_RAISED => return skip("already-running"),
        Err(_) => return skip("first-launch-refused"),
    };
    spawned.push((pid1, slot1));
    let owner1 = wm::owner_of_launch(slot1);
    let _ = wm::app_name_arm_launch(owner1, &path);
    let up = framed(slot1);
    // 1 — the same program again, with an argument.
    let second = launch(&[path.as_str(), ARG], false);
    let raised = matches!(second, Err(e) if e == sc::ONEINSTANCE_RAISED);
    if let Ok((p, s, _)) = second {
        spawned.push((p, s));
    }
    let slots = if raised { 1 } else { 2 };
    let (owner, given, rc) = sc::oneinstance_last();
    let focus_ok = raised && owner == owner1 && given && wm::focus_asid() == owner1;
    let arg_ok = raised && owner == owner1 && rc == 0;
    // 3 — ONEINSTANCE2: Quarry's opener on the running program raises it and hands it the file (no launch).
    #[cfg(feature = "quarry")]
    let quarry = {
        let r = crate::video::quarry::live::openers::program_running(&path, ARG, "text/plain");
        let (qo, _, qrc) = sc::oneinstance_last();
        if r.is_some() && qo == owner1 && qrc == 0 { "ok" } else { "FAIL" }
    };
    #[cfg(not(feature = "quarry"))]
    let quarry = "skip";
    let quarry_launch = oneinstance_quarry_launch_leg(&path, owner1); let pending = if sc::oneinstance_pending_selftest() { "ok" } else { "FAIL" }; // QUARRYLAUNCH (B754): Quarry's double-click on the running program (file tail); LINE-NEUTRAL fold
    // 2 — new=1: another copy.
    let new_flag = match launch(&[path.as_str()], true) {
        Ok((p, s, _)) => {
            spawned.push((p, s));
            if s != slot1 { 2 } else { 1 }
        }
        Err(_) => 1,
    };
    for &(p, s) in spawned.iter() {
        let _ = sc::bg_kill(p, s);
        let _ = sc::bg_poll(p, true);
        wm::app_name_forget(wm::owner_of_launch(s));
    }
    let (held_in_order, held_sent) = sc::oneinstance_hold_selftest(); // 4 — OPENARGQUEUE (B761): four held, four out in order
    let ok = up && raised && slots == 1 && focus_ok && arg_ok && new_flag == 2 && quarry != "FAIL" && pending == "ok" && quarry_launch != "FAIL" && held_in_order == held_sent;
    let arg = if arg_ok { alloc::string::String::from("ok") } else { format!("rc{}", rc) };
    serial_println!(
        ":: ONEINSTANCE: slots={} raised={} arg={} new_flag={} quarry={} pending={} quarry_launch={} hold={}/{} -> {} ::",
        slots, raised as u8, arg, new_flag, quarry, pending, quarry_launch, held_in_order, held_sent, if ok { "PASS" } else { "FAIL" }
    );
    if !ok {
        serial_println!(
            "[app] oneinstance app={} framed={} owner={} raised_owner={} given={} focus={}",
            wm::program_name(&path), up as u8, owner1, owner, given as u8, wm::focus_asid()
        );
    }
}

// LOCKPREFS (rmbp-ledger B748, BP-security-18) — TAIL-APPENDED, so no line above moves. `tests autolock`'s `prefs=` leg,
// folded onto its lines: the lock's policy is Principia's, read over the bus on a PrefChanged (`lock::prefs_pass`). The
// fixture writes `system.lock.after_idle_min` through the bus client (`prefs_client::pref_set`, the path Settings'
// `lock::persist` takes; inline here, the fixture is not the render task) to a value no idle stretch reaches (1440 or
// 1439 minutes: the pass may not idle-lock the fixture), runs ONE `lock::prefs_pass`, and asks that `lock::policy()`
// moved to it (the render task's own pass may have taken the edge first: the value is still asked of `policy()`); the
// operator's value is put back the same way and the lock follows it in one more pass. `prefs=client` = seen and
// restored; `prefs=skip` (the home not writable: the write would be refused, the SETTINGSBUS shape) does not fail the
// line; anything else is `prefs=FAIL`.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn lockprefs_leg() -> (bool, &'static str) {
    use crate::prefs::key;
    use crate::prefs_client::{pref_set, sys_int, PrefValue};
    use crate::video::lock;
    if crate::fs::vfs::home_unwritable(&crate::shell::vfs_mount_table(), &crate::prefs::path()).is_some() {
        serial_println!("[lock] prefs leg skipped: the home is not writable (a set would be refused)");
        return (true, "skip");
    }
    let _ = lock::prefs_pass(); // the policy is the store's before the write
    let orig = sys_int(key::LOCK_AFTER_IDLE_MIN, 0, 1440).unwrap_or(lock::IDLE_MIN_DEFAULT as i64);
    let want: i64 = if orig == 1440 { 1439 } else { 1440 };
    let before = lock::policy().0;
    let set_ok = pref_set(crate::prefs::NS, key::LOCK_AFTER_IDLE_MIN, PrefValue::Int(want)).is_ok();
    let reread = lock::prefs_pass();
    let seen = lock::policy().0;
    let back_ok = pref_set(crate::prefs::NS, key::LOCK_AFTER_IDLE_MIN, PrefValue::Int(orig)).is_ok();
    let _ = lock::prefs_pass();
    let restored = lock::policy().0 as i64 == orig;
    let ok = set_ok && before as i64 != want && seen as i64 == want && back_ok && restored;
    serial_println!(
        "[lock] prefs leg want={} before={} seen={} reread={} restored={} via={} -> {}",
        want, before, seen, reread as u8, restored as u8, crate::prefs_client::last_via(), if ok { "ok" } else { "bad" }
    );
    (ok, if ok { "client" } else { "FAIL" })
}


// ══════════════ HELPF1 (rmbp-ledger B746, BP-video-35) — `tests helpf1` — TAIL-APPENDED ══════════════
/// F1 and the shell's `help <words>`. The decision on the three table shapes (`fnrow::help_key`: PC bare F1 = help,
/// CRISPY bare F1 = brightness, CRISPY Shift+F1 = help, F2 never); then a synthetic Shift+F1 (Help on every table)
/// through THE router (`fnrow::fn_row_usage` returns `Help`), the latch drained by the Help window's pass, and the Help
/// rows counted on the window table (`wm::front_of_owner(help::window::OWNER)`: 0 -> 1) showing the focused owner's
/// page (`page_for_app`); the window is closed after. `help zoom` is a search (`help ls` and `help` are not) and its
/// top 5 hold the page whose links name `accessibility.zoom` (the Launcher's ranking, `help::top_pages`).
/// `f1=skip(no-panel)` when the window cannot open headless. `:: HELPF1: f1=ok shell=ok -> PASS ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn helpf1_selftest() {
    use crate::drivers::xhci::HID_MOD_SHIFT;
    use crate::help::{index, window};
    use crate::video::{fnrow, theme, wm};
    use crate::video::keymap::{self, Action};
    // HELPVERBDOC (B756): the PC rows NAME F1 as Help now, so the fn-row arm yields to the table there.
    let decide_ok = !fnrow::help_key(theme::PC_BINDINGS, fnrow::USAGE_F1, 0)
        && keymap::resolve(theme::PC_BINDINGS, 0, fnrow::USAGE_F1) == Some(Action::Help)
        && !fnrow::help_key(theme::CRISPY_BINDINGS, fnrow::USAGE_F1, 0)
        && fnrow::help_key(theme::CRISPY_BINDINGS, fnrow::USAGE_F1, HID_MOD_SHIFT)
        && !fnrow::help_key(theme::PC_BINDINGS, 0x3B, 0)
        && !fnrow::help_key(theme::CRISPY_BINDINGS, 0x3B, HID_MOD_SHIFT);
    index::retry();
    let loaded = index::ensure_loaded();
    // F1: a clean table first (no Help row, no latch pending).
    window::service();
    window::close();
    let before = wm::front_of_owner(window::OWNER).is_some() as usize;
    let want = window::page_for_app(window::app_of(wm::focus_asid()));
    // HELPVERBDOC (B756): where the live table names F1 as Help (the Softy tables) the press is the decoder's Action
    // through the route, and the fn-row router declines it; elsewhere Shift+F1 is the fn-row arm.
    let row_f1 = keymap::resolve(keymap::active(), HID_MOD_SHIFT, fnrow::USAGE_F1) == Some(Action::Help);
    let routed = if row_f1 {
        fnrow::fn_row_usage(fnrow::PATH_XHCI, fnrow::USAGE_F1, HID_MOD_SHIFT).is_none()
            && matches!(crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Action(Action::Help)), crate::pal::Event::Unknown)
    } else {
        fnrow::fn_row_usage(fnrow::PATH_XHCI, fnrow::USAGE_F1, HID_MOD_SHIFT) == Some(fnrow::FnAct::Help)
    };
    window::service();
    let t0 = crate::arch::ms();
    while !window::is_open() && crate::arch::ms().wrapping_sub(t0) < 500 {
        core::hint::spin_loop(); // the desktop pass may have drained the latch first
    }
    let front = wm::front_of_owner(window::OWNER);
    let after = front.is_some() as usize;
    let shown = window::shown();
    let f1 = if !routed || !decide_ok {
        "FAIL"
    } else if after == before + 1 && window::is_open() && shown == want {
        "ok"
    } else if !loaded || crate::video::panel_info_nonblocking().is_none() {
        "skip(no-panel)"
    } else {
        "FAIL"
    };
    window::close();
    // The shell: `help zoom` searches; the page whose links name accessibility.zoom is in its top 5.
    let q_ok = crate::help::shell_query("help zoom").as_deref() == Some("zoom")
        && crate::help::shell_query("help ls").is_none()
        && crate::help::shell_query("help").is_none()
        && crate::help::shell_query("help disk full").as_deref() == Some("disk full");
    let zoom_page = index::with(|ix| ix.pages.iter().find(|p| p.keys.iter().any(|k| k == "accessibility.zoom")).map(|p| p.slug.clone())).flatten().unwrap_or_default();
    let top = crate::help::top_pages("zoom", crate::help::SHELL_PAGES).unwrap_or_default();
    let shell_ok = q_ok && !zoom_page.is_empty() && top.len() <= crate::help::SHELL_PAGES && top.iter().any(|(s, _)| *s == zoom_page);
    serial_println!(
        "[help] fixture f1 decide={} routed={} rows={}->{} win={} page={} want={} shell q={} top={} zoom_page={} hits={}",
        decide_ok as u8, routed as u8, before, after, front.map(|w| w as i64).unwrap_or(-1), if shown.is_empty() { "-" } else { shown.as_str() }, want,
        q_ok as u8, top.first().map(|t| t.0.as_str()).unwrap_or("-"), if zoom_page.is_empty() { "-" } else { zoom_page.as_str() }, top.len()
    );
    // HELPVERBDOC (B756): `Action::Help` is a keymap row on all four tables and the route acts on it.
    let gui = crate::drivers::xhci::HID_MOD_GUI;
    let alt = crate::drivers::xhci::HID_MOD_ALT;
    let rows_ok = keymap::resolve(theme::CRISPY_BINDINGS, gui | HID_MOD_SHIFT, 0x38) == Some(Action::Help)
        && keymap::resolve(theme::CRISPY_BINDINGS, gui, 0x38) == Some(Action::ShowShortcuts)
        && keymap::resolve(keymap::softy2_table(true, false), alt | HID_MOD_SHIFT, 0x38) == Some(Action::Help)
        && keymap::resolve(keymap::softy2_table(false, true), 0, fnrow::USAGE_F1) == Some(Action::Help)
        && keymap::resolve(theme::PC_BINDINGS, 0, fnrow::USAGE_F1) == Some(Action::Help)
        && keymap::resolve(theme::CRISPY_BINDINGS, 0, fnrow::USAGE_F1) == Some(Action::BrightnessDown)
        && Action::Help.name() == "help"
        && crate::smallfix3::listed(Action::Help)
        && crate::smallfix3::ACTIONS.contains(&Action::Help);
    window::service();
    window::close();
    let c_before = wm::front_of_owner(window::OWNER).is_some() as usize;
    let c_want = window::page_for_app(window::app_of(wm::focus_asid()));
    let c_routed = matches!(crate::arch::x86_64::syscall::wc_route_event(crate::pal::Event::Action(Action::Help)), crate::pal::Event::Unknown);
    window::service();
    let t1 = crate::arch::ms();
    while !window::is_open() && crate::arch::ms().wrapping_sub(t1) < 500 {
        core::hint::spin_loop();
    }
    let c_after = wm::front_of_owner(window::OWNER).is_some() as usize;
    let c_shown = window::shown();
    let chord = if !rows_ok || !c_routed {
        "FAIL"
    } else if c_after == c_before + 1 && window::is_open() && c_shown == c_want {
        "ok"
    } else if !loaded || crate::video::panel_info_nonblocking().is_none() {
        "skip(no-panel)"
    } else {
        "FAIL"
    };
    window::close();
    serial_println!(
        "[help] fixture chord rows={} routed={} rows={}->{} page={} want={} table={}",
        rows_ok as u8, c_routed as u8, c_before, c_after, if c_shown.is_empty() { "-" } else { c_shown.as_str() }, c_want, keymap::active().name
    );
    let ok = f1 != "FAIL" && shell_ok && chord != "FAIL";
    serial_println!(":: HELPF1: f1={} shell={} chord={} -> {} ::", f1, if shell_ok { "ok" } else { "FAIL" }, chord, if ok { "PASS" } else { "FAIL" });
}

/// TRASHTOAST (rmbp-ledger B747; crawl A 26, BP-video-29): `:: TRASHTOAST: items=3 toasts=1 undone=3 -> PASS ::` — the
/// Trash verb over three items (`undo::batch_begin` / `trash` x3 / `batch_end`, the shape `ops::do_trash` runs over the
/// selection) posts ONE `Undo` toast and pushes ONE journal entry; that toast's own Undo (`undo::from_toast(seq)`, notify
/// `ACT_UNDO`) brings all three back. M2: a batch of one posts one toast (the classic entry) and its undo returns it. The
/// session's journal is set aside for the run and put back; the scratch folder is removed (`leftovers=`).
#[cfg(all(feature = "quarry", feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn trashtoast_selftest() {
    use alloc::{string::String, vec::Vec};
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as P};
    use crate::video::quarry::live::ops;
    use crate::video::quarry::undo;
    let t = crate::shell::vfs_mount_table();
    let home = crate::fs::trash::home_base();
    if t.stat(&home).is_err() {
        let _ = t.create(&home, NodeKind::Dir, P);
    }
    // FIXTURESAFE (SR10275): the scratch folder is the fixture's own, made fresh by an exclusive create; a taken name
    // SKIPs and is left as it is (before, any folder of this name was deleted, tree and all).
    let mut fx = match crate::fs::fixture::Fx::open(&t, &home, "TrashToastTest") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: TRASHTOAST: items=0 toasts=0 undone=0 empty=- -> SKIP reason={} ::", why);
            return;
        }
    };
    let base = String::from(fx.dir());
    // the person's Trash as it was: an item already there is never restored, deleted or counted by this fixture
    let before: Vec<String> = match crate::fs::trash::entries() {
        Ok(v) => v.into_iter().map(|e| e.name).collect(),
        Err(why) => {
            let _ = fx.close(&t);
            serial_println!(":: TRASHTOAST: items=0 toasts=0 undone=0 empty=- -> SKIP reason=trash-unreadable({}) ::", why);
            return;
        }
    };
    let saved = undo::fixture_take();
    let files: Vec<String> = ["ONE.TXT", "TWO.TXT", "THREE.TXT"].iter().map(|n| format!("{}/{}", base, n)).collect();
    let solo = format!("{}/SOLO.TXT", base);
    let mk = |p: &str| t.create(p, NodeKind::File, P).and_then(|_| t.write(p, 0, p.as_bytes(), P)).is_ok();
    let at = |p: &str| t.stat(p).is_ok();
    let made = files.iter().all(|p| mk(p)) && mk(&solo); // inside the fresh folder: every name was free
    // the batch of three: one toast, one entry, all gone
    let t0 = undo::trash_toasts();
    undo::batch_begin();
    let items = files.iter().filter(|p| undo::trash(p).is_ok()).count();
    let seq = undo::batch_end();
    let toasts = undo::trash_toasts() - t0;
    let entries = undo::depth().0;
    let gone = files.iter().all(|p| !at(p));
    // the toast's Undo: the whole batch back
    let pressed = seq.map(|s| undo::from_toast(&s.to_le_bytes())).unwrap_or("no-seq");
    let undone = files.iter().filter(|p| at(p)).count();
    // M2: one item is the classic entry and toast
    let t1 = undo::trash_toasts();
    undo::batch_begin();
    let solo_ok = undo::trash(&solo).is_ok();
    let solo_seq = undo::batch_end();
    let solo_toasts = undo::trash_toasts() - t1;
    let solo_back = solo_ok && solo_seq.map(|s| undo::from_toast(&s.to_le_bytes()) == "quarry-undone").unwrap_or(false) && at(&solo);
    let single = solo_toasts == 1 && solo_back;
    // DNDTRASH (B753): a drag of three onto the dock's Trash tile — `dnd::deliver`, the release's own call — is one
    // entry and one toast, and one Ctrl+Z (`undo::undo`) brings all three back; a drag of one posts one toast (M2)
    let dnd_files: Vec<String> = ["DND1.TXT", "DND2.TXT", "DND3.TXT"].iter().map(|n| format!("{}/{}", base, n)).collect();
    let dnd_made = dnd_files.iter().all(|p| mk(p));
    let pl = |paths: Vec<String>| crate::video::dnd::Payload { kind: crate::video::dnd::Kind::File, paths, dir: false, from: crate::video::wm::WIN_NONE, label: String::from("dnd") };
    let (d0, t2) = (undo::depth().0, undo::trash_toasts());
    let (_, d_ok) = crate::video::dnd::deliver(&pl(dnd_files.clone()), &crate::video::dnd::Target::Trash, false);
    let d_toasts = undo::trash_toasts() - t2;
    let d_entries = undo::depth().0.saturating_sub(d0);
    let d_gone = dnd_files.iter().all(|p| !at(p));
    let d_undone = undo::undo().is_ok() && dnd_files.iter().all(|p| at(p));
    let t3 = undo::trash_toasts();
    let (_, s_ok) = crate::video::dnd::deliver(&pl(alloc::vec![dnd_files[0].clone()]), &crate::video::dnd::Target::Trash, false);
    let d_single = s_ok && undo::trash_toasts() - t3 == 1 && !at(&dnd_files[0]) && undo::undo().is_ok() && at(&dnd_files[0]);
    let dnd = dnd_made && d_ok && d_toasts == 1 && d_entries == 1 && d_gone && d_undone && d_single;
    // clean-up: the fixture's own items still in the Trash (from its folder, and not there before it ran) come back
    // into its folder, and then the folder goes (its contents are the fixture's own files)
    let inside = format!("{}/", base);
    let own = |e: &crate::fs::trash::Entry| e.orig.starts_with(&inside) && !before.contains(&e.name);
    for e in crate::fs::trash::entries().unwrap_or_default().into_iter().filter(|e| own(e)) {
        let _ = crate::fs::trash::restore(&e.name);
    }
    fx.own_tree(&t);
    let _ = fx.close(&t);
    let leftovers = at(&base) as usize + crate::fs::trash::entries().unwrap_or_default().iter().filter(|e| own(e)).count();
    let empty = trashtoast_empty_leg(&home, &before); // TRASHBATCHDOCK (B762): the dock's Empty Trash, at the END (file tail)
    undo::fixture_put(saved);
    serial_println!("[trashtoast] made={} entries={} gone={} pressed={} single={} leftovers={} base={} dnd_toasts={} dnd_entries={} dnd_gone={} dnd_undone={} dnd_single={}", made, entries, gone, pressed, single, leftovers, base, d_toasts, d_entries, d_gone, d_undone, d_single);
    let pass = made && items == 3 && toasts == 1 && entries == 1 && gone && pressed == "quarry-undone" && undone == 3 && single && leftovers == 0 && dnd && empty != Some(false);
    let word = if !pass { "FAIL" } else if empty.is_none() { "SKIP reason=empty-leg-not-run" } else { "PASS" };
    serial_println!(":: TRASHTOAST: items={} toasts={} undone={} empty={} -> {} :: dnd={}", items, toasts, undone, match empty { Some(true) => "ok", Some(false) => "FAIL", None => "skip" }, word, if dnd { "ok" } else { "FAIL" });
}
// ══════════════ UNDOKEYS (rmbp-ledger B743) — `tests undokeys` — TAIL-APPENDED ══════════════

/// `tests undokeys`: Undo and Redo are KEYMAP rows (BP-input-2/3) and the zoom chord is consumed.
///
/// * `undo=` / `redo=`: a scratch file under the user's home is renamed through Quarry's journal (`undo::rename`, the
///   wrapper the menu and the keys call; the session's journal is set aside for the run), then `⌘Z` (the live table's
///   Command role + usage 0x1D) is resolved through `keymap::resolve_edge` — the decoders' own call — and the action it
///   answers is handed to `quarry::ops::action`, the arm `quarry::key_route` gives an `Event::Action`; the rename must be
///   undone (old name present, new absent). `⌘⇧Z` the same way must redo it.
/// * `zoom_consumed=`: a fixture slot takes the ring focus (as `tests keychars`). Control first: a bare `=` key-up
///   through the REAL x86 route (`wc_route_event`) lands in the slot's ring (1 event) — the path is live. Then `Win+=`
///   down through `resolve_edge`: it must answer `None` (no `Event::Action`), step the magnifier's asked factor
///   (`zoom::want`, the chord's atomics), and the key-up the decoder pushes when `=` lifts
///   (`hid_key_release_ascii`, which ignores GUI) must be consumed by the route with the ring untouched (0 events). The
///   factor, its persist flag and the ring focus are put back.
/// * `codes=`: `clipboard::action_code` for Undo / Redo, the ring-3 `INPUT_EV_ACTION` payloads.
///
/// `:: UNDOKEYS: undo=ok redo=ok zoom_consumed=ok codes=51/52 -> PASS ::`
#[cfg(all(feature = "witness", feature = "quarry", target_arch = "x86_64", feature = "wc"))]
fn undokeys_selftest() {
    use crate::arch::x86_64::syscall as sc;
    use crate::drivers::xhci::{hid_key_release_ascii, HID_MOD_GUI, HID_MOD_SHIFT};
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as P};
    use crate::pal::Event;
    use crate::video::keymap::{self, Action};
    use crate::video::quarry::live::ops;
    use crate::video::quarry::undo;
    use crate::video::zoom;
    #[cfg(feature = "login")]
    if crate::fs::users::screen_up() {
        serial_println!(":: UNDOKEYS: -> SKIP :: reason=login-screen-up (the screen takes every key-up first)");
        return;
    }
    let table = keymap::active();
    let none = [0u8; 6];
    let press = |u: u8, mods: u8| {
        let mut cur = [0u8; 6];
        cur[0] = u;
        keymap::resolve_edge(table, &cur, &none, mods)
    };
    let yn = |v: bool| if v { "ok" } else { "bad" };
    let (c_undo, c_redo) = (crate::video::clipboard::action_code(Action::Undo), crate::video::clipboard::action_code(Action::Redo));
    let codes_ok = c_undo == 51 && c_redo == 52;
    // M1 — the journal through the table.
    let t = crate::shell::vfs_mount_table();
    let home = crate::fs::trash::home_base();
    if t.stat(&home).is_err() {
        let _ = t.create(&home, NodeKind::Dir, P);
    }
    let base = format!("{}/UndoKeysTest", home);
    // FIXTURESAFE (SR10275): as UNDOMOVE — the folder is this run's own or the fixture SKIPs (it was deleted whole first).
    if crate::fs::fixture::taken(&t, &base) {
        serial_println!(":: UNDOKEYS: -> SKIP reason={} ::", crate::fs::fixture::taken_why_dir(&t, &base));
        return;
    }
    let saved = undo::fixture_take();
    let (old, new) = (format!("{}/OLD.TXT", base), format!("{}/NEW.TXT", base));
    let at = |p: &str| t.stat(p).is_ok();
    let made_base = ops::op_mkdir(&base).is_ok(); // only then is the folder this run's to delete
    let made = made_base && t.create(&old, NodeKind::File, P).is_ok();
    let renamed = made && undo::rename(&old, &new).is_ok() && at(&new) && !at(&old);
    let z = press(0x1D, table.cmd_role);
    let z_act = z.map(|(a, _)| a);
    let undo_ok = renamed && z_act == Some(Action::Undo) && ops::action(Action::Undo) && at(&old) && !at(&new);
    let sz = press(0x1D, table.cmd_role | HID_MOD_SHIFT);
    let sz_act = sz.map(|(a, _)| a);
    let redo_ok = undo_ok && sz_act == Some(Action::Redo) && ops::action(Action::Redo) && at(&new) && !at(&old);
    if made_base {
        let _ = ops::op_delete(&base);
    }
    let leftovers = at(&base) as u32;
    undo::fixture_put(saved);
    // M2 — the zoom chord reaches the magnifier and never the focused window.
    let want0 = zoom::want();
    let persist0 = zoom::take_persist().is_some();
    let slot = crate::procslot::SLOT_ID_MAX as u64;
    let focus0 = sc::user_input_active();
    sc::user_input_set_active(slot);
    let mut ring = [0u64; 16];
    let _ = sc::user_input_take(slot, &mut ring);
    let control_routed = matches!(sc::wc_route_event(Event::KeyUp(b'=')), Event::Unknown);
    let control_n = sc::user_input_take(slot, &mut ring);
    let chord = press(0x2E, HID_MOD_GUI);
    let zoom_step = zoom::want().0 == zoom::stepped(want0.0, 1);
    let up = hid_key_release_ascii(0x2E, HID_MOD_GUI, false);
    let swallowed = matches!(sc::wc_route_event(Event::KeyUp(up)), Event::Unknown);
    let chord_n = sc::user_input_take(slot, &mut ring);
    sc::user_input_set_active(focus0);
    let _ = zoom::take_persist();
    zoom::set_factor_at(want0.0, None, persist0);
    let zoom_ok = control_routed && control_n == 1 && chord.is_none() && zoom_step && swallowed && chord_n == 0;
    let (ring3, r3_ok) = undokeys_ring3(); let pass = undo_ok && redo_ok && zoom_ok && codes_ok && leftovers == 0 && r3_ok;
    serial_println!(
        ":: UNDOKEYS: undo={} redo={} zoom_consumed={} codes={}/{} -> {} :: table={} renamed={} cmd_z={} cmd_shift_z={} control_ring={} chord={} zoom_step={} release=0x{:02x} chord_ring={} leftovers={} ring3={}",
        yn(undo_ok), yn(redo_ok), yn(zoom_ok), c_undo, c_redo, if pass { "PASS" } else { "FAIL" },
        table.name, renamed, z_act.map(Action::name).unwrap_or("none"), sz_act.map(Action::name).unwrap_or("none"),
        control_n, chord.map(|(a, _)| a.name()).unwrap_or("consumed"), zoom_step, up, chord_n, leftovers, ring3
    );
}

// SOFTYMIC (rmbp-ledger B749; BP-video-24, BP-audio-10/12) — TAIL-APPENDED, so no line above moves.
// `tests softymic`: the microphone's in-use light in BOTH looks, and the Privacy row that names who holds it.
// (1) crispy — the Una bar's `micdot` row through the dot's centre, painted offscreen with a synthetic open count of 1
// (the accent dot) and of 0 (none); (2) softy — the taskbar band's row from its live model with the mic light on and
// off (the tray's first item's accent badge), and the live model agrees with the driver's count; (3) privacy — the pure
// note says `in use by <app>` on that app's microphone row while lit, nothing while dark or on another app's row, and
// the live note is silent while the light is out; (4) live — the kernel recorder opens the ONE source: with a capture
// device the pipe arms, `audio::mic_holder` names it, the Una bar paints the dot and the close puts it out; without one
// (QEMU's `usb-audio` has no capture alternate) `live=no-device(<why>)`. The painters are the live ones; the counts
// they are handed in (1)-(2) are the fixture's (the glass and the driver are untouched). One line:
// `:: SOFTYMIC: on=ok off=ok looks=2 privacy=ok -> PASS :: live=<ok|no-device(..)|FAIL> … ::`
#[cfg(all(feature = "uac", feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn softymic_selftest() {
    use crate::video::{look, menubar::micdot, settings::softymic, softy::taskbar, wm};
    let (pw, ph) = {
        let fb = *crate::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!(":: SOFTYMIC: -> SKIP :: reason=no-panel");
            return;
        }
        (fb.width(), fb.height())
    };
    #[cfg(feature = "login")]
    if !crate::video::desktopbuild::built() {
        serial_println!(":: SOFTYMIC: -> SKIP :: reason=no-desktop");
        return;
    }
    const RGB: u32 = 0x00FF_FFFF;
    let yn = |b: bool| if b { "ok" } else { "FAIL" };
    let say = |on: bool, look: &str| serial_println!("[mic] dot={} by=softymic look={} via=probe", if on { "on" } else { "off" }, look);
    // (1) crispy.
    let crispy = micdot::probe(pw);
    // (2) softy (the look switched in for the band's read, the look found put back).
    let was = look::current();
    let _ = look::set(look::Look::Softy, "tests");
    wm::composite();
    let softy = taskbar::mic_probe(pw, ph);
    let _ = look::set(was, "tests");
    wm::composite();
    let (c_on, c_off) = match crispy { Some((on, off, acc)) => (on & RGB == acc & RGB, off & RGB != acc & RGB), None => (false, false) };
    let (s_on, s_off, s_live) = match softy { Some((on, off, acc, live)) => (on & RGB == acc & RGB, off & RGB != acc & RGB, live), None => (false, false, false) };
    if c_on { say(true, "crispy"); }
    if c_off { say(false, "crispy"); }
    if s_on { say(true, "softy"); }
    if s_off { say(false, "softy"); }
    let looks = (c_on && c_off) as u32 + (s_on && s_off && s_live) as u32;
    // (3) privacy.
    const APP: &str = "softymic";
    let key = crate::prefs::decision_key(crate::fs::apptrust::MIC_DOMAIN, APP);
    let other = crate::prefs::decision_key(crate::fs::apptrust::MIC_DOMAIN, "softymic-other");
    let lit_now = crate::drivers::usb::uac::capture_armed() != 0;
    let privacy = softymic::note(&key, true, APP).as_deref() == Some("in use by softymic")
        && softymic::note(&key, false, APP).is_none()
        && softymic::note(&other, true, APP).is_none()
        && softymic::note(&key, true, "-").is_none()
        && (lit_now || softymic::in_use(&key).is_none());
    // (4) live: the kernel recorder's source, when a microphone has a capture alternate.
    let wait = |ms: u64, f: &dyn Fn() -> bool| -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().wrapping_sub(t0) >= ms {
                return false;
            }
            crate::arch::sched::sleep_ms(5);
        }
        true
    };
    let live: alloc::string::String = match crate::audio::source(crate::audio::KERNEL_RECORDER) {
        Err(e) => alloc::format!("no-device({})", e),
        Ok(src) => {
            let armed = wait(1_500, &|| crate::drivers::usb::uac::capture_armed() != 0);
            let mut nb = [0u8; 32];
            let (open, n) = crate::audio::mic_holder(&mut nb);
            let named = open >= 1 && &nb[..n] == crate::audio::KERNEL_RECORDER.as_bytes();
            let una = !look::is_softy();
            let lit = !una || wait(2_000, &|| micdot::painted());
            drop(src);
            let closed = wait(1_500, &|| crate::drivers::usb::uac::capture_armed() == 0);
            let dark = !una || wait(2_000, &|| !micdot::painted());
            serial_println!("[softymic] live armed={} named={} open={} lit={} closed={} dark={} look={}", armed as u8, named as u8, open, lit as u8, closed as u8, dark as u8, if una { "crispy" } else { "softy" });
            alloc::string::String::from(if armed && named && lit && closed && dark { "ok" } else { "FAIL" })
        }
    };
    let on = c_on && s_on;
    let off = c_off && s_off;
    let pass = on && off && looks == 2 && privacy && live != "FAIL";
    serial_println!(
        "[softymic] crispy={} softy={} softy_live={} lit_now={}",
        match crispy { Some((a, b, c)) => alloc::format!("{:#08x}/{:#08x}/{:#08x}", a, b, c), None => alloc::string::String::from("none") },
        match softy { Some((a, b, c, _)) => alloc::format!("{:#08x}/{:#08x}/{:#08x}", a, b, c), None => alloc::string::String::from("none") },
        s_live as u8, lit_now as u8
    );
    serial_println!(
        ":: SOFTYMIC: on={} off={} looks={} privacy={} -> {} :: live={} ::",
        yn(on), yn(off), looks, yn(privacy), if pass { "PASS" } else { "FAIL" }, live
    );
}

// LOCKCHANGED (rmbp-ledger B758, BP-security-18) — TAIL-APPENDED, so no line above moves. `tests autolock`'s `gets=` leg,
// folded onto its lines (the field is the line's LAST): the lock re-reads its policy only on a PrefChanged that names one
// of its three keys (`lock::prefs_pass` through `prefs_client::changed_since`). Counted with `lock::gets()` (the GETs
// `lock::refresh` makes): a bus write of `system.lock.after_idle_min` (1440 or 1439: no idle stretch reaches it) and ONE
// pass cost <= 3 (3 whether this pass or the render task's took the edge — the claim is exclusive); `system.settings.tab`
// moved to another tab and back, one pass after each, costs 0; then the delay is put back. `gets=<lock>/<other>`;
// `gets=skip` (the home not writable: a set would be refused) does not fail the line.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn lockchanged_leg() -> (bool, alloc::string::String) {
    use crate::prefs::key;
    use crate::prefs_client::{pref_set, sys_int, PrefValue};
    use crate::video::lock;
    if crate::fs::vfs::home_unwritable(&crate::shell::vfs_mount_table(), &crate::prefs::path()).is_some() {
        serial_println!("[lock] gets leg skipped: the home is not writable (a set would be refused)");
        return (true, alloc::string::String::from("skip"));
    }
    let set = |k: &str, v: i64| pref_set(crate::prefs::NS, k, PrefValue::Int(v)).is_ok();
    let _ = lock::prefs_pass(); // settle: every earlier change is behind the mark
    let orig = sys_int(key::LOCK_AFTER_IDLE_MIN, 0, 1440).unwrap_or(lock::IDLE_MIN_DEFAULT as i64);
    let want: i64 = if orig == 1440 { 1439 } else { 1440 };
    let g0 = lock::gets();
    let set_ok = set(key::LOCK_AFTER_IDLE_MIN, want);
    let _ = lock::prefs_pass();
    let lock_gets = lock::gets().wrapping_sub(g0);
    let seen = lock::policy().0 as i64 == want;
    let tab = sys_int(key::SETTINGS_TAB, 0, 255).unwrap_or(0);
    let other_tab = if tab == 0 { 1 } else { 0 };
    let g1 = lock::gets();
    let o1 = set(key::SETTINGS_TAB, other_tab);
    let r1 = lock::prefs_pass();
    let o2 = set(key::SETTINGS_TAB, tab);
    let r2 = lock::prefs_pass();
    let other_gets = lock::gets().wrapping_sub(g1);
    let back_ok = set(key::LOCK_AFTER_IDLE_MIN, orig);
    let _ = lock::prefs_pass();
    let restored = lock::policy().0 as i64 == orig;
    let ok = set_ok && seen && lock_gets <= 3 && o1 && o2 && !r1 && !r2 && other_gets == 0 && back_ok && restored;
    serial_println!(
        "[lock] gets leg lock_key={} other_key={} (tab {}->{}->{}) seen={} restored={} last={} via={} -> {}",
        lock_gets, other_gets, tab, other_tab, tab, seen as u8, restored as u8,
        crate::prefs_client::last_changed().map_or(alloc::string::String::from("-"), |(_, a)| a), crate::prefs_client::last_via(), if ok { "ok" } else { "bad" }
    );
    (ok, alloc::format!("{}/{}", lock_gets, other_gets))
}

// PREFSDELETED (rmbp-ledger B755, BP-security-18) — TAIL-APPENDED, so no line above moves. `tests autolock`'s `deleted=`
// leg, folded onto its lines after `prefs=`: a settings domain the user deletes resets its keys to their defaults (R98's
// delete watch) AND posts a PrefChanged per cleared key, so the lock re-reads in ONE `lock::prefs_pass` with no clock
// poll. The fixture keeps the lock domain's file bytes, writes `system.lock.after_idle_min` over the bus client to a
// non-default (1440, or 1439 when the operator already holds 1440; no idle stretch reaches it), lets the lock take it,
// deletes the domain file as Quarry would and runs THE delete watch (`prefs::delete_domain_watched`), runs ONE
// `prefs_pass` and asks `lock::policy()` for the three defaults (10, on, on); then the file is put back byte for byte
// (`prefs::restore_domain`, which posts its keys) and the lock is asked to follow back to the operator's policy.
// `deleted=ok` = the defaults seen in one pass and the operator's policy back; `deleted=skip` (home not writable, or the
// domain not on disk / held) does not fail the line; anything else is `deleted=FAIL`.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn lockdeleted_leg() -> (bool, &'static str) {
    use crate::prefs::key;
    use crate::prefs_client::{pref_set, PrefValue};
    use crate::video::lock;
    if crate::fs::vfs::home_unwritable(&crate::shell::vfs_mount_table(), &crate::prefs::path()).is_some() {
        serial_println!("[lock] deleted leg skipped: the home is not writable");
        return (true, "skip");
    }
    let d = crate::prefs::domain_of_key(crate::prefs::NS, key::LOCK_AFTER_IDLE_MIN);
    let _ = lock::prefs_pass();
    let orig = lock::policy();
    let Some(bytes) = crate::prefs::domain_bytes(&d) else {
        serial_println!("[lock] deleted leg skipped: settings/{} is not on disk (or held)", d);
        return (true, "skip");
    };
    let want: u32 = if orig.0 == 1440 { 1439 } else { 1440 };
    let set_ok = pref_set(crate::prefs::NS, key::LOCK_AFTER_IDLE_MIN, PrefValue::Int(want as i64)).is_ok();
    let _ = lock::prefs_pass();
    let moved = lock::policy().0 == want;
    let gone = crate::prefs::delete_domain_watched(&d);
    let (dk, ds) = crate::prefs::deleted_counts(); // PREFSUNSET (SR169): every cleared key posted (its default or the unset form)
    let reread = lock::prefs_pass();
    let seen = lock::policy();
    let defaults = seen == (lock::IDLE_MIN_DEFAULT as u32, true, true);
    let back_ok = crate::prefs::restore_domain(&d, &bytes);
    let _ = lock::prefs_pass();
    let restored = lock::policy() == orig;
    let ok = set_ok && moved && gone && defaults && back_ok && restored && dk > 0 && ds == dk;
    serial_println!(
        "[lock] deleted leg domain={} want={} moved={} gone={} reread={} seen={}/{}/{} restored={} keys={} unsent={} -> {}",
        d, want, moved as u8, gone as u8, reread as u8, seen.0, seen.1 as u8, seen.2 as u8, restored as u8, dk, dk.saturating_sub(ds), if ok { "ok" } else { "bad" }
    );
    (ok, if ok { "ok" } else { "FAIL" })
}

// HWTAB2 (rmbp-ledger B759, BP-bar-25, BP-video-32) — TAIL-APPENDED, so no line above moves. `tests hwreport`'s
// HWTAB2 legs, folded onto `hwtab_leg`'s tail: a census line's press puts the line on the clipboard (read back equal,
// the note says copied; the user's clipboard put back), and `Report…`'s save writes `<home>/hardware-report.txt`
// through the VFS (read back: the image line, the features line, every census line; its toast posted). The PASS line
// ends `clip=ok report=ok`; a home that vetoes writes reads `report=skip(home-not-writable:<k>)` and does not fail.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn hwtab2_leg() -> (alloc::string::String, alloc::string::String) {
    crate::video::settings::hwtab2_probe()
}

// QUARRYLAUNCH (rmbp-ledger B754; BP-ring3-18) — TAIL-APPENDED, so no line above moves. `tests oneinstance`'s
// `quarry_launch=` leg, folded onto its lines: Quarry's double-click body (`quarry::live::launch`, through the witness
// wrapper `launch_probe`) on the program the fixture already runs. With the gate armed the launch spawns with argv
// `[path]`, so the reply is `ONEINSTANCE_RAISED` and the last raise names the running owner with rc 0 (no argument).
// `ok`, `FAIL` (a second copy started, or another refusal; the reply is printed), `skip` on a build without `quarry`.
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn oneinstance_quarry_launch_leg(path: &str, owner1: u64) -> &'static str {
    #[cfg(feature = "quarry")]
    {
        let reply = crate::video::quarry::live::launch_probe(path);
        let (owner, _, rc) = crate::arch::syscall::oneinstance_last();
        if reply == crate::arch::syscall::ONEINSTANCE_RAISED && owner == owner1 && rc == 0 {
            return "ok";
        }
        serial_println!("[app] oneinstance quarry_launch reply={} raised_owner={} rc={}", reply, owner, rc);
        "FAIL"
    }
    #[cfg(not(feature = "quarry"))]
    {
        let _ = (path, owner1);
        "skip"
    }
}

// FSEARCHICONS (rmbp-ledger B760, BP-video-36, BP-storage-27) — TAIL-APPENDED, so no line above moves. The `icons=` leg of
// `tests filesearch`, over the fixture's own RAM volume (the same `filesearch::answer` the Launcher runs): the type cache
// cleared; `beach kind:text` (a FILTERED query, which reads the stored facts) caches exactly the row it shows,
// `/d00/Beach` = text/plain (`icons_fill=1`, reads > 0); the name-only `beach` reads no attribute (`key_reads=0`); the
// cached `Beach` (no extension) is handed to the painter as `typed_path` (`/d00/Beach.txt`, `typed=1`), the uncached
// `old beach.pdf` as its own path (`plain=1`); with Quarry the pixels agree (`paint=ok`: cached == draw_icon(typed) !=
// draw_icon(path), uncached == draw_icon(path); `skip` without Quarry); 64 inserts, the first touched, one more: 64
// held, the touched kept, the second dropped (`lru=1`); cleared at the end (the live session's cache keeps no test row).
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "unafs"))]
fn filesearch_icons<D: ::unafs::BlockDevice>(fs: &mut ::unafs::UnaFS<D>) -> (bool, alloc::string::String) {
    use crate::video::launcher::filesearch as fsr;
    use alloc::vec::Vec;
    let ask = |fs: &mut ::unafs::UnaFS<D>, q: &str| -> Vec<fsr::Row> {
        match fsr::answer(fs, &fsr::parse(q), &[]) {
            Ok(Some(a)) => a.rows,
            _ => Vec::new(),
        }
    };
    fsr::icon_cache_clear();
    let r0 = fsr::attr_reads();
    let f = ask(fs, "beach kind:text");
    let fill_reads = fsr::attr_reads().wrapping_sub(r0);
    let filled = fill_reads > 0 && f.len() == 1 && f[0].leaf() == "Beach" && fsr::icon_cache_len() == 1 && fsr::cached_type("/d00/Beach").as_deref() == Some("text/plain");
    let r1 = fsr::attr_reads();
    let rows = ask(fs, "beach");
    let key_reads = fsr::attr_reads().wrapping_sub(r1);
    let beach = rows.iter().find(|r| r.leaf() == "Beach");
    let pdf = rows.iter().find(|r| r.leaf() == "old beach.pdf");
    let typed = beach.and_then(|r| fsr::icon_path(&r.path, r.dir));
    let typed_ok = typed.as_deref().is_some_and(|t| t.starts_with("/d00/Beach.") && fsr::typed_path("/d00/Beach", "text/plain").as_deref() == Some(t));
    let plain_ok = pdf.is_some_and(|r| fsr::icon_path(&r.path, r.dir).is_none());
    #[allow(unused_mut)]
    let mut paint = "skip";
    #[cfg(feature = "quarry")]
    if let (Some(b), Some(p), Some(t)) = (beach, pdf, typed.as_deref()) {
        const S: usize = 32;
        let draw = |path: &str| -> Vec<u32> {
            let mut v = alloc::vec![0u32; S * S];
            crate::video::quarry::live::iconview::draw_icon(&mut v, S, S, 0, 0, S, path, false, crate::video::text::Face::Ui);
            v
        };
        let row = |path: &str| -> Vec<u32> {
            let mut v = alloc::vec![0u32; S * S];
            fsr::icon(&mut v, S, S, 0, 0, S, path, false);
            v
        };
        let (cb, cp) = (row(&b.path), row(&p.path));
        paint = if cb == draw(t) && cb != draw(&b.path) && cp == draw(&p.path) { "ok" } else { "FAIL" };
    }
    let paint_reads = fsr::attr_reads().wrapping_sub(r1);
    fsr::icon_cache_clear();
    for i in 0..fsr::TYPE_CACHE_MAX {
        fsr::note_type(&format!("/lru/{}", i), "text/plain");
    }
    let _ = fsr::cached_type("/lru/0");
    fsr::note_type("/lru/new", "text/plain");
    let lru = fsr::icon_cache_len() == fsr::TYPE_CACHE_MAX
        && fsr::cached_type("/lru/0").is_some()
        && fsr::cached_type("/lru/1").is_none()
        && fsr::cached_type("/lru/new").is_some();
    fsr::icon_cache_clear();
    let cleared = fsr::icon_cache_len() == 0;
    let ok = filled && key_reads == 0 && paint_reads == 0 && typed_ok && plain_ok && paint != "FAIL" && lru && cleared;
    let detail = format!(
        "icons_fill={} fill_reads={} key_reads={} typed={} plain={} paint={} lru={} cleared={} typed_path={}",
        filled as u8, fill_reads, key_reads + paint_reads, typed_ok as u8, plain_ok as u8, paint, lru as u8, cleared as u8, typed.as_deref().unwrap_or("-")
    );
    (ok, detail)
}

// RING3UNDO (rmbp-ledger B771) — TAIL-APPENDED, so no line above moves.
/// CHARTER: RING3UNDO (B771): the ring-3 leg of `tests undokeys`, Una's when the image carries it (`unaapp::undo_leg`);
/// `("skip", true)` on a kernel without `una`.
#[cfg(all(feature = "una", feature = "witness", feature = "quarry", target_arch = "x86_64", feature = "wc"))]
fn undokeys_ring3() -> (&'static str, bool) {
    crate::unaapp::undo_leg()
}
#[cfg(all(not(feature = "una"), feature = "witness", feature = "quarry", target_arch = "x86_64", feature = "wc"))]
fn undokeys_ring3() -> (&'static str, bool) {
    ("skip", true)
}

// ── TICKLESS (rmbp-ledger B765, blueprint cores.md BP-cores-18) — `tests tickless` ─────────────────────────────────
//
// FILE-TAIL append under the `tickless` knob (x86). Registered beside `tests fpu`, never run at boot (R80).
// (a) a 2 s window with this task asleep: per online core `[tick] core= wakes_per_s= deadline_us= mode= idle=`, where
//     idle = no dispatch on that core in the window; the verdict is over the idle TICKLESS-eligible cores (core 0 is
//     periodic while the ms clock is its tick, and the HID pump core is periodic). (b) sleep_ms accuracy on a task
//     pinned to an idle eligible core, measured on the system clock (TSC us when the clock is the TSC, else ms).
//     (c) the quantum: two spinners pinned to that core both progress by the midpoint and the core dispatches >= 20
//     times in 300 ms (the periodic tick came back while it is busy). The lid poll and DIMIDLE ride the usb-pump's
//     1-tick sleep (a sleeper deadline), the mechanism leg (b) measures. Detail: the one-shot arm-vs-wake error.
#[cfg(all(target_arch = "x86_64", feature = "tickless"))]
mod tickless_t {
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static SLEEP_ERR_US: AtomicU64 = AtomicU64::new(0);
    pub static SLEEP_DONE: AtomicU64 = AtomicU64::new(0);
    pub static SPIN_END_MS: AtomicU64 = AtomicU64::new(0);
    pub static SPIN_CNT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

    /// The system clock in us: the TSC when it IS the ms clock, else the ms clock itself.
    pub fn now_us() -> u64 {
        let hz = crate::arch::apic::tsc_hz();
        if crate::arch::clockcore::tsc_clock() && hz != 0 {
            (crate::arch::now_cycles() as u128 * 1_000_000 / hz as u128) as u64
        } else {
            crate::arch::ms() * 1000
        }
    }

    /// Leg (b), on the pinned core: each requested sleep against the clock; the worst |error| in us.
    pub fn sleep_leg(_: usize) {
        for &n in [1u64, 2, 5, 10, 17, 50, 1, 2, 5, 10, 17, 50].iter() {
            let t0 = now_us();
            crate::arch::sched::sleep_ms(n);
            let el = now_us().saturating_sub(t0);
            SLEEP_ERR_US.fetch_max(el.abs_diff(n * 1000), Relaxed);
            SLEEP_DONE.fetch_add(1, Relaxed);
        }
    }

    /// Leg (c): spin (never yielding) until the end, counting.
    pub fn spin_leg(i: usize) {
        while crate::arch::ms() < SPIN_END_MS.load(Relaxed) {
            SPIN_CNT[i & 1].fetch_add(1, Relaxed);
            core::hint::spin_loop();
        }
    }
}

#[cfg(all(target_arch = "x86_64", feature = "tickless"))]
fn tickless_selftest() {
    use crate::arch::sched::{self, tickless, JoinResult};
    use core::sync::atomic::Ordering::Relaxed;
    use tickless_t::*;
    if crate::arch::apic::apic_timer_hz() == 0 {
        serial_println!(":: TICKLESS: cores=0 idle_wakes_per_s<=- sleep_ms_err<=- quantum=- -> SKIP reason=uncalibrated ::");
        return;
    }
    let mut cores = alloc::vec![0usize];
    for c in crate::arch::smp::online_aps() {
        if c != 0 && !cores.contains(&c) {
            cores.push(c);
        }
    }
    // (a) the idle window.
    let w0: alloc::vec::Vec<(u64, u64)> = cores.iter().map(|&c| (tickless::census(c).0, sched::meter_cpu_ticks(c).0)).collect();
    let t0 = crate::arch::ms();
    sched::sleep_ms(2000);
    let el = (crate::arch::ms() - t0).max(1);
    let here = crate::arch::percpu::this_cpu().cpu_index as usize;
    let mut idle = alloc::vec::Vec::new();
    let mut worst = 0u64;
    for (i, &c) in cores.iter().enumerate() {
        let (wakes, arm_us, _) = tickless::census(c);
        let busy = sched::meter_cpu_ticks(c).0.wrapping_sub(w0[i].1);
        let wps = wakes.wrapping_sub(w0[i].0) * 1000 / el;
        let elig = tickless::eligible(c);
        serial_println!("[tick] core={} wakes_per_s={} deadline_us={} mode={} idle={}", c, wps, arm_us, if elig { "tickless" } else { "periodic" }, (busy == 0) as u8);
        if busy == 0 && elig {
            idle.push(c);
            worst = worst.max(wps);
        }
    }
    let Some(&target) = idle.iter().rev().find(|&&c| c != here) else {
        serial_println!(":: TICKLESS: cores={} idle_wakes_per_s<=- sleep_ms_err<=- quantum=- -> SKIP reason=no-idle-core ::", cores.len());
        return;
    };
    // (b) sleep accuracy on the idle core.
    SLEEP_ERR_US.store(0, Relaxed);
    SLEEP_DONE.store(0, Relaxed);
    let h = sched::spawn_joinable("tickless-sleep", sleep_leg, 0, target, sched::PRIO_NORMAL);
    let sleep_ok = h.join_timeout(crate::arch::ms_to_ticks(3000)) == JoinResult::Completed && SLEEP_DONE.load(Relaxed) == 12;
    let err_us = SLEEP_ERR_US.load(Relaxed);
    let err_ms = (err_us + 500) / 1000;
    // (c) the quantum on the same core.
    SPIN_CNT[0].store(0, Relaxed);
    SPIN_CNT[1].store(0, Relaxed);
    let d0 = sched::meter_cpu_ticks(target).0;
    let k0 = crate::arch::percpu::cpu(target).map_or(0, |p| p.ticks.load(Relaxed));
    SPIN_END_MS.store(crate::arch::ms() + 300, Relaxed);
    let a = sched::spawn_joinable("tickless-spin0", spin_leg, 0, target, sched::PRIO_LOW);
    let b = sched::spawn_joinable("tickless-spin1", spin_leg, 1, target, sched::PRIO_LOW);
    sched::sleep_ms(150);
    let (m0, m1) = (SPIN_CNT[0].load(Relaxed), SPIN_CNT[1].load(Relaxed));
    let ja = a.join_timeout(crate::arch::ms_to_ticks(2000));
    let jb = b.join_timeout(crate::arch::ms_to_ticks(2000));
    let disp = sched::meter_cpu_ticks(target).0.wrapping_sub(d0);
    let ticks = crate::arch::percpu::cpu(target).map_or(0, |p| p.ticks.load(Relaxed)).wrapping_sub(k0);
    let qok = m0 > 0 && m1 > 0 && disp >= 20 && ja == JoinResult::Completed && jb == JoinResult::Completed;
    let (late, early) = tickless::arm_err_us();
    let pass = worst <= 10 && sleep_ok && err_ms <= 1 && qok;
    serial_println!(
        ":: TICKLESS: cores={} idle_wakes_per_s<={} sleep_ms_err<={} quantum={} -> {} :: idle_cores={} target=c{} sleep_err_us={} sleep_legs={} spin_mid={}/{} dispatches={} ticks={} arm_err_us late={} early={} slack_us={} beat_ms={} ::",
        cores.len(), worst, err_ms, if qok { "ok" } else { "FAIL" }, if pass { "PASS" } else { "FAIL" },
        idle.len(), target, err_us, SLEEP_DONE.load(Relaxed), m0, m1, disp, ticks, late, early, tickless::SLACK_US, tickless::IDLE_BEAT_MS
    );
    tally(pass);
}

/// SCROLLVIEW (rmbp-ledger B764) — `tests scrollview`: wm's one scroll model, measured. (1) A 10 000-px extent in a
/// 56 x 300 viewport of a 72-px-stride surface (sentinels around it) scrolled 200 steps of a fixed pseudo-random walk
/// (small moves, moves past a viewport, runs into both ends): each step's offset is the independent clamp, the
/// surface after `wm::scroll_blit` + the strip painted equals the content at the new offset, nothing outside the
/// viewport moved, and the repaint is the strip alone (`repaint_px <= |dy| x w`, `blit + repaint = viewport` on a
/// move). (2) The thumb: exact at both ends, its length the formula's, monotonic, its inverse within a line, and
/// `draw::scrollbar` paints the thumb and track inks where the model says. (3) Quarry's list and (4) Settings'
/// Hardware list: the live strip bodies against a full paint, pixel for pixel.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn scrollview_selftest() {
    use crate::video::wm::{scroll_blit, ScrollView};
    const STRIDE: usize = 72;
    const H: usize = 320;
    const SENT: u32 = 0x00A5_5A5A;
    let (vx, vy, vw, vh) = (8usize, 10usize, 56usize, 300usize);
    let content = |x: usize, cy: usize| -> u32 { ((cy as u32).wrapping_mul(0x9E37_79B1) ^ (x as u32).wrapping_mul(0x85EB_CA77)) & 0x00FF_FFFF };
    let mut px: alloc::vec::Vec<u32> = alloc::vec![SENT; STRIDE * H];
    let mut view = ScrollView { offset: 0, extent: 10_000, viewport: (vx, vy, vw, vh), line: 1 };
    let paint_rows = |px: &mut [u32], off: usize, y0: usize, y1: usize| {
        for y in y0..y1 {
            for x in vx..vx + vw {
                px[y * STRIDE + x] = content(x, off + (y - vy));
            }
        }
    };
    paint_rows(&mut px, 0, vy, vy + vh);
    let max = view.extent - vh;
    let (mut clamp_ok, mut blit_ok) = (true, true);
    let (mut clamps, mut fulls, mut max_rep, mut max_blit) = (0usize, 0usize, 0usize, 0usize);
    let mut seed: u32 = 0x5C01_1E55;
    let mut steps = 0usize;
    for k in 0..200usize {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let r = (seed >> 8) as isize;
        let dy: isize = match k % 10 {
            0 => if (r & 1) == 0 { vh as isize + 41 } else { -(vh as isize) - 77 },
            1 if k < 40 => -2_000,
            2 if k > 160 => 3_000,
            _ => (r % 801) - 400,
        };
        let want = (view.offset as isize + dy).clamp(0, max as isize) as usize;
        let st = view.step(dy);
        if st.off != want || st.off > max {
            clamp_ok = false;
        }
        if st.off as isize != view.offset as isize + dy {
            clamps += 1;
        }
        let blit = scroll_blit(&mut px, STRIDE, &st);
        paint_rows(&mut px, st.off, st.strip.0, st.strip.1);
        let repaint = (st.strip.1 - st.strip.0) * vw;
        let n = st.moved.unsigned_abs();
        if blit != st.blit_px || repaint > n * vw || (n > 0 && blit + repaint != vw * vh) || (n == 0 && repaint + blit != 0) {
            blit_ok = false;
        }
        if n >= vh {
            fulls += 1;
        }
        max_rep = max_rep.max(repaint);
        max_blit = max_blit.max(blit);
        view.offset = st.off;
        for y in 0..H {
            for x in 0..STRIDE {
                let inside = x >= vx && x < vx + vw && y >= vy && y < vy + vh;
                let want = if inside { content(x, st.off + (y - vy)) } else { SENT };
                if px[y * STRIDE + x] != want {
                    blit_ok = false;
                }
            }
        }
        steps += 1;
    }
    let reached_ends = clamps > 0;
    // (2) the thumb.
    let track = vh;
    let tmin = crate::ui::px(24).min(track);
    let th_want = (track * vh / 10_000).max(tmin).min(track);
    let mut thumb_ok = true;
    let mut last = 0usize;
    for off in (0..=max).step_by(97).chain(core::iter::once(max)) {
        let v = ScrollView { offset: off, ..view };
        match v.thumb(track) {
            Some((ty, th)) => {
                if th != th_want || ty + th > track || ty < last || (off == 0 && ty != 0) || (off == max && ty + th != track) {
                    thumb_ok = false;
                }
                let back = v.offset_at_thumb(track, ty);
                let span = track - th;
                if back.abs_diff(off) > max.div_ceil(span.max(1)) + 1 {
                    thumb_ok = false;
                }
                last = ty;
            }
            None => thumb_ok = false,
        }
    }
    if (ScrollView { offset: 0, extent: 200, viewport: (0, 0, 10, 300), line: 1 }).thumb(300).is_some() {
        thumb_ok = false;
    }
    {
        use crate::video::draw;
        let bw = draw::scrollbar_w();
        let (sw, sh) = (bw + 4, 200usize);
        let mut buf: alloc::vec::Vec<u32> = alloc::vec![0; sw * sh];
        let v = ScrollView { offset: 5_000, extent: 10_000, viewport: (0, 0, 10, sh), line: 1 };
        let (ty, th) = v.thumb(sh).unwrap_or((0, 0));
        let mut s = draw::Surf::new(&mut buf, sw);
        draw::scrollbar(&mut s, draw::Rect::new(2, 0, bw as i32, sh as i32), Some((ty as i32, th as i32)), draw::ControlState::NORMAL);
        let cx = 2 + bw / 2;
        let at = |y: usize| buf[y * sw + cx] & 0x00FF_FFFF;
        let thumb_in = at(ty + th / 2) == crate::video::theme::line_strong() & 0x00FF_FFFF;
        let track_in = (ty > bw + 2 && at(ty / 2) == crate::video::theme::surface_sunken() & 0x00FF_FFFF) || (ty + th + bw + 2 < sh && at((ty + th + sh) / 2) == crate::video::theme::surface_sunken() & 0x00FF_FFFF);
        if !(thumb_in && track_in && buf[0] == 0) {
            thumb_ok = false;
        }
    }
    // (3) Quarry's list, (4) the Hardware list.
    #[cfg(feature = "quarry")]
    let quarry = crate::video::quarry::live::scrollview_probe();
    #[cfg(not(feature = "quarry"))]
    let quarry: Result<usize, &'static str> = Err("no-quarry");
    let hw = crate::video::settings::scrollview_probe();
    let word = |r: &Result<usize, &'static str>| -> alloc::string::String { match r { Ok(_) => alloc::string::String::from("ok"), Err(e) => alloc::format!("FAIL({})", e) } };
    serial_println!(
        "[scrollview] extent=10000 viewport={}x{} stride={} steps={} clamps={} full_strips={} max_repaint_px={} max_blit_px={} thumb_min={} quarry_steps={} hw_steps={}",
        vw, vh, STRIDE, steps, clamps, fulls, max_rep, max_blit, tmin, quarry.as_ref().copied().unwrap_or(0), hw.as_ref().copied().unwrap_or(0)
    );
    // (5) RING3SCROLL (B778): a ring-3 window through the bus verb — registered, one wheel step, one INPUT_EV_SCROLL with
    // the clamped offset, the bar in its gutter — each arch's own arm (x86 `wc` `busx_scroll_set`; aarch64 `bus_scroll_set`, SCROLLARM64 SR172); an aarch64 desktop with no EL0 has no ring-3 window: `none(no-el0)`.
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    let ring3 = crate::arch::syscall::scroll_ring3_probe();
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    let ring3: Result<usize, &'static str> = Ok(0);
    let ring3_word = if cfg!(any(target_arch = "x86_64", feature = "aarch64_el0")) { word(&ring3) } else { alloc::string::String::from("none(no-el0)") };
    let (panes, panes_ok) = scrollpanes_legs(); // SCROLLPANES (B777): the eight pane words (tree icons columns tabs types overlay sidebar cols), before the verdict
    let pass = steps == 200 && clamp_ok && reached_ends && blit_ok && thumb_ok && quarry.is_ok() && hw.is_ok() && panes_ok && ring3.is_ok();
    serial_println!(
        ":: SCROLLVIEW: steps={} clamp={} blit={} thumb={} quarry={} hw={} {} -> {} :: ring3={}",
        steps, if clamp_ok && reached_ends { "ok" } else { "FAIL" }, if blit_ok { "ok" } else { "FAIL" }, if thumb_ok { "ok" } else { "FAIL" }, word(&quarry), word(&hw), panes, if pass { "PASS" } else { "FAIL" }, ring3_word
    );
}

/// USBSUSPEND (rmbp-ledger B766, BP-power-7): `tests usbsuspend` (R80: registered, never at boot). Ask both USB drivers for
/// the suspend, wait (≤2 s) for both passes, read each suspended xHCI port's PLS, ask for the resume, wait (≤2 s) for UP, then
/// a keyboard report over EP0 (GET_REPORT) and the interrupt endpoint's state — never re-enumerated; the panel stays lit.
/// EHCIWAKE (B776): QEMU's default usb-kbd rides EHCI, now suspended too: PASS on it with `ehci=<s>/<n>`, s = n (`usbsuspend_ehci_leg`).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_selftest() {
    use crate::drivers::xhci::{self, suspend as xs};
    let wait = |ms: u64, f: &dyn Fn() -> bool| -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().wrapping_sub(t0) >= ms {
                return false;
            }
            crate::arch::sched::sleep_ms(5);
        }
        true
    };
    if matches!(xhci::claim(), Err(xhci::XhciClaimError::NotReady)) {
        serial_println!(":: USBSUSPEND: ports=0 suspended=0 resumed=0 kbd=none -> SKIP reason=no-xhci ::");
        return;
    }
    #[cfg(feature = "ehcihid")] use crate::drivers::ehci::suspend as es; #[cfg(feature = "ehcihid")] let (e_down, e_up): (fn() -> bool, fn() -> bool) = (es::suspended, es::up);
    #[cfg(not(feature = "ehcihid"))] let (e_down, e_up): (fn() -> bool, fn() -> bool) = (|| true, || true);
    let to0 = xs::ep0_timeouts(); let rw0 = xhci::ep0_rewinds(); let h0 = xhci::hub_td_counts(); let td0 = xhci::td_counts(); xs::request(true); #[cfg(feature = "ehcihid")] es::request(true);
    let in_u3 = wait(2_000, &|| xs::suspended() && e_down());
    let c = xs::census();
    let held = usbsuspend_held_queue(in_u3); let io = usbsuspend_io_leg(in_u3); let rsp = usbsuspend_resuspend_leg(io, &wait);
    xs::request(false); #[cfg(feature = "ehcihid")] es::request(false);
    let up = wait(2_000, &|| xs::up() && e_up());
    let held_word = usbsuspend_held_collect(held);
    let r = xs::census(); let (ep0_word, ep0_refused, ep0_replayed) = usbsuspend_held_ep0_leg(up && held_word != "none", &wait); let rs = usbsuspend_reset_leg(up && held_word != "none", &wait); let hub = usbsuspend_hub_leg(h0, up); let ks = usbsuspend_key_leg(&wait, &|| xs::up() && e_up()); let tds = usbsuspend_tds(td0); // SLEEPRESUME2 (B887): every cycle's Stop TD checks (file-tail fn); SLEEPRESUME (B863): the hub TD after UP, then the login-entry key cycle LAST (it waits for all-up); HELDSLOTEP0 (B804): the second, xHCI-only cycle (file-tail fn), after this cycle's census; LINE-NEUTRAL fold, code first
    let mut probe = None;
    let t0 = crate::arch::ms();
    while probe.is_none() && crate::arch::ms().wrapping_sub(t0) < 1_000 {
        match xhci::claim() { Ok(mut x) => probe = Some(x.kbd_report_probe()), Err(_) => crate::arch::sched::sleep_ms(5) }
    }
    let (kbd, ep) = match probe {
        None => ("busy", 0xFF),
        Some(None) => ("none", 0xFF),
        Some(Some((cc, ep, len))) if matches!(cc, 1 | 13) && ep == 1 && len > 0 => ("ok", ep),
        Some(Some((_, ep, _))) => ("fail", ep),
    };
    let (e, e_kbd) = usbsuspend_ehci_leg(kbd == "none");
    let verdict = if xs::ep0_timeouts() != to0 { "FAIL reason=xhci-dead" } else if !in_u3 || !up {
        "FAIL reason=phase-timeout"
    } else if c.pls3 != c.suspended || r.resumed < c.suspended || e.resumed < e.suspended || r.ep_running < r.ep_stopped || !matches!(io, "ok" | "none") || ks != "ok" || hub == "lost" || rsp == "miss" || tds.2 != 0 { "FAIL"
    } else if kbd != "none" { if kbd != "ok" || c.suspended == 0 || held_word != "ok" || ep0_word != "ok" || rs.0 != "ok" || rs.1 != "ok" || rs.2 != "ok" { "FAIL" } else { "PASS" }
    } else if e_kbd == "none" {
        "SKIP reason=no-kbd"
    } else if e_kbd != "ok" || e.ports == 0 || e.suspended != e.ports {
        "FAIL"
    } else {
        "PASS"
    };
    let (kbd_on, kbd_word) = if kbd != "none" { ("xhci", kbd) } else { ("ehci", e_kbd) };
    serial_println!(
        ":: USBSUSPEND: ports={} suspended={} resumed={} kbd={} ep_stopped={} ep_running={} -> {} :: pls3={} kept={} kbd_ep={} remote_wakes={} ehci={}/{} ehci_kept={} ehci_resumed={} wake_armed={} kbd_on={} held_report={} held_rings={} held_ep0_refused={} replayed={} ep0_after_wake={} ep0_timeouts={} stuck={} held_halt_replayed={} phy_skipped={} rewinds={} held_recovery={} port_reset={} reenum={} ep0_after_reset={} reset={} io_resume={} key_swallow={} hub_td={} resuspend={} tds=kept:{},requeued:{},lost:{}",
        c.ports, c.suspended, r.resumed, kbd_word, r.ep_stopped, r.ep_running, verdict, c.pls3, c.kept, ep, r.remote_wakes, e.suspended, e.ports, e.kept, e.resumed, e.wake_armed, kbd_on, held_word, r.held_rings, ep0_refused, ep0_replayed, kbd, xs::ep0_timeouts().wrapping_sub(to0), r.stuck, xs::census().held_halt_replayed, xs::census().phy_skipped, xhci::ep0_rewinds().wrapping_sub(rw0), xs::census().held_recovery, rs.0, rs.1, rs.2, rs.3, io, ks, hub, rsp, tds.0, tds.1, tds.2 // HELDMAP (B838): the second (held-EP0) cycle's census; rewinds= is 0 because the rewind is unreachable while the ring push is infallible, not because it never happened
    );
}

// ══════════════ TRASHBATCHDOCK (rmbp-ledger B762) — `tests trashtoast`'s `empty=` leg — TAIL-APPENDED ══════════════

/// TRASHBATCHDOCK (B762, BP-video-29): the dock's Empty Trash body (`dock::empty_trash_now`, what the service pass runs
/// after the confirm). A clean Trash (the TRASH fixture's own `empty()` slate), three scratch files trashed as ONE batch
/// (one journal entry), then the empty: the Trash holds 0, the undo stack holds 0 (`undo::drop_trash_entries`), and
/// exactly one `Trash emptied` toast was posted. Runs on `trashtoast_selftest`'s set-aside journal; the scratch folder
/// is removed. `[trashtoast] empty before=3 items=3 bytes=<n> ms=<n> after=0 journal=1->0 toasts=1`.
#[cfg(all(feature = "quarry", feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn trashtoast_empty_leg(home: &str, before: &[alloc::string::String]) -> Option<bool> {
    use alloc::{string::String, vec::Vec};
    use crate::video::quarry::live::ops;
    use crate::video::quarry::undo;
    // FIXTURESAFE (SR10275): the Dock's Empty Trash after-part (journal, toast, counters) over a delete of ONLY the
    // fixture's own three items, by the names the Trash gave them (`fs::trash::purge_counted`); the person's Trash is
    // never emptied. "before" and "after" count the fixture's own items. Its own fresh folder; a taken name SKIPs the leg (`None`).
    let t = crate::shell::vfs_mount_table();
    let mut fx = match crate::fs::fixture::Fx::open(&t, home, "TTEMPTY") {
        Ok(f) => f,
        Err(why) => {
            serial_println!("[trashtoast] empty leg not run -> SKIP reason={}", why);
            return None;
        }
    };
    let base = String::from(fx.dir());
    let files: Vec<String> = ["E1.TXT", "E2.TXT", "E3.TXT"].iter().map(|n| format!("{}/{}", base, n)).collect();
    let made = files.iter().all(|p| fx.file_at(&t, p, p.as_bytes()));
    undo::batch_begin();
    let trashed = files.iter().filter(|p| undo::trash(p).is_ok()).count();
    let _ = undo::batch_end();
    let mine = || -> Vec<String> {
        // Another Trash operation (the Dock's read) may be running: a refusal is asked again, for 2 s, never counted as empty.
        let t0 = crate::arch::ms();
        let all = loop {
            match crate::fs::trash::entries() {
                Ok(v) => break v,
                Err(_) if crate::arch::ms().wrapping_sub(t0) < 2_000 => {}
                Err(_) => break Vec::new(),
            }
        };
        all.into_iter().filter(|e| e.orig.starts_with(&base) && !before.contains(&e.name)).map(|e| e.name).collect()
    };
    let names = mine();
    let before_n = names.len();
    let j0 = undo::depth().0;
    let t0 = crate::video::dock::emptied_toasts();
    let r = crate::video::dock::empty_trash_finish(crate::video::notify::person(), crate::fs::trash::purge_counted(&names));
    let toasts = crate::video::dock::emptied_toasts() - t0;
    let after = mine().len();
    let j1 = undo::depth().0;
    fx.own_tree(&t);
    let _ = fx.close(&t);
    let (n, bytes, ms) = r.as_ref().map(|&(n, b, ms, _)| (n, b, ms)).unwrap_or((0, 0, 0));
    serial_println!("[trashtoast] empty before={} items={} bytes={} ms={} after={} journal={}->{} toasts={}", before_n, n, bytes, ms, after, j0, j1, toasts);
    Some(made && trashed == 3 && before_n == 3 && r.is_ok() && n == 3 && after == 0 && j0 == 1 && j1 == 0 && toasts == 1 && t.stat(&base).is_err())
}

// SINKALL (rmbp-ledger B767; BP-audio-14/15/16) — TAIL-APPENDED. `tests sinkall`: the Player, the video's sound and the
// alert are mixer sources and the chosen sink is the only writer. For each sink (HDA, USB with `UNAOS_UAC=1`, BT when
// an A2DP stream runs) chosen through `audio::sink` (the person's choice restored after): the alert through its real
// latch (`hda::play::request_alert`, the service tick) — the mixer's source count goes 0 -> 1 -> 0 and the alert's
// frames reach that sink's output. On the first live sink, the Player's source fns as `player` and as `video`
// (`hda::play::fixture_source`), and the alert over a running Player (the Player's source survives the alert's close).
// QEMU has no Bluetooth: the BT output's path runs offline (`mixer::bt_synthetic`). direct_writes = HDA stream epochs
// not opened by the mixer. usb_volume = the device's Feature Unit took SET_CUR (ok), or with no device the descriptor
// walk of QEMU's unit (fixture).
// Wire: `[sinkall] leg …`, `[audio] source=<player|video|alert> sink=<hda|usb|bt> frames=<n>`,
// `:: SINKALL: sources=<n> direct_writes=<n> usb_volume=<ok|fixture|mixer|FAIL|not-built> -> PASS|SKIP|FAIL :: hda= usb= bt= overlap= pause_ms=<n> slider_ms=<n> start_gap_ms=<n> ::` (PLAYSTARTGAP B805: start_gap_ms -1 = not measured, else PASS needs <= `hda::play::REFILL_MS` = 203, `sinkall_start`, file tail; SINKALLDOCS B781: -1 when not measured; PASS needs <= 250; the leg is `sinkall_pause`, file tail; MIXERPUMP B787: slider_ms <= 20, `sinkall_slider`, file tail).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))] // L2: the sinkall family reads the master (`video::status`, x86 `wc`)
fn sinkall_selftest() {
    use crate::audio::{self, mixer, Sink};
    use crate::drivers::hda::play;
    if mixer::sources() != 0 || play::busy() || play::alert_sounding() {
        serial_println!(":: SINKALL: sources=- direct_writes=- usb_volume=- -> SKIP reason=output-in-use ::");
        return;
    }
    let was = audio::current();
    let (e0, o0) = (play::epoch(), mixer::hda_opens());
    let hda = sinkall_alert("hda", 0);
    let usb = sinkall_alert("usb", 1);
    let bt_live = sinkall_alert("bt", 2);
    let bt = if bt_live != "absent" {
        bt_live
    } else {
        let (open, after, _, _, ok) = mixer::bt_synthetic(&play::alert_pcm());
        if open == 1 && after == 0 && ok { "synthetic" } else { "FAIL" }
    };
    let live = if hda == "ok" { Some(("hda", 0usize)) } else if usb == "ok" { Some(("usb", 1usize)) } else { None };
    let (mut sources, mut overlap, mut pause_ms) = (0u32, "-", u64::MAX); let mut start_gap: Option<u64> = None; let mut clock = "-"; // PLAYSTARTGAP (B805): None = not measured
    if let Some((s, k)) = live {
        sources = 1; // the alert reached a sink
        let _ = audio::sink(s);
        sources += sinkall_player("player", s, k) as u32;
        sources += sinkall_player("video", s, k) as u32; clock = sinkall_clock(s, k);
        overlap = if sinkall_overlap(s) { "ok" } else { "FAIL" }; pause_ms = sinkall_pause(s); start_gap = sinkall_start(s); // SINKALLDOCS (B781): the Player's pause lands within the sink's queue (file tail). PLAYSTARTGAP (B805): a file play's start gap on the HDA ring (file tail)
    }
    let usb_volume = sinkall_usb_volume(usb); let slider_ms = sinkall_slider(hda, usb); let idle_level = sinkall_idle_level(usb); #[cfg(all(target_arch = "x86_64", feature = "a2dp"))] let bt_clock = sinkall_bt_clock(bt_live); // MIXERPUMP (B787): a set through `status::set_volume` reaches its carrier within one period + 10 ms (file tail)
    let direct = play::epoch().wrapping_sub(e0) as i64 - mixer::hda_opens().wrapping_sub(o0) as i64;
    let _ = audio::sink(if was == Sink::Usb { "usb" } else if was == Sink::Hda { "hda" } else { "bt" });
    let failed = [hda, usb, bt_live, bt, overlap, usb_volume, idle_level, clock].iter().any(|v| *v == "FAIL"); #[cfg(all(target_arch = "x86_64", feature = "a2dp"))] let failed = failed || bt_clock == "FAIL"; // A2DPKAT (rmbp-ledger B870): the player clock leg on BT (file tail). LINE-NEUTRAL append, before this comment.
    let verdict = if live.is_none() { "SKIP" } else if !failed && sources == 3 && direct == 0 && pause_ms <= SINKALL_PAUSE_MS && slider_ms <= SINKALL_SLIDER_MS && start_gap.map_or(true, |g| g <= play::REFILL_MS) { "PASS" } else { "FAIL" };
    serial_println!(
        ":: SINKALL: sources={} direct_writes={} usb_volume={} -> {} :: hda={} usb={} bt={} overlap={} pause_ms={} slider_ms={} start_gap_ms={} ::",
        sources, direct, usb_volume, verdict, hda, usb, bt, overlap, pause_ms as i64, slider_ms as i64, start_gap.map_or(-1, |g| g as i64)
    );
}

/// One sink's alert leg: `ok`, `absent` (the sink cannot be chosen on this image or bench) or `FAIL`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_alert(sink: &str, k: usize) -> &'static str {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    if crate::audio::sink(sink).is_err() {
        serial_println!("[sinkall] leg source=alert sink={} -> absent", sink);
        return "absent";
    }
    let d0 = mixer::delivered()[k];
    let n0 = mixer::sources();
    let asked = play::request_alert().is_ok();
    let one = asked && play::pump_until(1_000, || mixer::sources() == 1);
    let zero = one && play::pump_until(4_000, || mixer::sources() == 0 && !play::alert_sounding());
    let frames = mixer::delivered()[k].wrapping_sub(d0);
    let alert = (play::alert_pcm().len() / 2) as u64; // mono 16-bit, 48 kHz
    let want = if k == 2 { alert * 44_100 / 48_000 } else { alert };
    let ok = n0 == 0 && one && zero && frames + 2 >= want;
    serial_println!("[sinkall] leg source=alert sink={} sources={}->{}->{} frames={} want={} -> {}", sink, n0, one as u8, if zero { 0 } else { 1 }, frames, want, if ok { "ok" } else { "FAIL" });
    if ok { "ok" } else { "FAIL" }
}

/// The Player's source as `name` on `sink`: 200 ms through the Player's fns, played out, closed by the service tick.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_player(name: &'static str, sink: &str, k: usize) -> bool {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    const N: u64 = 9_600;
    let d0 = mixer::delivered()[k];
    let opened = play::fixture_source(name).is_ok();
    let fed = opened && play::pump_until(2_000, || play::fixture_feed(N) >= N);
    play::fixture_end();
    let done = fed && play::pump_until(4_000, || !play::busy());
    let frames = mixer::delivered()[k].wrapping_sub(d0);
    let ok = done && frames >= N;
    serial_println!("[sinkall] leg source={} sink={} fed={} done={} frames={} -> {}", name, sink, fed as u8, done as u8, frames, if ok { "ok" } else { "FAIL" });
    if !done {
        play::stop();
    }
    ok
}

/// The alert over a running Player on `sink`: both sources mixed, the alert closes, the Player's source is still open
/// (the stop split: the alert's close and any re-arm of the output never end the play); then the Player is stopped.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_overlap(sink: &str) -> bool {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    const LONG: u64 = 48_000 * 4;
    if play::fixture_source("player").is_err() {
        return false;
    }
    let primed = play::pump_until(1_000, || play::fixture_feed(LONG) >= 9_600);
    let asked = primed && play::request_alert().is_ok();
    let two = asked && play::pump_until(1_000, || play::fixture_feed(LONG) > 0 && mixer::sources() == 2);
    let gone = two && play::pump_until(4_000, || play::fixture_feed(LONG) > 0 && !play::alert_sounding());
    let survived = gone && play::busy() && mixer::sources() == 1;
    play::stop();
    let closed = play::pump_until(500, || mixer::sources() == 0);
    let ok = survived && closed;
    serial_println!("[sinkall] leg overlap sink={} two={} alert_closed={} player_survived={} closed={} -> {}", sink, two as u8, gone as u8, survived as u8, closed as u8, if ok { "ok" } else { "FAIL" });
    ok
}

/// The USB sink's volume: the live device's Feature Unit took SET_CUR (`ok`), has no Volume control (`mixer`: the mixer
/// scales), refused (`FAIL`); with no device, QEMU's unit through the descriptor walk (`fixture`).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_usb_volume(usb: &str) -> &'static str {
    #[cfg(feature = "uac")]
    {
        use crate::drivers::usb::uac;
        if usb != "ok" {
            return if uac::fu_fixture() { "fixture" } else { "FAIL" };
        }
        let took = crate::drivers::hda::play::pump_until(1_500, || uac::volume_state().0 > 0 || uac::volume_state().1);
        let (sets, refused) = uac::volume_state();
        serial_println!("[sinkall] usb volume sets={} refused={} on_device={} waited={}", sets, refused as u8, uac::volume_on_device() as u8, took as u8);
        if refused { "FAIL" } else if sets > 0 { "ok" } else if !uac::volume_on_device() { "mixer" } else { "FAIL" }
    }
    #[cfg(not(feature = "uac"))]
    {
        let _ = usb;
        "not-built"
    }
}

// PREFSRELOAD (rmbp-ledger B763) — TAIL-APPENDED: `tests settingsmap` runs SETTINGSMAP's own leg
// (`video::settings::selftest_map`, unchanged) and then the session-reload leg, whose verdict line ends `reload=ok`.
// The leg: the tree the store holds is kept as the previous session's (`prefs::snapshot`); ONE key
// (`system.locale.first_day`) is written to the store (`prefs::set`, its own PrefChanged); the session is switched
// against that kept tree (`prefs::reload_session` — the diff a login or logout runs, `[prefs] reload gen= changed= ms=`)
// and exactly that key's PrefChanged arrives, once (`changed=1`, and the kernel subscriber's count moves by 1). The key is
// put back afterwards. No session row is touched and SESSION_GEN is not moved (its other readers are not this leg's).
// `:: SETTINGSMAP: reload leg key=system.locale.first_day changed=<n> arrived=<n|na> -> PASS|FAIL :: reload=<ok|bad> ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn settingsmap_selftest() {
    use crate::prefs::{key, PrefValue, NS};
    crate::video::settings::selftest_map();
    fn arrived_n() -> Option<u32> {
        #[cfg(any(feature = "aarch64_el0", target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))]
        {
            crate::prefs_client::subscribe();
            return Some(crate::prefs_client::CHANGED_N.load(Ordering::Acquire));
        }
        #[allow(unreachable_code)]
        None
    }
    crate::prefs::ensure_loaded();
    let k = key::LOCALE_FIRST_DAY;
    let old = crate::prefs::snapshot();
    let was = crate::prefs::text(k);
    let want = if was.as_deref() == Some("sun") { "sat" } else { "sun" };
    let wrote = crate::prefs::set(NS, k, PrefValue::Str(alloc::string::String::from(want)));
    let (changed, arrived) = if wrote.is_ok() {
        let c0 = arrived_n();
        let n = crate::prefs::reload_session(&old);
        (n, c0.and_then(|c| arrived_n().map(|c1| c1.wrapping_sub(c))))
    } else {
        (0, None)
    };
    // FIXTURESAFE (SR10275): a key the person never set goes back to unset, not to a stored default.
    let _ = match was { Some(w) => crate::prefs::set(NS, k, PrefValue::Str(w)).is_ok(), None => crate::prefs::unset(NS, k).is_ok() };
    let ok = wrote.is_ok() && changed == 1 && arrived.map_or(true, |a| a == 1);
    serial_println!(
        ":: SETTINGSMAP: reload leg key={}.{} changed={} arrived={} wrote={} -> {} :: reload={} ::",
        NS, k, changed, arrived.map_or(alloc::string::String::from("na"), |a| format!("{}", a)),
        if wrote.is_ok() { "ok" } else { "refused" }, if ok { "PASS" } else { "FAIL" }, if ok { "ok" } else { "bad" }
    );
    settingsmap_switch_leg(); settingsmap_ring_leg(); settingsmap_tabs_leg(); // A11YFILTER (B857): the tabs leg (file tail). SESSIONGENPOLL (B782): the switch leg (file tail). SUBSCRIBEKEEP (B796): the ring leg (file tail)
}

// SESSIONGENPOLL (rmbp-ledger B782) — TAIL-APPENDED: `tests settingsmap`'s switch leg. Settings, the lock, the clock and the
// look no longer poll `fs::users::SESSION_GEN`: a session switch reaches them only as the reload's PrefChanged
// (PREFSRELOAD B763). The leg: one key Settings' view shows (`system.display.idle_min`) is written to a differing value
// and the session is switched against the tree held before (`prefs::reload_session`). Pass 1 runs the four consumers'
// service halves (`settings::bus_changes_idle` — Settings' view —, `look::service`, `clock::locale::service`,
// `lock::prefs_pass`): the key's frame reaches Settings' drain. Pass 2 runs them again with nothing new pending and
// counts the login-generation reads (`fs::users::session_gen_reads`, the counted gateway `prefs::session_gen` uses):
// a poll would read it every pass, so the poll's absence is `gen_reads=0`. The key is put back afterwards.
// `:: SETTINGSMAP: switch leg key=system.display.idle_min changed=<n> frames=<n> gen_reads=<n> -> PASS|FAIL :: switch=<ok|bad> ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn settingsmap_switch_leg() {
    use crate::prefs::{key, PrefValue, NS};
    fn consumers_pass() -> usize {
        let (_, idle, _) = crate::video::settings::bus_changes_idle();
        crate::video::look::service();
        let _ = crate::clock::locale::service();
        #[cfg(feature = "login")]
        let _ = crate::video::lock::prefs_pass();
        idle
    }
    crate::prefs_client::subscribe();
    let _ = consumers_pass(); // the queue and the marks settled before the switch
    let k = key::IDLE_MIN;
    let old = crate::prefs::snapshot();
    let was = crate::prefs::int(k, 0, 1440);
    let want = if was == Some(15) { 30 } else { 15 };
    let wrote = crate::prefs::set(NS, k, PrefValue::Int(want));
    let (changed, frames, reads) = if wrote.is_ok() {
        let _ = crate::video::settings::bus_changes_idle(); // the write's own frame drained: only the switch's is counted
        let n = crate::prefs::reload_session(&old);
        let frames = consumers_pass();
        let r0 = session_gen_reads_now();
        let _ = consumers_pass();
        (n, frames, session_gen_reads_now().wrapping_sub(r0))
    } else {
        (0, 0, 0)
    };
    let _ = crate::prefs::set(NS, k, PrefValue::Int(was.unwrap_or(prefs_core::display::IDLE_MIN_DEFAULT)));
    let ok = wrote.is_ok() && changed == 1 && frames >= 1 && reads == 0;
    serial_println!(
        ":: SETTINGSMAP: switch leg key={}.{} changed={} frames={} gen_reads={} wrote={} -> {} :: switch={} ::",
        NS, k, changed, frames, reads, if wrote.is_ok() { "ok" } else { "refused" }, if ok { "PASS" } else { "FAIL" }, if ok { "ok" } else { "bad" }
    );
}

// PREFSCLIENTKEYS (rmbp-ledger B779) — TAIL-APPENDED, so no line above moves. `tests settingsmap`'s `gets_other=` leg (the
// line's LAST field): a PrefChanged for a key no poller reads costs ZERO bus GETs across every PrefChanged consumer — the
// Settings drain (`settings::bus_changes`: `from_prefs` only on a shown key, the keyboard / accessibility / appearance
// re-reads only on their own prefix), `appearance::service`, `look::service` and `clock::locale::service` (keyed through
// `prefs_client::changed_take`), and `lock::prefs_pass` (LOCKCHANGED's claim). `system.privacy.remember` (read straight
// from the store where it is used, never over the bus by a pass) is flipped over the bus client and put back, every pass
// run once after each write; `gets_total()` (every `pref_get`) must not move, and the ring must have seen both changes
// (`edges>=2`, so a 0 is a measured 0, not a missed change). Home not writable -> `skip` (the SETTINGSBUS shape).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn prefsclientkeys_leg() -> (bool, alloc::string::String) {
    use crate::prefs::key;
    use crate::prefs_client::{changed_mark, gets_total, last_changed, pref_set, PrefValue};
    if crate::fs::vfs::home_unwritable(&crate::shell::vfs_mount_table(), &crate::prefs::path()).is_some() {
        serial_println!("[prefsbus] keys leg skipped: the home is not writable (a set would be refused)");
        return (true, alloc::string::String::from("skip"));
    }
    prefchanged_passes(); // settle: every earlier change is behind each pass's mark
    let was = match crate::prefs_client::pref_get(crate::prefs::NS, key::PRIVACY_REMEMBER) { Ok(v) => v.as_bool().unwrap_or(true), Err(e) if e == una_abi::ENOENT => true, Err(e) => { serial_println!("[prefsbus] keys leg skipped: the key's GET failed errno={} (the fixture never writes a value it did not read)", e); return (true, alloc::string::String::from("skip")); } }; // CRAWLE (LEDGER SR173): unset = the default; a FAILED GET is `skip`, never a flip of the person's key. LINE-NEUTRAL, code first
    let (g0, m0) = (gets_total(), changed_mark());
    let a = pref_set(crate::prefs::NS, key::PRIVACY_REMEMBER, PrefValue::Bool(!was)).is_ok();
    prefchanged_passes();
    let b = pref_set(crate::prefs::NS, key::PRIVACY_REMEMBER, PrefValue::Bool(was)).is_ok();
    prefchanged_passes();
    let other = gets_total().wrapping_sub(g0);
    let edges = changed_mark().wrapping_sub(m0);
    let ok = a && b && edges >= 2 && other == 0;
    serial_println!(
        "[prefsbus] keys leg other_key=system.{} sets={}/{} edges={} gets={} last={} via={} -> {}",
        key::PRIVACY_REMEMBER, a as u8, b as u8, edges, other,
        last_changed().map_or(alloc::string::String::from("-"), |(_, s)| s), crate::prefs_client::last_via(), if ok { "ok" } else { "bad" }
    );
    (ok, alloc::format!("{}", other))
}

/// PREFSCLIENTKEYS (B779): one run of every PrefChanged consumer's pass (the leg above).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn prefchanged_passes() {
    let _ = crate::video::settings::bus_changes();
    crate::video::appearance::service();
    crate::video::look::service();
    let _ = crate::clock::locale::service();
    #[cfg(feature = "login")]
    {
        let _ = crate::video::lock::prefs_pass();
    }
}

// ---- WCPAR2 (rmbp-ledger B770) M3 — `tests wcpar`: the compose fan-out against the serial loop ----------------

/// `tests wcpar`: 60 frames of 8 overlapping windows composed back-to-front into a heap back buffer, once
/// serially (N=1, `FrameBuffer::blit` per row — the CPU blitter's own fallback loop) and once through
/// `wcpar::par_blit_bands` (N = online APs, max 3; the presenter composes alongside the pool and joins).
/// Every frame's two buffers are compared and the last is CRC'd; then one frame with an injected late
/// worker band (`inject_stall_once`, past the 2 ms deadline) must still be pixel-identical. Heap
/// buffers only — the panel is never touched. Wire:
/// `[wc] par bands=<n> compose_us=<n> serial_us=<n> crc_eq=<0|1> frames=60 windows=8 late=<n> busy=<n> stall_late=<n> stall_eq=<0|1> crc=<hex>`
/// `:: WCPAR: bands=<n> crc_eq=<0|1> speedup=<a.bc> bar=1.50 -> PASS|FAIL|SKIP ::`
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "facet"))]
fn wcpar_selftest() {
    use crate::video::wcpar;
    const BW: usize = 1280;
    const BH: usize = 800;
    const WW: usize = 480;
    const WH: usize = 360;
    const NWIN: usize = 8;
    const FRAMES: usize = 60;
    const BPP: usize = 4;
    let n = wcpar::workers().min(3);
    if n < 2 {
        serial_println!(":: WCPAR: bands={} crc_eq=0 speedup=0.00 bar=1.50 -> SKIP :: reason=workers={} (no APs to fan out to)", n, wcpar::workers());
        return;
    }
    let heap = |len: usize| -> Option<alloc::vec::Vec<u8>> {
        let mut v = alloc::vec::Vec::new();
        v.try_reserve_exact(len).ok()?;
        v.resize(len, 0);
        Some(v)
    };
    let (Some(b1), Some(b3)) = (heap(BW * BH * BPP), heap(BW * BH * BPP)) else {
        serial_println!(":: WCPAR: bands={} crc_eq=0 speedup=0.00 bar=1.50 -> SKIP :: reason=heap-short", n);
        return;
    };
    let mut wins: alloc::vec::Vec<alloc::vec::Vec<u8>> = alloc::vec::Vec::new();
    for k in 0..NWIN {
        let Some(mut s) = heap(WW * WH * BPP) else {
            serial_println!(":: WCPAR: bands={} crc_eq=0 speedup=0.00 bar=1.50 -> SKIP :: reason=heap-short", n);
            return;
        };
        for y in 0..WH {
            for x in 0..WW {
                let o = (y * WW + x) * BPP;
                s[o] = (x * 3 + k * 29) as u8;
                s[o + 1] = (y * 5 ^ (k * 47)) as u8;
                s[o + 2] = (x ^ y ^ (k * 13)) as u8;
                s[o + 3] = 0xFF;
            }
        }
        wins.push(s);
    }
    let mk = |v: &alloc::vec::Vec<u8>| {
        let mut f = crate::video::FrameBuffer::new();
        f.init(v.as_ptr() as usize, v.len(), unaos_boot_info::FrameBufferInfo { width: BW, height: BH, stride: BW, bytes_per_pixel: BPP, pixel_format: unaos_boot_info::PixelFormat::Bgr });
        f
    };
    let (f1, f3) = (mk(&b1), mk(&b3));
    let (rb, pitch) = (WW * BPP, BW * BPP);
    // Window k's origin on frame `fr`: a cascade that slides a little each frame (always inside the buffer).
    let origin = |k: usize, fr: usize| (40 + k * 96 + (fr % 8) * 4, 30 + k * 52 + (fr % 5) * 3);
    let clear = |f: &crate::video::FrameBuffer, fr: usize| {
        let row = [(fr as u8) ^ 0x5A; BW * BPP];
        for y in 0..BH {
            f.blit(y * pitch, &row);
        }
    };
    // One frame, serial: the CPU blitter's per-row loop.
    let serial = |fr: usize| {
        for (k, s) in wins.iter().enumerate() {
            let (x, y) = origin(k, fr);
            let d0 = (y * BW + x) * BPP;
            for r in 0..WH {
                f1.blit(d0 + r * pitch, &s[r * rb..(r + 1) * rb]);
            }
        }
    };
    // One frame, fanned out: each window's rows in `n` bands; a refused job (pool busy) runs serially.
    let fanned = |fr: usize, late: &mut u32, busy: &mut u32| {
        for (k, s) in wins.iter().enumerate() {
            let (x, y) = origin(k, fr);
            let d0 = (y * BW + x) * BPP;
            match wcpar::par_blit_bands(&f3, s, rb, d0, pitch, WH, n) {
                Some(l) => *late += l,
                None => {
                    *busy += 1;
                    for r in 0..WH {
                        f3.blit(d0 + r * pitch, &s[r * rb..(r + 1) * rb]);
                    }
                }
            }
        }
    };
    let (mut serial_cyc, mut par_cyc, mut late, mut busy) = (0u64, 0u64, 0u32, 0u32);
    let mut eq = true;
    for fr in 0..FRAMES {
        clear(&f1, fr);
        clear(&f3, fr);
        let t0 = crate::arch::now_cycles();
        serial(fr);
        let t1 = crate::arch::now_cycles();
        fanned(fr, &mut late, &mut busy);
        let t2 = crate::arch::now_cycles();
        serial_cyc += t1.saturating_sub(t0);
        par_cyc += t2.saturating_sub(t1);
        eq &= b1 == b3;
    }
    let (c1, c3) = (crate::hash::crc32(&b1), crate::hash::crc32(&b3));
    let crc_eq = eq && c1 == c3;
    // The deadline leg: a worker band stalls 5 ms (past the 2 ms deadline); the presenter takes it late.
    let fr = FRAMES;
    clear(&f1, fr);
    clear(&f3, fr);
    serial(fr);
    wcpar::inject_stall_once(5_000);
    let (mut stall_late, mut stall_busy) = (0u32, 0u32);
    fanned(fr, &mut stall_late, &mut stall_busy);
    wcpar::inject_stall_once(0);
    let stall_eq = b1 == b3 && crate::hash::crc32(&b1) == crate::hash::crc32(&b3);
    let serial_us = crate::video::blitter::cycles_to_us(serial_cyc) / FRAMES as u64;
    let compose_us = crate::video::blitter::cycles_to_us(par_cyc) / FRAMES as u64;
    let x100 = if compose_us == 0 { 0 } else { serial_us * 100 / compose_us };
    serial_println!(
        "[wc] par bands={} compose_us={} serial_us={} crc_eq={} frames={} windows={} late={} busy={} stall_late={} stall_eq={} crc={:#010x}",
        n, compose_us, serial_us, crc_eq as u8, FRAMES, NWIN, late, busy + stall_busy, stall_late, stall_eq as u8, c3
    );
    let pass = crc_eq && stall_eq;
    serial_println!(
        ":: WCPAR: bands={} crc_eq={} speedup={}.{:02} bar=1.50 -> {} ::",
        n, crc_eq as u8, x100 / 100, x100 % 100, if pass { "PASS" } else { "FAIL" }
    );
}
// ══════════════ EHCIWAKE (rmbp-ledger B776) — `tests usbsuspend`'s EHCI half — TAIL-APPENDED ══════════════

/// EHCIWAKE (B776): the EHCI half of `tests usbsuspend` — its census after the resume and, when no xHCI keyboard
/// answered (`probe`), the EHCI keyboard's GET_REPORT (`ok` = a report of bytes and an un-halted interrupt QH).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc", feature = "ehcihid"))]
fn usbsuspend_ehci_leg(probe: bool) -> (crate::drivers::ehci::suspend::Census, &'static str) {
    use crate::drivers::ehci::suspend as es;
    let mut got = None;
    let t0 = crate::arch::ms();
    while probe && got.is_none() && crate::arch::ms().wrapping_sub(t0) < 1_000 {
        match es::kbd_report_probe() { Some(p) => got = Some(p), None => crate::arch::sched::sleep_ms(5) }
    }
    let word = match got {
        None if probe => "busy",
        None => "none",
        Some(None) => "none",
        Some(Some((len, ep_ok))) => if len > 0 && ep_ok { "ok" } else { "fail" },
    };
    (es::census(), word)
}

/// EHCIWAKE (B776): no EHCI driver on this image — the EHCI half is empty.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc", not(feature = "ehcihid")))]
fn usbsuspend_ehci_leg(_probe: bool) -> (UsbsuspendNoEhci, &'static str) {
    (UsbsuspendNoEhci::default(), "none")
}
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc", not(feature = "ehcihid")))]
#[derive(Default)]
struct UsbsuspendNoEhci { ports: u32, suspended: u32, kept: u32, resumed: u32, wake_armed: u32 }
// SINKALLDOCS (rmbp-ledger B781; BP-audio-17) — TAIL-APPENDED: `tests sinkall`'s pause leg. A Player pause holds its
// source out of the mix (`mixer::pause`); what already left the mixer still plays, so the Player's position (the A/V
// clock, `hda::play::position_ms`) keeps moving until the sink's queue drains. pause_ms = the last move of that position
// after `pause(true)` (a position still for 150 ms is stopped). On HDA the queue is `hda::play::HIGH_FRAMES` (224 ms);
// PASS in `sinkall_selftest` needs <= SINKALL_PAUSE_MS. Wire: `[sinkall] leg pause sink= steady= stopped= pause_ms= closed=`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
const SINKALL_PAUSE_MS: u64 = 250;

/// The Player's pause latency on `sink` in ms (u64::MAX when it could not be measured).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_pause(sink: &str) -> u64 {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    use core::cell::Cell;
    const LONG: u64 = 48_000 * 6;
    if play::fixture_source("player").is_err() {
        return u64::MAX;
    }
    let steady = play::pump_until(3_000, || {
        let _ = play::fixture_feed(LONG);
        let p = play::position_ms();
        p != u64::MAX && p >= 300
    });
    let mut p0 = play::position_ms();
    for _ in 0..1_000 {
        if p0 != u64::MAX {
            break;
        }
        p0 = play::position_ms();
    }
    let t0 = crate::arch::ms();
    let _ = play::pause(true);
    let last = Cell::new((p0, t0));
    let stopped = steady
        && play::pump_until(2_000, || {
            let now = crate::arch::ms();
            let p = play::position_ms();
            if p != u64::MAX && p != last.get().0 {
                last.set((p, now));
            }
            now.saturating_sub(last.get().1) >= 150
        });
    let pause_ms = if stopped { last.get().1.saturating_sub(t0) } else { u64::MAX };
    play::stop();
    let closed = play::pump_until(500, || mixer::sources() == 0);
    serial_println!(
        "[sinkall] leg pause sink={} steady={} stopped={} pause_ms={} closed={}",
        sink, steady as u8, stopped as u8, pause_ms as i64, closed as u8
    );
    if closed { pause_ms } else { u64::MAX }
}

/// SCROLLPANES (rmbp-ledger B777) — `tests scrollview`'s pane legs, printed at the END of its pass line:
/// `tree=ok icons=ok columns=ok tabs=ok types=ok overlay=ok sidebar=ok cols=ok`. Quarry's tree, Icons grid and Columns focus pane walked
/// through their live step bodies against a full paint; Settings' tab column and File Types rows stepped through
/// their models against an independent clamp; the overlay gate (the context menu or a mark stops the blit); Quarry's
/// sidebar walked through its live step body (SIDEBARWHEEL rmbp-ledger B792); every non-focus Columns column walked through
/// its live step body (MILLERWHEEL rmbp-ledger B798, `cols_steps` = the sum over the columns). `(words, all ok)`.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn scrollpanes_legs() -> (alloc::string::String, bool) {
    let word = |r: &Result<usize, &'static str>| -> alloc::string::String { match r { Ok(_) => alloc::string::String::from("ok"), Err(e) => alloc::format!("FAIL({})", e) } };
    #[cfg(feature = "quarry")]
    let [tree, icons, columns, overlay, sidebar, cols] = crate::video::quarry::live::scrollpanes_probe();
    #[cfg(not(feature = "quarry"))]
    let [tree, icons, columns, overlay, sidebar, cols]: [Result<usize, &'static str>; 6] = [Err("no-quarry"); 6];
    let [tabs, types] = crate::video::settings::scrollpanes_probe();
    let all = [&tree, &icons, &columns, &tabs, &types, &overlay, &sidebar, &cols];
    serial_println!(
        "[scrollview] panes tree_steps={} icons_steps={} columns_steps={} tabs_steps={} types_steps={} overlay_legs={} sidebar_steps={} cols_steps={}",
        tree.as_ref().copied().unwrap_or(0), icons.as_ref().copied().unwrap_or(0), columns.as_ref().copied().unwrap_or(0), tabs.as_ref().copied().unwrap_or(0), types.as_ref().copied().unwrap_or(0), overlay.as_ref().copied().unwrap_or(0), sidebar.as_ref().copied().unwrap_or(0), cols.as_ref().copied().unwrap_or(0)
    );
    (
        alloc::format!("tree={} icons={} columns={} tabs={} types={} overlay={} sidebar={} cols={}", word(&tree), word(&icons), word(&columns), word(&tabs), word(&types), word(&overlay), word(&sidebar), word(&cols)),
        all.iter().all(|r| r.is_ok()),
    )
}

// MIXERPUMP (rmbp-ledger B787; BP-audio-16) — TAIL-APPENDED: `tests sinkall`'s slider leg. A level set through
// `status::set_volume` (Settings' slider, the status menu, Softy, AVRCP) reaches its carrier by the master stage's one
// hand-off (`mixer::level_changed`): HDA = the codec amp verb `set_volume` issues (`by=amp`); USB = the device's Feature
// Unit SET_CUR (`uac::volume_state`'s count moves, `by=set-cur`); a USB device with no Volume control is the mixer's
// (`by=mixer`, no device write, not measured). slider_ms = ms from the call to the carrier holding the level, with a
// Player source playing on that sink; the worst over the live sinks; PASS in `sinkall_selftest` needs <= SINKALL_SLIDER_MS
// (one 10 ms period + 10 ms). Wire: `[sinkall] leg slider sink= by=<amp|set-cur|mixer> level=<a>-><b> slider_ms= closed=`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
const SINKALL_SLIDER_MS: u64 = crate::audio::mixer::PERIOD_US as u64 / 1000 + 10;

/// The worst slider latency over the sinks whose alert leg was `ok` (u64::MAX when a carrier did not take the level,
/// a source did not close, or nothing was measured).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_slider(hda: &str, usb: &str) -> u64 {
    let (mut worst, mut measured) = (0u64, false);
    for (s, k, st) in [("hda", 0usize, hda), ("usb", 1usize, usb)] {
        if st != "ok" || crate::audio::sink(s).is_err() {
            continue;
        }
        if let Some(ms) = sinkall_slider_on(s, k) {
            worst = worst.max(ms);
            measured = true;
        }
    }
    if measured { worst } else { u64::MAX }
}

/// (SET_CUR rounds the USB device took, its Feature Unit carries the volume now); (0, false) without `uac`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_usb_sets() -> (u32, bool) {
    #[cfg(feature = "uac")]
    return (crate::drivers::usb::uac::volume_state().0, crate::drivers::usb::uac::volume_on_device());
    #[cfg(not(feature = "uac"))]
    (0, false)
}

/// One sink's slider leg: Some(ms) measured (u64::MAX when the carrier did not take it or the source did not close),
/// None when the sink's level is the mixer's own (no device write to measure).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_slider_on(sink: &str, k: usize) -> Option<u64> {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    use crate::video::status;
    const LONG: u64 = 48_000 * 4;
    if play::fixture_source("player").is_err() {
        return Some(u64::MAX);
    }
    // it plays (its frames are heard), not only taken: the stream comes up on a task (PUMPHDA B1091), and a level set under that
    // start waits for the codec's lock, 30 ms here
    let steady = play::pump_until(3_000, || play::fixture_feed(LONG) >= 9_600 && mixer::output() == Some(sink) && matches!(play::position_ms(), 100..=60_000));
    let (l0, m0) = status::volume();
    let lv = if l0 >= 16 { 15 } else { l0 + 1 };
    let by = if k == 0 { "amp" } else if sinkall_usb_sets().1 { "set-cur" } else { "mixer" };
    let s0 = sinkall_usb_sets().0;
    let t0 = crate::arch::ms();
    let amp = status::set_volume(lv, m0);
    let held = steady
        && match by {
            "amp" => amp,
            "set-cur" => play::pump_until(1_000, || {
                let _ = play::fixture_feed(LONG);
                sinkall_usb_sets().0 != s0
            }),
            _ => false,
        };
    let ms = if held { crate::arch::ms().saturating_sub(t0) } else { u64::MAX };
    let _ = status::set_volume(l0, m0);
    play::stop();
    let closed = play::pump_until(500, || mixer::sources() == 0);
    serial_println!(
        "[sinkall] leg slider sink={} by={} level={}->{} slider_ms={} closed={}",
        sink, by, l0, lv, if by == "mixer" { -1 } else { ms as i64 }, closed as u8
    );
    if by == "mixer" {
        return if closed { None } else { Some(u64::MAX) };
    }
    Some(if closed { ms } else { u64::MAX })
}

// ══════════════ XHCIHOLDDCI (rmbp-ledger B795) — `tests usbsuspend`'s held leg — TAIL-APPENDED ══════════════

/// XHCIHOLDDCI (B795, BP-power-7): while the ports are SUSPENDED, queue the xHCI keyboard's GET_REPORT over EP0
/// (`held_report_queue`: its doorbell is held and remembered). `Err` = the leg's word (`phase`, `none`, `unheld`, `busy`).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_held_queue(in_u3: bool) -> Result<u64, &'static str> {
    if !in_u3 {
        return Err("phase");
    }
    let t0 = crate::arch::ms();
    loop {
        match crate::drivers::xhci::claim() {
            Ok(mut x) => return x.held_report_queue(),
            Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
            Err(_) => return Err("busy"),
        }
    }
}

/// XHCIHOLDDCI (B795): after UP, the held GET_REPORT's completion (`held_report_collect`): `ok` = a report of bytes,
/// `fail` = an error or no bytes, `lost` = its pending was replaced; a queue refusal passes its own word through.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_held_collect(queued: Result<u64, &'static str>) -> &'static str {
    let phys = match queued {
        Ok(p) => p,
        Err(w) => return w,
    };
    let t0 = crate::arch::ms();
    loop {
        match crate::drivers::xhci::claim() {
            Ok(mut x) => {
                return match x.held_report_collect(phys) {
                    Some((cc, len)) if matches!(cc, 1 | 13) && len > 0 => "ok",
                    Some(_) => "fail",
                    None => "lost",
                };
            }
            Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
            Err(_) => return "busy",
        }
    }
}

// SUBSCRIBEKEEP (rmbp-ledger B796, BP-security-18) — TAIL-APPENDED: `tests settingsmap`'s ring leg. The last-changed ring is
// `prefs_client`'s own (on at its first reader, sticky), so a session switch reaches the look and the locale with NO kernel
// subscriber at all. The leg holds every subscriber off (`prefs_client::subscriber_hold`: the lock's, Settings' and this
// fixture's `subscribe()` are no-ops), runs one settle pass of the consumers, and reads `on=` BEFORE the fixture touches the
// ring (a consumer, not the fixture, switched it on). The switch is `prefs::reload_session` against a COPY of the tree with
// `system.look` and `system.locale.first_day` flipped (the store is never written: nothing to put back, no glass switch), so
// exactly those two keys' PrefChanged are posted (`changed=2`). `look=` / `locale=` are the ring's answer for each consumer's
// own keys (`changed_since` from the fixture's mark); with a user session open the consumers' own passes run and their bus
// GETs are counted (look >= 1, locale >= 3 — the re-read the switch caused); no session -> `na` (both read nothing without
// one). The re-read is counted by its GETs and not by its `via=` word: a switch's re-read prints `via=bus` (look.rs:118,
// locale.rs:405); `via=login` is only each consumer's first-ever read (`SEEN_CHANGES == u32::MAX`). `queued=0`: with the
// subscribers held, the Settings queue took no frame (`CHANGED_N` did not move).
// `:: SETTINGSMAP: ring leg subscriber=held changed=<n> queued=<n> on=<0|1> look=<hit|miss> locale=<hit|miss> look_gets=<n|na> locale_gets=<n|na> -> PASS|FAIL :: ring=<owned|lost> ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn settingsmap_ring_leg() {
    use crate::prefs::{key, PrefValue, NS};
    use crate::prefs_client as pc;
    use prefs_core::appearance as ap;
    fn settle() {
        let _ = crate::video::settings::bus_changes();
        crate::video::look::service();
        let _ = crate::clock::locale::service();
        #[cfg(feature = "login")]
        let _ = crate::video::lock::prefs_pass();
    }
    let mut wb = [0u8; crate::prefs::WHO_BUF];
    let session = crate::prefs::user_name_in(&mut wb).is_some();
    let _ = pc::subscriber_hold(true);
    settle(); // every earlier change behind each consumer's mark
    let on = pc::ring_on(); // read before the fixture's own ring read below
    let m0 = pc::changed_mark();
    let q0 = pc::CHANGED_N.load(Ordering::Acquire);
    let mut old = crate::prefs::snapshot();
    let lv = if old.get(NS, ap::LOOK_KEY).and_then(|v| v.as_str()) == Some(ap::LOOKS[1]) { ap::LOOKS[0] } else { ap::LOOKS[1] };
    let fv = if old.get(NS, key::LOCALE_FIRST_DAY).and_then(|v| v.as_str()) == Some("sun") { "sat" } else { "sun" };
    let staged = old.set(NS, ap::LOOK_KEY, PrefValue::Str(alloc::string::String::from(lv))).is_ok()
        && old.set(NS, key::LOCALE_FIRST_DAY, PrefValue::Str(alloc::string::String::from(fv))).is_ok();
    let changed = if staged { crate::prefs::reload_session(&old) } else { 0 };
    let (_, look_hit) = pc::changed_since(m0, |ns, k| ns == NS && k == ap::LOOK_KEY);
    let (_, locale_hit) = pc::changed_since(m0, |ns, k| ns == NS && k.starts_with("locale."));
    let (look_gets, locale_gets) = if session {
        let g0 = pc::gets_total();
        crate::video::look::service();
        let g1 = pc::gets_total();
        let _ = crate::clock::locale::service();
        let g2 = pc::gets_total();
        (Some(g1.wrapping_sub(g0)), Some(g2.wrapping_sub(g1)))
    } else {
        (None, None)
    };
    #[cfg(feature = "login")]
    let _ = crate::video::lock::prefs_pass();
    let queued = pc::CHANGED_N.load(Ordering::Acquire).wrapping_sub(q0);
    let _ = pc::subscriber_hold(false);
    let need_on = cfg!(feature = "login") || session;
    let ok = staged && changed == 2 && queued == 0 && look_hit && locale_hit && (on || !need_on)
        && look_gets.map_or(true, |g| g >= 1) && locale_gets.map_or(true, |g| g >= 3);
    let na = |g: Option<u32>| g.map_or(alloc::string::String::from("na"), |g| format!("{}", g));
    serial_println!(
        ":: SETTINGSMAP: ring leg subscriber=held changed={} queued={} on={} look={} locale={} look_gets={} locale_gets={} -> {} :: ring={} ::",
        changed, queued, on as u8, if look_hit { "hit" } else { "miss" }, if locale_hit { "hit" } else { "miss" },
        na(look_gets), na(locale_gets), if ok { "PASS" } else { "FAIL" }, if ok { "owned" } else { "lost" }
    );
}

/// EHCIHUBDISC (rmbp-ledger B801, BP-input-21): `tests ehci` (R80: registered, never at boot) — the EHCI hub
/// status-change leg. The pure halves (bitmap decode, a port's subtree) run on every image; the live census needs a hub
/// on an EHCI bus, which QEMU cannot attach (its usb-hub is full speed, its EHCI ports high speed only), so QEMU reads
/// `SKIP(no-hub)` and the metal reads PASS once a hub's status endpoint is armed. `hub_change=` counts serviced changes; `recycled=` the pool slots a retired endpoint gave back (EHCIPOOLRECYCLE B807; its pure round-trip gates `subtree=`).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc", feature = "ehcihid"))]
fn ehci_hub_selftest() {
    crate::drivers::ehci::hubchange::selftest();
}

// PLAYSTARTGAP (rmbp-ledger B805; BP-audio-17) — TAIL-APPENDED: `tests sinkall`'s start leg. One second of the
// tone (`hda::play::fixture_source` / `fixture_feed`; the kernel reads no sound file since STRIACUT SR10301, so these numbers
// do not compare with the older TEST.WAV ones). start_gap_ms = the longest interval between two service passes of the HDA stream in
// its first second (`hda::play::start_gap_ms`, the flights' `[play] t=` cadence; f28 showed 479 ms on TEST.WAV), counted
// only when the stream's epoch moved (the stream is this play's). None (-1) = not measured: the live sink is not HDA, or the stream was not this play's. PASS in `sinkall_selftest` needs <= `REFILL_MS` (203). QEMU's
// VFS is fast: this leg cannot tell the old service-pass read from the new; the rmbp TEST.WAV flight is the measure.
// Wire: `[sinkall] leg start sink= done= epoch_moved= start_gap_ms= refill_ms= reattach= walk= crst= replayed=` (NETSPLIT B852: the opens' re-attach / full-probe deltas; HDASTART B869: the cold re-attaches (CRST) and the verbs replayed).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_start(sink: &str) -> Option<u64> {
    use crate::drivers::hda::play;
    if sink != "hda" {
        serial_println!("[sinkall] leg start sink={} -> not-measured (the ring is the HDA stream's)", sink);
        return None;
    }
    const N: u64 = 48_000;
    let e0 = play::epoch(); let sc0 = crate::drivers::hda::start_counts(); // NETSPLIT (B852) M3: how the open was served (re-attach vs full probe)
    let opened = play::fixture_source("player").is_ok();
    let fed = opened && play::pump_until(4_000, || play::fixture_feed(N) >= N);
    play::fixture_end();
    let done = fed && play::pump_until(4_000, || !play::busy());
    let moved = play::epoch() != e0;
    let gap = if !done { Some(u64::MAX) } else if moved { play::start_gap_ms() } else { None };
    if !done {
        play::stop();
    }
    serial_println!(
        "[sinkall] leg start sink={} done={} epoch_moved={} start_gap_ms={} refill_ms={} reattach={} walk={} crst={} replayed={}",
        sink, done as u8, moved as u8, gap.map_or(-1, |g| g as i64), play::REFILL_MS, { let sc = crate::drivers::hda::start_counts(); sc.0.wrapping_sub(sc0.0) }, { let sc = crate::drivers::hda::start_counts(); sc.1.wrapping_sub(sc0.1) }, { let sc = crate::drivers::hda::start_counts(); sc.2.wrapping_sub(sc0.2) }, { let sc = crate::drivers::hda::start_counts(); sc.3.wrapping_sub(sc0.3) }
    );
    gap
}

// ══════════════ HELDSLOTEP0 (rmbp-ledger B804) — `tests usbsuspend`'s held-EP0 leg — TAIL-APPENDED ══════════════

/// HELDSLOTEP0 (B804, BP-power-7): a SECOND, xHCI-only suspend cycle (in the first, the LED push replayed in the restart pass
/// would replace the parked GET_REPORT, so the legs do not share a cycle). While SUSPENDED the held keyboard's lock-LED
/// bitmap is marked owed (`held_leds_probe`); `service_hid_leds`' SET_REPORT is refused by `ep0_control`'s one check and
/// owed; after the resume `endpoints_restart` replays it. `(word, refused, replayed)`: `ok` iff refused >= 1 and
/// replayed >= 1; `phase` (a phase timed out), `none` (no held xHCI keyboard), `busy` (no claim), else `fail`.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_held_ep0_leg(run: bool, wait: &dyn Fn(u64, &dyn Fn() -> bool) -> bool) -> (&'static str, u32, u32) {
    use crate::drivers::xhci::{self, suspend as xs};
    if !run {
        return ("phase", 0, 0);
    }
    xs::request(true);
    if !wait(2_000, &|| xs::suspended()) {
        xs::request(false);
        let _ = wait(2_000, &|| xs::up());
        return ("phase", 0, 0);
    }
    let t0 = crate::arch::ms();
    let marked = loop {
        match xhci::claim() {
            Ok(mut x) => break Some(x.held_leds_probe() && x.held_halt_probe()), // HELDMAP (B838): the held keyboard's interrupt-IN put on the halt queue too, so `service_hid_halts` meets the held slot
            Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
            Err(_) => break None,
        }
    };
    if marked == Some(true) {
        let _ = wait(500, &|| { let c = xs::census(); c.held_ep0_refused >= 1 && c.held_halt_owed >= 1 }); // HELDMAP (B838): the halt owed, nothing issued
    }
    xs::request(false);
    let up = wait(2_000, &|| xs::up());
    let c = xs::census();
    let word = match marked {
        None => "busy",
        Some(false) => "none",
        Some(true) if !up => "phase",
        Some(true) if c.held_ep0_refused >= 1 && c.replayed >= 1 && c.held_halt_replayed >= 1 && c.held_recovery == 0 => "ok", // HELDMAP (B838): the owed halt taken by the restart; no EP0 recovery on a held slot
        Some(true) => "fail",
    };
    (word, c.held_ep0_refused, c.replayed)
}

// IDLEUSBLEVEL (rmbp-ledger B808; BP-audio-16) — TAIL-APPENDED: `tests sinkall`'s idle-level leg. A level set while the
// mixer holds no output reaches the USB device's Feature Unit (`mixer::level_changed` -> `usb_level`, the EP0 door's
// SET_CUR on the next service pass), and the first period after the next `acquire` plays at it: the device's held level
// (`uac::volume_held`) is the new one when the first period is handed, and no SET_CUR raced it (`resent=0`). Runs before
// `sinkall_selftest` restores the person's sink. Wire: `[sinkall] leg idle-level sink=usb level=<a>-><b> idle_held=
// first_period= held_at_first= resent= closed= idle_level=<ok|FAIL>` or `… -> idle_level=skip reason=<no-device|no-unit|busy>`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_idle_level(usb: &str) -> &'static str {
    #[cfg(feature = "uac")]
    {
        use crate::audio::mixer;
        use crate::drivers::hda::play;
        use crate::drivers::usb::uac;
        use crate::video::status;
        const LONG: u64 = 48_000 * 4;
        let skip = |why: &str| {
            serial_println!("[sinkall] leg idle-level sink=usb -> idle_level=skip reason={}", why);
            "skip"
        };
        if usb != "ok" || crate::audio::sink("usb").is_err() {
            return skip("no-device");
        }
        if !uac::volume_on_device() {
            return skip("no-unit");
        }
        if !play::pump_until(1_000, || mixer::sources() == 0 && mixer::output().is_none()) {
            return skip("busy");
        }
        let (l0, m0) = status::volume();
        let lv = if l0 >= 8 { l0 - 4 } else { l0 + 4 };
        let _ = status::set_volume(lv, m0);
        let took = play::pump_until(1_000, || uac::volume_held() == Some((lv, m0)));
        let idle = mixer::output().is_none();
        let (s0, d0) = (uac::volume_state().0, mixer::delivered()[1]);
        let first = play::fixture_source("player").is_ok()
            && play::pump_until(1_000, || {
                let _ = play::fixture_feed(LONG);
                mixer::delivered()[1] > d0
            });
        let held = uac::volume_held();
        let resent = uac::volume_state().0 != s0;
        play::stop();
        let closed = play::pump_until(500, || mixer::sources() == 0);
        let _ = status::set_volume(l0, m0);
        let ok = took && idle && first && held == Some((lv, m0)) && !resent && closed;
        serial_println!(
            "[sinkall] leg idle-level sink=usb level={}->{} idle_held={} first_period={} held_at_first={} resent={} closed={} idle_level={}",
            l0, lv, (took && idle) as u8, first as u8, held.map_or(-1, |(l, _)| l as i32), resent as u8, closed as u8, if ok { "ok" } else { "FAIL" }
        );
        if ok { "ok" } else { "FAIL" }
    }
    #[cfg(not(feature = "uac"))]
    {
        let _ = usb;
        "not-built"
    }
}

/// WIFIDATA (rmbp-ledger B803) — TAIL-APPENDED: the SECOND word after the fixture name (`tests wifi <ssid> <gw>`:
/// the gateway S10a's ARP asks for), read by `wifi::verb` through `arg2()`; `None` when absent. Set on `run`'s
/// argument line beside `ARG`, under the same knob as its one reader.
#[cfg(feature = "wifi")]
static ARG2: crate::sync::Mutex<Option<alloc::string::String>> = crate::sync::Mutex::new(None);
#[cfg(feature = "wifi")]
fn arg2_set(a: Option<&str>) { *ARG2.lock() = a.map(alloc::string::String::from); }
#[cfg(feature = "wifi")]
pub fn arg2() -> Option<alloc::string::String> { ARG2.lock().clone() }

/// TRACKPADMT (rmbp-ledger B818, BP-input-20) — TAIL-APPENDED: `tests trackpadmt` (R80: registered, never at boot). The
/// Wellspring TYPE2 contacts KAT: flight 37's TPRAW2 frame and frames derived from it through the live route
/// (`ehci::mtreport::selftest`). QEMU has no pad: the KAT is the leg, metal is the measure.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn trackpadmt_selftest() {
    crate::drivers::ehci::mtreport::selftest();
}

// TEXTSCALE2 (rmbp-ledger B814): `tests textscale2` — after a font-size set, the windowed shell repaints at the console's
// new cell (`console::shell_face`, written by the render task's `font_follow`) and Aether's chrome face restyles (its
// `[aether] restyle font_size=<px>` line, through its `system.display.` subscription). `tests textscale` (TEXTSCALE) was
// not in this file at the cut, so this registers its own name.
// `:: TEXTSCALE2: shell=<ok|bad|skip(..)> cell=<h0>-><h1> aether=<ok|bad|skip(..)> -> PASS|FAIL|SKIP ::`
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn textscale2_selftest() {
    use crate::prefs::PrefValue;
    const WANT: i64 = 20;
    let wait = |ms: u64, f: &mut dyn FnMut() -> bool| -> bool {
        let t0 = crate::arch::ms();
        loop {
            if f() {
                return true;
            }
            if crate::arch::ms().saturating_sub(t0) >= ms {
                return false;
            }
            crate::arch::sched::yield_now();
        }
    };
    let was = crate::prefs::int("display.font_size", 9, 32);
    let want = if was == Some(WANT) { WANT - 4 } else { WANT };
    let h0 = crate::video::text::grid_cell().1;
    let shell_row = crate::video::wm::shell_row_geometry().is_some();
    // Aether first (it must be running and subscribed before the set): the fixtures' launch path.
    #[cfg(feature = "aether")]
    let aether_run = textscale2_aether_spawn();
    let set_ok = crate::prefs::set(crate::prefs::NS, "display.font_size", PrefValue::Int(want)).is_ok();
    let moved = set_ok && wait(2_500, &mut || {
        crate::video::text::service();
        crate::video::text::grid_cell().1 != h0
    });
    let h1 = crate::video::text::grid_cell().1;
    let shell = if !shell_row {
        "skip(no-shell-window)"
    } else if moved && wait(3_000, &mut || {
        let (e, rows, _, ch) = crate::console::shell_face();
        e == crate::video::text::epoch() && ch == h1 && rows > 0
    }) {
        "ok"
    } else {
        "bad"
    };
    #[cfg(feature = "aether")]
    let aether = match aether_run {
        Some((pid, slot)) => {
            let hit = set_ok && wait(4_000, &mut || crate::serial_line::line_watch_hit());
            crate::serial_line::line_watch_disarm();
            let _ = crate::arch::syscall::bg_kill(pid, slot);
            if hit { "ok" } else { "bad" }
        }
        None => "skip(no-aether-image)",
    };
    #[cfg(not(feature = "aether"))]
    let aether = "skip(no-aether-knob)";
    // FIXTURESAFE (SR10275): a key the person never set goes back to unset, not to a stored default.
    let _ = match was { Some(w) => crate::prefs::set(crate::prefs::NS, "display.font_size", PrefValue::Int(w)).is_ok(), None => crate::prefs::unset(crate::prefs::NS, "display.font_size").is_ok() };
    let bad = shell == "bad" || aether == "bad" || !set_ok;
    let v = if bad { "FAIL" } else if shell == "ok" && aether == "ok" { "PASS" } else { "SKIP" };
    crate::serial_line::tail_arm();
    serial_println!(":: TEXTSCALE2: shell={} cell={}->{} aether={} set={} -> {} ::", shell, h0, h1, aether, set_ok as u8, v);
}

/// TEXTSCALE2: AETHER.ELF launched the way the fixtures launch it (`tests aether`'s path: the program volume, the
/// production spawn), held until its page report (its first `theme::due` has subscribed by then); the restyle
/// watch is armed on return. `Some((pid, slot))` running, `None` absent or refused.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "aether"))]
fn textscale2_aether_spawn() -> Option<(u64, u64)> {
    use crate::arch::syscall as sc;
    let fs = crate::fs::rootdisk::program_source().ok()?;
    let cap = sc::user_image_cap();
    let de = fs.find_app("AETHER.ELF").ok().filter(|d| d.size != 0 && d.size as usize <= cap)?;
    let mut img = alloc::vec::Vec::new();
    fs.read_file(&de, &mut img, cap).ok()?;
    crate::fs::appres::sight("/apps/AETHER.ELF");
    crate::serial_line::line_watch_arm(":: AETHER: page");
    let Ok((pid, slot, _)) = sc::spawn_user_image_bg(&img) else {
        crate::serial_line::line_watch_disarm();
        return None;
    };
    crate::video::wm::app_name_arm_launch(sc::owner_of_launch(slot), "/apps/AETHER.ELF");
    let t0 = crate::arch::ms();
    while !crate::serial_line::line_watch_hit() && crate::arch::ms().saturating_sub(t0) < 20_000 {
        crate::arch::sched::yield_now();
    }
    let up = crate::serial_line::line_watch_hit();
    crate::serial_line::line_watch_arm("[aether] restyle font_size=");
    if !up {
        crate::serial_line::line_watch_disarm();
        let _ = sc::bg_kill(pid, slot);
        return None;
    }
    Some((pid, slot))
}

// ══════════════ SLEEP2 (rmbp-ledger B812, BP-power-7) — `tests sleep`'s xHCI leg — TAIL-APPENDED ══════════════
// Flight 37 (image 30): `tests sleep` printed PASS while the xHCI control endpoint never answered again (1267 EP0
// sync-pump timeouts). `tests sleep` is now LIDSLEEP's own fixture (`lidsleep::sleep_selftest`, unchanged) and then
// this leg: the resume has finished, no synchronous EP0 timed out across the fixture and the 5 s after its last wake,
// no port is stuck, and EP0 answers after the wake (`kbd_report_probe`, the xHCI keyboard's GET_REPORT).

/// `tests sleep` (registered on the SLEEP line): the sleep fixture, then (`wc`) the xHCI leg.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))] // L2: `video::lidsleep` is `wc`-gated on x86; the registration already sits in the `wc` block
fn sleep_usb_selftest() {
    #[cfg(feature = "wc")] let to0 = crate::drivers::xhci::suspend::ep0_timeouts(); #[cfg(feature = "wc")] let rs0 = crate::drivers::xhci::suspend::census().reset;
    crate::video::lidsleep::sleep_selftest();
    #[cfg(feature = "wc")] sleep_xhci_leg(to0, rs0);
}

/// `:: SLEEPUSB: suspended= resumed= stuck= ep0_timeouts= ep0_after_wake= reset= -> PASS|FAIL reason=…|SKIP reason=no-xhci ::`.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn sleep_xhci_leg(to0: u32, rs0: u32) {
    use crate::drivers::xhci::{self, suspend as xs};
    if matches!(xhci::claim(), Err(xhci::XhciClaimError::NotReady)) {
        serial_println!(":: SLEEPUSB: suspended=0 resumed=0 stuck=0 ep0_timeouts=0 ep0_after_wake=none reset=0 -> SKIP reason=no-xhci ::");
        return;
    }
    let t0 = crate::arch::ms();
    while !xs::up() && crate::arch::ms().wrapping_sub(t0) < 2_000 { crate::arch::sched::sleep_ms(5); }
    let up = xs::up();
    crate::arch::sched::sleep_ms(5_000);
    let mut probe = None;
    let t1 = crate::arch::ms();
    while probe.is_none() && crate::arch::ms().wrapping_sub(t1) < 1_000 {
        match xhci::claim() { Ok(mut x) => probe = Some(x.kbd_report_probe()), Err(_) => crate::arch::sched::sleep_ms(5) }
    }
    let ep0 = match probe {
        None => "busy",
        Some(None) => "none",
        Some(Some((cc, _, len))) if matches!(cc, 1 | 13) && len > 0 => "ok",
        Some(Some(_)) => "fail",
    };
    let timeouts = xs::ep0_timeouts().wrapping_sub(to0);
    let c = xs::census();
    let verdict = if timeouts > 0 {
        "FAIL reason=xhci-dead"
    } else if c.stuck > 0 {
        "FAIL reason=port-stuck"
    } else if ep0 == "fail" {
        "FAIL reason=xhci-dead"
    } else if !up {
        "FAIL reason=phase-timeout"
    } else {
        "PASS"
    };
    serial_println!(
        ":: SLEEPUSB: suspended={} resumed={} stuck={} ep0_timeouts={} ep0_after_wake={} reset={} -> {} ::",
        c.suspended, c.resumed, c.stuck, timeouts, ep0, c.reset.wrapping_sub(rs0), verdict
    );
}

// AUTOLOCK2 (rmbp-ledger B819, BP-security-18) — TAIL-APPENDED, so no line above moves. CHARTER: the fixture's credential
// is held to the lock's ONE verdict (`users::verify`, the same fn the screen's `Job::Unlock` calls; the users record's
// PBKDF2, never the keyed root's KDF) before `tests autolock` raises the screen. FLIGHT 37 boot 3: the bench's first user
// was a human's `una`, the name guard passed, the fixture typed the QEMU credential, was refused and left the machine
// locked. Now a credential the session does not hold SKIPs and the screen is never raised. `Some(kdf_ms)` = it holds.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn autolock_credential(name: &[u8], pw: &[u8]) -> Option<u64> {
    let t0 = crate::arch::ms();
    let held = crate::fs::users::verify(name, pw);
    let kdf_ms = crate::arch::ms().saturating_sub(t0);
    if held {
        return Some(kdf_ms);
    }
    serial_println!(":: AUTOLOCK: entered=0 leaked_keys=0 reopened=- table_same=- ms=- -> SKIP reason=credential-not-fixture verify=users kdf_ms={} ::", kdf_ms);
    None
}

/// **`tests a11yfilters`** (A11YFILTERS B705, then A11YSHADOW rmbp-ledger B816, BP-video-25): the settings fixture
/// unchanged, then [`a11yshadow_leg`].
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn a11yfilters_selftest() {
    crate::video::settings::selftest_a11yfilters();
    a11yshadow_leg();
}

/// A11YSHADOW (B816) — a window that did NOT present keeps no stale shadow under a colour filter. One 8x8 window
/// (focussteal's idiom: the user's verb, so it is mapped focused and on top) at the panel's centre casts; with the
/// filter off a scanout word in its bottom shadow margin (alpha > 0, no window box over it, clear of the sprite) is
/// read; then the filter changes through the ONE call Settings makes (`a11yfilter::changed`: the latch, the looks epoch,
/// damage-all, a full present) and the window presents nothing; up to 8 composite passes, and the word must be the
/// inverted one (`before ^ 0xFFFFFF` — invert is exact on the same unfiltered source). Without the epoch follow the
/// shadow extent is never re-laid (the occluders keep the desktop layer off it) and the word stays `before`: FAIL.
/// Every latch, the focus and the window are restored.
/// `[a11y] shadow_follows=<ok|FAIL> win=<id> at=<x>,<y> alpha=<a> before=<hex> after=<hex> want=<hex> passes=<n>`
/// `:: A11YSHADOW: shadow_follows=ok relaid=<n> -> PASS ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn a11yshadow_leg() {
    use crate::origin::{with, Origin};
    use crate::video::blitter::a11yfilter as af;
    use crate::video::wm::{self, desktop};
    static SURF: [u32; 64] = [0; 64];
    const OWNER: u64 = 0xA115;
    const _: () = assert!(!wm::is_kernel_owner(OWNER));
    const PASSES: usize = 8;
    let read = |x: usize, y: usize| crate::video::WRITER.lock().read_pixel(x, y);
    // The filter change as the Settings seam makes it: the ONE call (`a11yfilter::changed`, A11YFILTER B857).
    let change = |m: usize, inv: bool| {
        let _ = af::changed(m, inv);
    };
    let pause = || {
        let t = crate::arch::ms() + 5;
        while crate::arch::ms() < t {
            crate::arch::sched::yield_now();
        }
    };
    let Some(pi) = crate::video::panel_info_nonblocking().filter(|p| p.width != 0 && p.height != 0) else {
        serial_println!(":: A11YSHADOW: -> SKIP (no panel) ::");
        return;
    };
    let (m0, i0) = (af::mode(), af::invert());
    let saved = wm::focus_asid();
    with(Origin::Glass, || wm::spawn_focus_arm(OWNER));
    let win = wm::create(OWNER, &raw const SURF as usize, core::mem::size_of_val(&SURF), 8, 8, 32, b"a11ysh");
    if win == wm::WIN_NONE {
        wm::spawn_focus_forget(OWNER);
        serial_println!(":: A11YSHADOW: -> SKIP (window table full) ::");
        return;
    }
    if wm::spawn_focus_take(OWNER) {
        wm::focus_changed(OWNER);
    }
    let _ = wm::move_to(win, pi.width / 2, pi.height / 2);
    if m0 != 0 || i0 {
        change(0, false);
    }
    wm::composite(); let box0 = a11yshadow_settle(win); let mut moved = false; // F39A11Y (rmbp-ledger B1101): the row settled before the probe point is chosen (fn at this file's tail). LINE-NEUTRAL fold, code first.
    // The probe point: the bottom margin of this window's cast, alpha > 0, no window box over it, clear of the sprite.
    let sprite = crate::video::cursor::sprite_box();
    let clear_of_sprite = |x: i32, y: i32| match sprite {
        Some((bx, by, bw, bh)) => {
            let (bx, by) = (bx as i32 - 4, by as i32 - 4);
            x < bx || y < by || x >= bx + bw as i32 + 8 || y >= by + bh as i32 + 8
        }
        None => true,
    };
    let mut at: Option<(i32, i32, u32)> = None;
    if let Some(c) = desktop::casts_now().iter().find(|c| c.id == win).copied() {
        let (_, _, _, ey1) = c.extent();
        let mid = (c.x0 + c.x1) / 2;
        'rows: for y in c.y1..ey1.min(pi.height as i32) {
            for x in [mid, mid - 8, mid + 8, c.x0 + 2, c.x1 - 3] {
                if x < 0 || x >= pi.width as i32 || wm::hit_test(x, y).is_some() || !clear_of_sprite(x, y) {
                    continue;
                }
                let mut al = 0u32;
                c.for_each_alpha(y, x, x + 1, |_, a| al = a);
                if al >= 8 {
                    at = Some((x, y, al));
                    break 'rows;
                }
            }
        }
    }
    let (verdict, relaid, calls, extra) = match at {
        None => {
            serial_println!(":: A11YSHADOW: -> SKIP (no shadow pixel clear of the windows and the sprite) ::");
            (None, 0, 0, 0)
        }
        Some((x, y, al)) => {
            let (ux, uy) = (x as usize, y as usize);
            let before = read(ux, uy).unwrap_or(0);
            let want = before ^ 0x00FF_FFFF;
            let r0 = wm::a11yshadow::relays();
            let (c0, w0) = (af::changes(), desktop::relay_walks()); // A11YFILTER (B857): the change's calls and the re-lay's damage-alls
            change(0, true);
            let (mut after, mut passes) = (before, 0usize);
            while passes < PASSES {
                wm::composite();
                passes += 1;
                after = read(ux, uy).unwrap_or(0);
                if after == want {
                    break;
                }
                pause();
            }
            let relaid = wm::a11yshadow::relays().wrapping_sub(r0);
            let (calls, extra) = (af::changes().wrapping_sub(c0), desktop::relay_walks().wrapping_sub(w0));
            serial_println!("[a11y] shadows stale passes={} covered={}", 1 + extra, crate::video::theme::epoch());
            let ok = after == want && before != want; let (names, mv) = a11yshadow_names(win, OWNER, box0, x, y); moved = mv; // F39A11Y (B1101): box0/box1, the cast, the occluders and the focus at the point. LINE-NEUTRAL fold, code first.
            serial_println!(
                "[a11y] shadow_follows={} win={} at={},{} alpha={} before={:06x} after={:06x} want={:06x} passes={} {}",
                if ok { "ok" } else { "FAIL" }, win, x, y, al, before, after, want, passes, names
            );
            (Some(ok), relaid, calls, extra)
        }
    };
    let (cpass, lpass, cwalks) = shadowcover_legs(); change(m0, i0); // SHADOWDAMAGE (rmbp-ledger B865): the CONTRAST and lens bumpers' re-lays, counted (fn at this file's tail). LINE-NEUTRAL fold, code first.
    wm::focus_changed(saved);
    wm::close(win);
    wm::composite();
    if let Some(ok) = verdict {
        let pass = ok && calls == 1 && extra == 0 && cpass == 1 && lpass != "0" && cwalks == 0 && !moved; // F39A11Y (B1101): a row that moved under the probe is a FAIL named `moved=1`
        serial_println!(
            ":: A11YSHADOW: shadow_follows={} relaid={} changed_calls={} extra_pass={} contrast_pass={} lens_pass={} relay_walks={} moved={} -> {} ::",
            if ok { "ok" } else { "FAIL" }, relaid, calls, extra, cpass, lpass, extra + cwalks, moved as u8, if pass { "PASS" } else { "FAIL" }
        );
    }
}

// BOOTLIST (rmbp-ledger B817, R132) — TAIL-APPENDED. Peter (flight 37): "we need a better way to run these tests". The
// bench typed 71 verbs one by one over the serial door at 40–90 s a verb; the list went dark twice behind a slow fixture
// and the typer typed into a dead door and into a lock screen. Now the kernel runs the flight's list ITSELF from the ESP
// at the boot's first `[desktop] built` ([`bootlist`]). `run`'s budget hook: a list fixture abandoned at its budget is
// still inside `run` when it returns; [`RUN_GEN`] keeps that late return off `CUR` and `RUNNING` (the folds at `run`).

/// BOOTLIST (B817): `run`'s generation — bumped by [`supersede`]; a run whose generation moved touches neither CUR nor RUNNING.
static RUN_GEN: AtomicU32 = AtomicU32::new(0);

/// BOOTLIST (B817): the list fixture `name` overran its budget. Only when `run` is executing THAT fixture now (never the
/// seat's own run, never an outer `tests bootlist`): retire the run — CUR and RUNNING free for the next fixture. `true` when retired.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn supersede(name: &str) -> bool {
    if !(RUNNING.load(Ordering::Acquire) && running_is(name)) {
        return false;
    }
    RUN_GEN.fetch_add(1, Ordering::AcqRel);
    *CUR.lock() = "";
    RUNNING.store(false, Ordering::Release);
    true
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod bootlist {
    //! CHARTER: Kernel — kernel-by-ruling R132 (BOOTLIST: the kernel runs the flight's fixture list from the ESP at the first [desktop] built; seam: kernel-only)
    //!
    //! BOOTLIST (rmbp-ledger B817). [`start`] (from `boot::oldest_say`, the boot's first `[desktop] built`) spawns ONE
    //! `bootlist` worker. It waits for the services and the session, reads `/boot/TESTS.LIST` through the mount table
    //! (absent: one line, nothing runs; no rebuild changes the list), [`parse`]s it, and [`run_list`]s it: one verb at a
    //! time, each on its own `bootlist-fx` child through `tests::shell_verb` — the path a typed `tests <v>` takes, so the
    //! fixture's own `::` lines and `:: TESTS: run` / `:: TESTS: ran=` are unchanged — watched by TESTWATCH, with a
    //! per-fixture budget (default 60 s, `@<s>` per line). An overrun prints `:: <VERB>: -> SKIP(budget <s>s) ::` and the
    //! list moves on; the child is left where it is, never killed. The HEAVY tier (`HEAVY:` lines, and nameindextx /
    //! abimage wherever they sit) runs after the light tier's summary, or only on a boot after the first-user boot when
    //! `/boot/TESTS.HEAVY` says `boot2`. Before each fixture the worker waits out a lock, the login screen and a `tests`
    //! the seat typed (`[bootlist] paused why=<lock|login|tests-busy>`). The door is never taken.
    //!
    //! HONEST LIMITS: pass/fail/skip is the verdict tap's PASS/FAIL delta across the fixture, so an abandoned fixture's
    //! late verdict lands in the delta of whichever fixture runs then; an abandoned fixture keeps running beside the next. BOOTLISTARM (rmbp-ledger B874): the same module on the aarch64 desktop family (Pi, Orin), started by the same `boot::oldest_say` call (the crystal login's `desktopbuild::build` reaches it there too); the arch differences, the ONE overrun path (`abandon`: the child marked abandoned and named; its later return counted `late=`) and the `@<board>` identity live in `bootlist_arm` at the file's end (LINE-NEUTRAL: every line of this module changed in place). aarch64 limit: a fixture child that never yields holds its core, so the budget fires only when it yields.
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
    use core::sync::atomic::{AtomicBool, AtomicU32};

    pub const LIST_PATH: &str = "/boot/TESTS.LIST";
    pub const HEAVY_PATH: &str = "/boot/TESTS.HEAVY";
    const LIST_CAP: usize = 64 * 1024;
    pub const BUDGET_DEFAULT_S: u32 = 60;
    const BUDGET_MAX_S: u32 = 3600;
    /// Heavy wherever they appear (flight 37: NAMEINDEXTX 5 min under MOUNT+CARD, ABIMAGE 9 min on the card).
    const HEAVY_ALWAYS: &[&str] = &["nameindextx", "abimage"];
    /// The child's stack: the shell-job's (`shelltask.rs` STACK).
    const STACK: usize = 64 * 1024;
    const POLL_MS: u64 = 50;
    const PROBE: &str = "# probe (BOOTLIST B817)\nprobefast\nprobeslow @1\nprobeboard @elsewhere\nHEAVY:\nprobeheavy @probe\n";

    /// One list line.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Entry {
        /// The fixture name, and its one argument when the line carries one (`play flac`).
        pub words: Vec<String>,
        pub budget_s: u32,
        pub heavy: bool,
    }

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    struct Tally {
        ran: u32,
        pass: u32,
        fail: u32,
        skip: u32,
        budget_skips: u32,
    }

    struct Job {
        seq: u32,
        words: Vec<String>,
        exec: Option<fn(&[String])>,
    }

    static STARTED: AtomicBool = AtomicBool::new(false);
    static GEN: AtomicU32 = AtomicU32::new(0);
    /// The highest generation whose child returned (generations only grow, so a late child never hides a newer one).
    static DONE: AtomicU32 = AtomicU32::new(0);
    /// Children inside their fixture now (abandoned ones included).
    static LIVE: AtomicU32 = AtomicU32::new(0);
    static JOB: crate::sync::Mutex<Job> = crate::sync::Mutex::new(Job { seq: 0, words: Vec::new(), exec: None });

    fn ms() -> u64 {
        crate::arch::ms()
    }

    #[allow(dead_code)] fn place() -> usize {
        super::bootlist_arm::place()
    }

    /// The list's text -> its entries. PURE. One verb per line (a leading `tests` is allowed, one argument word kept),
    /// `#` starts a comment, blank lines skipped, `HEAVY:` puts every later line in the heavy tier, `@<s>` is the budget, `@<board>` (a letter first) limits the line to the named boards and counts it `other` elsewhere (BOOTLISTARM B874; untagged = every board).
    pub fn parse(text: &str, board: &str) -> (Vec<Entry>, u32) {
        let mut out = Vec::new(); let mut other = 0u32;
        let mut heavy_tier = false;
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line.eq_ignore_ascii_case("HEAVY:") {
                heavy_tier = true;
                continue;
            }
            let mut words: Vec<String> = Vec::new();
            let mut budget_s = BUDGET_DEFAULT_S; let (mut tagged, mut mine) = (false, false);
            for w in line.split_whitespace() {
                if let Some(s) = w.strip_prefix('@') { if s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) { tagged = true; mine |= s.eq_ignore_ascii_case(board); continue; }
                    if let Ok(n) = s.trim_end_matches('s').parse::<u32>() {
                        budget_s = n.clamp(1, BUDGET_MAX_S);
                    }
                    continue;
                }
                if words.is_empty() && w == "tests" {
                    continue;
                }
                if words.len() < 2 {
                    words.push(String::from(w));
                }
            }
            if words.is_empty() {
                continue;
            }
            if tagged && !mine { other += 1; continue; } let heavy = heavy_tier || HEAVY_ALWAYS.contains(&words[0].as_str());
            out.push(Entry { words, budget_s, heavy });
        }
        (out, other)
    }

    /// Does the heavy tier run on THIS boot? PURE. `boot2` mode: only on a boot whose desktop came from the login
    /// screen (`boot::ignite_from`), never the first-user boot.
    pub fn heavy_now(boot2: bool, from: &str) -> bool {
        !boot2 || from == "login-screen"
    }

    /// The first [desktop] built of the boot (`boot::oldest_say`): spawn the one worker and return.
    pub fn start() {
        if STARTED.swap(true, AcqRel) {
            return;
        }
        super::bootlist_arm::go("bootlist", worker, 0, Some(48 * 1024)); // SR10335: 25,080 B by calls on x86, 20,448 on the Orin
    }

    fn worker(_arg: usize) {
        while !crate::boot::services_up() {
            super::bootlist_arm::sleep(250);
        }
        wait_clear();
        let mt = crate::shell::vfs_mount_table();
        let bytes = match mt.read(LIST_PATH, 0, LIST_CAP) {
            Ok(b) => b,
            Err(_) => {
                serial_println!("[bootlist] list=absent path={} (nothing runs)", LIST_PATH);
                return;
            }
        };
        let boot2 = matches!(mt.read(HEAVY_PATH, 0, 64), Ok(b) if String::from_utf8_lossy(&b).split_whitespace().next() == Some("boot2"));
        drop(mt);
        let text = String::from_utf8_lossy(&bytes);
        let (entries, other) = parse(&text, super::bootlist_arm::board());
        let from = crate::boot::ignite_from();
        let heavy = entries.iter().filter(|e| e.heavy).count();
        serial_println!(
            "[bootlist] list src={} bytes={} light={} heavy={} heavy_mode={} boot={} cpu={} board={} other={}",
            LIST_PATH, bytes.len(), entries.len() - heavy, heavy, if boot2 { "boot2" } else { "after" }, from, crate::arch::percpu::this_cpu().cpu_index, super::bootlist_arm::board(), other
        );
        let _ = run_list(&entries, exec_tests, true, heavy_now(boot2, from));
    }

    /// The light tier, the light summary, then (when `heavy_now`) the heavy tier and the final summary. Returns the
    /// cumulative tally and every summary it printed.
    fn run_list(entries: &[Entry], exec: fn(&[String]), gated: bool, heavy_now: bool) -> (Tally, Vec<(Tally, &'static str)>) {
        let t0 = ms();
        let mut t = Tally::default();
        let mut said = Vec::new();
        for e in entries.iter().filter(|e| !e.heavy) {
            one(e, exec, gated, &mut t);
        }
        let n_heavy = entries.iter().filter(|e| e.heavy).count();
        let word = if n_heavy == 0 { "none" } else { "deferred" };
        summary(&t, word, t0); super::bootlist_arm::tally_say();
        said.push((t, word));
        if n_heavy == 0 || !heavy_now {
            return (t, said);
        }
        serial_println!("[bootlist] tier=heavy n={} (after the light tier's summary)", n_heavy);
        for e in entries.iter().filter(|e| e.heavy) {
            one(e, exec, gated, &mut t);
        }
        summary(&t, "ran", t0); super::bootlist_arm::tally_say();
        said.push((t, "ran"));
        (t, said)
    }

    fn summary(t: &Tally, heavy: &str, t0: u64) {
        serial_println!(":: BOOTLIST: ran={} pass={} fail={} skip={} heavy={} ms={} ::", t.ran, t.pass, t.fail, t.skip, heavy, ms().saturating_sub(t0));
    }

    /// One entry on its own child, bounded by its budget.
    fn one(e: &Entry, exec: fn(&[String]), gated: bool, t: &mut Tally) {
        if gated {
            wait_clear();
        }
        let seq = GEN.fetch_add(1, AcqRel).wrapping_add(1);
        {
            let mut j = JOB.lock();
            j.seq = seq;
            j.words = e.words.clone();
            j.exec = Some(exec);
        }
        let before = super::verdicts();
        t.ran += 1;
        super::bootlist_arm::go("bootlist-fx", child, seq as usize, Some(STACK));
        let t0 = ms();
        let budget_ms = e.budget_s as u64 * 1000;
        loop {
            if DONE.load(Acquire) >= seq {
                break;
            }
            let age = ms().saturating_sub(t0);
            if age >= budget_ms {
                super::bootlist_arm::abandon(&e.words[0], e.budget_s, seq, LIVE.load(Acquire));
                // BOOTLISTARM (B874): the run's retirement, the SKIP line and the abandon mark are `bootlist_arm::abandon`'s — ONE overrun path, both arches.
                t.skip += 1;
                t.budget_skips += 1;
                return;
            }
            super::bootlist_arm::sleep(if age < 200 { 5 } else { POLL_MS });
        }
        let after = super::verdicts();
        if after.1 != before.1 {
            t.fail += 1;
        } else if after.0 != before.0 {
            t.pass += 1;
        } else {
            t.skip += 1;
        }
    }

    /// The `bootlist-fx` child: its job's words (if its generation is still the current one), TESTWATCH around the fixture.
    fn child(arg: usize) {
        let seq = arg as u32;
        let (words, exec) = {
            let j = JOB.lock();
            if j.seq != seq {
                return;
            }
            (j.words.clone(), j.exec)
        };
        let Some(exec) = exec else { return };
        let mut line = String::from("tests");
        for w in &words {
            line.push(' ');
            line.push_str(w);
        }
        LIVE.fetch_add(1, AcqRel);
        super::bootlist_arm::watch_arm(&line);
        exec(&words);
        super::bootlist_arm::watch_disarm(); super::bootlist_arm::late(seq);
        LIVE.fetch_sub(1, AcqRel);
        DONE.fetch_max(seq, AcqRel);
    }

    /// The list's exec: the path a typed `tests <v>` takes (the registration chain, `run`), on a scratch console.
    fn exec_tests(words: &[String]) {
        let args: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
        let mut con = crate::console::Console::new();
        super::run_verb(&args, &mut con);
    }

    /// What holds the list before its next fixture: the lock, the login screen, a `tests` the seat typed.
    fn blocker() -> Option<&'static str> {
        #[cfg(feature = "login")]
        {
            if crate::video::lock::active() {
                return Some("lock");
            }
            if crate::video::crystal::login::is_open() {
                return Some("login");
            }
        }
        if super::RUNNING.load(Acquire) {
            return Some("tests-busy");
        }
        None
    }

    fn wait_clear() {
        let Some(mut why) = blocker() else { return };
        let t0 = ms();
        serial_println!("[bootlist] paused why={}", why);
        loop {
            super::bootlist_arm::sleep(250);
            match blocker() {
                None => break,
                Some(w) if w != why => {
                    serial_println!("[bootlist] paused why={}", w);
                    why = w;
                }
                Some(_) => {}
            }
        }
        serial_println!("[bootlist] resumed why={} after_ms={}", why, ms().saturating_sub(t0));
    }

    /// `tests bootlist`: inline under the verb; spawned on its own task when a boot source registers it (`tests-at-boot`).
    pub fn selftest() {
        if super::RUNNING.load(Acquire) && super::running_is("bootlist") {
            probe();
        } else {
            super::bootlist_arm::go("bootlist-probe", probe_task, 0, None);
        }
    }

    fn probe_task(_arg: usize) {
        probe();
    }

    /// The RAM list through the same [`parse`] and [`run_list`]: one budget SKIP and both summaries.
    fn probe() {
        let (entries, other) = parse(PROBE, "probe"); let (a0, l0) = super::bootlist_arm::counts();
        let heavy = entries.iter().filter(|e| e.heavy).count();
        let parsed_ok = other == 1 && entries.len() == 3
            && heavy == 1
            && entries.get(1).map(|e| e.words[0] == "probeslow" && e.budget_s == 1).unwrap_or(false)
            && entries.get(2).map(|e| e.heavy && e.budget_s == BUDGET_DEFAULT_S).unwrap_or(false);
        serial_println!("[bootlist] list src=ram bytes={} light={} heavy={} heavy_mode=after boot=probe", PROBE.len(), entries.len() - heavy, heavy);
        let (t, said) = run_list(&entries, probe_exec, false, true);
        let tl = |t: &Tally| (t.ran, t.pass, t.fail, t.skip);
        let summary_ok = said.len() == 2
            && tl(&said[0].0) == (2, 1, 0, 1)
            && said[0].1 == "deferred"
            && tl(&said[1].0) == (3, 2, 0, 1)
            && said[1].1 == "ran";
        let w0 = ms();
        while LIVE.load(Acquire) > 0 && ms().saturating_sub(w0) < 4000 {
            super::bootlist_arm::sleep(POLL_MS);
        }
        let (da, dl) = super::bootlist_arm::since(a0, l0); serial_println!("[bootlist] probe abandoned={} late={} other={}", da, dl, other); let pass = parsed_ok && t.budget_skips == 1 && summary_ok && da == 1 && dl == 1;
        serial_println!(
            ":: BOOTLIST: probe entries={} heavy={} budget_skips={} summary={} -> {} ::",
            entries.len(), heavy, t.budget_skips, if summary_ok { "ok" } else { "bad" }, if pass { "PASS" } else { "FAIL" }
        );
    }

    /// The probe's fixtures: fast and heavy print a PASS; slow sleeps past its 1 s budget and prints no verdict.
    fn probe_exec(words: &[String]) {
        match words.first().map(|s| s.as_str()) {
            Some("probeslow") => {
                super::bootlist_arm::sleep(2500);
                serial_println!("[bootlist] probe verb=probeslow woke after its budget (abandoned; no verdict)");
            }
            Some(v) => serial_println!("[bootlist] probe verb={} -> PASS", v),
            None => {}
        }
    }
}

// ── KEYBOOT2 (rmbp-ledger B810) — `tests keyboot` gains the UNLOCK LEG (folded onto the registration line: the token
// `keyboot_tests`). KEYBOOT's fixture ran the slot on a RAM volume and never the unlock the metal form runs; FLIGHT 37
// §6's hang was in that unlock. The leg lends a keyed RAM volume (m=19 MiB, `KdfParams::FLOOR`) as the unlock target
// and submits through `login::kb_leg_submit` — the same `kb_dispatch` -> `dispatch` -> `login-submit` -> `kb_compute`
// -> `unafs::keyboot_unwrap` the form's Enter takes, and the render pulse's `submit_drain` -> `kb_apply` ->
// `unafs::keyboot_bind`. A wrong password is refused by the slot's tag (`why=mac`); the right one binds the RAM volume
// and its witness file reads back; the unlock path's own masked spans stay under 2 ms and the KDF runs with
// interrupts live. `SKIP` while a real hold is open (the root's unlock owns the target).

/// KEYBOOT2: `tests keyboot` — KEYBOOT's fixture, then the unlock leg.
#[cfg(all(feature = "lumen", feature = "login", any(target_arch = "aarch64", feature = "unafs")))] // SR9675: `keyring` rides `lumen`, and `register("keyboot", ..)` sits in `ensure_lumen`
fn keyboot_tests() {
    crate::keyring::keyboot_selftest();
    keyboot_unlock_leg(); keyboot_words_key_leg(); // WORDSPOINTER (B1094): the recovery-words sheet's key path, headless (file tail). LINE-NEUTRAL fold, code first.
}

/// KEYBOOT2: the unlock leg (see the section head).
#[cfg(all(feature = "lumen", feature = "login", any(target_arch = "aarch64", feature = "unafs")))] // SR9675: calls `keyring::volkey_seal`
fn keyboot_unlock_leg() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        use crate::fs::unafs;
        use crate::video::crystal::login;
        use ::unafs::{KdfParams, MemDevice, UnaFS};
        const PW: &[u8] = b"keyboot2-fixture-pw";
        const WRONG: &[u8] = b"keyboot2-fixture-pX";
        const WITNESS: &[u8] = b"KEYBOOT2 witness: the RAM volume bound through the form's own unlock";
        const MASKED_BOUND_US: u64 = 2_000;
        let line = |wrong: &str, unlock: &str, bind: &str, r: &unafs::KbReport, verdict: &str| {
            serial_println!(
                ":: KEYBOOT2: wrong={} unlock={} bind={} on={} kdf_ms={} read_ms={} bind_ms={} masked_max_us={} kdf_if={} m={}KiB -> {} ::",
                wrong, unlock, bind, login::kb_on(), r.kdf_ms, r.read_ms, r.bind_ms, r.masked_max_us, r.kdf_if, KdfParams::FLOOR.m_kib, verdict
            )
        };
        let mut fs = match UnaFS::format(MemDevice::with_blocks(512), 0) {
            Ok(f) => f,
            Err(_) => return serial_println!(":: KEYBOOT2: wrong=none unlock=none bind=none -> FAIL (format refused) ::"),
        };
        let root = fs.superblock().root_inode;
        let wrote = fs.create_file(root, "w.txt".into()).and_then(|id| fs.write_data(id, 0, WITNESS)).is_ok();
        let Ok((slot, _words)) = crate::keyring::volkey_seal(PW, KdfParams::FLOOR) else {
            return serial_println!(":: KEYBOOT2: wrong=none unlock=none bind=none -> FAIL (seal refused) ::");
        };
        if !(wrote && fs.set_key_slot(slot).is_ok()) {
            return serial_println!(":: KEYBOOT2: wrong=none unlock=none bind=none -> FAIL (keying refused) ::");
        }
        let bytes = fs.into_device().into_bytes();
        // UNAFSCONTRACT3 (SR10250): into_device ended the instance
        if !unafs::keyboot_lend_ram(bytes) {
            return serial_println!(":: KEYBOOT2: wrong=none unlock=none bind=none -> SKIP (the root's hold is open or a volume is lent) ::");
        }
        // One submit through the form's own path, then the outcome applied by the render pulse (bounded).
        let run = |pw: &[u8]| -> bool {
            if !login::kb_leg_submit(pw) {
                return false;
            }
            let t0 = crate::arch::ms();
            while login::submit_busy() {
                if crate::arch::ms().saturating_sub(t0) > 20_000 {
                    return false;
                }
                #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
                login::submit_drain();
                core::hint::spin_loop();
            }
            true
        };
        let wrong_ran = run(WRONG);
        let rw = unafs::keyboot_report();
        let refused_mac = wrong_ran && rw.outcome == "mac";
        let right_ran = run(PW);
        let r = unafs::keyboot_report();
        let mounted = unafs::keyboot_ram_take();
        let landed = mounted.is_some_and(|mut m| m.resolve_path("/w.txt").and_then(|id| m.read_data(id, 0, WITNESS.len() as u64)).is_ok_and(|d| d == WITNESS));
        let kdf_ok = r.kdf_if != "0" && rw.kdf_if != "0";
        let pass = refused_mac && right_ran && landed && r.masked_max_us.max(rw.masked_max_us) <= MASKED_BOUND_US && kdf_ok;
        line(
            if refused_mac { "refused(mac)" } else if wrong_ran { "OPENED" } else { "timeout" },
            if right_ran { "ok" } else { "timeout" },
            if landed { "landed" } else { "FAIL" },
            &unafs::KbReport { masked_max_us: r.masked_max_us.max(rw.masked_max_us), ..r },
            if pass { "PASS" } else { "FAIL" },
        );
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    serial_println!(":: KEYBOOT2: unlock=not-built -> SKIP (no unlock form in this build) ::");
}

// OVERLAYOCC (rmbp-ledger B827, BP-video-17) M3 — `tests overlays` (witness, x86 `wc`): every kernel overlay row is in the
// compositor's occluder sets, read back live. Two legs through the overlays' pub doors only — the Launcher (`launcher::open`
// / `close`) and the switcher (`appswitch::fixture_hold` + `key_door(CycleWindow)` + `service`, Esc door to close) — each finds
// its row by diffing `wm::overlay_rows` before/after the open, then reads it back with `toastflicker_leg`'s shape
// (notify.rs): 48 samples 25 ms apart, every 8th re-queues the desktop rect over the box, each runs `wm::composite`.
// Wire: `[overlays] leg=<n> win= box=<x>,<y>,<w>x<h> readback= leaks=` · `:: OVERLAYS: launcher=<ok|LEAK|skip(..)>
// appswitch=<..> readback=<n> leaks=<n> -> PASS|FAIL|SKIP ::`. Go-red: `wm::overlay_occludes` -> `false`.
#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc"))]
fn overlays_selftest() {
    use crate::video::{appswitch, launcher, wm};
    let say = |l: &str, a: &str, rb: usize, lk: usize, v: &str| serial_println!(":: OVERLAYS: launcher={} appswitch={} readback={} leaks={} -> {} ::", l, a, rb, lk, v);
    let panel = crate::video::WRITER.lock().is_ready();
    if !panel {
        return say("skip(panel)", "skip(panel)", 0, 0, "SKIP");
    }
    if crate::video::blitter::a11yfilter::active() {
        return say("skip(filter)", "skip(filter)", 0, 0, "SKIP");
    }
    if crate::video::zoom::want().0 >= 2 {
        return say("skip(zoom)", "skip(zoom)", 0, 0, "SKIP");
    }
    let mut before = alloc::vec::Vec::new();
    let mut after = alloc::vec::Vec::new();
    let fresh = |b: &alloc::vec::Vec<wm::WinId>, a: &alloc::vec::Vec<wm::WinId>| a.iter().copied().find(|id| !b.contains(id));
    // Leg 1: the Launcher.
    let (mut rb_all, mut lk_all) = (0usize, 0usize); let mut ext = OverlaysExt::default(); // OVERLAYARM (B847): the extras, bodies at the file tail
    let launcher_word: alloc::string::String = if launcher::is_open() {
        "skip(busy)".into()
    } else {
        wm::overlay_rows(&mut before);
        let _ = launcher::open();
        launcher::service(); // drain the owed snapshot / rank / paint so the surface is settled before sampling
        wm::overlay_rows(&mut after);
        let w = if launcher::is_open() { fresh(&before, &after) } else { None };
        let word = match w {
            Some(win) => {
                let (rb, lk) = overlays_read("launcher", win); overlays_ext_leg(&mut ext, win);
                rb_all += rb;
                lk_all += lk;
                overlays_word(rb, lk)
            }
            None => "skip(headless)".into(),
        };
        launcher::close();
        word
    };
    // Leg 2: the switcher, through its pub doors (Cmd held by the HID edge, Cmd-Tab by the key door, the pass shows it).
    let apps = appswitch::apps().len();
    let switch_word: alloc::string::String = if apps < 2 {
        "skip(oneapp)".into()
    } else if appswitch::is_active() {
        "skip(busy)".into()
    } else {
        // SWITCHFIXTURE (B847): Cmd is held through appswitch's own fixture door, never the HID byte — the live decoder
        // writes that byte per report (`hid_edge`), and its Cmd-up edge would commit the strip mid-read. While held, the
        // decoder's write defers to the fixture; the strip is cancelled by the Esc key door and Cmd released after it.
        wm::overlay_rows(&mut before);
        appswitch::fixture_hold(true);
        appswitch::key_door(crate::pal::Event::Action(crate::video::keymap::Action::CycleWindow));
        appswitch::service();
        wm::overlay_rows(&mut after);
        let w = if appswitch::is_active() { fresh(&before, &after) } else { None };
        let word = match w {
            Some(win) => {
                let (rb, lk) = overlays_read("appswitch", win); overlays_ext_leg(&mut ext, win);
                rb_all += rb;
                lk_all += lk; ext.cmd_held = Some(appswitch::is_active()); // still up after 48 samples: no live report committed it
                overlays_word(rb, lk)
            }
            None => "skip(oneapp)".into(),
        };
        appswitch::key_door(crate::pal::Event::Key(0x1B)); // the Esc key door: cancel (nothing activated)
        appswitch::service();
        appswitch::fixture_hold(false); // Cmd up through the same door, the strip closed: no commit
        word
    };
    let leak = launcher_word == "LEAK" || switch_word == "LEAK"; overlays_arm_door(&mut ext, false);
    let v = if leak || ext.bad() { "FAIL" } else if rb_all == 0 { "SKIP" } else { "PASS" };
    overlays_say(launcher_word.as_str(), switch_word.as_str(), rb_all, lk_all, v, &ext);
}

/// `tests overlays`' leg word: `LEAK` (a point differed), `skip(unread)` (no point read), else `ok`.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn overlays_word(readback: usize, leaks: usize) -> alloc::string::String {
    (if leaks > 0 { "LEAK" } else if readback == 0 { "skip(unread)" } else { "ok" }).into()
}

/// `tests overlays`' read-back of one overlay row `win`: `(readback, leaks)`. A 3x3 interior lattice per sample, the arrow's
/// box skipped; a point counts only when the row's surface reads before and after the panel read agree (the owner did not
/// repaint under the read); a leak is a panel pixel that is not the surface's.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn overlays_read(leg: &str, win: crate::video::wm::WinId) -> (usize, usize) {
    use crate::video::wm;
    let (mut readback, mut leaks) = (0usize, 0usize);
    let mut boxed = (0usize, 0usize, 0usize, 0usize);
    for k in 0..48 {
        let Some(i) = wm::info(win) else { break };
        boxed = (i.x, i.y, i.w, i.h);
        if k % 8 == 0 {
            crate::video::screen::request_present_rect(i.x, i.y, i.w, i.h);
        }
        wm::composite();
        let sprite = crate::video::cursor::sprite_box();
        for gj in 1..=3usize {
            for gi in 1..=3usize {
                let (sx, sy) = (i.w * gi / 4, i.h * gj / 4);
                let (px, py) = (i.x + sx, i.y + sy);
                if sprite.map(|b| px >= b.0 && py >= b.1 && px < b.0 + b.2 && py < b.1 + b.3).unwrap_or(false) {
                    continue; // the arrow's pixels are the cursor's, not the row's
                }
                let a = wm::surface_pixel(win, sx, sy);
                let got = {
                    let fb = *crate::video::WRITER.lock();
                    fb.read_pixel(px, py)
                };
                let b = wm::surface_pixel(win, sx, sy);
                if let (Some(a), Some(b), Some(g)) = (a, b, got) {
                    if a == b {
                        readback += 1;
                        if (a ^ g) & 0x00ff_ffff != 0 {
                            if leaks < 4 {
                                serial_println!("[overlays] leak leg={} k={} at={},{} surface={:06x} panel={:06x} top={:?}", leg, k, px, py, a & 0x00ff_ffff, g & 0x00ff_ffff, wm::hit_test(px as i32, py as i32).map(|h| h.0));
                            }
                            leaks += 1;
                        }
                    }
                }
            }
        }
        #[cfg(target_arch = "x86_64")] { crate::arch::sched::sleep_ms(25); } #[cfg(target_arch = "aarch64")] { overlays_nap(25); } // OVERLAYARM2 (B866): aarch64 has no sleep_ms (the arch::ms yield loop, file tail)
    }
    serial_println!("[overlays] leg={} win={} box={},{},{}x{} readback={} leaks={}", leg, win, boxed.0, boxed.1, boxed.2, boxed.3, readback, leaks);
    (readback, leaks)
}

// TEXTSCALE (rmbp-ledger B813): `tests textscale` — Flight 37's largest text step overwrote Settings (the UI face grew,
// the layout did not). Each step of [13, 16, 20, 26, 32] css is followed through the real `follow_prefs` path (the
// fixture's css override on its preference line, `video::text::textscale::step`), then every Settings tab is painted
// offscreen at WIN_W x WIN_H() and its drawn text runs are read against each other and against the controls the paint
// recorded (`settings::textscale::probe`). The effective size is min(step, cap), the cap the largest size whose window
// stands between the bar and the dock; the capped window must fit. Restores the preference's size at the end.
// `:: TEXTSCALE: steps=5 overlap=0 cap=<c> -> PASS :: bumps=<n> moved=<n> fits=<0|1> clipped=<n>`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_selftest() {
    const STEPS: [i64; 5] = [13, 16, 20, 26, 32];
    let e0 = crate::video::text::epoch(); let mut tsw = textscale_win_open(); // TEXTSCALE3 (B849): Activity and a long-text File view open for the window legs (`textscale_win_*`, file tail)
    let (mut done, mut overlap, mut moved, mut clipped, mut cap_seen, mut fits, mut kit) = (0usize, 0usize, 0usize, 0u32, 0i64, true, true);
    let mut last_line = crate::video::theme::metrics().line;
    let mut why = "-";
    for &css in STEPS.iter() { let e_before = crate::video::text::epoch(); // TEXTSCALE3 (B849): the epoch before this step (the window legs' `moved`)
        let Some((cap, eff)) = crate::video::text::textscale::step(css) else {
            why = "not-applied";
            break;
        };
        cap_seen = cap; textscale_win_leg(&mut tsw, css, e_before); // TEXTSCALE3 (B849): each Face::Ui window's rows at this step, then the restyle fan-out's frames
        let m = crate::video::theme::metrics();
        if m.line != last_line {
            moved += 1;
            last_line = m.line;
        }
        let fit = match crate::video::panel_info_nonblocking() {
            Some(i) if i.width > 0 => crate::video::text::textscale::cap_for(i.width, i.height, crate::video::dpi::s2()) >= eff || eff <= crate::video::text::GRID_BASE_CSS as i64,
            _ => true,
        };
        fits &= fit;
        match crate::video::settings::textscale::probe() {
            Some(p) => {
                serial_println!(
                    "[textscale] step css={} cap={} eff={} line={} row={} win_h={} runs={} hits={} tt={} tc={} kit={} clipped={} stacked={}",
                    css, cap, eff, p.line, p.row, p.win_h, p.runs, p.hits, p.tt, p.tc, if p.kit { "ok" } else { "bad" }, p.clipped, p.stacked
                );
                overlap += p.tt + p.tc;
                clipped += p.clipped; tsw.stacked = p.stacked; // TEXTSCALE3 (B849): the last step is the largest (32 css)
                kit &= p.kit;
                done += 1;
            }
            None => {
                why = "heap";
                break;
            }
        }
    }
    let restored = crate::video::text::textscale::step(0).is_some(); let rs2 = textscale_reseat2_leg(); textscale_win_close(&mut tsw); // TEXTSCALE3 (B849): the windows this test opened close
    let bumps = crate::video::text::epoch().wrapping_sub(e0);
    let v = if done == 0 && why == "not-applied" {
        "SKIP"
    } else if done == STEPS.len() && overlap == 0 && kit && fits && restored && tsw.ok() && rs2.2 {
        "PASS"
    } else {
        "FAIL"
    };
    if v == "SKIP" {
        why = "no-face";
    }
    serial_println!(
        ":: TEXTSCALE: steps={} overlap={} cap={} -> {} :: bumps={} moved={} fits={} clipped={} kit={} restored={} why={} stacked={} windows={}/{} frames={}/{} reseat={} clipped_after={} seated={} instgui={} drag={}",
        done, overlap, cap_seen, v, bumps, moved, fits as u8, clipped, if kit { "ok" } else { "bad" }, restored as u8, why, tsw.stacked, tsw.bad, tsw.legs, tsw.frames, tsw.want, tsw.reseat, tsw.clipped_after, tsw.seated, rs2.0, rs2.1
    );
}

/// PREFSRELOAD's session-gen read counter: fs::users is declared only under `login`
/// (fs/mod.rs tail); the knob-off twin reads 0 so the tenant-input row is byte-identical.
#[cfg(all(feature = "witness", feature = "login"))] // L2: `fs::users::session_gen_reads` is `witness`-gated, and the one caller (`settingsmap_switch_leg`) is too
fn session_gen_reads_now() -> u32 { crate::fs::users::session_gen_reads() }
#[cfg(all(feature = "witness", not(feature = "login")))]
fn session_gen_reads_now() -> u32 { 0 }

// ══════════════ PORTRESET (rmbp-ledger B837, BP-power-7) — `tests usbsuspend`'s reset leg — TAIL-APPENDED ══════════════

/// PORTRESET (B837): a THIRD, xHCI-only cycle. The fixture hook (`reset_fixture_arm`) makes the resume judge the xHCI
/// keyboard's port stuck; the pump's UP pass then resets that port and re-enumerates it through the attach path, and EP0
/// answers again on the new slot (`kbd_report_probe`, GET_REPORT). `(port_reset, reenum, ep0_after_reset, resets)`:
/// `port_reset` = `ok` | `stuck` (the reset was judged stuck) | `timeout` (not judged in 15 s) | `phase` | `none` (no xHCI
/// keyboard, or not run) | `busy` (no claim); `reenum` / `ep0_after_reset` = `ok` | `fail` | `-`. The hook is disarmed on
/// every exit.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_reset_leg(run: bool, wait: &dyn Fn(u64, &dyn Fn() -> bool) -> bool) -> (&'static str, &'static str, &'static str, u32) {
    use crate::drivers::xhci::{self, suspend as xs};
    if !run {
        return ("none", "-", "-", 0);
    }
    let c0 = xs::census();
    let claim = |f: &mut dyn FnMut(&mut xhci::XhciController)| -> bool {
        let t0 = crate::arch::ms();
        loop {
            match xhci::claim() {
                Ok(mut x) => { f(&mut *x); return true; }
                Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
                Err(_) => return false,
            }
        }
    };
    let mut armed = None;
    if !claim(&mut |x: &mut xhci::XhciController| armed = x.reset_fixture_arm()) {
        return ("busy", "-", "-", 0);
    }
    let Some(port) = armed else { return ("none", "-", "-", 0) };
    xs::request(true);
    if !wait(2_000, &|| xs::suspended()) {
        xs::request(false);
        let _ = wait(2_000, &|| xs::up());
        xs::reset_fixture_disarm();
        return ("phase", "-", "-", 0);
    }
    xs::request(false);
    let up = wait(2_000, &|| xs::up());
    let judged = up && wait(15_000, &|| xs::census().reset > c0.reset && !xs::resetting());
    xs::reset_fixture_disarm();
    let c = xs::census();
    let resets = c.reset.wrapping_sub(c0.reset);
    let port_reset = if !up { "phase" } else if !judged { "timeout" } else if c.reset_ok > c0.reset_ok { "ok" } else { "stuck" };
    let mut on_port = false;
    let mut probe = None;
    if !claim(&mut |x: &mut xhci::XhciController| { on_port = x.kbd_on_port(port); probe = x.kbd_report_probe(); }) {
        return (port_reset, "-", "-", resets);
    }
    let reenum = if on_port { "ok" } else { "fail" };
    let ep0 = match probe {
        Some((cc, _, len)) if matches!(cc, 1 | 13) && len > 0 => "ok",
        _ => "fail",
    };
    (port_reset, reenum, ep0, resets)
}

// OVERLAYARM (rmbp-ledger B847, BP-video-17) — TAIL-APPENDED bodies of `overlays_selftest`'s line-neutral folds: the occluder
// predicate's last readers and the doors OVERLAYOCC left owed. Per read leg: `bracket_src=` (notify's bracket reader,
// `wm::overlay_live`, names the row) and `verify_rows=` (the read-back excuse set, `occluders_above`, admits it, through
// `wm::verify_admits`); the switcher's `cmd_held=` (the strip survived the read under the fixture-held Cmd); `arm_door=` (the
// Start flyout, whose open is the one `overlay_open` door on both desktop families, sits at its own origin).
// Wire: `:: OVERLAYS: ... -> <V> :: arm_door=<ok|n/a|FAIL> bracket_src=<wm|MISS|n/a> verify_rows=<n> cmd_held=<ok|LOST|n/a>`.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[derive(Default)]
struct OverlaysExt {
    /// Legs read (a row found and sampled).
    legs: usize,
    /// Legs whose row `wm::overlay_live` named.
    bracket: usize,
    /// Legs whose row `occluders_above` admitted.
    verify: usize,
    /// The switcher still up after its read (`None`: the leg did not read).
    cmd_held: Option<bool>,
    /// `ok` / `n/a` / `FAIL` (empty until the Start leg ran).
    arm_door: &'static str,
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
impl OverlaysExt {
    fn bracket_word(&self) -> &'static str {
        if self.legs == 0 { "n/a" } else if self.bracket == self.legs { "wm" } else { "MISS" }
    }
    fn cmd_word(&self) -> &'static str {
        match self.cmd_held { Some(true) => "ok", Some(false) => "LOST", None => "n/a" }
    }
    fn arm_word(&self) -> &'static str {
        if self.arm_door.is_empty() { "n/a" } else { self.arm_door }
    }
    /// A FAIL extra: the bracket reader missed a row, the excuse set left one out, the strip was committed under the
    /// fixture's Cmd, or the Start row was not at its origin.
    fn bad(&self) -> bool {
        self.bracket_word() == "MISS" || self.verify < self.legs || self.cmd_word() == "LOST" || self.arm_word() == "FAIL"
    }
}

/// One read leg's extras, while its row `win` is still open.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn overlays_ext_leg(ext: &mut OverlaysExt, win: crate::video::wm::WinId) {
    use crate::video::wm;
    ext.legs += 1;
    if wm::overlay_live(win) {
        ext.bracket += 1;
    }
    if wm::verify_admits(win) {
        ext.verify += 1;
    }
}

/// The Start leg (OVERLAYENTRY-ARM): Start opened through `startmenu::open`, its fresh overlay row found by diffing
/// `wm::overlay_rows`, which must sit at the flyout's `rect()` less the shadow band, `w + 2m` x `h + 2m`; then closed.
/// `n/a` when a flyout is already open or the open is refused. With `read` (the aarch64 leg, OVERLAYARM2 B866) the open
/// row is also read back (`overlays_read`) and its extras taken (`overlays_ext_leg`) before the close: `(readback, leaks)`.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn overlays_arm_door(ext: &mut OverlaysExt, read: bool) -> (usize, usize) {
    use crate::video::{softy::startmenu, wm};
    if startmenu::open_kind() != 0 {
        ext.arm_door = "n/a";
        return (0, 0);
    }
    let mut before = alloc::vec::Vec::new();
    let mut after = alloc::vec::Vec::new();
    wm::overlay_rows(&mut before);
    if !startmenu::open(1, "overlays") {
        ext.arm_door = "n/a";
        return (0, 0);
    }
    wm::overlay_rows(&mut after);
    let m = startmenu::shadow_band();
    let win = after.iter().copied().find(|id| !before.contains(id));
    let placed = match (win, startmenu::rect()) {
        (Some(id), Some((x, y, w, h))) => wm::info(id)
            .map(|i| i.x + m == x && i.y + m == y && i.w == w + 2 * m && i.h == h + 2 * m)
            .unwrap_or(false),
        _ => false,
    };
    serial_println!("[overlays] leg=start win={} placed={} band={}", win.unwrap_or(wm::WIN_NONE), placed as u8, m);
    let rd = match (read, win) {
        (true, Some(id)) => {
            let r = overlays_read("start", id);
            overlays_ext_leg(ext, id);
            r
        }
        _ => (0, 0),
    };
    let _ = startmenu::close("overlays");
    ext.arm_door = if placed { "ok" } else { "FAIL" };
    rd
}

/// The summary line with the extras after its `::` (the early SKIP lines keep the bare shape).
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn overlays_say(l: &str, a: &str, rb: usize, lk: usize, v: &str, ext: &OverlaysExt) {
    serial_println!(
        ":: OVERLAYS: launcher={} appswitch={} readback={} leaks={} -> {} :: arm_door={} bracket_src={} verify_rows={} cmd_held={}",
        l, a, rb, lk, v, ext.arm_word(), ext.bracket_word(), ext.verify, ext.cmd_word()
    );
}
/// MEMLINE3 (rmbp-ledger B845, BP-cores-22, BP-video-18) — `tests memline` on x86 `wc`: desktopbuild's MEMLINE line
/// (unchanged), then [`memleak`].
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn memline_selftest() {
    crate::video::desktopbuild::memline_selftest();
    memleak(); fixtureretain(); // FIXTURERETAIN (B1017): the per-fixture attribution's KAT, after MEMLEAK (LINE-NEUTRAL append, code first)
}

/// MEMLINE3 (B845): wait (yielding) until the desktop is built and its first paint read back, at most `ms`.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn memleak_settle(ms: u64) -> bool {
    let t0 = crate::arch::ms();
    while !crate::video::desktopbuild::settled() && crate::arch::ms().saturating_sub(t0) < ms {
        crate::arch::sched::yield_now();
    }
    crate::video::desktopbuild::settled()
}

/// MEMLINE3 (B845) — THE OWNER ROWS ACROSS TWO REBUILDS. The census is read at R0 (the settled desktop), then the
/// fixture rebuilds the desktop object twice (`teardown` + `build`, the pair Log Out and login call) and reads it after
/// each (R1, R2). An owner row (never the `other` overflow) that grew R0 < R1 < R2 is a leak:
/// `[memline] leak? tag=<name|task:<n>> kb=<r0>-><r1>-><r2>`. Then the RETIRED picture: the reaper frees it
/// `RETIRED_GRACE_MS` after its retire, so a picture still held is waited for (bounded, grace + 1000 ms of age) before
/// it is read — `ok` (none held), `grace/<ms>` (held, inside the bound), `late/<ms>`.
/// `:: MEMLEAK: tags=<n> trimmed=<n> retired_freed=<ok|grace/<ms>|late/<ms>> leak_rows=<n> -> PASS|FAIL :: rebuilds=2
/// reclaimed=<n> trim_stage=<n> trim_shadow=<n> retired=<n> dropped=<n>`; PASS = no leak row and not late.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn memleak() {
    use crate::allocator::census;
    use crate::video::desktopbuild as db;
    const SETTLE_MS: u64 = 3_000;
    if !db::built() {
        serial_println!(":: MEMLEAK: -> SKIP :: reason=no-desktop-built");
        return;
    }
    if !memleak_settle(SETTLE_MS) {
        serial_println!(":: MEMLEAK: -> SKIP :: reason=build-in-flight");
        return;
    }
    let r0 = census::snapshot();
    let mut rs = [r0; 2];
    for (k, slot) in rs.iter_mut().enumerate() {
        db::teardown("memline");
        db::build("memline");
        if !memleak_settle(SETTLE_MS) {
            serial_println!(":: MEMLEAK: -> SKIP :: reason=rebuild-timeout rebuild={}", k + 1);
            return;
        }
        *slot = census::snapshot();
    }
    let (r1, r2) = (rs[0], rs[1]);
    let mut leak_rows = 0u32;
    let mut tags = 0u32;
    for r in r2.rows.iter().flatten() {
        if r.tagged {
            tags += 1;
        }
        if !r.tagged && r.name == "other" {
            continue;
        }
        let (b0, b1, b2) = (r0.bytes_of(r.name, r.tagged), r1.bytes_of(r.name, r.tagged), r2.bytes_of(r.name, r.tagged));
        if b0 < b1 && b1 < b2 {
            leak_rows += 1;
            serial_println!("[memline] leak? tag={}{} kb={}->{}->{}", if r.tagged { "" } else { "task:" }, r.name, b0 / 1024, b1 / 1024, b2 / 1024);
        }
    }
    let bound = memleak_retired_grace() + 1_000;
    while let (Some(age), _) = memleak_retired() {
        if age > bound {
            break;
        }
        crate::arch::sched::yield_now();
    }
    let (held, retired) = memleak_retired();
    let late = matches!(held, Some(age) if age > bound);
    let (ts, tw) = crate::video::wm::pool_trimmed();
    let word = match held {
        None => alloc::string::String::from("ok"),
        Some(age) if !late => alloc::format!("grace/{}", age),
        Some(age) => alloc::format!("late/{}", age),
    };
    let pass = leak_rows == 0 && !late;
    serial_println!(
        ":: MEMLEAK: tags={} trimmed={} retired_freed={} leak_rows={} -> {} :: rebuilds=2 reclaimed={} trim_stage={} trim_shadow={} retired={} dropped={}",
        tags, ts + tw, word, leak_rows, if pass { "PASS" } else { "FAIL" }, r2.reclaimed, ts, tw, retired, r2.dropped
    );
}

/// MEMLINE3 (B845): wallpaper's RETIRED state (`video::wallpaper` is `facet`-gated; without it no picture is held).
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "facet"))]
fn memleak_retired() -> (Option<u64>, u32) {
    crate::video::wallpaper::retired_state()
}
#[cfg(all(target_arch = "x86_64", feature = "wc", not(feature = "facet")))]
fn memleak_retired() -> (Option<u64>, u32) {
    (None, 0)
}
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "facet"))]
fn memleak_retired_grace() -> u64 {
    crate::video::wallpaper::RETIRED_GRACE_MS
}
#[cfg(all(target_arch = "x86_64", feature = "wc", not(feature = "facet")))]
fn memleak_retired_grace() -> u64 {
    0
}

// TEXTSCALE3 (rmbp-ledger B849): `tests textscale`'s window legs — every Face::Ui kernel window at each text step
// (`[textscale] win=<name> css=<c> grow=<h> rows_ok=<0|1|skip(..)>`: each window's own `textscale_rows` witness; Quarry
// is face-cell-bound, `skip(face-cell)`), then the restyle fan-out (`quarry::live::font_repaint_pass`, idempotent per
// epoch) and a 50 ms poll of each opened window's restyle frames (`[textscale] frames css=<c> moved=<0|1>
// activity=<0|1> fileview=<0|1>`). Same gate as the fixture.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
struct TsWin {
    /// Activity / the File view are open for the legs (frames are polled); `*_own`: this test opened it (closes it).
    act: bool,
    fv: bool,
    act_own: bool,
    fv_own: bool,
    /// Each window's restyle-frame count after the last leg.
    f: (u32, u32),
    legs: usize,
    bad: usize,
    frames: usize,
    want: usize,
    stacked: u32,
    /// TEXTSCALERESEAT (B880): this test opened the login card / the dialog (closes it); the re-seats the two rows took
    /// over the run (deltas from `r0`, their counters at open), the per-step rows whose height missed `h_at`, the rows
    /// seated at the last step, and the steps that moved the text epoch.
    login_own: bool,
    dlg_own: bool,
    reseat: u32,
    clipped_after: u32,
    seated: u32,
    moved_steps: u32,
    r0: (u32, u32),
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
impl TsWin {
    /// No window leg read rows_ok=0, and every moved step reached every opened window as a frame.
    fn ok(&self) -> bool {
        self.bad == 0 && self.frames >= self.want && self.clipped_after == 0 && (self.seated == 0 || self.reseat > 0 || self.moved_steps == 0)
    }
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_win_open() -> TsWin {
    let act_own = !crate::video::activity::is_open() && crate::video::activity::open().is_ok();
    let mut text = alloc::string::String::new();
    for i in 0..48 {
        text.push_str(&alloc::format!("{:02} the quick brown fox jumps over the lazy dog, and the view re-wraps this line at every text size\n", i));
    }
    let fv_own = !crate::video::fileview::is_open() && crate::video::fileview::open_text("textscale", &text).is_ok();
    // TEXTSCALERESEAT (B880): the login card (the bare shot's form, over the session) and a dialog, seated for the re-seat legs.
    #[cfg(feature = "login")]
    let login_own = !crate::video::crystal::login::is_open() && crate::video::crystal::login::shot_bare_open(false);
    #[cfg(not(feature = "login"))]
    let login_own = false;
    let dlg_own = !crate::video::dialog::is_up()
        && crate::video::dialog::post(crate::video::dialog::Dlg::new(crate::video::dialog::Icon::Caution, b"Text size", b"TEXTSCALERESEAT fixture", b"re-seats at every text step", &[b"OK"]))
        && {
            crate::video::dialog::open_now();
            crate::video::dialog::is_up()
        };
    #[cfg(feature = "login")]
    let r0l = crate::video::crystal::login::reseat_probe().map_or(0, |p| p.0);
    #[cfg(not(feature = "login"))]
    let r0l = 0u32;
    let r0 = (r0l, crate::video::dialog::reseat_probe().map_or(0, |p| p.0));
    TsWin {
        act: crate::video::activity::is_open(),
        fv: crate::video::fileview::is_open(),
        act_own,
        fv_own,
        f: (crate::video::activity::textscale_frames(), crate::video::fileview::textscale_frames()),
        legs: 0,
        bad: 0,
        frames: 0,
        want: 0,
        stacked: 0,
        login_own,
        dlg_own,
        reseat: 0,
        clipped_after: 0,
        seated: 0,
        moved_steps: 0,
        r0,
    }
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_win_leg(t: &mut TsWin, css: i64, e_before: u32) {
    serial_println!("[textscale] win=quarry css={} grow={} rows_ok=skip(face-cell)", css, crate::video::theme::metrics().grow(0));
    t.legs += 1;
    let mut v: alloc::vec::Vec<(&str, (usize, bool))> = alloc::vec::Vec::new();
    v.push(("fileview", crate::video::fileview::textscale_rows()));
    v.push(("textedit", crate::video::textedit::textscale_rows()));
    v.push(("activity", crate::video::activity::textscale_rows()));
    #[cfg(feature = "login")]
    v.push(("login", crate::video::crystal::login::textscale_rows()));
    #[cfg(not(feature = "login"))]
    serial_println!("[textscale] win=login css={} grow=0 rows_ok=skip(knob-off)", css);
    v.push(("dialog", crate::video::dialog::textscale_rows())); textscale_shell_leg(&mut v, css);
    for (name, (g, ok)) in v {
        serial_println!("[textscale] win={} css={} grow={} rows_ok={}", name, css, g, ok as u8);
        t.legs += 1;
        if !ok {
            t.bad += 1;
        }
    }
    #[cfg(feature = "quarry")]
    crate::video::quarry::live::font_repaint_pass();
    let now = || (crate::video::activity::textscale_frames(), crate::video::fileview::textscale_frames());
    let mut tries = 0;
    let got = loop {
        let n = now();
        let g = (n.0 != t.f.0, n.1 != t.f.1);
        if ((!t.act || g.0) && (!t.fv || g.1)) || tries == 9 {
            break g;
        }
        tries += 1;
        { let t0 = crate::arch::ms(); while crate::arch::ms().saturating_sub(t0) < 5 { crate::arch::sched::yield_now(); } } // TEXTSCALE3 (B849): arch-neutral 5 ms wait (sched::sleep_ms is x86-only; this leg is desktop-family)
    };
    let moved = crate::video::text::epoch() != e_before;
    serial_println!("[textscale] frames css={} moved={} activity={} fileview={}", css, moved as u8, got.0 as u8, got.1 as u8);
    if moved {
        t.want += t.act as usize + t.fv as usize;
        t.frames += (t.act && got.0) as usize + (t.fv && got.1) as usize;
    }
    t.f = now();
    // TEXTSCALERESEAT (B880): the restyle hooks re-seat the login card (`font_repaint`; the fan-out above is quarry-gated)
    // and the dialog (`service` -> `font_follow`, idempotent per epoch); each seated row's height must be `h_at` now.
    #[cfg(all(feature = "login", not(feature = "quarry")))]
    crate::video::crystal::login::font_repaint();
    crate::video::dialog::service();
    #[cfg(feature = "login")]
    let lp = crate::video::crystal::login::reseat_probe();
    #[cfg(not(feature = "login"))]
    let lp: Option<(u32, usize, usize)> = None;
    let dp = crate::video::dialog::reseat_probe();
    let show = |p: Option<(u32, usize, usize)>| p.map_or(alloc::string::String::from("skip"), |(_, h, w)| alloc::format!("{}/{}", h, w));
    serial_println!("[textscale] reseat css={} login={} dialog={}", css, show(lp), show(dp));
    t.moved_steps += moved as u32;
    t.seated = lp.is_some() as u32 + dp.is_some() as u32;
    t.clipped_after += lp.map_or(0, |p| (p.1 != p.2) as u32) + dp.map_or(0, |p| (p.1 != p.2) as u32);
    t.reseat = lp.map_or(0, |p| p.0.wrapping_sub(t.r0.0)) + dp.map_or(0, |p| p.0.wrapping_sub(t.r0.1));
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_win_close(t: &mut TsWin) {
    if t.act_own {
        crate::video::activity::close();
        t.act_own = false;
    }
    if t.fv_own {
        crate::video::fileview::close();
        t.fv_own = false;
    }
    if t.dlg_own {
        crate::video::dialog::answer(crate::video::dialog::Answer::Cancel);
        t.dlg_own = false;
    }
    #[cfg(feature = "login")]
    {
        if t.login_own {
            let _ = crate::video::crystal::login::shot_bare_close();
            t.login_own = false;
        }
    }
}

// AUDIOSINK (rmbp-ledger B850; BP-audio-17) — TAIL-APPENDED: `tests sinkall`'s Player clock leg. SINKALL (B767) made the
// Player a mixer source whose A/V clock is `hda::play::position_ms` -> `mixer::played_now` (the sink's played frames:
// on HDA `queued` reads the ring's LPIB through `r3_pos`), but no leg sampled it. This one plays 1 s through the Player's
// own source fns (`fixture_source("player")`), steps the service tick and reads the clock each step: it must never step
// back, must advance (largest ms between two advances, after the first, <= `hda::play::REFILL_MS`, the ring's refill
// window — the start leg's bound), must reach >= 800 ms, and the source must close by `play_poll`. The clock is read
// BEFORE `busy` (a closed play stops the sampling); a 0 after a value is the close's edge (`play_poll` takes the source
// before it clears `busy`), skipped, never a backstep. A FAIL fails SINKALL. Wire: `[sinkall] leg player src= sink=
// position_ms= monotone= backsteps= gap_ms= moves= closed= frames= -> ok|FAIL`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "wc"))]
fn sinkall_clock(sink: &str, k: usize) -> &'static str {
    use crate::audio::mixer;
    use crate::drivers::hda::play;
    const N: u64 = 48_000;
    let d0 = mixer::delivered()[k];
    let src = match play::fixture_source("player") {
        Ok(id) => id,
        Err(why) => {
            serial_println!("[sinkall] leg player sink={} open={} -> FAIL", sink, why);
            return "FAIL";
        }
    };
    let t0 = crate::arch::ms();
    let (mut ended, mut closed) = (false, false);
    let (mut last, mut backsteps, mut moves, mut gap, mut moved_at) = (0u64, 0u32, 0u32, 0u64, t0);
    while crate::arch::ms().saturating_sub(t0) < 4_000 {
        if !ended && play::fixture_feed(N) >= N {
            play::fixture_end();
            ended = true;
        }
        let _ = play::pump_until(2, || false);
        let p = play::position_ms();
        if !play::busy() {
            closed = true;
            break;
        }
        if p == u64::MAX || (p == 0 && last > 0) {
            continue;
        }
        let now = crate::arch::ms();
        if p < last {
            backsteps += 1;
        } else if p > last {
            if moves > 0 {
                gap = gap.max(now.saturating_sub(moved_at));
            }
            moved_at = now;
            moves += 1;
            last = p;
        }
    }
    if !closed {
        play::stop();
        let _ = play::pump_until(500, || mixer::sources() == 0);
    }
    let frames = mixer::delivered()[k].wrapping_sub(d0);
    let ok = closed && backsteps == 0 && moves > 0 && last >= 800 && gap <= play::REFILL_MS; #[cfg(all(target_arch = "x86_64", feature = "a2dp"))] let ok = ok || (k == 2 && closed && backsteps == 0 && moves > 0 && last + sinkall_bt_delay_ms() >= 800 && gap <= play::REFILL_MS); // A2DPKAT (rmbp-ledger B870): on BT the 800 ms are played audio before the headset's reported delay (file tail). LINE-NEUTRAL append, before this comment.
    serial_println!(
        "[sinkall] leg player src={} sink={} position_ms={} monotone={} backsteps={} gap_ms={} moves={} closed={} frames={} -> {}",
        src, sink, last, if backsteps == 0 { "ok" } else { "FAIL" }, backsteps, gap, moves, closed as u8, frames, if ok { "ok" } else { "FAIL" }
    );
    if ok { "ok" } else { "FAIL" }
}

// SHELLFACE (rmbp-ledger B858): `tests textscale`'s shell row — the windowed shell (x86 `wc`, the Pi `render_pass` and
// Orin `jd2_console_pump` shells on aarch64 `desktop_firmware`) at each text step, read off `console::shell_face` (its
// render pass's `font_follow` writes it) with TEXTSCALE2's predicate: painted at the current face epoch, at the console
// cell, with rows. Up to 2 s for the owning pass to run. A shell that never painted (no windowed shell on this boot)
// prints `[textscale] win=shell css=<c> grow=0 rows_ok=skip(no-shell-window)` and adds no row. Same gate as the leg.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_shell_leg(v: &mut alloc::vec::Vec<(&str, (usize, bool))>, css: i64) {
    let t0 = crate::arch::ms();
    let ok = loop {
        let (e, rows, _, ch) = crate::console::shell_face();
        let hit = e != 0 && e == crate::video::text::epoch() && ch == crate::video::text::grid_cell().1 && rows > 0;
        if hit || crate::arch::ms().saturating_sub(t0) >= 2_000 {
            break hit;
        }
        crate::arch::sched::yield_now();
    };
    if !ok && crate::console::shell_face().0 == 0 {
        serial_println!("[textscale] win=shell css={} grow=0 rows_ok=skip(no-shell-window)", css);
        return;
    }
    v.push(("shell", (crate::video::text::grid_cell().1, ok)));
}

// A11YFILTER (rmbp-ledger B857, BP-video-20) — TAIL-APPENDED: `tests settingsmap`'s tabs leg. A selected tab past the
// column's visible rows scrolls into view, by a selection AND by another client's `system.settings.tab` write (the
// PrefChanged drain); the offscreen probes take the same live column rule (`settings::tabs_probe`). The store's tab is
// written the way the switch leg writes its key, and restored by the probe.
// `:: SETTINGSMAP: tabs leg tab=<name> switch=<top> prefchanged=<top|na> -> PASS|FAIL :: tab_scroll=<ok|bad|skip(..)> probes_rule=<live|moot|bad> ::`
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn settingsmap_tabs_leg() {
    use crate::prefs::{key, PrefValue, NS};
    use crate::video::settings::tabs_probe;
    crate::prefs_client::subscribe();
    let write = |t: usize| {
        let _ = crate::prefs::set(NS, key::SETTINGS_TAB, PrefValue::Int(t as i64));
    };
    let (scroll, rule, detail) = tabs_probe(&write);
    let ok = scroll == "ok" && rule != "bad";
    serial_println!(
        ":: SETTINGSMAP: tabs leg {} -> {} :: tab_scroll={} probes_rule={} ::",
        detail, if ok { "PASS" } else { "FAIL" }, scroll, rule
    );
}

// OVERLAYARM2 (rmbp-ledger B866, BP-video-17) — TAIL-APPENDED: `tests overlays` on the aarch64 `desktop_firmware` desktop,
// registered through the same bare `register("overlays", overlays_selftest)` token (the DONE2 region's cfg picks the fn).
// The Launcher and the switcher are x86's (`launcher`, `appswitch`: x86 `wc` only), so the aarch64 leg is Start alone:
// `overlays_arm_door` with `read` opens Start through the one `overlay_open` door, checks its origin, reads the row back
// (`overlays_read`) and takes its extras (`overlays_ext_leg`). The `launcher=` slot carries the Start flyout's read — the
// aarch64 desktop's only launcher door; `appswitch=skip(x86)`.
// Wire: `:: OVERLAYS: launcher=<ok|LEAK|skip(..)> appswitch=skip(x86) readback=<n> leaks=<n> -> PASS|FAIL|SKIP :: arm_door=..`.

/// `overlays_read`'s 25 ms pause on aarch64 (no `sleep_ms` there): the `arch::ms` yield loop (`a11yshadow_leg`'s `pause`).
#[cfg(all(feature = "witness", target_arch = "aarch64", feature = "desktop_firmware"))]
fn overlays_nap(ms: u64) {
    let t = crate::arch::ms() + ms;
    while crate::arch::ms() < t {
        crate::arch::sched::yield_now();
    }
}

/// `tests overlays` on aarch64: the Start-only leg.
#[cfg(all(feature = "witness", target_arch = "aarch64", feature = "desktop_firmware"))]
fn overlays_selftest() {
    let say = |l: &str, rb: usize, lk: usize, v: &str| serial_println!(":: OVERLAYS: launcher={} appswitch=skip(x86) readback={} leaks={} -> {} ::", l, rb, lk, v);
    if !crate::video::WRITER.lock().is_ready() {
        return say("skip(panel)", 0, 0, "SKIP");
    }
    if crate::video::blitter::a11yfilter::active() {
        return say("skip(filter)", 0, 0, "SKIP");
    }
    let mut ext = OverlaysExt::default();
    let (rb, lk) = overlays_arm_door(&mut ext, true);
    let word: alloc::string::String = if ext.legs == 0 { "skip(start)".into() } else { overlays_word(rb, lk) };
    let v = if lk > 0 || ext.bad() { "FAIL" } else if rb == 0 { "SKIP" } else { "PASS" };
    overlays_say(word.as_str(), "skip(x86)", rb, lk, v, &ext);
}

// ══════════════ MICCURSOR (rmbp-ledger B871, BP-audio-12) — `tests micring3`'s two-reader leg — TAIL-APPENDED ══════════════
// Run (4), from the final `forget();` line of [`micring3_selftest`] with its own `wait` / `finish` / `idle`: the grant kept,
// `micring3 hold` launched TWICE (OPEN on one slot answers -EBUSY, so two programs), both sources open, a 1000 ms window
// in which each slot's READ frames (`audio::ring3_frames`) are measured against what the producer wrote (the ring's head
// delta / frame bytes); `split=0` iff each reader read at least 3/4 of it (one shared tail gave each about half). Then the
// Revoke in the Privacy tab's order closes BOTH (`sources_closed=2`), the pipe goes idle, both programs saw -EPERM.
// Wire: `[micring3] run=two readers=<n> frames_a=<n> frames_b=<n> produced=<n> split=<0|1> sources_closed=<n> idle=<0|1>
// eperm_a=<0|1> eperm_b=<0|1>`.

#[cfg(all(feature = "uac", target_arch = "x86_64", feature = "wc"))]
struct MicTwo {
    readers: u32,
    a: u64,
    b: u64,
    split: u8,
    ok: bool,
}

#[cfg(all(feature = "uac", target_arch = "x86_64", feature = "wc"))]
fn micring3_two(bytes: &[u8], key: &str, wait: &dyn Fn(u64, &dyn Fn() -> bool) -> bool, finish: &dyn Fn(u64, u64) -> Option<i32>, idle: &dyn Fn() -> bool) -> MicTwo {
    const APP: &str = "micring3";
    const REVOKED: usize = 3;
    let mut out = MicTwo { readers: 0, a: 0, b: 0, split: 1, ok: false };
    crate::prefs::decide(crate::fs::apptrust::MIC_DOMAIN, APP, "-", "allow");
    let ra = crate::arch::syscall::spawn_user_image_bg_argv(bytes, &[APP, "hold"]);
    let rb = crate::arch::syscall::spawn_user_image_bg_argv(bytes, &[APP, "hold"]);
    let ((pa, sa, _), (pb, sb, _)) = match (ra, rb) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            for r in [a, b] {
                match r {
                    Ok((p, s, _)) => {
                        let _ = finish(p, s);
                    }
                    Err(why) => serial_println!("[micring3] run=two refused={}", why),
                }
            }
            return out;
        }
    };
    let (ua, ub) = (sa as usize, sb as usize);
    let r0 = crate::audio::ring3_counts()[REVOKED];
    if !wait(3_000, &|| crate::audio::ring3_open(ua) != 0 && crate::audio::ring3_open(ub) != 0) {
        let (st_a, st_b) = (finish(pa, sa), finish(pb, sb));
        serial_println!("[micring3] run=two status_a={:?} status_b={:?} (both sources not open in 3 s)", st_a, st_b);
        return out;
    }
    out.readers = 2;
    let fb = crate::drivers::usb::uac::capture_frame_bytes().max(1) as u64;
    let (a0, b0, h0) = (crate::audio::ring3_frames(ua), crate::audio::ring3_frames(ub), crate::drivers::usb::uac::capture_head());
    wait(1_000, &|| false);
    let (a1, b1, h1) = (crate::audio::ring3_frames(ua), crate::audio::ring3_frames(ub), crate::drivers::usb::uac::capture_head());
    let produced = h1.wrapping_sub(h0) as u64 / fb;
    out.a = a1 - a0;
    out.b = b1 - b0;
    out.split = if produced > 0 && out.a * 4 >= produced * 3 && out.b * 4 >= produced * 3 { 0 } else { 1 };
    crate::fs::apptrust::mic_revoked(key); // the tab's order: the hook BEFORE the store write
    let dropped = crate::prefs::revoke(key);
    let n_closed = crate::audio::ring3_counts()[REVOKED] - r0;
    let shut = crate::audio::ring3_open(ua) == 0 && crate::audio::ring3_open(ub) == 0 && n_closed == 2;
    let idle4 = idle();
    let (st_a, st_b) = (finish(pa, sa), finish(pb, sb));
    let (ea, eb) = (st_a.is_some_and(|s| s & (1 << 22) != 0), st_b.is_some_and(|s| s & (1 << 22) != 0));
    out.ok = out.split == 0 && dropped && shut && idle4 && ea && eb;
    serial_println!(
        "[micring3] run=two readers={} frames_a={} frames_b={} produced={} split={} sources_closed={} idle={} eperm_a={} eperm_b={}",
        out.readers, out.a, out.b, produced, out.split, n_closed, idle4 as u8, ea as u8, eb as u8
    );
    out
}

// SHADOWDAMAGE (rmbp-ledger B865, BP-video-25) — TAIL-APPENDED: `a11yshadow_leg`'s two more bumpers, on its existing
// `change(m0, i0)` line. Each bump is made through its own production door and the shadow pass's re-lay is counted: a
// covered epoch re-lays STALE-only, so `desktop::relay_walks` does not move. CONTRAST: `theme::set_contrast` (the door
// Settings' toggle and `contrast_follow` take), on and back. LENS (x86 `wc`): `zoom::set(2, ..)` + `zoom::service` (the
// Settings pass's engage), then the asked factor restored; `-` when the lens was already on or refused to engage.
// Returns `(contrast_pass, lens_pass, relay_walks)`; go-red: `theme.rs` `set_contrast`'s `contrast_bumped()` back to a
// bare `EPOCH.fetch_add` -> contrast_pass=0 relay_walks>=1.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn shadowcover_legs() -> (u8, &'static str, u32) {
    use crate::video::wm::{self, desktop};
    let pause = || {
        let t = crate::arch::ms() + 5;
        while crate::arch::ms() < t {
            crate::arch::sched::yield_now();
        }
    };
    // The counters, taken BEFORE a bump, so a re-lay another pass takes in the gap is still seen.
    let snap = || (wm::a11yshadow::relays(), desktop::relay_walks());
    // Up to 8 composites until the shadow pass has re-laid since `s`: (re-laid, walks since `s`).
    let settle = |s: (u32, u32)| -> (bool, u32) {
        let mut relaid = wm::a11yshadow::relays() != s.0;
        let mut k = 0;
        while !relaid && k < 8 {
            wm::composite();
            relaid = wm::a11yshadow::relays() != s.0;
            k += 1;
            if !relaid {
                pause();
            }
        }
        (relaid, desktop::relay_walks().wrapping_sub(s.1))
    };
    let c0 = crate::video::theme::contrast();
    let s0 = snap();
    let _ = crate::video::theme::set_contrast(!c0);
    let (on_relaid, on_walks) = settle(s0);
    let s1 = snap();
    let _ = crate::video::theme::set_contrast(c0);
    let (off_relaid, off_walks) = settle(s1);
    let cwalks = on_walks + off_walks;
    let cpass = (on_relaid && off_relaid && cwalks == 0) as u8;
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let (lpass, lwalks): (&'static str, u32) = {
        use crate::video::zoom;
        let (z0, f0) = zoom::want();
        if z0 >= 2 {
            ("-", 0)
        } else {
            let s = snap();
            zoom::set(2, f0);
            zoom::service();
            if zoom::want().0 != 2 {
                ("-", 0) // refused: engage named it on the wire and put the ask back to 0
            } else {
                let (relaid, w) = settle(s);
                zoom::set(z0, f0);
                zoom::service();
                (if relaid && w == 0 { "1" } else { "0" }, w)
            }
        }
    };
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    let (lpass, lwalks): (&'static str, u32) = ("-", 0);
    serial_println!(
        "[a11y] shadowcover contrast_relaid={}/{} lens={} walks=contrast:{},lens:{}",
        on_relaid as u8, off_relaid as u8, lpass, cwalks, lwalks
    );
    (cpass, lpass, cwalks + lwalks)
}

// A2DPKAT (rmbp-ledger B870; BP-audio-17) — TAIL-APPENDED: `tests sinkall`'s Player clock leg (AUDIOSINK B850's
// `sinkall_clock`) on the BT output when an A2DP stream is kept (metal only: QEMU has no Bluetooth, the leg skips and
// says why). On BT `mixer::played_now` subtracts the headset's AVDTP DelayReport (read at stream start), so the clock
// ends near 1000 ms - delay: the leg's 800 ms bound is taken before the delay (`sinkall_clock`'s folded BT arm). A
// FAIL fails SINKALL. Wire: `[sinkall] leg player sink=bt -> skip reason=<no-a2dp-stream|bt-alert-failed>` or
// `[sinkall] leg player sink=bt delay_ms=<n> src=<sink|none> -> run`, then `sinkall_clock`'s `[sinkall] leg player`.
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "a2dp", feature = "wc"))]
fn sinkall_bt_clock(bt_live: &str) -> &'static str {
    if bt_live != "ok" {
        serial_println!("[sinkall] leg player sink=bt -> skip reason={}", if bt_live == "absent" { "no-a2dp-stream" } else { "bt-alert-failed" });
        return "skip";
    }
    if crate::audio::sink("bt").is_err() {
        serial_println!("[sinkall] leg player sink=bt -> skip reason=no-a2dp-stream");
        return "skip";
    }
    let d = crate::drivers::ehci::bthid::avdtp::delay_tenth_ms();
    serial_println!("[sinkall] leg player sink=bt delay_ms={} src={} -> run", sinkall_bt_delay_ms(), if d.is_some() { "sink" } else { "none" });
    sinkall_clock("bt", 2)
}

/// A2DPKAT: the streaming headset's reported delay in ms (0 when none).
#[cfg(all(target_arch = "x86_64", feature = "hda-tone", feature = "a2dp", feature = "wc"))]
fn sinkall_bt_delay_ms() -> u64 {
    crate::drivers::ehci::bthid::avdtp::delay_tenth_ms().map_or(0, |t| t as u64 / 10)
}

// ══════════════ SLEEPRESUME (rmbp-ledger B863, BP-power-7/13) — `tests usbsuspend`'s io, hub and key legs — TAIL-APPENDED ══════════════

/// SLEEPRESUME (B863) M1: while SUSPENDED, a TEST UNIT READY to a held storage slot (`io_resume_probe`) must resume its port
/// and complete. `ok` | `none` (no storage record) | `unheld` | `refused` | `fail` | `busy` (no claim in 1 s) | `phase`; an
/// `unheld` slot whose port another storage caller already resumed by I/O (`io_resumes` grew) reads `ok`.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_io_leg(in_u3: bool) -> &'static str {
    use crate::drivers::xhci;
    if !in_u3 { return "phase"; }
    let n0 = xhci::io_resumes();
    let t0 = crate::arch::ms();
    loop {
        match xhci::claim() {
            Ok(mut x) => {
                let w = x.io_resume_probe();
                return if w == "unheld" && xhci::io_resumes() != n0 { "ok" } else { w };
            }
            Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
            Err(_) => return "busy",
        }
    }
}

/// SLEEPRESUME (B863) M3: what the cycle's Stop found on a hub's status-change TD (`requeued` | `kept` | `none`: no hub was
/// stopped), and after UP the hub's endpoint must still hold a TD for the controller (`lost` otherwise, a FAIL).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_hub_leg(h0: (u32, u32), up: bool) -> &'static str {
    use crate::drivers::xhci;
    let (kept, requeued) = xhci::hub_td_counts();
    let word = if requeued != h0.1 { "requeued" } else if kept != h0.0 { "kept" } else { return "none" };
    if !up { return word; }
    let t0 = crate::arch::ms();
    loop {
        match xhci::claim() {
            Ok(x) => return if x.hub_td_armed() == Some(false) { "lost" } else { word },
            Err(_) if crate::arch::ms().wrapping_sub(t0) < 1_000 => crate::arch::sched::sleep_ms(5),
            Err(_) => return word,
        }
    }
}

/// SLEEPRESUME (B863) M2: a real login-entry sleep (`lidsleep::key_cycle("loginwindow")`, the entry the login window's
/// Sleep reaches through `power::sleep_request`) woken by a key: the key is swallowed and the entry is named `login`. Waits
/// (bounded 2 s) for every driver back UP and restores the backlight level it found if the cycle left another. `ok` | `fail`
/// | `busy` (already asleep).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_key_leg(wait: &dyn Fn(u64, &dyn Fn() -> bool) -> bool, all_up: &dyn Fn() -> bool) -> &'static str {
    use crate::video::{backlight, lidsleep};
    if lidsleep::asleep() { return "busy"; }
    let found = backlight::readback_now();
    let woke = lidsleep::key_cycle("loginwindow");
    let swallowed = lidsleep::wake_key_swallowed();
    let src = lidsleep::entry_src();
    let _ = wait(2_000, all_up);
    let restored = match found {
        Some(p) if backlight::readback_now() != Some(p) => backlight::set_raw_via(p, "usbsuspend-key").readback == Some(p),
        _ => true,
    };
    serial_println!("[usbsuspend] key leg woke={} swallowed={} src={} backlight_restored={}", woke as u8, swallowed as u8, src, restored as u8);
    if woke && swallowed && src == "login" && restored { "ok" } else { "fail" }
}

// AUTOLOCK3 (rmbp-ledger B875, BP-security-18, BP-security-2) — TAIL-APPENDED, so no line above moves. CHARTER: on a
// build that armed the fixture knob (`autolock_fixture`, UNAOS_AUTOLOCK_FIXTURE=1) `tests autolock` takes its credential
// from the card's staged fixture file (the arroyo card builder's AUTOLOCK3 step, after CARDREGISTRY, ROOTACL owning it)
// through the mount table's one read path (BOOTLIST's), never from a compiled literal; the pair still goes to AUTOLOCK2's
// `users::verify` guard and the one typist (`users::screen_key`). The wire carries the user name and the password's
// LENGTH only; the RAM copy is zeroed on drop. M2: the keyed root's state (the public `unafs::root_unlocked` /
// `root_locked`) is read before the lock and after the reopen, and PASS needs it kept — a lock never re-asks the root's key.
#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
struct FixtureCred {
    name: alloc::vec::Vec<u8>,
    pw: alloc::vec::Vec<u8>,
}

#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
impl Drop for FixtureCred {
    fn drop(&mut self) {
        for b in self.pw.iter_mut() {
            unsafe { core::ptr::write_volatile(b as *mut u8, 0) };
        }
        core::sync::atomic::compiler_fence(Ordering::SeqCst);
    }
}

/// The staged fixture credential: line 1 the user name (1..=NAME_MAX bytes), line 2 the password (non-empty); `\r` trimmed.
#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const AUTOLOCK_CRED_PATH: &str = "/system/fixtures/autolock.cred";

/// AUTOLOCK3: read [`AUTOLOCK_CRED_PATH`] (cap 256 B) through `shell::vfs_mount_table().read`. Absent or malformed ->
/// the AUTOLOCK SKIP line and `None` (the screen is never raised); held -> one `[lock] fixture credential` line naming
/// the user and the password's byte count only. The read buffer is zeroed before it is freed.
#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn autolock_fixture_cred() -> Option<FixtureCred> {
    let mut raw = match crate::shell::vfs_mount_table().read(AUTOLOCK_CRED_PATH, 0, 256) {
        Ok(b) => b,
        Err(_) => {
            serial_println!(":: AUTOLOCK: entered=0 leaked_keys=0 reopened=- table_same=- ms=- -> SKIP reason=fixture-file-absent path={} ::", AUTOLOCK_CRED_PATH);
            return None;
        }
    };
    let n = raw.len();
    let cred = {
        let mut lines = raw.split(|&b| b == b'\n').map(|l| l.strip_suffix(&b"\r"[..]).unwrap_or(l));
        let name: &[u8] = lines.next().unwrap_or_default();
        let pw: &[u8] = lines.next().unwrap_or_default();
        if !name.is_empty() && name.len() <= crate::fs::users::NAME_MAX && !pw.is_empty() {
            Some(FixtureCred { name: name.to_vec(), pw: pw.to_vec() })
        } else {
            None
        }
    };
    for b in raw.iter_mut() {
        unsafe { core::ptr::write_volatile(b as *mut u8, 0) };
    }
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
    drop(raw);
    match cred {
        Some(c) => {
            serial_println!(
                "[lock] fixture credential src={} user={} pw_bytes={} (the password is never printed)",
                AUTOLOCK_CRED_PATH, core::str::from_utf8(&c.name).unwrap_or("?"), c.pw.len()
            );
            Some(c)
        }
        None => {
            serial_println!(":: AUTOLOCK: entered=0 leaked_keys=0 reopened=- table_same=- ms=- -> SKIP reason=fixture-file-malformed path={} bytes={} ::", AUTOLOCK_CRED_PATH, n);
            None
        }
    }
}

/// AUTOLOCK3 M2: 0 = unkeyed (or no native root compiled), 1 = keyed and open this boot, 2 = keyed and not open.
/// Read-only: the KB_* words are unafs.rs's.
#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn autolock_root_state() -> u8 {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        if crate::fs::unafs::root_locked() {
            return 2;
        }
        if crate::fs::unafs::root_unlocked() {
            return 1;
        }
    }
    0
}

/// AUTOLOCK3 M2: after the reopen the root's state equals `root0` and is not keyed-and-closed.
/// `[lock] fixture root=<keyed|unkeyed|none|locked> before=<…> kept=<1|0> (the lock never re-asks the root's key)`
#[cfg(all(feature = "autolock_fixture", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn autolock_root_kept(root0: u8) -> bool {
    fn label(s: u8) -> &'static str {
        match s {
            1 => "keyed",
            2 => "locked",
            _ if cfg!(any(target_arch = "aarch64", feature = "unafs")) => "unkeyed",
            _ => "none",
        }
    }
    let now = autolock_root_state();
    let kept = now == root0 && now != 2;
    serial_println!("[lock] fixture root={} before={} kept={} (the lock never re-asks the root's key)", label(now), label(root0), kept as u8);
    kept
}
// ── BOOTLISTARM (rmbp-ledger B874, R132) — TAIL-APPENDED (nothing above moves; `bootlist`'s lines changed in place). The
// Pi and the Orin run their TESTS.LIST too: `bootlist` widens to the desktop family and its arch differences live here —
// the scheduler's sleep / spawn / placement and TESTWATCH (x86 only). The overrun is ONE path on both arches ([`abandon`]:
// the run retired, the B817 SKIP line, the child marked abandoned and named); a marked child's return is counted by
// [`late`] (`[bootlist] late … late=<n>`), and a tally line rides beside every summary (whose format the x86-wc spec pins).
// A list line's `@<board>` tags are matched against `boot::oldest().0` (rmbp12, zenbook, pi4, orin): no second board identity.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
mod bootlist_arm {
    //! CHARTER: Kernel — kernel-by-ruling R132 (BOOTLISTARM: the list runner's arch shims and its one overrun path; seam: kernel-only)
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::sync::atomic::AtomicU32;
    use core::sync::atomic::Ordering::{AcqRel, Acquire};

    /// The abandoned children not yet returned — `(seq, verb, abandoned at ms)`. A leaf lock: pushed by [`abandon`] (the
    /// worker), taken once by [`late`] (the child), never held across a print or a spawn.
    static ABANDONED: crate::sync::Mutex<Vec<(u32, String, u64)>> = crate::sync::Mutex::new(Vec::new());
    static ABANDON_N: AtomicU32 = AtomicU32::new(0);
    static LATE_N: AtomicU32 = AtomicU32::new(0);

    fn ms() -> u64 {
        crate::arch::ms()
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn place() -> usize {
        crate::arch::smp::worker_cpu(0).unwrap_or(crate::arch::sched::CPU_AUTO)
    }

    /// aarch64 has no `worker_cpu`: the scheduler places the task (load-balanced).
    #[cfg(target_arch = "aarch64")]
    pub(super) fn place() -> usize {
        crate::arch::sched::CPU_AUTO
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn sleep(n: u64) {
        crate::arch::sched::sleep_ms(n);
    }

    /// aarch64 has no `sleep_ms`: the `arch::ms()` yield loop.
    #[cfg(target_arch = "aarch64")]
    pub(super) fn sleep(n: u64) {
        let t0 = ms();
        while ms().saturating_sub(t0) < n {
            crate::arch::sched::yield_now();
        }
    }

    /// Spawn `f(arg)` at the default priority, on `stack` bytes when given.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn go(name: &'static str, f: fn(usize), arg: usize, stack: Option<usize>) {
        match stack {
            Some(sz) => crate::arch::sched::spawn_stack(name, f, arg, place(), crate::arch::sched::PRIO_NORMAL, sz),
            None => crate::arch::sched::spawn(name, f, arg, place(), crate::arch::sched::PRIO_NORMAL),
        }
    }

    /// aarch64's spawns take no priority (the default level) and return the task id.
    #[cfg(target_arch = "aarch64")]
    pub(super) fn go(name: &'static str, f: fn(usize), arg: usize, stack: Option<usize>) {
        let _ = match stack {
            Some(sz) => crate::arch::sched::spawn_stack(name, f, arg, place(), sz),
            None => crate::arch::sched::spawn(name, f, arg, place()),
        };
    }

    /// TESTWATCH around the fixture (x86: the module's gate makes x86 imply `wc`, TESTWATCH's own gate).
    #[cfg(target_arch = "x86_64")]
    pub(super) fn watch_arm(line: &str) {
        crate::tests_watch::arm(line);
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn watch_disarm() {
        crate::tests_watch::disarm();
    }

    /// No TESTWATCH on aarch64 (owed).
    #[cfg(target_arch = "aarch64")]
    pub(super) fn watch_arm(_line: &str) {}

    #[cfg(target_arch = "aarch64")]
    pub(super) fn watch_disarm() {}

    /// This board's name for the list's `@<board>` tags: `boot::oldest().0` (one identity per boot; ZENBOOKOLDEST Z12: the Zenbook says `zenbook`).
    #[cfg(feature = "login")]
    pub(super) fn board() -> &'static str {
        crate::boot::oldest().0
    }

    /// No `login`, no OLDEST: no board-tagged line runs.
    #[cfg(not(feature = "login"))]
    pub(super) fn board() -> &'static str {
        ""
    }

    /// Beside every summary: the boot's abandoned and late counts.
    pub(super) fn tally_say() {
        serial_println!("[bootlist] tally abandoned={} late={}", ABANDON_N.load(Acquire), LATE_N.load(Acquire));
    }

    /// THE overrun path, both arches: retire the run ([`super::supersede`]), print the B817 SKIP line, and mark the child
    /// — left running, never killed — abandoned and named, so its return is counted by [`late`]. The caller tallies the skip.
    pub(super) fn abandon(verb: &str, budget_s: u32, seq: u32, live: u32) {
        super::supersede(verb);
        serial_println!(":: {}: -> SKIP(budget {}s) ::", verb.to_ascii_uppercase(), budget_s);
        ABANDONED.lock().push((seq, String::from(verb), ms()));
        let n = ABANDON_N.fetch_add(1, AcqRel).wrapping_add(1);
        serial_println!("[bootlist] abandoned verb={} seq={} task=bootlist-fx live={} abandoned={}", verb, seq, live, n);
    }

    /// A `bootlist-fx` child returning: if [`abandon`] marked it, count it late and say so.
    pub(super) fn late(seq: u32) {
        let hit = {
            let mut a = ABANDONED.lock();
            match a.iter().position(|x| x.0 == seq) {
                Some(i) => Some(a.swap_remove(i)),
                None => None,
            }
        };
        if let Some((_, verb, at)) = hit {
            let n = LATE_N.fetch_add(1, AcqRel).wrapping_add(1);
            serial_println!("[bootlist] late verb={} seq={} over_ms={} late={}", verb, seq, ms().saturating_sub(at), n);
        }
    }

    /// `(abandoned, late)` so far (the probe's baseline).
    pub(super) fn counts() -> (u32, u32) {
        (ABANDON_N.load(Acquire), LATE_N.load(Acquire))
    }

    /// `(abandoned, late)` since the baseline [`counts`] returned.
    pub(super) fn since(a0: u32, l0: u32) -> (u32, u32) {
        let (a, l) = counts();
        (a.wrapping_sub(a0), l.wrapping_sub(l0))
    }
}

// LEASERENEW (rmbp-ledger B888, BP-net-16) — TAIL-APPENDED. `tests dhcprenew`: one DHCP renewal on the live smoltcp lease
// (x86 smolnet, QEMU user-net). slirp leases 86400 s, so `smolnet::renew_probe` caps the lease at 8 s through smoltcp's
// public `set_max_lease_duration` and `reset`s the socket: `[net] dhcp lease lost`, the SOCK-5 lease line, ~4 s later
// `[net] dhcp renewed lease=<s> ip=same t1_at=<ms>`. Registered beside `tests notelemetry`.
// Wire: `:: DHCPRENEW: first=<s> renewed=<n> changed=<n> -> PASS|FAIL reason=<no-reacquire|no-renewal|changed> ::`,
// `-> SKIP reason=<no-stack|no-dhcp-socket|no-lease>`.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
fn dhcprenew_selftest() {
    match crate::smolnet::renew_probe(8, 15_000) {
        Err(why) => serial_println!(":: DHCPRENEW: first=0 renewed=0 changed=0 -> SKIP reason={} ::", why),
        Ok((reacquired, first, renewed, changed)) => {
            let fail = if !reacquired { Some("no-reacquire") } else if renewed == 0 { Some("no-renewal") } else if changed != 0 { Some("changed") } else { None };
            match fail {
                None => serial_println!(":: DHCPRENEW: first={} renewed={} changed={} -> PASS ::", first, renewed, changed),
                Some(why) => serial_println!(":: DHCPRENEW: first={} renewed={} changed={} -> FAIL reason={} ::", first, renewed, changed, why),
            }
        }
    }
}
// TEXTSCALERESEAT2 (rmbp-ledger B886; BP-video-40) — TAIL-APPENDED: `tests textscale`'s drag and installer legs, run after
// the restore and before the fixture windows close. DRAG: a real bottom-edge resize gesture on the fixture dialog through
// wm's own seam (`resize_begin`, `drag_motion`, `drag_end`), half-way to its capacity and then past it; after each,
// `dialog::service` (`drag_follow`) must have laid the dialog out at the row's height, and the row never passes capacity.
// INSTGUI (x86 `wc` + `instgui` only): the installer re-seats at the largest step (`instgui=<h>/<want>`, h == want).
// Wire: `[textscale] reseat2 drag=<ok|bad|skip> grew=<h0>-><h1> cap=<c> instgui=<h>/<want>|skip`; the summary's tail
// tokens `instgui=` and `drag=`; a `bad` or a mismatch fails TEXTSCALE.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn textscale_reseat2_leg() -> (alloc::string::String, &'static str, bool) {
    use crate::video::dialog;
    fn drag_leg() -> (&'static str, (usize, usize, usize)) {
        use crate::video::{dialog, wm};
        dialog::service(); // the restore's text step re-seats the dialog first (`font_follow`, once per epoch)
        let Some((win, cap, _)) = dialog::drag_probe() else { return ("skip", (0, 0, 0)) };
        let Some(i) = wm::info(win) else { return ("skip", (0, 0, 0)) };
        if cap <= i.h {
            return ("skip", (i.h, i.h, i.h));
        }
        let (gx, gy) = (i.x as i32 + 8, (i.y + i.h) as i32);
        let gesture = |dy: usize| -> bool {
            if !wm::resize_begin(win, wm::RS_B, gx, gy) {
                return false;
            }
            let _ = wm::drag_motion(gx, gy + dy as i32);
            let _ = wm::drag_end();
            dialog::service();
            true
        };
        if !gesture(((cap - i.h) / 2).max(1)) {
            return ("bad", (i.h, 0, 0));
        }
        let (Some(a), Some((_, _, laid_a))) = (wm::info(win), dialog::drag_probe()) else { return ("bad", (i.h, 0, 0)) };
        if !gesture(cap * 2) {
            return ("bad", (i.h, a.h, 0));
        }
        let (Some(b), Some((_, _, laid_b))) = (wm::info(win), dialog::drag_probe()) else { return ("bad", (i.h, a.h, 0)) };
        let ok = a.h > i.h && a.h == laid_a && b.h <= cap && b.h == laid_b;
        (if ok { "ok" } else { "bad" }, (i.h, a.h, b.h))
    }
    let (drag, grew) = drag_leg();
    let (ig, ig_ok) = textscale_instgui_leg();
    let cap = dialog::drag_probe().map_or(0, |p| p.1);
    serial_println!("[textscale] reseat2 drag={} grew={}->{} cap={} instgui={}", drag, grew.0, grew.1, cap, ig); let _ = grew.2;
    (ig, drag, drag != "bad" && ig_ok)
}

#[cfg(all(feature = "witness", target_arch = "x86_64", feature = "wc", feature = "instgui"))]
fn textscale_instgui_leg() -> (alloc::string::String, bool) {
    use crate::video::instgui;
    let own = !instgui::is_open();
    if own {
        instgui::open();
    }
    if !instgui::is_open() {
        return (alloc::string::String::from("skip"), true);
    }
    let r = crate::video::text::textscale::step(32).map(|_| {
        instgui::font_repaint();
        instgui::reseat_probe()
    });
    let _ = crate::video::text::textscale::step(0);
    instgui::font_repaint();
    if own {
        instgui::close();
    }
    match r {
        Some(Some((_, h, want))) => (alloc::format!("{}/{}", h, want), h == want),
        _ => (alloc::string::String::from("skip"), true),
    }
}

#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")), not(all(target_arch = "x86_64", feature = "wc", feature = "instgui"))))]
fn textscale_instgui_leg() -> (alloc::string::String, bool) {
    (alloc::string::String::from("skip"), true)
}

// ══════════════ SLEEPRESUME2 (rmbp-ledger B887, BP-power-7/13) — `tests usbsuspend`'s resuspend and tds legs, `tests sleepkey` — TAIL-APPENDED ══════════════

/// SLEEPRESUME2 (B887) M1: still SUSPENDED after the io leg, the port it resumed must be parked again by the suspend
/// service once idle (`xhci::IO_IDLE_MS`): `ok` (`io_resuspends` grew within the window + 1.5 s) | `miss` (a FAIL) |
/// `none` (the io leg resumed nothing).
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_resuspend_leg(io: &str, wait: &dyn Fn(u64, &dyn Fn() -> bool) -> bool) -> &'static str {
    use crate::drivers::xhci;
    if io != "ok" { return "none"; }
    let n0 = xhci::io_resuspends();
    if wait(xhci::IO_IDLE_MS + 1_500, &|| xhci::io_resuspends() != n0) { "ok" } else { "miss" }
}

/// SLEEPRESUME2 (B887) M3: the Stop's TD checks across every cycle of the test, every interrupt-IN endpoint (hub, keyboard,
/// pointer): (kept, re-queued TDs, lost endpoints) since `td0`. `lost > 0` is a FAIL.
#[cfg(all(target_arch = "x86_64", feature = "lidsleep", feature = "wc"))]
fn usbsuspend_tds(td0: (u32, u32, u32)) -> (u32, u32, u32) {
    let (k, r, l) = crate::drivers::xhci::td_counts();
    (k.wrapping_sub(td0.0), r.wrapping_sub(td0.1), l.wrapping_sub(td0.2))
}

/// SLEEPRESUME2 (B887) M2: `tests sleepkey` (aarch64 `desktop_firmware`; R80: registered, never at boot) — a login-entry
/// sleep (`lidsleep::key_cycle("loginwindow")`, the entry the login window's Sleep reaches through `power::sleep_request`)
/// woken by a key: the key is swallowed by the one claim and the entry is named `login`.
/// `:: SLEEPKEY: src=<login|…> input_wake_key_swallowed=<0|1> woke=<0|1> -> PASS|FAIL ::` (` reason=no-drain` unwoken).
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
fn sleepkey_login_selftest() {
    use crate::video::lidsleep;
    if lidsleep::asleep() {
        serial_println!(":: SLEEPKEY: src=- input_wake_key_swallowed=0 woke=0 -> SKIP :: reason=asleep");
        return;
    }
    let woke = lidsleep::key_cycle("loginwindow");
    let ks = lidsleep::wake_key_swallowed();
    let src = lidsleep::entry_src();
    let ok = woke && ks && src == "login";
    serial_println!(
        ":: SLEEPKEY: src={} input_wake_key_swallowed={} woke={} -> {} ::{}",
        src, ks as u8, woke as u8, if ok { "PASS" } else { "FAIL" }, if woke { "" } else { " reason=no-drain" }
    );
}

// PIDESKQEMULIST (rmbp-ledger B894) — TAIL-APPENDED: a `tests` the operator types into the Pi's windowed shell runs on its
// own `tests-fx` child, in `bootlist-fx`'s shape (`bootlist_arm::go`, a scratch console, `shell_verb`'s own path). On
// aarch64 `desktop_firmware` the windowed shell IS the `render` task (main.rs `render_pass`), and a fixture that waits for
// that pass — `textscale_shell_leg`'s 2 s wait for `font_follow` — could never see it run when the fixture ran on it
// (`rows_ok=0`, a FORBID in pi4-regression.spec). Only the `render` task hands off (bootlist's children and `tests-fx` itself
// run inline); `tests list` stays inline (its table is for the glass). One typed run at a time; the verdicts are on the wire.
// The call is folded onto `shell_verb`'s first ensure line, code first (LINE-NEUTRAL).
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
mod typed_child {
    //! CHARTER: Kernel — kernel-by-ruling R132 (PIDESKQEMULIST: a typed `tests` run leaves the Pi render task for its own child; seam: kernel-only)
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::sync::atomic::AtomicBool;
    use core::sync::atomic::Ordering::{AcqRel, Release};

    /// The child's stack, `bootlist-fx`'s size.
    const STACK: usize = 64 * 1024;
    /// The words the child runs; written by [`hand`] before the spawn, taken once by [`child`].
    /// With them, the login generation the line was typed in (SR10298): the run is that login's.
    static WORDS: crate::sync::Mutex<Option<(Vec<String>, Option<u32>)>> = crate::sync::Mutex::new(None);
    /// A typed run is live on `tests-fx`.
    static LIVE: AtomicBool = AtomicBool::new(false);

    /// `true` = the run was handed to `tests-fx` (or refused while one is live); `false` = run inline.
    pub(super) fn hand(args: &[&str], console: &mut crate::console::Console) -> bool {
        if crate::arch::sched::current_name() != Some("render") || matches!(args.first().copied(), None | Some("list")) { // the usage and the list print where they were typed
            return false;
        }
        if LIVE.swap(true, AcqRel) {
            console.println("tests: a typed run is already on its own task (tests-fx)");
            return true;
        }
        *WORDS.lock() = Some((args.iter().map(|a| String::from(*a)).collect(), crate::fs::pathauth::line_session()));
        serial_println!("[tests] typed run handed to task=tests-fx words={}", args.join(" "));
        console.println("tests: running on its own task (tests-fx); the verdicts are on the wire");
        super::bootlist_arm::go("tests-fx", child, 0, Some(STACK));
        true
    }

    /// The `tests-fx` child: the typed words through `shell_verb` on a scratch console.
    fn child(_arg: usize) {
        let (words, typed) = WORDS.lock().take().unwrap_or_default();
        let args: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
        let mut con = crate::console::Console::new();
        let line = crate::fs::pathauth::LineMark::enter(typed);
        if line.is_err() || crate::fs::pathauth::line_ended() {
            serial_println!("[tests] typed run dropped reason=session-ended");
        } else {
            super::run_verb(&args, &mut con);
        }
        LIVE.store(false, Release);
    }
}

// ── PUMPSTACK (rmbp-ledger B1006) — the per-fixture stack witness, called from `run`'s fixture line (one fold). The
// reading is the RUNNING task's lifetime high-water (`sched::current_stack_high`, RENDSTACK's `stack_high_water`):
// exact per fixture on a `bootlist-fx` child (one child per list row), cumulative on a `shell-job` running
// `tests all`. `on=` names the task, so a capture says which stack each fixture ran on (flight 38: `uvccam` on the list's
// 64 KiB child, never the pump). x86 `witness` only; the aarch64 line is owed (STACK-POOL-ONE). At the tail. ──
#[cfg(all(feature = "witness", target_arch = "x86_64"))]
fn fixture_stack_note(name: &str) {
    if let Some((task, high, size)) = crate::arch::sched::current_stack_high() {
        serial_println!("[tests] fixture={} on={} stack_high={} size={}", name, task, high, size);
    }
}

// ── FIXTURERETAIN (rmbp-ledger B1017, BP-video-18, BP-cores-22) — TAIL-APPENDED. Flight 38's census held
// `task:bootlist-fx +18387` KiB: every list child is named `bootlist-fx`, so the row was the sum over sixteen fixtures
// (~16252 KiB of it GEN7's GEN7TLB holds, now tagged `gen7-held` and counted once). `tests::run` now arms
// `census::fx_enter(<fixture>)` around each fixture, so a >= 64 KiB block is `fx:<verb>`. The KAT, inside `tests
// memline` after MEMLEAK: a 192 KiB probe under `fx_enter("fixtureretain-probe")`, TWICE — held, its row holds it
// (`attributed`); dropped, the row returns to where the run found it (`delta<k>` = 0); then a 128 KiB block must land
// under the enclosing run's own `fx:memline` (`nest`: the probe's drop restored the word). x86 `wc`.
// Wire: `[fixtureretain] top fx:<verb>:<kb>,…` · `:: FIXTURERETAIN: fixtures=<n> freed_kb=<n> once_kb=<n>
// attributed=<y|n> nest=<ok|bad> surf_ok=<1|0|skip> surf_bypass_ok=<1|0|skip> -> PASS|FAIL :: delta1=<kb> delta2=<kb>` · `-> SKIP :: reason=<census-unarmed|alloc>`.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn fixtureretain() {
    use crate::allocator::census;
    const PROBE: usize = 192 * 1024;
    const NEST: usize = 128 * 1024;
    const ROW: &str = "fx:fixtureretain-probe";
    if !census::armed() {
        serial_println!(":: FIXTURERETAIN: -> SKIP :: reason=census-unarmed");
        return;
    }
    let mut attributed = true;
    let mut deltas = [0i64; 2];
    for d in deltas.iter_mut() {
        let b0 = census::snapshot().bytes_of(ROW, true);
        {
            let _fx = census::fx_enter("fixtureretain-probe");
            let mut v: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
            if v.try_reserve_exact(PROBE).is_err() {
                serial_println!(":: FIXTURERETAIN: -> SKIP :: reason=alloc");
                return;
            }
            attributed &= census::snapshot().bytes_of(ROW, true) >= b0 + PROBE as u64;
            drop(v);
        }
        *d = census::snapshot().bytes_of(ROW, true) as i64 - b0 as i64;
    }
    let n0 = census::snapshot().bytes_of("fx:memline", true);
    let mut v: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    let nest = v.try_reserve_exact(NEST).is_ok() && census::snapshot().bytes_of("fx:memline", true) >= n0 + NEST as u64;
    drop(v);
    let s = census::snapshot(); let surf_ok = windowsurftag_leg(); let surf_bypass_ok = closehook_leg(); /* WMCLOSEHOOK (B1038): the bypass-close leg, body at the file tail */ // WINDOWSURFTAG (B1030): the window-surface leg (LINE-NEUTRAL append, code first; body at the file tail)
    let mut fx: [(&str, u64); census::ROWS] = [("", 0); census::ROWS];
    let mut n = 0usize;
    for r in s.rows.iter().flatten() {
        if r.tagged && r.name.starts_with("fx:") && n < fx.len() {
            fx[n] = (r.name, r.bytes);
            n += 1;
        }
    }
    let fx = &mut fx[..n];
    fx.sort_unstable_by_key(|r| core::cmp::Reverse(r.1));
    let mut top = alloc::string::String::new();
    for &(name, bytes) in fx.iter().take(5) {
        if !top.is_empty() {
            top.push(',');
        }
        top.push_str(name);
        top.push_str(&alloc::format!(":{}", bytes / 1024));
    }
    serial_println!("[fixtureretain] top {}", if top.is_empty() { "-" } else { top.as_str() });
    let freed = deltas == [0, 0];
    let pass = attributed && nest && freed && surf_ok != Some(false) && surf_bypass_ok != Some(false);
    serial_println!(
        ":: FIXTURERETAIN: fixtures={} freed_kb={} once_kb={} gen7_released_kb={} attributed={} nest={} surf_ok={} surf_bypass_ok={} -> {} :: delta1={} delta2={}",
        n, if freed { PROBE / 1024 } else { 0 }, s.bytes_of("gen7-held", true) / 1024, { #[cfg(any(feature = "gen7r9", feature = "gen7blit"))] { crate::drivers::gpu::gen7::held_released_kb() } #[cfg(not(any(feature = "gen7r9", feature = "gen7blit")))] { 0usize } }, if attributed { "y" } else { "n" },
        if nest { "ok" } else { "bad" }, match surf_ok { Some(true) => "1", Some(false) => "0", None => "skip" }, match surf_bypass_ok { Some(true) => "1", Some(false) => "0", None => "skip" }, if pass { "PASS" } else { "FAIL" }, deltas[0] / 1024, deltas[1] / 1024
    );
}

// ── DESKTOPHIDGAP (rmbp-ledger B1020) — the verb running now, for the `[lag] stall` line's `fixture=` token. FILE-TAIL. ──
/// DESKTOPHIDGAP (B1020): the fixture [`run`] is executing now (the existing `CUR`), `-` when none or `CUR` is contended —
/// read with [`running_is`]'s own bounded try (never a sleep: the lag roll calls it). Flight 38's stall lines could not say
/// which verb they sat beside (gatesteal2, unafslock, idlenet).
pub fn running_verb() -> &'static str {
    for _ in 0..64 {
        if let Some(c) = CUR.try_lock() {
            return if c.is_empty() { "-" } else { *c };
        }
        core::hint::spin_loop();
    }
    "-"
}

// ── WINDOWSURFTAG (rmbp-ledger B1030, BP-cores-22, BP-video-18) — FILE-TAIL. FIXTURERETAIN's window-surface leg ──
// A 100 KiB surface (>= BIG, so tracked) handed to `wm::create` is renamed `window-surface` by the create seam
// (`census::retag_tracked`); closed and dropped, the row returns to where the leg found it. `None` = no window or no
// memory (`surf_ok=skip`, not a fail). Called from `fixtureretain` (x86 `wc`).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn windowsurftag_leg() -> Option<bool> {
    use crate::allocator::census;
    use crate::video::wm;
    const SURF_OWNER: u64 = 0xF5E;
    const SURF_WORDS: usize = 160 * 160;
    let w0 = census::snapshot().bytes_of("window-surface", true);
    let mut sv: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
    if sv.try_reserve_exact(SURF_WORDS).is_err() {
        return None;
    }
    sv.resize(SURF_WORDS, 0);
    let len = SURF_WORDS * 4;
    let id = wm::create(SURF_OWNER, sv.as_ptr() as usize, len, 8, 8, 32, b"surftag");
    if id == wm::WIN_NONE {
        return None;
    }
    let open_ok = census::snapshot().bytes_of("window-surface", true) >= w0 + len as u64;
    wm::close(id);
    drop(sv);
    Some(open_ok && census::snapshot().bytes_of("window-surface", true) == w0)
}

// ── WMCLOSEHOOK (rmbp-ledger B1038, BP-cores-22, BP-video-18) — FILE-TAIL. FIXTURERETAIN's bypass-close leg ──
// A 100 KiB surface held in a leg-owned static, its id cell registered with a close hook, is closed by a bare `wm::close(id)`
// — the call every bypass route makes (`close_all_furniture` loops it; running that here would take down the live desktop)
// — and the leg never frees its own buffer: wm's WINID teardown clears the cell and, after the drain, runs the hook, so the
// `window-surface` row returns to where the leg found it AND the static's capacity is 0. `None` = no window or no memory
// (`surf_bypass_ok=skip`). Called from `fixtureretain` (x86 `wc`).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static CLOSEHOOK_WIN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(crate::video::wm::WIN_NONE);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static CLOSEHOOK_SURF: crate::sync::Mutex<alloc::vec::Vec<u32>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

/// The leg's close-free: what an owner's hook does — drop only the buffer the closed row seated.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn closehook_free(_id: crate::video::wm::WinId, surf: usize) {
    let mut s = CLOSEHOOK_SURF.lock();
    if s.as_ptr() as usize == surf {
        *s = alloc::vec::Vec::new();
    }
}

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn closehook_leg() -> Option<bool> {
    use crate::allocator::census;
    use crate::video::wm;
    use core::sync::atomic::Ordering;
    const HOOK_OWNER: u64 = 0xF5F;
    const SURF_WORDS: usize = 160 * 160;
    let w0 = census::snapshot().bytes_of("window-surface", true);
    let base = {
        let mut s = CLOSEHOOK_SURF.lock();
        s.clear();
        if s.try_reserve_exact(SURF_WORDS).is_err() {
            return None;
        }
        s.resize(SURF_WORDS, 0);
        s.as_ptr() as usize
    };
    let len = SURF_WORDS * 4;
    let id = wm::create(HOOK_OWNER, base, len, 8, 8, 32, b"closehook");
    if id == wm::WIN_NONE {
        *CLOSEHOOK_SURF.lock() = alloc::vec::Vec::new();
        return None;
    }
    CLOSEHOOK_WIN.store(id, Ordering::Release);
    if !wm::winid_register_close_hook(&CLOSEHOOK_WIN, "closehook-leg", closehook_free) {
        wm::close(id);
        *CLOSEHOOK_SURF.lock() = alloc::vec::Vec::new();
        return None;
    }
    let open_ok = census::snapshot().bytes_of("window-surface", true) >= w0 + len as u64;
    wm::close(id); // the bypass: the leg does not free its buffer; wm clears the cell and runs the hook
    let cell_cleared = CLOSEHOOK_WIN.load(Ordering::Acquire) == wm::WIN_NONE;
    let freed = CLOSEHOOK_SURF.lock().capacity() == 0;
    Some(open_ok && cell_cleared && freed && census::snapshot().bytes_of("window-surface", true) == w0)
}

// ── HOLDSTAGE (rmbp-ledger B1093) — `tests holdstage`: the no-store bound under the KEYBOOT hold, as pure shapes through
// `users::stage_wait_at` (the one predicate `desktop_allowed`'s wait reads) and `users::no_store_coherent` (the witness's
// clause). The go-red is the OLD guard (`now < 30_000`), which published `no-store` at 30 s under the hold (FLIGHT 39 boots
// 2-3). `live_held` must read 0: `tests` is refused while `desktop_allowed` is false, so a run under the hold is a defect.
#[cfg(feature = "login")]
fn holdstage_tests() {
    use crate::fs::users::{keyboot_held, no_store_coherent, stage_wait_at};
    const BOUND: u64 = 30_000;
    let held = stage_wait_at(30_004, true, 0); // the f39 instant: held -> waits
    let free = !stage_wait_at(30_004, false, 0) && stage_wait_at(29_999, false, 0); // no hold: the old reading
    let rel = stage_wait_at(60_000, false, 50_000) && !stage_wait_at(80_001, false, 50_000); // re-armed from the release edge
    let old_guard_publishes = !(30_004u64 < BOUND); // the OLD guard at the f39 instant
    let go_red = old_guard_publishes && held; // the old and the new must differ there
    let coh = !no_store_coherent(true) && no_store_coherent(false);
    let live = keyboot_held();
    let pass = held && free && rel && go_red && coh && !live;
    serial_println!(
        ":: HOLDSTAGE: held={} free={} released={} old_guard={} coherent={} live_held={} -> {} ::",
        if held { "wait" } else { "PUBLISH" }, if free { "publish" } else { "BAD" }, if rel { "wait/publish" } else { "BAD" },
        if go_red { "publish(go-red)" } else { "SAME" }, if coh { "held:no/free:yes" } else { "BAD" }, live as u8,
        if pass { "PASS" } else { "FAIL" }
    );
    tally(pass);
}

// ── WORDSPOINTER (rmbp-ledger B1094) — `tests keyboot` gains the WORDS KEY LEG (folded onto `keyboot_tests`' unlock-leg
// line). The recovery-words sheet's Continue now takes Enter/Space after a 2 s dwell and a 600 ms key-quiet gap; this
// leg drives the sheet HEADLESS through `login::consume_key` (the key routes' entry) via `login::words_key_leg`: ten
// back-to-back Enters inside the dwell and an Enter right after another key leave it up (`held=withheld`), `a` past
// the dwell leaves it up (`letter=withheld`), an Enter after the quiet gap presses Continue (`enter=continued`), and the
// pointer pin is not held (`pin=released`; the headless sheet never pins). No window, no words, no pin.

/// WORDSPOINTER: the words key leg (see the section head).
#[cfg(all(feature = "lumen", feature = "login", any(target_arch = "aarch64", feature = "unafs")))] // SR9675: its one caller is `keyboot_tests`
fn keyboot_words_key_leg() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        let (held, letter, enter, pin) = crate::video::crystal::login::words_key_leg();
        if held == 2 {
            return serial_println!(":: WORDSKEY: held=none letter=none enter=none -> SKIP (screen up) ::");
        }
        let pass = held == 1 && letter == 1 && enter == 1 && pin;
        serial_println!(
            ":: WORDSKEY: held={} letter={} enter={} via=key pin={} -> {} ::",
            if held == 1 { "withheld" } else { "SKIPPED" },
            if letter == 1 { "withheld" } else { "SKIPPED" },
            if enter == 1 { "continued" } else { "stuck" },
            if pin { "released" } else { "HELD" },
            if pass { "PASS" } else { "FAIL" }
        );
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    serial_println!(":: WORDSKEY: unlock=not-built -> SKIP (no words sheet in this build) ::");
}

// F39A11Y (rmbp-ledger B1101, BP-video-25 kept) — TAIL-APPENDED: `a11yshadow_leg`'s settle and its names. FLIGHT 39 boot 1
// read `shadow_follows=FAIL` with after = the background inverted EXACTLY (the shadow absent at the point, not stale) and
// the point at 132,376 though the leg asked the panel's centre: a row that moves after the point is chosen gets its old
// extent filled flat. The leg now waits for the row to settle, and every verdict names what held the point afterwards.

/// The row's content box `(x, y, w, h)` from the window table (`wm::info`), or `None` when the row is gone.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn a11yshadow_box(win: crate::video::wm::WinId) -> Option<(usize, usize, usize, usize)> {
    crate::video::wm::info(win).map(|i| (i.x, i.y, i.w, i.h))
}

/// Composite (5 ms apart) up to 8 passes until the row's box reads the same on two passes; that box.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn a11yshadow_settle(win: crate::video::wm::WinId) -> Option<(usize, usize, usize, usize)> {
    let mut last = a11yshadow_box(win);
    for _ in 0..8 {
        let t = crate::arch::ms() + 5;
        while crate::arch::ms() < t {
            crate::arch::sched::yield_now();
        }
        crate::video::wm::composite();
        let now = a11yshadow_box(win);
        if now == last {
            break;
        }
        last = now;
    }
    last
}

/// After the filter change: `box0=<x>,<y>,<w>,<h> box1=.. cast1=<alpha|-> occ1=<in|out> focus1=<held|moved>` and
/// whether the row moved (`box0 != box1`). `cast1` = the row's published cast's alpha at the point (`-`: no cast),
/// `occ1` = the point inside a box the desktop present leaves alone (`wm::occluders`), `focus1` = wm's focus still ours.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn a11yshadow_names(win: crate::video::wm::WinId, owner: u64, box0: Option<(usize, usize, usize, usize)>, x: i32, y: i32) -> (alloc::string::String, bool) {
    use crate::video::wm::{self, desktop};
    let fmt_box = |b: Option<(usize, usize, usize, usize)>| b.map_or(alloc::string::String::from("-"), |(bx, by, bw, bh)| alloc::format!("{},{},{},{}", bx, by, bw, bh));
    let box1 = a11yshadow_box(win);
    let cast1 = desktop::casts_now().iter().find(|c| c.id == win).copied().map(|c| {
        let mut al = 0u32;
        c.for_each_alpha(y, x, x + 1, |_, a| al = a);
        al
    });
    let mut occ: alloc::vec::Vec<(usize, usize, usize, usize)> = alloc::vec::Vec::new();
    let _ = wm::occluders(&mut occ);
    let (ux, uy) = (x as usize, y as usize);
    let inside = occ.iter().any(|&(ox, oy, ow, oh)| ux >= ox && ux < ox + ow && uy >= oy && uy < oy + oh);
    let names = alloc::format!(
        "box0={} box1={} cast1={} occ1={} focus1={}",
        fmt_box(box0), fmt_box(box1), cast1.map_or(alloc::string::String::from("-"), |a| alloc::format!("{}", a)),
        if inside { "in" } else { "out" }, if wm::focus_asid() == owner { "held" } else { "moved" }
    );
    (names, box0 != box1)
}

// ROOTHOLD (LEDGER SR9860) — TAIL-APPENDED. Under `tests-at-boot` `register` runs a fixture at its registration, and
// the first `ensure_shellux` call reached `ensure_attr` / `ensure_volumes` at ~5 s, before the x86 root pass bound the
// root (heartbeat gate 3: `TESTF: staged=0/24 missing=all -> FAIL :: reason=no-dir` at serial 1452, `[vfs] root =`
// at 1681, `root-pass BOUND` at 1785), so the fixtures that read the root volume judged a table with no `/`. A fixture
// that reads the root registers through `register_root`: on x86 under `tests-at-boot`, while
// `fs::bootdisk::root_pass_open` is closed (the gate hda, bthid and the Bluetooth campaign ask), it is HELD here and
// prints `[tests] hold <name>`; `fs::bootdisk::root_pass_service` calls `root_release` at its verdict (bound, or settled
// with none), which prints `[tests] release n=… verdict=…` and runs the held fixtures in order. Every other
// configuration is `register` unchanged (aarch64 has no root pass; a default build defers to the verb).
#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
static ROOT_HELD: crate::sync::Mutex<alloc::vec::Vec<(&'static str, fn())>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

/// ROOTHOLD (SR9860): register a fixture that READS THE ROOT VOLUME (or `/apps` under it); see the block above.
pub fn register_root(name: &'static str, f: fn()) {
    #[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
    {
        // First ask outside the lock (it prints the one `root-pass HOLD probe=tests-root` line); the decisive ask is under
        // ROOT_HELD, the lock `root_release` takes after the verdict is stored, so a fixture is never lost between the two.
        if !crate::fs::bootdisk::root_pass_open("tests-root") {
            let mut h = ROOT_HELD.lock();
            if !crate::fs::bootdisk::root_pass_open("tests-root") {
                let fresh = !h.iter().any(|e| e.0 == name);
                if fresh { h.push((name, f)); }
                drop(h);
                if fresh { serial_println!("[tests] hold {} at={}ms :: ROOTHOLD: the fixture reads the root volume and runs on the root pass's verdict ::", name, crate::arch::ms()); }
                return;
            }
        }
    }
    register(name, f);
}

/// ROOTHOLD (SR9860): the root pass has its verdict (`verdict` = `bound` | `none`); run the held fixtures, once.
#[cfg(feature = "tests-at-boot")]
pub fn root_release(verdict: &str) {
    #[cfg(target_arch = "x86_64")]
    {
        let mut names = alloc::string::String::new();
        let n = { let h = ROOT_HELD.lock(); for (n, _) in h.iter() { if !names.is_empty() { names.push(','); } names.push_str(n); } h.len() };
        if n == 0 {
            return;
        }
        serial_println!("[tests] release n={} verdict={} at={}ms held={} :: ROOTHOLD: the root pass has its verdict; the fixtures that read the root run now ::", n, verdict, crate::arch::ms(), names);
        off_pump("root-fixtures", run_held);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = verdict;
}

#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
fn run_held() {
    let held = core::mem::take(&mut *ROOT_HELD.lock());
    for (n, f) in held {
        AT_BOOT.fetch_add(1, Ordering::Relaxed);
        { let _k = crate::fs::pathauth::FixtureMark::boot(); call(n, f); }
    }
}

/// PUMPFIXTURES (LEDGER SR10540): the boot's batteries that the usb-pump comes to (the login battery, the fixtures held for the
/// root) run on one task of their own, in the order they were posted. The pump used to run them: it was silent for more than its
/// bound, a second pump was started beside it, and the two ran two batteries at once, one signing people in and out under the
/// other's legs. With no core for the task they run here, as before.
#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
static JOBS: crate::drivers::masklock::MaskedMutex<(alloc::collections::VecDeque<(&'static str, fn())>, bool)> = crate::drivers::masklock::MaskedMutex::new((alloc::collections::VecDeque::new(), false));

#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
static LOGIN_RAN: AtomicBool = AtomicBool::new(false);
/// When it ended, in ms of the boot.
#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
static LOGIN_OVER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The batteries that sign nobody in or out, and the login's own (`login-end` alone: this boot has no accounts store).
#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
const LOGIN_FREE: [&str; 4] = ["ladder", "aether", "login", "login-end"];
/// Does the login battery still have to run, or the 30 s of the render task that a first sign-in in it opened (a witness of the desktop judges them alone)? Asked for [`DISK_WAIT_MS`] of the boot at most; then the others go on, and it is said.
#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
fn login_owed() -> bool {
    if !cfg!(feature = "loginst") {
        return false;
    }
    let ran = LOGIN_RAN.load(Ordering::Acquire);
    if crate::arch::ms() < DISK_WAIT_MS {
        return !ran || crate::arch::ms().saturating_sub(LOGIN_OVER.load(Ordering::Acquire)) < 30_000;
    }
    if ran {
        return false;
    }
    if !LOGIN_RAN.swap(true, Ordering::AcqRel) {
        serial_println!("[tests] no login battery after {} ms: the others go on without it", DISK_WAIT_MS);
    }
    false
}

#[cfg(all(feature = "tests-at-boot", target_arch = "x86_64"))]
pub fn off_pump(name: &'static str, f: fn()) {
    /// `tests` typed at the shell has the same: the render task's.
    const STACK: usize = 96 * 1024;
    fn task(_: usize) {
        loop {
            let (name, f) = {
                let owed = login_owed();
                let mut j = JOBS.lock();
                // LOGINFIRST (SR10699): the login battery needs the boot's own root session, and the others end it.
                let at = if owed { j.0.iter().position(|b| LOGIN_FREE.contains(&b.0)) } else { Some(0) };
                let Some(at) = at else {
                    drop(j);
                    crate::arch::sched::sleep_ticks(20);
                    continue;
                };
                let Some(next) = j.0.remove(at) else {
                    j.1 = false;
                    return;
                };
                next
            };
            let t0 = crate::arch::ms();
            f();
            if name.starts_with("login") {
                LOGIN_OVER.store(crate::arch::ms(), Ordering::Release);
                LOGIN_RAN.store(true, Ordering::Release);
            }
            #[cfg(feature = "witness")]
            let (_, high, of) = crate::arch::sched::current_stack_high().unwrap_or_default();
            #[cfg(not(feature = "witness"))] // no stack paint in this build: 0 = not measured
            let (high, of) = (0usize, STACK);
            serial_println!("[tests] battery={} over ms={} stack high={} of={}", name, crate::arch::ms().saturating_sub(t0), high, of);
        }
    }
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).or_else(|| crate::arch::smp::worker_cpu(0)) else { return f() };
    serial_println!("[tests] battery={} on=task cpu={} at={}ms (SR10540: never on the pump)", name, cpu, crate::arch::ms());
    let start = {
        let mut j = JOBS.lock();
        j.0.push_back((name, f));
        !core::mem::replace(&mut j.1, true)
    };
    if start {
        crate::arch::sched::spawn_stack("boot-fixtures", task, 0, cpu, crate::arch::sched::PRIO_NORMAL, STACK);
    }
}

/// PATHWALL (SR10311): the app stores `tests pathauth` drives (`fs/pathwit.rs` is a kernel file and names no app).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static PATHWIT_APPS: crate::fs::pathwit::Apps = crate::fs::pathwit::Apps {
    search: |q| crate::fs::search::query(q, 8).unwrap_or_default().into_iter().map(|h| h.path).collect(),
    restore: |n| crate::fs::trash::restore(n).map(|_| ()),
};

/// BUSYLEFT (SR10242) — `tests kelfstage`'s unreadable leg (file tail): on the passed-trial seed, a stat or read that
/// fails for KELF.SHA, KELF.SHA.NEW or KERNEL.NEW makes `promote_on`, and for those or KERNEL.ELF makes `heal_on` (on
/// the torn state: no KERNEL.ELF, KERNEL.NEW present) answer `Err` with the RAM directory byte-identical — never a
/// promotion without its record, never a heal that renamed on a read it could not make.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))]
fn kelfstage_unreadable(seed: &RamEsp) -> bool {
    use crate::install::abimage::{self, kelfsha};
    use crate::install::abslot;
    let names: [&'static str; 4] = [kelfsha::NAME, kelfsha::NEXT, abslot::ELF, abslot::NEW];
    let mut torn = seed.clone();
    torn.files.retain(|(n, _)| !n.eq_ignore_ascii_case(abslot::ELF));
    let mut ok = true;
    for bad in names {
        let mut e = seed.clone();
        e.bad = Some(bad);
        let p = abimage::promote_on(&mut e);
        let p_ok = bad == abslot::ELF || (p.is_err() && e.files == seed.files); // the promotion never READS KERNEL.ELF (it renames it): that name is the heal's
        let mut h = torn.clone();
        h.bad = Some(bad);
        let r = abimage::heal_on(&mut h);
        let h_ok = r.is_err() && h.files == torn.files;
        serial_println!("[kelfstage] unreadable name={} promote={} heal={} -> {}", bad, if bad == abslot::ELF { "-" } else if p.is_err() { "refused" } else { "RAN" }, if r.is_err() { "refused" } else { "RAN" }, if p_ok && h_ok { "ok" } else { "WRONG" });
        ok &= p_ok && h_ok;
    }
    ok
}

// =================================================================================================================
// MEMROOM (SBRKCEIL §S10, CONDITIONS-R3 1/3/4; LEDGER SR10268, BP-ring3-20) — `tests memroom`. FILE TAIL.
// Legs: (a) cap · (b) global alone · (c) global, a second program · (d) KDF charge (lumen builds) · (f) closed by
// memory · (g) the listing window · (g2) the volumes' own windows · (h) the query bound. Leg (e) (the served short read)
// is not built: it needs a 1 MiB file on the Pi lane's SD image (a hand boot without `if=sd` has no volume). One line:
// `:: MEMROOM: cap=<r> global=<r> second=<r> kdf=<ok|fail|-> read=- oom=<ok|fail> list=<ok|fail> query=<ok|fail>
//  leaked_kb=<n> cards=<n> -> PASS|FAIL ::`. Registered where the ring-3 boot fixtures register (x86 `u8x_launcher`,
// aarch64 `u7_launcher`); under `tests-at-boot` it runs there.
// =================================================================================================================

#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub use memroom_t::memroom_selftest;
#[cfg(target_arch = "x86_64")]
pub use memroom_t::memroom_vol_late;
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
mod memroom_t {
use alloc::format;
use alloc::string::String as MrString;
use alloc::vec::Vec as MrVec;

#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".section .rodata.memroom, \"a\"",
    ".balign 4",
    ".global __mr_hog_start", "__mr_hog_start:",
    "1: movz x0, #0x10, lsl #16", "mov x8, #58", "svc #0", "tbz x0, #63, 1b",
    "2: mov x8, #4", "svc #0", "b 2b",
    ".global __mr_hog_end", "__mr_hog_end:",
    ".global __mr_oom_start", "__mr_oom_start:",
    "1: movz x0, #0x10, lsl #16", "mov x8, #58", "svc #0", "tbz x0, #63, 1b",
    "mov x0, #12", "mov x8, #2", "svc #0",
    "3: b 3b",
    ".global __mr_oom_end", "__mr_oom_end:",
    ".global __mr_ex1_start", "__mr_ex1_start:",
    "1: movz x0, #0x10, lsl #16", "mov x8, #58", "svc #0", "tbz x0, #63, 1b",
    "mov x0, #1", "mov x8, #2", "svc #0",
    "3: b 3b",
    ".global __mr_ex1_end", "__mr_ex1_end:",
    ".global __mr_flt_start", "__mr_flt_start:",
    "1: movz x0, #0x10, lsl #16", "mov x8, #58", "svc #0", "tbz x0, #63, 1b",
    "mov x0, #0", "str x0, [x0]",
    "3: b 3b",
    ".global __mr_flt_end", "__mr_flt_end:",
    ".global __mr_idle_start", "__mr_idle_start:",
    "2: mov x8, #4", "svc #0", "b 2b",
    ".global __mr_idle_end", "__mr_idle_end:",
    ".text",
);
#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    static __mr_hog_start: u8;
    static __mr_hog_end: u8;
    static __mr_oom_start: u8;
    static __mr_oom_end: u8;
    static __mr_ex1_start: u8;
    static __mr_ex1_end: u8;
    static __mr_flt_start: u8;
    static __mr_flt_end: u8;
    static __mr_idle_start: u8;
    static __mr_idle_end: u8;
}

/// A one-segment R+X ELF64 of `code` at the ELF window's base (`va`, `machine`): the ELF-window model on either arch.
fn memroom_elf(code: &[u8], va: u64, machine: u16) -> MrVec<u8> {
    const OFF: usize = 0x1000;
    let mut img = alloc::vec![0u8; OFF + code.len()];
    img[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    img[4] = 2;
    img[5] = 1;
    img[6] = 1;
    img[16..18].copy_from_slice(&2u16.to_le_bytes());
    img[18..20].copy_from_slice(&machine.to_le_bytes());
    img[20..24].copy_from_slice(&1u32.to_le_bytes());
    img[24..32].copy_from_slice(&va.to_le_bytes());
    img[32..40].copy_from_slice(&64u64.to_le_bytes());
    img[52..54].copy_from_slice(&64u16.to_le_bytes());
    img[54..56].copy_from_slice(&56u16.to_le_bytes());
    img[56..58].copy_from_slice(&1u16.to_le_bytes());
    let p = 64;
    img[p..p + 4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    img[p + 4..p + 8].copy_from_slice(&5u32.to_le_bytes()); // R+X
    img[p + 8..p + 16].copy_from_slice(&(OFF as u64).to_le_bytes());
    img[p + 16..p + 24].copy_from_slice(&va.to_le_bytes());
    img[p + 24..p + 32].copy_from_slice(&va.to_le_bytes());
    img[p + 32..p + 40].copy_from_slice(&(code.len() as u64).to_le_bytes());
    img[p + 40..p + 48].copy_from_slice(&0x1000u64.to_le_bytes());
    img[p + 48..p + 56].copy_from_slice(&0x1000u64.to_le_bytes());
    img[OFF..].copy_from_slice(code);
    img
}

/// Leg (f2)'s fixture: SYS_SBRK 1 MiB until refused, then a store to address 0 (a fault inside the refused return).
fn memroom_flt() -> MrVec<u8> {
    #[cfg(target_arch = "x86_64")]
    {
        let mut v = alloc::vec![0xB8, 0x3A, 0x00, 0x00, 0x00, 0xBF, 0x00, 0x00, 0x10, 0x00, 0x0F, 0x05, 0x48, 0x85, 0xC0, 0x79, 0xEF];
        v.extend_from_slice(&[0xC6, 0x04, 0x25, 0x00, 0x00, 0x00, 0x00, 0x01, 0xEB, 0xFE]); // mov byte [0], 1; jmp $
        v
    }
    #[cfg(target_arch = "aarch64")]
    { memroom_elf(unsafe { core::slice::from_raw_parts(&raw const __mr_flt_start, &raw const __mr_flt_end as usize - &raw const __mr_flt_start as usize) }, una_abi::USER_XWIN_VA_ARM, 183) }
}

/// Leg (e2)'s fixture: an ELF-window image that only yields (x86 `map_elf_model`; aarch64 `place`).
fn memroom_idle_elf() -> MrVec<u8> {
    #[cfg(target_arch = "x86_64")]
    { memroom_elf(&[0xB8, 0x04, 0x00, 0x00, 0x00, 0x0F, 0x05, 0xEB, 0xF7], una_abi::USER_XWIN_VA_X86, 62) }
    #[cfg(target_arch = "aarch64")]
    { memroom_elf(unsafe { core::slice::from_raw_parts(&raw const __mr_idle_start, &raw const __mr_idle_end as usize - &raw const __mr_idle_start as usize) }, una_abi::USER_XWIN_VA_ARM, 183) }
}

/// The three fixtures as launchable images: (hog: 1 MiB SYS_SBRK until refused, then yield forever; oom: then
/// exit EXIT_OOM; ex1: then exit 1). x86: flat code (the ELF window's fixed model, as `appfault`); aarch64: a
/// one-segment ELF64 at `USER_XWIN_VA_ARM` (the ELF-window model, where SYS_SBRK lives).
fn memroom_images() -> [MrVec<u8>; 3] {
    #[cfg(target_arch = "x86_64")]
    {
        const _: () = assert!(una_abi::SYS_SBRK == 0x3A && una_abi::SYS_YIELD == 4 && una_abi::SYS_EXIT == 2 && una_abi::EXIT_OOM == 0x0C);
        let grow: [u8; 17] = [0xB8, 0x3A, 0x00, 0x00, 0x00, 0xBF, 0x00, 0x00, 0x10, 0x00, 0x0F, 0x05, 0x48, 0x85, 0xC0, 0x79, 0xEF];
        let hold: [u8; 9] = [0xB8, 0x04, 0x00, 0x00, 0x00, 0x0F, 0x05, 0xEB, 0xF7];
        let exit = |st: u8| [0xB8, 0x02, 0x00, 0x00, 0x00, 0xBF, st, 0x00, 0x00, 0x00, 0x0F, 0x05, 0xEB, 0xFE];
        let cat = |b: &[u8]| { let mut v = grow.to_vec(); v.extend_from_slice(b); v };
        [cat(&hold), cat(&exit(0x0C)), cat(&exit(0x01))]
    }
    #[cfg(target_arch = "aarch64")]
    {
        let blob = |a: *const u8, b: *const u8| unsafe { core::slice::from_raw_parts(a, b as usize - a as usize) };
        let elf = |code: &[u8]| memroom_elf(code, una_abi::USER_XWIN_VA_ARM, 183);
        [
            elf(blob(&raw const __mr_hog_start, &raw const __mr_hog_end)),
            elf(blob(&raw const __mr_oom_start, &raw const __mr_oom_end)),
            elf(blob(&raw const __mr_ex1_start, &raw const __mr_ex1_end)),
        ]
    }
}

/// Launch `img`: `(pid, bg handle, usermem slot)`.
fn memroom_launch(img: &[u8], tag: &'static str) -> Option<(u64, u64, usize)> {
    match crate::arch::syscall::spawn_user_image_bg_argv(img, &[tag]) {
        Ok((pid, h, _)) => Some((pid, h, crate::usermem::last_begun())),
        Err(why) => {
            serial_println!("[memroom] run={} refused={}", tag, why);
            None
        }
    }
}

/// Wait (<= 3 s, yielding) until slot `s` has a refusal.
fn memroom_wait_refused(s: usize) -> bool {
    let dl = crate::arch::ms() + 3_000;
    while crate::usermem::refusals(s) == 0 && crate::arch::ms() < dl {
        crate::arch::sched::yield_now();
    }
    crate::usermem::refusals(s) > 0
}

/// Wait (<= 3 s) for `pid` to end; kill it past that. Reaps.
fn memroom_end(pid: u64, h: u64) {
    use crate::arch::syscall::BgPoll;
    let dl = crate::arch::ms() + 3_000;
    while matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running) && crate::arch::ms() < dl {
        crate::arch::sched::yield_now();
    }
    if matches!(crate::arch::syscall::bg_poll(pid, false), BgPoll::Running) {
        let _ = crate::arch::syscall::bg_kill(pid, h);
    }
    let _ = crate::arch::syscall::bg_poll(pid, true);
    let dl = crate::arch::ms() + 500;
    while crate::arch::ms() < dl {
        crate::arch::sched::yield_now();
    }
}

/// Kill a holding fixture now.
fn memroom_kill(pid: u64, h: u64) {
    let _ = crate::arch::syscall::bg_kill(pid, h);
    let _ = crate::arch::syscall::bg_poll(pid, true);
    let dl = crate::arch::ms() + 500;
    while crate::arch::ms() < dl {
        crate::arch::sched::yield_now();
    }
}

/// Leg (g)/(h)'s volume: 100,000 names / hits, generated, never stored. Its `list_window` and `query_limited`
/// stream (as UnaFS's `query_limited` and a visiting backend do); `read_dir` and `query` build the whole set (the
/// paths the mutations route back through).
struct MemroomVol;
const MEMROOM_N: u64 = 100_000;
fn memroom_name(i: u64, b: &mut [u8; 24]) -> &str {
    let n = crate::usermem::fill(b, format_args!("f{:06}", i));
    core::str::from_utf8(&b[..n]).unwrap_or("")
}
impl crate::fs::vfs::VfsBackend for MemroomVol {
    fn volume_name(&self) -> &str { "memroom" }
    fn read_dir(&self, _rel: &str) -> Result<MrVec<crate::fs::vfs::DirEnt>, crate::fs::vfs::VfsError> {
        let mut b = [0u8; 24];
        Ok((0..MEMROOM_N).map(|i| crate::fs::vfs::DirEnt { name: MrString::from(memroom_name(i, &mut b)), kind: crate::fs::vfs::NodeKind::File, size: 0, mtime: None }).collect())
    }
    fn stat(&self, _rel: &str) -> Result<crate::fs::vfs::Stat, crate::fs::vfs::VfsError> {
        Ok(crate::fs::vfs::Stat { kind: crate::fs::vfs::NodeKind::Dir, size: 0, id: None, mtime: None })
    }
    fn read(&self, _rel: &str, _o: u64, _l: usize) -> Result<MrVec<u8>, crate::fs::vfs::VfsError> { Err(crate::fs::vfs::VfsError::IsADirectory) }
    fn authorize_read(&self, _rel: &str, _p: &str) -> Result<(), crate::fs::vfs::VfsError> { Ok(()) }
    fn volume_id(&self) -> Option<u64> { None }
    fn list_window(&self, _rel: &str, off: u64, cap: usize, out: &mut MrVec<u8>) -> Result<(), crate::fs::vfs::VfsError> {
        let mut w = crate::fs::vfs::ListWindow::new(off, cap, out)?;
        let mut b = [0u8; 24];
        for i in 0..MEMROOM_N {
            if w.push(memroom_name(i, &mut b), crate::fs::vfs::NodeKind::File) {
                break;
            }
        }
        Ok(())
    }
    fn query(&self, _e: &str, _p: &str) -> Result<MrVec<(u64, MrString)>, crate::fs::vfs::VfsError> {
        let mut b = [0u8; 24];
        Ok((0..MEMROOM_N).map(|i| (i, format!("/{}", memroom_name(i, &mut b)))).collect())
    }
    fn query_limited(&self, _e: &str, _p: &str, limit: usize) -> Result<(MrVec<(u64, MrString)>, bool), crate::fs::vfs::VfsError> {
        let n = (MEMROOM_N as usize).min(limit);
        let mut v = MrVec::new();
        v.try_reserve_exact(n).map_err(|_| crate::fs::vfs::VfsError::Backend("nomem"))?;
        let mut b = [0u8; 24];
        for i in 0..n as u64 {
            v.push((i, format!("/{}", memroom_name(i, &mut b))));
        }
        Ok((v, MEMROOM_N as usize > limit))
    }
}

/// (g2) a scratch directory's entry names: `n` files, names of `base..base + spread` bytes (so a FAT name takes a varying
/// run of LFN slots and a UnaFS entry a varying record length).
fn memroom_vol_name(i: usize, base: usize, spread: usize) -> MrString {
    let mut s = format!("mr-g2-{:04}-", i);
    while s.len() < base + (i * 7) % spread.max(1) {
        s.push((b'a' + (s.len() % 26) as u8) as char);
    }
    s
}

fn memroom_vol_clean(mt: &crate::fs::vfs::MountTable, dir: &str, n: usize, base: usize, spread: usize) {
    let k = crate::fs::vfs::KERNEL_PRINCIPAL;
    if mt.stat(dir).is_err() {
        return;
    }
    for i in (0..n).rev() { // last first: a run cut short leaves the first names, never a gap
        let _ = mt.unlink(&format!("{}/{}", dir, memroom_vol_name(i, base, spread)), k);
    }
    let _ = mt.remove_dir(dir, k);
}

/// (g2) the longest the names are made for; the clean-up takes about as long again.
const MEMROOM_VOL_MS: u64 = 15_000;

/// (g2) make `dir` with up to `n` files (after clearing what an interrupted run left), for [`MEMROOM_VOL_MS`] at most: on
/// QEMU's Pi the 300 took over two minutes and the lane's later tests never ran (SR10669). The number made.
fn memroom_vol_fixture(mt: &crate::fs::vfs::MountTable, dir: &str, n: usize, base: usize, spread: usize) -> Result<usize, &'static str> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    memroom_vol_clean(mt, dir, n, base, spread);
    mt.create(dir, NodeKind::Dir, K).map_err(|_| "mkdir")?;
    let t0 = crate::arch::ms();
    for i in 0..n {
        if i >= 8 && crate::arch::ms().saturating_sub(t0) > MEMROOM_VOL_MS { return Ok(i); }
        mt.create(&format!("{}/{}", dir, memroom_vol_name(i, base, spread)), NodeKind::File, K).map_err(|_| "create")?;
    }
    Ok(n)
}

/// (g2) REVIEW-1c05f9fb5 condition 5: `dir` through the backend's own `list_window` (`list_window_as`) against the old
/// body, `listing_window(list_as(..))`, byte for byte:
/// - every window of `SMALL` bytes (more for a long listing: about 64 windows, an odd size) paged from 0 (each window edge, names cut mid-way), summing to the whole listing;
/// - `PATH_IO_MAX` windows at 0, at the edge `SMALL` and either side of it, at the last byte and at the end.
/// A control (the window one byte on, against the window at 0) must DIFFER, so the comparison can fail.
/// `(entries, listing bytes, windows compared)`.
fn memroom_vol_cmp(mt: &crate::fs::vfs::MountTable, dir: &str) -> Result<(usize, usize, usize), &'static str> {
    use crate::fs::vfs::{listing_window, KERNEL_PRINCIPAL as K};
    let ents = mt.list_as(dir, K).map_err(|_| "old-list")?;
    let len = listing_window(&ents, 0, usize::MAX).len();
    #[allow(non_snake_case)]
    let SMALL = (len / 64).max(61) | 1;
    let mut windows = 0usize;
    let mut off = 0usize;
    loop {
        let got = mt.list_window_as(dir, K, off as u64, SMALL).map_err(|_| "new-list")?;
        windows += 1;
        if got != listing_window(&ents, off as u64, SMALL) {
            return Err("page-differs");
        }
        if got.is_empty() {
            break;
        }
        off += got.len();
    }
    if off != len {
        return Err("pages-short");
    }
    let big = una_abi::PATH_IO_MAX;
    for o in [0, SMALL - 1, SMALL, SMALL + 1, len.saturating_sub(1), len] {
        let got = mt.list_window_as(dir, K, o as u64, big).map_err(|_| "new-list")?;
        windows += 1;
        if got != listing_window(&ents, o as u64, big) {
            return Err("window-differs");
        }
    }
    let shifted = mt.list_window_as(dir, K, 1, SMALL).map_err(|_| "new-list")?;
    if len > 1 && shifted == listing_window(&ents, 0, SMALL) {
        return Err("control-equal");
    }
    Ok((ents.len(), len, windows))
}

/// (g2) one backend's half: build the fixture, compare, clean up; the verdict word, and one line.
fn memroom_vol_leg(fs: &str, mt: &crate::fs::vfs::MountTable, dir: &str, n: usize, base: usize, spread: usize) -> &'static str {
    let t0 = crate::arch::ms();
    let r = memroom_vol_fixture(mt, dir, n, base, spread).and_then(|_| memroom_vol_cmp(mt, dir));
    let t1 = crate::arch::ms();
    memroom_vol_clean(mt, dir, n, base, spread);
    match r {
        Ok((e, b, w)) => {
            serial_println!("[memroom] leg=vol fs={} dir={} entries={} of={} bytes={} windows={} equal=true control=differs ms={} clean_ms={}", fs, dir, e, n, b, w, t1.saturating_sub(t0), crate::arch::ms().saturating_sub(t1));
            "ok"
        }
        Err(why) => {
            serial_println!("[memroom] leg=vol fs={} dir={} -> FAIL reason={}", fs, dir, why);
            "FAIL"
        }
    }
}

/// (g2) the FAT half: `/MRG2DIR` with 40 names of 11..50 bytes on the Default source, mounted at `/` of its own table —
/// a run of LFN slots each, so the directory spans several sectors and clusters. `-` = no FAT volume now.
fn memroom_vol_fat() -> &'static str {
    if crate::fs::fat::mount().is_err() {
        serial_println!("[memroom] leg=vol fs=fat -> SKIP reason=no-fat-volume");
        return "-";
    }
    let mut mt = crate::fs::vfs::MountTable::new();
    let fat = crate::fs::vfs::FatBackend::new("fat", crate::fs::vfs::KERNEL_PRINCIPAL, true);
    if fat.read_only() {
        serial_println!("[memroom] leg=vol fs=fat -> SKIP reason=fat-read-only (not the system's disk, nobody signed in: SR10495)");
        return "-";
    }
    mt.mount("/", alloc::boxed::Box::new(fat));
    memroom_vol_leg("fat", &mt, "/MRG2DIR", 40, 11, 40)
}

/// (g2) the UnaFS half: `/memroom-g2` with 300 names of 230..246 bytes, so the directory's record passes `ls_visit`'s
/// 64 KiB piece. `-` = no UnaFS volume, or a build without it.
fn memroom_vol_una() -> &'static str {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        if crate::fs::unafs::locate().is_err() {
            serial_println!("[memroom] leg=vol fs=unafs -> SKIP reason=no-unafs-volume");
            return "-";
        }
        let mut mt = crate::fs::vfs::MountTable::new();
        mt.mount("/", alloc::boxed::Box::new(crate::fs::vfs::NativeBackend::new("native")));
        return memroom_vol_leg("unafs", &mt, "/memroom-g2", 300, 230, 17);
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        serial_println!("[memroom] leg=vol fs=unafs -> SKIP reason=no-unafs-build");
        "-"
    }
}

/// (g2) x86: set by a `tests memroom` whose FAT half found no volume; `fat::probe_once` runs it once the volume mounts.
#[cfg(target_arch = "x86_64")]
static MR_VOL_OWED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// (g2) the owed FAT half, from `fat::probe_once` (the main loop, no storage lock held). Nothing unless the battery ran
/// and skipped it, so a boot without the battery writes nothing.
#[cfg(target_arch = "x86_64")]
pub fn memroom_vol_late() {
    if MR_VOL_OWED.swap(false, core::sync::atomic::Ordering::AcqRel) {
        let v = memroom_vol_fat();
        serial_println!(":: MEMROOM: vol=fat:{} (after the FAT mount) -> {} ::", v, if v == "ok" { "PASS" } else if v == "-" { "SKIP" } else { "FAIL" });
    }
}

/// The model listing's bytes `[off, off + cap)`, recomputed entry by entry (no copy of the whole listing).
fn memroom_model_eq(got: &[u8], off: u64, cap: usize) -> bool {
    let (mut pos, mut k) = (0u64, 0usize);
    let mut b = [0u8; 24];
    for i in 0..MEMROOM_N {
        let name = memroom_name(i, &mut b);
        for &c in name.as_bytes().iter().chain(b"\n".iter()) {
            if pos >= off && k < cap {
                if got.get(k) != Some(&c) {
                    return false;
                }
                k += 1;
            }
            pos += 1;
        }
        if k == cap {
            break;
        }
    }
    k == got.len()
}

/// Does `f` come true within 2 s?
fn memroom_comes_to(f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while !f() {
        if crate::arch::ms().saturating_sub(t0) > 2_000 { return false; }
        crate::arch::sched::yield_now();
    }
    true
}

/// Slot `s` holds nothing on either pool (another program may take the slot at once and give it back: 2 s).
fn memroom_slot_empty(s: usize) -> bool {
    use crate::usermem::{held, Pool};
    memroom_comes_to(|| held(s, Pool::Heap) == 0 && held(s, Pool::Frames) == 0)
}

static MR_HOLDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static MR_HELD_RUN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The kill leg's kernel task: holds one PENDING grant on each pool for slot `s` (and, on lumen builds, the KDF run's
/// lock with its guard never dropped), then runs until killed — spinning on x86 (retired at a preemption), yielding
/// on aarch64 (a kill boundary).
fn memroom_holder(s: usize) {
    use crate::usermem::{self as um, Ask, Pool, What};
    let a = um::ask(Ask { slot: s, pool: Pool::Heap, bytes: 1 << 20, kernel_extra: 0, limit: u64::MAX, what: What::Read });
    let b = um::ask(Ask { slot: s, pool: Pool::Frames, bytes: 1 << 20, kernel_extra: 0, limit: u64::MAX, what: What::Read });
    #[cfg(feature = "lumen")]
    MR_HELD_RUN.store(crate::keyring::test_hold_run_forever(), core::sync::atomic::Ordering::Release);
    MR_HOLDING.store(a.is_ok() && b.is_ok(), core::sync::atomic::Ordering::Release);
    let _held = (a, b);
    loop {
        #[cfg(target_arch = "x86_64")]
        core::hint::spin_loop();
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::yield_now();
    }
}

/// Spawn the holder for slot `s`, wait until it holds, kill it, wait for the reap. `true` = held and reaped.
fn memroom_kill_holder(s: usize) -> bool {
    use core::sync::atomic::Ordering::Acquire;
    MR_HOLDING.store(false, core::sync::atomic::Ordering::Release);
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    #[cfg(target_arch = "x86_64")]
    {
        let kill = alloc::sync::Arc::new(crate::arch::sched::KillSwitch::new());
        let tid = crate::arch::sched::spawn_stack_killable("memroom-hold", memroom_holder, s, cpu, crate::arch::sched::PRIO_NORMAL, 16 * 1024, kill.clone());
        let t0 = crate::arch::ms();
        while !MR_HOLDING.load(Acquire) && crate::arch::ms() - t0 < 2_000 {
            crate::arch::sched::sleep_ms(2);
        }
        let held = MR_HOLDING.load(Acquire);
        kill.request();
        let t0 = crate::arch::ms();
        while !kill.is_reaped() && crate::arch::ms() - t0 < 3_000 {
            crate::arch::sched::sleep_ms(2);
        }
        let _ = tid;
        held && kill.is_reaped()
    }
    #[cfg(target_arch = "aarch64")]
    {
        let tid = crate::arch::sched::spawn("memroom-hold", memroom_holder, s, cpu);
        let t0 = crate::arch::ms();
        while !MR_HOLDING.load(Acquire) && crate::arch::ms() - t0 < 2_000 {
            crate::arch::sched::yield_now();
        }
        let held = MR_HOLDING.load(Acquire);
        let Some(t) = crate::arch::sched::kill(tid, 0) else { return false };
        let t0 = crate::arch::ms();
        while !crate::arch::sched::kill_confirmed(&t) && crate::arch::ms() - t0 < 3_000 {
            crate::arch::sched::yield_now();
        }
        let ok = crate::arch::sched::kill_confirmed(&t);
        crate::arch::sched::kill_release(t);
        held && ok
    }
}

pub fn memroom_selftest() {
    use crate::usermem as um;
    const MIB: u64 = 1 << 20;
    let p = um::program_pool();
    let [hog, oom, ex1] = memroom_images();
    let leak0 = um::leaked();
    let cards0 = um::cards();
    let drift0 = um::drift(); // REVIEW-0f144c0c4 N1: no book drift across the whole test
    let word = |ok: bool| if ok { "ok" } else { "FAIL" };
    // (a) cap: the slot's one-shot 4 MiB cap.
    um::cap_next(4 * MIB);
    let cap = match memroom_launch(&hog, "memroom-cap") {
        Some((pid, h, s)) => {
            let refused = memroom_wait_refused(s);
            let (why, held) = (um::last_why(s), um::held(s, p));
            serial_println!("[memroom] leg=cap slot={} refused={} reason={} held_kb={}", s, refused, why, held >> 10);
            memroom_kill(pid, h);
            refused && why == "cap" && held <= 4 * MIB
        }
        None => false,
    };
    um::cap_next(0);
    // (b) global, alone, on a 16 MiB virtual pool armed over what is held now; (c) a second program meanwhile.
    let h0 = um::held_total(p);
    let k = um::kernel_held(p);
    um::pool_limit_next(p, 16 * MIB);
    let (mut global, mut second) = (false, false);
    if let Some((pa, ha, sa)) = memroom_launch(&hog, "memroom-a") {
        let refused = memroom_wait_refused(sa);
        let (why, held) = (um::last_why(sa), um::held(sa, p));
        let want = (16 * MIB).saturating_sub(k) / 2;
        serial_println!("[memroom] leg=global slot={} refused={} reason={} held_kb={} want_kb={} others_kb={} k_kb={}", sa, refused, why, held >> 10, want >> 10, h0 >> 10, k >> 10);
        global = refused && why == "global" && held + 2 * MIB + h0 >= want && held <= want + MIB;
        if let Some((pb, hb, sb)) = memroom_launch(&hog, "memroom-b") {
            let refused = memroom_wait_refused(sb);
            let (why, held) = (um::last_why(sb), um::held(sb, p));
            serial_println!("[memroom] leg=second slot={} refused={} reason={} held_kb={}", sb, refused, why, held >> 10);
            second = refused && why == "global" && held < MIB;
            memroom_kill(pb, hb);
        }
        memroom_kill(pa, ha);
    }
    um::pool_limit_next(p, 0);
    // (d) the KDF charge: a non-fulfiller SYS_KDF body of m = KDF_M_KIB_MIN on a heap pool of m is refused `global`.
    #[cfg(feature = "lumen")]
    let kdf = {
        let m = una_abi::KDF_M_KIB_MIN;
        let mut req = alloc::vec![0u8; una_abi::KDF_HDR_LEN + 8 + 16];
        let n = una_abi::kdf_request(m, una_abi::KDF_T_MIN, 1, b"memroom!", &[0x4Du8; 16], &mut req).unwrap_or(0);
        um::pool_limit_next(um::Pool::Heap, m as u64 * 1024);
        let r = crate::keyring::kdf_for(&req[..n], um::SLOT_NONE, false);
        um::pool_limit_next(um::Pool::Heap, 0);
        let why = um::last_why(um::SLOT_NONE);
        serial_println!("[memroom] leg=kdf m_kib={} r={} reason={}", m, match r { Ok(_) => 0, Err(e) => e }, why);
        if matches!(r, Err(e) if e == una_abi::ENOMEM) && why == "global" { "ok" } else { "FAIL" }
    };
    #[cfg(not(feature = "lumen"))]
    let kdf = "-";
    // (f) closed by memory: EXIT_OOM while the burst is open is oom; exit 1 after a refusal is not.
    let oom_ok = {
        let e0 = um::oom_ends();
        um::cap_next(2 * MIB);
        let one = memroom_launch(&oom, "memroom-oom").map(|(pid, h, _)| memroom_end(pid, h)).is_some();
        let e1 = um::oom_ends();
        um::cap_next(2 * MIB);
        let two = memroom_launch(&ex1, "memroom-exit1").map(|(pid, h, _)| memroom_end(pid, h)).is_some();
        um::cap_next(0);
        let e2 = um::oom_ends();
        serial_println!("[memroom] leg=oom launched={}/{} oom_exit_oom={} oom_exit_1={}", one as u8, two as u8, e1 - e0, e2 - e1);
        // (f2) REVIEW-4b8110515 condition 11: a FAULT inside the refused return is closed by memory too.
        um::cap_next(2 * MIB);
        let three = memroom_launch(&memroom_flt(), "memroom-fault").map(|(pid, h, _)| memroom_end(pid, h)).is_some();
        um::cap_next(0);
        let e3 = um::oom_ends();
        serial_println!("[memroom] leg=fault launched={} oom_fault={}", three as u8, e3 - e2);
        one && two && three && e1 - e0 == 1 && e2 - e1 == 0 && e3 - e2 == 1
    };
    // (e2) REVIEW-0f144c0c4 N1/7: an ELF-window program's image, stack and tables are held by its slot while it runs,
    // and its end releases them with no drift.
    let elf_ok = {
        let d0 = um::drift();
        let th0 = um::held_total(p);
        match memroom_launch(&memroom_idle_elf(), "memroom-elf") {
            Some((pid, h, s)) => {
                let held = um::held(s, p);
                memroom_kill(pid, h);
                let (d1, th1) = (um::drift(), um::held_total(p));
                serial_println!("[memroom] leg=elf slot={} held_kb={} drift={} total_before_kb={} total_after_kb={}", s, held >> 10, d1 - d0, th0 >> 10, th1 >> 10);
                held >= 3 * 4096 && d1 == d0 && memroom_slot_empty(s)
            }
            None => false,
        }
    };
    // (g) the listing window and (h) the query bound, over a 100,000-entry volume, measured by the heap high-water.
    let mut mt = crate::fs::vfs::MountTable::new();
    mt.mount("/", alloc::boxed::Box::new(MemroomVol));
    let (off, wcap) = (512 * 1024u64, una_abi::PATH_IO_MAX); // the 100,000 names are 800,000 bytes: a window well inside it
    let base = crate::allocator::heap_high_reset();
    let got = mt.list_window_as("/", "system", off, wcap);
    let rise_g = crate::allocator::heap_high().saturating_sub(base);
    let mut rise_g = rise_g;
    for _ in 0..31 {
        // the high-water is the whole heap's: another task can only add to the window's own rise, so the least is its bound
        if rise_g < 2 * wcap + 64 * 1024 { break; }
        crate::arch::sched::yield_now();
        let base = crate::allocator::heap_high_reset();
        let again = mt.list_window_as("/", "system", off, wcap);
        rise_g = rise_g.min(crate::allocator::heap_high().saturating_sub(base));
        drop(again);
    }
    let list = matches!(&got, Ok(b) if b.len() == wcap && memroom_model_eq(b, off, wcap)) && rise_g < 2 * wcap + 64 * 1024;
    serial_println!("[memroom] leg=list off={} cap={} got={} rise_kb={}", off, wcap, got.as_ref().map_or(0, |b| b.len()), rise_g >> 10);
    drop(got);
    let qcap = una_abi::ATTR_OUT_MAX;
    let base = crate::allocator::heap_high_reset();
    let q = mt.query_limited("k == 1", "system", qcap / crate::fs::attrsys::QUERY_HIT_MIN);
    let rise_h = crate::allocator::heap_high().saturating_sub(base);
    let mut rise_h = rise_h;
    for _ in 0..31 {
        if (rise_h as u64) < 2 * qcap as u64 + 64 * 1024 { break; }
        crate::arch::sched::yield_now();
        let base = crate::allocator::heap_high_reset();
        let again = mt.query_limited("k == 1", "system", qcap / crate::fs::attrsys::QUERY_HIT_MIN);
        rise_h = rise_h.min(crate::allocator::heap_high().saturating_sub(base));
        drop(again);
    }
    let query = matches!(&q, Ok((_, true))) && (rise_h as u64) < 2 * qcap as u64 + 64 * 1024;
    serial_println!("[memroom] leg=query cap={} hits={} more={} rise_kb={}", qcap, q.as_ref().map_or(0, |v| v.0.len()), q.as_ref().map_or(false, |v| v.1), rise_h >> 10);
    drop(q);
    drop(mt);
    // (g2) the kernel's FAT and UnaFS `list_window` overrides on this lane's volumes. The x86 lane's FAT is the USB stick,
    // which the main loop brings up only after this battery: a FAT half skipped here is owed to `memroom_vol_late`.
    let vol_fat = memroom_vol_fat();
    #[cfg(target_arch = "x86_64")]
    MR_VOL_OWED.store(vol_fat == "-", core::sync::atomic::Ordering::Release);
    let vol_una = memroom_vol_una();
    // (k) REVIEW B1/B2: a task killed while it holds a pending grant on each pool (and, on lumen builds, the KDF run):
    // after its slot ends, held_total, the pending totals and K are back at their values before the leg, and the run
    // is free again.
    let kill = {
        let base = [um::held_total(um::Pool::Heap), um::held_total(um::Pool::Frames), um::pending_total(um::Pool::Heap), um::pending_total(um::Pool::Frames), um::kernel_held(um::Pool::Heap), um::kernel_held(um::Pool::Frames)];
        match memroom_launch(&hog, "memroom-kill") {
            Some((pid, h, s)) => {
                let _ = memroom_wait_refused(s); // the hog holds at its refusal (window or global), then yields
                let reaped = memroom_kill_holder(s);
                let mid = um::pending_total(um::Pool::Heap);
                memroom_kill(pid, h);
                let after = [um::held_total(um::Pool::Heap), um::held_total(um::Pool::Frames), um::pending_total(um::Pool::Heap), um::pending_total(um::Pool::Frames), um::kernel_held(um::Pool::Heap), um::kernel_held(um::Pool::Frames)];
                let run = !MR_HELD_RUN.load(core::sync::atomic::Ordering::Acquire) || {
                    #[cfg(feature = "lumen")]
                    { crate::keyring::test_run_free() }
                    #[cfg(not(feature = "lumen"))]
                    { true }
                };
                serial_println!("[memroom] leg=kill reaped={} pend_mid_kb={} before={:?} after={:?} run_held={} run_free={}", reaped, mid >> 10, base.map(|v| v >> 10), after.map(|v| v >> 10), MR_HELD_RUN.load(core::sync::atomic::Ordering::Acquire), run);
                // the held totals are every program's: this slot's own must be nothing. The pending totals and the kernel's
                // part go up and down with others' work: each must come back to its value within the wait.
                let settled = [(2usize, um::Pool::Heap), (3, um::Pool::Frames)].iter().all(|&(k, p)| memroom_comes_to(|| um::pending_total(p) <= base[k]) && memroom_comes_to(|| um::kernel_held(p) <= base[k + 2]));
                reaped && memroom_slot_empty(s) && settled && run
            }
            None => false,
        }
    };
    let leaked_kb = (um::leaked() - leak0) >> 10;
    let drift = um::drift() - drift0;
    let ok = cap && global && second && kdf != "FAIL" && oom_ok && elf_ok && list && vol_fat != "FAIL" && vol_una != "FAIL" && query && kill && leaked_kb == 0 && drift == 0;
    serial_println!(
        ":: MEMROOM: cap={} global={} second={} kdf={} read=- oom={} elf={} list={} vol=fat:{},unafs:{} query={} kill={} leaked_kb={} drift={} cards={} pool={} -> {} ::",
        word(cap), word(global), word(second), kdf, word(oom_ok), word(elf_ok), word(list), vol_fat, vol_una, word(query), word(kill), leaked_kb, drift, um::cards() - cards0, p.word(), if ok { "PASS" } else { "FAIL" }
    );
}
} // mod memroom_t
