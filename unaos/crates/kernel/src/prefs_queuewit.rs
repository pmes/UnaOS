// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). LEDGER SR11074, SAVEQUEUE: what the task that draws and the input pumps change is written by the worker.
//!
//! `tests settingsflow`, first: an ordinary disk, nothing held, a thousand changes of twenty-four settings in three files by the task that draws,
//! one every 5 ms. No notice, no refused write, and how long that task waited at most; then the files are read.
//! `:: SETTINGSFLOW: changes=1000 notices=<n> refused=<n> draw_max_ms=<ms> writes=<n> write_max_ms=<ms> on_disk=<n>/24 after_ms=<ms> bound=50 -> PASS|FAIL ::`
//!
//! `tests savequeue`, the disk held as a slow commit holds it, this task taken for the one that draws:
//!  * `press` its longest stay in a change; `order` two changes of one key, the later is in the file; `back` a permission taken back: how it
//!    is answered at once, and whether it is out of the file after; `pump` the input pump's stay in the save of the Dock's pins;
//!  * `gaveup` every write refused: the value goes back to the file's and the person is told, and a permission taken back stays taken back;
//!  * `view` a folder's view: the stay, and whether the folder has it after; `end` a logout's save step with a change waiting.
//! `tests savequeueold`: the same with the old way (the red; not in a list that must pass).
//! `:: SAVEQUEUE: way=<now|old> press=<ms> order=<v> back=<asks|given>/<out|in> pump=<ms> gaveup=<v>/<told>/<asks|given> view=<ms>/<0|1> end=<ms>/<left> bound=50 -> PASS|FAIL|NOT RUN ::`
//!
//! `tests savecut` (the list's last: it ends the boot): twelve changes in three files wait for a held disk, and the machine is reset. The next
//! boot reads the files (whole, all of them the old ones), makes twelve more and resets while the worker writes them; the third boot reads them
//! again (each whole, the old or the new). No sign-in is needed for the second and third.
//! `:: SAVECUT: queued=<n> first=<old>/<new>/<torn> writing=<n> second=<old>/<new>/<torn> -> PASS|FAIL|NOT RUN ::`

use super::*;
use crate::fs::unafs::splitwrite::{held_as_a_commit, hold_as_a_commit};
use core::sync::atomic::{AtomicU64, Ordering::SeqCst};

const D: &str = "fixqueue";
const BOUND: u64 = 50;

fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while !f() {
        if crate::arch::ms().saturating_sub(t0) >= ms {
            return false;
        }
        crate::arch::sched::sleep_ms(5);
    }
    true
}

fn free() -> bool {
    until(20_000, || !held_as_a_commit())
}

/// As the task that draws: how long `f` kept it.
fn drawing<R>(f: impl FnOnce() -> R) -> (u64, R) {
    let t0 = crate::arch::ms();
    let r = crate::drivers::diskcmd::as_render(f);
    (crate::arch::ms().saturating_sub(t0), r)
}

fn file(path: &str) -> Option<PrefTree> {
    PrefTree::parse(core::str::from_utf8(&read_all(path)?).ok()?).ok()
}

fn in_file(ns: &str, k: &str) -> Option<PrefValue> {
    file(&domain_path(&prefs_core::files::domain_of(ns, k)))?.get(ns, k).cloned()
}

fn kept(ns: &str, k: &str) -> bool {
    KEPT.lock().iter().any(|e| e.ns == ns && e.k == k)
}

/// The input pump's stay in the Dock's save.
static PUMP_MS: AtomicU64 = AtomicU64::new(u64::MAX);

pub(crate) fn pumped(ms: u64) {
    let _ = PUMP_MS.compare_exchange(u64::MAX, ms, SeqCst, SeqCst);
}

pub(super) fn now() {
    run(false);
}

pub(super) fn old() {
    run(true);
}

fn run(old: bool) {
    let way = if old { "old" } else { "now" };
    const APP: &str = "/volumes/savequeue-probe/QUEUE.ELF";
    let int = |n| PrefValue::Int(n);
    let key = decision_key(decide::NET, APP);
    let asks = || decided(decide::NET, APP, "-").is_none();
    let word = |asks: bool| if asks { "asks" } else { "given" };
    let not_run = |why: &str| serial_println!(":: SAVEQUEUE: way={} -> NOT RUN ({}) ::", way, why);

    // What was before: 0 in the file, the permission given and in the file.
    decide(decide::NET, APP, "-", "allow");
    let _ = decisions_flush();
    if set(D, "n", int(0)).is_err() || !until(20_000, || in_file(D, "n") == Some(int(0)) && in_file(NS, &key).is_some()) || asks() {
        return not_run("the values from before are not in the files");
    }
    saveturn::OLD.store(old, SeqCst);

    // The disk held: two changes of one key, and a permission taken back.
    if !hold_as_a_commit(2_500) {
        saveturn::OLD.store(false, SeqCst);
        return not_run("the disk was not held");
    }
    let a = drawing(|| set(D, "n", int(1))).0;
    let b = drawing(|| set(D, "n", int(2))).0;
    let c = drawing(|| revoke(&key)).0;
    let press = a.max(b).max(c);
    let back_now = word(asks());
    let _ = free();
    let _ = until(8_000, || in_file(D, "n") == Some(int(2)) && in_file(NS, &key).is_none());
    let order = in_file(D, "n").and_then(|v| v.as_int()).unwrap_or(-1);
    let back_file = if in_file(NS, &key).is_none() { "out" } else { "in" };

    // The Dock's pins, saved by the input pump.
    PUMP_MS.store(u64::MAX, SeqCst);
    let pins = hold_as_a_commit(400).then(|| crate::video::dock::savequeue_ask(true));
    let _ = until(5_000, || PUMP_MS.load(SeqCst) != u64::MAX);
    let pump = PUMP_MS.load(SeqCst);
    let _ = free();
    if pins.is_some() {
        crate::video::dock::savequeue_ask(false);
    }

    // Every write refused.
    decide(decide::NET, APP, "-", "allow");
    let _ = decisions_flush();
    let _ = until(8_000, || in_file(NS, &key).is_some() && !kept(NS, &key));
    let said = SAID_N.load(SeqCst);
    SAID.store(false, SeqCst);
    saveturn::GIVE_UP.store(1_500, SeqCst);
    saveturn::REFUSE.store(true, SeqCst);
    let _ = drawing(|| set(D, "n", int(5)));
    let took = get(D, "n") == Some(int(5));
    let _ = drawing(|| revoke(&key));
    let _ = until(12_000, || !kept(D, "n") && SAID_N.load(SeqCst) > said);
    let gaveup = get(D, "n").and_then(|v| v.as_int()).unwrap_or(-1);
    let told = SAID_N.load(SeqCst) - said;
    let firm = word(asks());
    saveturn::REFUSE.store(false, SeqCst);
    saveturn::GIVE_UP.store(u64::MAX, SeqCst);
    let late = until(20_000, || in_file(NS, &key).is_none());

    // A folder's view.
    let view = crate::video::quarry::live::folderview::savequeue_leg(|| hold_as_a_commit(1_500), |f| drawing(f).0, || free());

    // A logout with a change waiting for a held disk.
    let end = hold_as_a_commit(700).then(|| {
        let _ = drawing(|| set(D, "n", int(7)));
        END_AT.store(0, SeqCst);
        let ms = drawing(session_ending).0;
        (ms, KEPT.lock().iter().filter(|e| e.ns == D).count(), in_file(D, "n") == Some(int(7)))
    });
    let _ = free();

    saveturn::OLD.store(false, SeqCst);
    let _ = free();
    let _ = unset(D, "n");
    let _ = store_mt().unlink(&domain_path(D), crate::fs::vfs::KERNEL_PRINCIPAL);

    let (Some(_), Some(view), Some(end)) = (pins, view, end) else { return not_run("the disk was not held for each leg, or there is no folder for a view") };
    let ok = press <= BOUND && order == 2 && back_now == "asks" && back_file == "out" && pump <= BOUND && took && gaveup == 2 && told == 1 && firm == "asks" && late
        && view.0 <= BOUND && view.1 && end.0 <= 2_500 && end.1 == 0 && end.2;
    serial_println!(
        ":: SAVEQUEUE: way={} press={} order={} back={}/{} pump={} gaveup={}/{}/{} view={}/{} end={}/{} bound={} -> {} ::",
        way, press, order, back_now, back_file, pump as i64, gaveup, told, firm, view.0, view.1 as u8, end.0, end.1, BOUND, if ok { "PASS" } else { "FAIL" }
    );
}

/// `tests prefself` (SR11074): PREFS.ELF is started and holds the settings verbs, the disk is held, and the drawing task changes a setting and reads one.
/// `:: PREFSELF: started=<0|1> set_ms=<n> read_ms=<n> file=<0|1> bound=50 -> PASS|FAIL|NOT RUN ::`; FAIL when it does not take the verbs in 15 s.
#[cfg(feature = "busreg")]
pub(super) fn prefself() {
    let holds = || crate::bus_route::fulfiller_row(una_abi::BUS_VERB_R3PREF_SET).is_some_and(|(r, _)| crate::arch::syscall::pref_row_in_session(r));
    if !holds() {
        let _ = crate::video::dock::post_line_launch("/apps/PREFS.ELF");
    }
    if !until(15_000, holds) {
        serial_println!(":: PREFSELF: started=0 bound={} -> FAIL :: reason=PREFS.ELF-did-not-take-the-settings-verbs ::", BOUND);
        return;
    }
    let k = key::IDLE_MIN;
    let was = get(NS, k);
    let new = PrefValue::Int(if was == Some(PrefValue::Int(33)) { 34 } else { 33 });
    if !hold_as_a_commit(700) {
        serial_println!(":: PREFSELF: started=1 -> NOT RUN reason=disk-not-held ::");
        return;
    }
    let set_ms = drawing(|| crate::prefs_client::pref_set(NS, k, new.clone())).0;
    let read_ms = drawing(|| crate::prefs_client::sys_get(k)).0;
    let _ = free();
    let there = until(10_000, || in_file(NS, k) == Some(new.clone()));
    let _ = match was {
        Some(v) => set(NS, k, v).is_ok(),
        None => unset(NS, k).is_ok(),
    };
    let ok = set_ms <= BOUND && read_ms <= BOUND && there;
    serial_println!(":: PREFSELF: started=1 set_ms={} read_ms={} file={} bound={} -> {} ::", set_ms, read_ms, there as u8, BOUND, if ok { "PASS" } else { "FAIL" });
}

pub(super) fn flow() {
    const N: i64 = 1000;
    let at = |i: i64| (FILES[(i % 3) as usize], alloc::format!("k{}", i % 24 / 3));
    let (said, refused, writes) = (SAID_N.load(SeqCst), REFUSED_N.load(SeqCst), WRITES_N.load(SeqCst));
    SAID.store(false, SeqCst);
    let longest_before = WRITE_MAX_MS.swap(0, SeqCst);
    let (mut longest, mut taken) = (0, 0);
    for i in 0..N {
        let (d, k) = at(i);
        let (ms, r) = drawing(|| set(d, &k, PrefValue::Int(i)));
        longest = longest.max(ms);
        taken += r.is_ok() as i64;
        crate::arch::sched::sleep_ms(5);
    }
    let t0 = crate::arch::ms();
    let there = || (N - 24..N).filter(|&i| { let (d, k) = at(i); in_file(d, &k) == Some(PrefValue::Int(i)) }).count();
    let _ = until(20_000, || there() == 24);
    let (n, after) = (there(), crate::arch::ms().saturating_sub(t0));
    let _ = until(5_000, || waiting() == 0);
    let (said, refused) = (SAID_N.load(SeqCst) - said, REFUSED_N.load(SeqCst) - refused);
    let (writes, write_max) = (WRITES_N.load(SeqCst) - writes, WRITE_MAX_MS.fetch_max(longest_before, SeqCst));
    for i in 0..24 {
        let (d, k) = at(i);
        let _ = unset(d, &k);
    }
    let ok = taken == N && said == 0 && refused == 0 && longest <= BOUND && n == 24;
    serial_println!(
        ":: SETTINGSFLOW: changes={} notices={} refused={} draw_max_ms={} writes={} write_max_ms={} on_disk={}/24 after_ms={} bound={} -> {} ::",
        taken, said, refused, longest, writes, write_max, n, after, BOUND, if ok { "PASS" } else { "FAIL" }
    );
}

// ── a folder's view across a Log Out ──

const ME: &[u8] = b"una";
const PW: &[u8] = b"correct-horse"; // the lane's own account

fn me() -> bool {
    let mut nb = [0u8; crate::fs::users::NAME_MAX];
    matches!(crate::fs::users::whoami(&mut nb), Some(n) if &nb[..n] == ME)
}

fn typed(s: &[u8]) {
    for &b in s {
        crate::pal::push_event(crate::pal::Event::Key(b));
    }
}

/// `tests viewkept` (LEDGER SR11074): a folder's view changed just before a Log Out, the disk held for longer than the Log Out waits: it stays kept
/// for that person, nobody at the sign-in screen gets it written, and after their next sign-in the folder has it.
/// `:: VIEWKEPT: left=<0|1> away=<0|1> signed_in=<0|1> back=<0|1> after_ms=<n> -> PASS|FAIL|NOT RUN|SKIP ::`
#[cfg(feature = "login")]
pub(super) fn view_kept() {
    use crate::fs::users;
    use crate::video::login;
    use crate::video::quarry::live::folderview::viewkept;
    if !me() || !users::verify(ME, PW) || crate::video::lock::active() || login::is_open() {
        serial_println!(":: VIEWKEPT: -> SKIP reason=not-the-test-account ::");
        return;
    }
    let _ = crate::fs::pathauth::glasswit_lift(); // this task acts as the person at the screen from here on
    let Some(dir) = viewkept::folder() else {
        serial_println!(":: VIEWKEPT: -> NOT RUN reason=no-folder-of-theirs ::");
        return;
    };
    if !hold_as_a_commit(9000) {
        serial_println!(":: VIEWKEPT: -> NOT RUN reason=disk-not-held ::");
        return;
    }
    let _ = drawing(|| viewkept::put(&dir));
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    let up = until(5000, login::is_open);
    let left = viewkept::left(&dir);
    let let_go = until(20_000, || !held_as_a_commit());
    crate::arch::sched::sleep_ms(3000); // nobody is signed in, the disk is free: it must go on waiting
    let away = viewkept::left(&dir);
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = until(30_000, || me() && !login::is_open());
    let t0 = crate::arch::ms();
    let back = until(20_000, || !viewkept::left(&dir) && viewkept::has(&dir));
    let ms = crate::arch::ms() - t0;
    viewkept::clean(&dir);
    let word = if !left || !up || !let_go { "NOT RUN (the view was written before the Log Out ended)" } else if away && signed && back { "PASS" } else { "FAIL" };
    serial_println!(":: VIEWKEPT: left={} away={} signed_in={} back={} after_ms={} -> {} ::", left as u8, away as u8, signed as u8, back as u8, ms, word);
}

// ── the machine is cut ──

const MARK: &str = "/savecut.mark";
const FILES: [&str; 3] = ["fixcuta", "fixcutb", "fixcutc"];
const KEYS: [&str; 4] = ["a", "b", "c", "d"];

fn lay(v: i64) -> usize {
    FILES.iter().flat_map(|d| KEYS.iter().map(move |k| (d, k))).filter(|(d, k)| set(d, k, PrefValue::Int(v)).is_ok()).count()
}

fn waiting() -> usize {
    KEPT.lock().iter().filter(|e| FILES.contains(&e.ns.as_str())).count()
}

/// The files under `dir`: whole with every key `old`, whole with every key `new`, anything else.
fn count(dir: &str, old: i64, new: i64) -> (usize, usize, usize) {
    let mut n = (0, 0, 0);
    for d in FILES {
        let t = file(&alloc::format!("{}/{}", dir, d));
        let all = |v: i64| t.as_ref().is_some_and(|t| KEYS.iter().all(|k| t.get(d, k) == Some(&PrefValue::Int(v))));
        if all(old) {
            n.0 += 1;
        } else if all(new) {
            n.1 += 1;
        } else {
            n.2 += 1;
        }
    }
    n
}

fn mark(text: &str) -> bool {
    write_all(MARK, text.as_bytes()).is_ok()
}

pub(super) fn cut() {
    let dir = Owner::now().dir();
    let laid = lay(1);
    if laid != 12 || !until(10_000, || count(&dir, 1, 1).0 == 3 && waiting() == 0) || !mark(&alloc::format!("1 {}", dir)) || !hold_as_a_commit(20_000) {
        serial_println!(":: SAVECUT: laid={} -> NOT RUN (the old files, the mark or the held disk were not to be had) ::", laid);
        return;
    }
    let _ = drawing(|| lay(2));
    serial_println!("[savecut] queued={} held={}: the machine is reset now", waiting(), held_as_a_commit() as u8);
    crate::arch::sched::sleep_ms(600); // the worker has begun, and waits for the disk
    crate::arch::acpi_power::reboot();
}

/// The boot after a cut: from the settings' pass, once, on a task of its own.
pub(super) fn after_cut() {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if crate::arch::ms() < 5_000 || ASKED.swap(true, Ordering::AcqRel) {
        return;
    }
    let cpu = crate::arch::smp::worker_cpu(0).unwrap_or(0);
    crate::arch::sched::spawn_stack("savecut", look, 0, cpu, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::RENDER_PATH_STACK_SIZE);
}

fn look(_: usize) {
    let Some(b) = read_all(MARK) else { return };
    let text = String::from_utf8_lossy(&b).into_owned();
    let mut w = text.splitn(3, ' ');
    let (phase, dir) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
    if phase == "1" {
        let n = count(dir, 1, 2);
        let own = Owner::now().dir();
        let laid = lay(3);
        let ready = laid == 12 && until(10_000, || count(&own, 3, 3).0 == 3 && waiting() == 0);
        if !ready || !mark(&alloc::format!("2 {} {}/{}/{}", own, n.0, n.1, n.2)) {
            serial_println!(":: SAVECUT: first={}/{}/{} laid={} -> NOT RUN (the second cut could not be laid) ::", n.0, n.1, n.2, laid);
            return;
        }
        let _ = drawing(|| lay(4));
        let q = waiting();
        // Each file is written, read back and renamed: cut when the first of the three is through.
        let one = until(10_000, || waiting() < 12);
        serial_println!("[savecut] first={}/{}/{} writing={} of {}: the machine is reset now", n.0, n.1, n.2, one as u8, q);
        crate::arch::acpi_power::reboot();
    }
    if phase == "2" {
        let first = w.next().unwrap_or("-");
        let n = count(dir, 3, 4);
        let _ = store_mt().unlink(MARK, crate::fs::vfs::KERNEL_PRINCIPAL);
        let ok = first == "3/0/0" && n.2 == 0;
        serial_println!(":: SAVECUT: first={} second={}/{}/{} -> {} ::", first, n.0, n.1, n.2, if ok { "PASS" } else { "FAIL" });
    }
}
