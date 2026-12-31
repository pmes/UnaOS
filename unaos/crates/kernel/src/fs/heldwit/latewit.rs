// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! r44 (LEDGER SR10711). The legs a test image drives over the login screen. Compiled into test images only.
//!
//! A SESSION FOR THE FIXTURES THAT NEED ONE. The boot battery ends with nobody signed in (LOGINFIRST, SR10699), and the
//! desktop fixtures of [`SEATED`] read and write a person's own settings on a built desktop. [`seat`] signs one in
//! through the screen, in the disk fixtures' turn, so no other fixture changes the session meanwhile.
//!
//! `tests elessar-login` (x86, `loginst`), two accounts. `slow`: a right password given up on, then another person's wrong one:
//! nobody is signed in. `inflight`: Log Out while an unlock, then a password change, is on the worker: the login screen stays
//! up and the password is the old one. Then one person signs in, the program starts, three cards and an unshown post are on their way, a dialog
//! is up, a screenshot is being written, Log Out; nothing of it is left (no layer, no holder, no post, no dialog), the
//! screenshot's post is still theirs (`shot`), and the other person's session shows none of it (`kept`: one post is filed as if
//! it had crossed). `stored`: a post's own "Open" reads as whoever is logged in, and as nobody when nobody is.
//! `dialogs`: of three alerts Log Out finds unanswered, the machine's comes back for the next person, the leaver's own waits
//! for them, and the one that says itself again is gone.

use crate::fs::users;
use crate::video::crystal::login::late::{nap, BOUND, CHECKED, ENDED, HOLD};
use crate::video::crystal::login::*;
use core::sync::atomic::{AtomicBool, Ordering};

/// The lane's own account.
const ME: (&[u8], &[u8]) = (b"una", b"correct-horse");
/// The fixtures that need a person signed in and the desktop built.
const SEATED: [&str; 17] = [
    "settings", "settingsmap", "prefs", "dockpins", "memline", "power", "uninstall", "appmenu", "firstuser", "loginwindow", "updateui",
    // a sign-in reads the person's settings, and the look with them, so these two take their turn as well
    "softy", "softydots",
    // these ask for an administrator's authority over the startup partition
    "abimage", "rootdisk", "bootfat", "bootfatseam",
];

/// Register the legs once (`tests heldhome`'s registration calls it).
pub fn ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        *crate::tests::BEFORE.lock() = Some(seat);
        crate::tests::register_root("logout", logout_fixture);
        crate::tests::register_root("elessar-login", login_selftest);
    }
}

/// `tests::call` asks this before every fixture.
fn seat(name: &str) -> Option<crate::tests::DiskTurn> {
    if !SEATED.contains(&name) || users::root_session() {
        return None;
    }
    let turn = crate::tests::disk_turn(name);
    // This lane's accounts are on another FAT volume than the root, and `/home/una` names a folder of the root (QUEUE
    // HOMEOTHERVOLUME): made here, or nothing of theirs is saved.
    let mt = crate::shell::vfs_mount_table();
    for d in ["/home", "/home/una"] {
        if mt.stat(d).is_err() {
            let made = mt.create(d, crate::fs::vfs::NodeKind::Dir, crate::fs::vfs::KERNEL_PRINCIPAL);
            serial_println!("[tests] {} needs {}: made={}", name, d, made.is_ok() as u8);
        }
    }
    drop(mt);
    let built = || crate::video::desktopbuild::built();
    let mut nb = [0u8; users::NAME_MAX];
    if users::whoami(&mut nb).is_some() && built() {
        return turn;
    }
    let t0 = crate::arch::ms();
    if !is_open() {
        reopen_after_logout();
    }
    let signed = sign_in(ME.0, ME.1);
    let up = signed && wait(60_000, || {
        crate::video::desktopbuild::service(); // this task may be the one that carries it
        built()
    });
    serial_println!("[tests] {} needs a session: user=una signed_in={} desktop={} ms={}", name, signed as u8, up as u8, crate::arch::ms().saturating_sub(t0));
    turn
}

/// LOGINFLOW2 M2 (LOGOUTUI M4) fixture (`loginst`): (1) a refused Log Out's alert opens and OK/Enter closes it
/// (`:: LOGOUTUI: close=ok`); (2) an accepted Log Out (session open as `name`) puts the screen back over an empty
/// desktop, and logging in again re-mints the furniture. Registered in `tests` as "logout".
fn logout_fixture() {
    let (name, password) = ME;
    let _turn = crate::tests::disk_turn("logout"); // it signs people in and out
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let mut nb = [0u8; users::NAME_MAX];
    // 1 — the refused Log Out's alert, with none of an earlier fixture waiting behind it
    crate::video::dialog::fixture_clear();
    FORM.lock().state = State::Closed;
    let dwas = crate::video::dialog::headless(true); // DIALOG2: the refusal is the alert widget now — model-only here
    refused_alert("no-users");
    let alert_up = crate::video::dialog::is_up() && !is_open();
    let passes = !consume_key(b'\n'); crate::video::dialog::answer(crate::video::dialog::Answer::Default); // the screen takes nothing; OK closes the alert
    let alert_closed = passes && !is_open() && !crate::video::dialog::is_up();
    crate::video::dialog::headless(dwas);
    FORM.lock().state = State::Closed;
    // 2 — the accepted Log Out round trip
    let _ = users::logout();
    let in_ok = users::login(name, password).is_ok();
    let r0 = REIGNITED.load(Ordering::Relaxed);
    reopen_after_logout();
    let screen_back = is_open() && users::whoami(&mut nb).is_none() && SWEPT.load(Ordering::Relaxed);
    let feed = |s: &[u8]| { for &b in s { let _ = consume_key(b); } };
    feed(name); let _ = consume_key(b'\t'); feed(password); enter();
    let back_in = !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name);
    let furniture = REIGNITED.load(Ordering::Relaxed).wrapping_sub(r0) == 1 && !SWEPT.load(Ordering::Relaxed) && crate::loginfurn::nothing_posted(); // LOGINFURN (R88): relogin is BARE too
    let _ = users::logout();
    take_down();
    FORM.lock().state = State::Closed;
    HEADLESS.store(was, Ordering::Relaxed);
    let ok = alert_up && alert_closed && in_ok && screen_back && back_in && furniture;
    serial_println!(
        ":: LOGOUT: alert_open={} alert_ok_closes={} session={} screen_back_empty={} relogin={} desktop_bare={} -> {} ::",
        alert_up, alert_closed, in_ok, screen_back, back_in, furniture, if ok { "PASS" } else { "FAIL —" }
    );
}

fn wait(bound: u64, f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while !f() {
        if crate::arch::ms().saturating_sub(t0) > bound {
            return false;
        }
        nap();
    }
    true
}

/// The screen is up. `ok` = the late worker opened nothing and the second submit got its own answer.
pub fn leg(name: &[u8], password: &[u8], other: &[u8], wrong: &[u8]) -> &'static str {
    let mut word = "no-turn"; // another fixture kept the worker's core: nothing was tried
    for _ in 0..6 {
        let slow = NUMBER.load(Ordering::Acquire) + 1;
        HOLD.store(slow, Ordering::Release);
        type_in(name, password);
        let _ = consume_key(b'\n');
        if !wait(SUBMIT_BOUND_MS, || CHECKED.load(Ordering::Acquire) == slow) {
            HOLD.store(0, Ordering::Release);
            settle();
            if !is_open() {
                return "early"; // it got its turn at the last moment, and signed in
            }
            continue;
        }
        BOUND.store(0, Ordering::Relaxed);
        settle(); // the form gives up while the worker waits
        BOUND.store(SUBMIT_BOUND_MS, Ordering::Relaxed);
        let gave_up = is_open() && FORM.lock().message == "Could not finish - try again";
        type_in(other, wrong);
        let _ = consume_key(b'\n');
        HOLD.store(slow + 1, Ordering::Release); // the slow one goes on, with the second submit in flight
        let ended = wait(SUBMIT_BOUND_MS, || ENDED.load(Ordering::Acquire) == slow);
        submit_drain();
        HOLD.store(0, Ordering::Release);
        settle();
        if users::session_key() != 0 || !is_open() {
            return "fail";
        }
        word = if !gave_up { "not-given-up" } else if !ended { "stuck" } else { "ok" };
        if FORM.lock().message == "Login failed" {
            return word;
        }
        word = "no-answer"; // the second one had no turn in its 15 s: again
    }
    word
}

/// The screen is up with nobody logged in, and is again after it. `name` unlocks, then changes the password, and Log Out
/// comes while the worker computes. `ok` = the late outcome left the login screen up, with its keys, and wrote nothing.
pub fn logout_leg(name: &[u8], password: &[u8]) -> &'static str {
    for setpw in [false, true] {
        let mut turn = false;
        for _ in 0..6 {
            if !sign_in(name, password) {
                return "no-login";
            }
            let up = if setpw { let _ = open_change_password(name); setpw_form() } else { lock() };
            if !up {
                reopen_after_logout();
                return "no-form";
            }
            let slow = NUMBER.load(Ordering::Acquire) + 1;
            HOLD.store(slow, Ordering::Release);
            let feed = |s: &[u8]| s.iter().for_each(|&b| { let _ = consume_key(b); });
            feed(password);
            if setpw {
                feed(b"\tin-flight-pw\tin-flight-pw");
            }
            feed(b"\n");
            turn = wait(SUBMIT_BOUND_MS, || CHECKED.load(Ordering::Acquire) == slow);
            reopen_after_logout();
            HOLD.store(0, Ordering::Release);
            let ended = !turn || wait(SUBMIT_BOUND_MS, || ENDED.load(Ordering::Acquire) == slow);
            settle();
            if !is_open() || users::session_key() != 0 || !consume_key(b'x') {
                open(); // nobody is logged in and no screen is up: the rest of the lane needs one
                return if setpw { "setpw-down" } else { "unlock-down" };
            }
            if !ended {
                return "stuck";
            }
            if turn {
                break; // else another fixture kept the worker's core: again
            }
        }
        if !turn {
            return "no-turn";
        }
    }
    if users::verify(name, password) { "ok" } else { "written" }
}

/// `tests elessar-login`: see the head of this file.
#[cfg(not(feature = "facet"))]
pub fn login_selftest() {
    serial_println!(":: ELESSAR-LOGIN: -> SKIP reason=no-facet ::");
}

/// `tests elessar-login`: see the head of this file.
#[cfg(feature = "facet")]
pub fn login_selftest() {
    use crate::video::{crystal::login, notify as pb, wm::layers, deskprog, bezel, wmcap};
    use crate::video::{dialog, facet, prtscr};
    // The first session is another person's; the second is the lane's own account's, and stays open.
    const A: (&[u8], &[u8]) = (b"elother", b"elother-pw");
    const B: (&[u8], &[u8]) = (b"una", b"correct-horse");
    crate::video::elessarapp::apps_wait();
    let _ = crate::fs::pathauth::glasswit_lift(); // as the people it signs in, never as a fixture
    let _turn = crate::tests::disk_turn("elessar-login");
    let until = |bound: u64, f: &mut dyn FnMut() -> bool| -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().saturating_sub(t0) > bound {
                return false;
            }
            crate::video::desktopbuild::service(); // this task may be the one that carries both
            deskprog::service();
            crate::arch::sched::sleep_ms(5);
        }
        true
    };
    let running = || crate::video::desktopbuild::built() && deskprog::session_open() && wmcap::ready() && deskprog::life().0;
    let post = |t: &[u8]| pb::post_full(b"ellogin", t, b"the first session's", b"", pb::ACT_NONE, b"");
    let mine = || pb::journal().v.iter().filter(|p| p.app() == b"ellogin").count();
    // A stored "Open" of `path`, run by its own service pass: why the viewer refused it ("" = it opened).
    let open = |path: &str| {
        *facet::LAST_WHY.lock() = None;
        let _ = pb::post_full(b"elstored", b"Stored", b"an open", b"Open", pb::ACT_OPEN_FILE, path.as_bytes());
        let seq = || pb::journal().v.iter().filter(|p| p.app() == b"elstored").map(|p| p.seq).last();
        let _ = until(5_000, &mut || seq().is_some()) && seq().is_some_and(pb::act) && until(20_000, &mut || {
            facet::service();
            facet::LAST_WHY.lock().is_some()
        });
        facet::LAST_WHY.lock().clone()
    };
    pb::strays(true);
    let _ = crate::fs::users::delete_user(A.0); // a run that did not come to its end
    let made = crate::fs::users::create_user(A.0, A.1).is_ok();
    login::reopen_after_logout();
    let slow = leg(B.0, B.1, A.0, b"not-theirs");
    let inflight = if made { logout_leg(A.0, A.1) } else { "no-user" };
    let first = made && login::sign_in(A.0, A.1);
    let start = first && until(90_000, &mut || running());
    let cards = start && [b"One", b"Two", b"Thr", b"Fou"].iter().all(|t| post(&t[..])) && until(5_000, &mut || mine() == 4 && layers::open_rows() == 3);
    // Theirs to read, and no picture: any reason but the permission's.
    // Their home is `/home/elother`, or on a FAT lane on the accounts' own volume.
    let mt = crate::shell::vfs_mount_table();
    let homes = mt.prefixes().into_iter().filter(|p| *p != "/").map(|p| alloc::format!("{}/HOME/elother", p));
    let home = core::iter::once(crate::fs::trash::home_base()).chain(homes).find(|h| mt.stat(h).is_ok()).unwrap_or_default();
    let file = alloc::format!("{}/ELSTORED.PNG", home);
    let put = !home.is_empty() && mt.put_file(&file, b"no picture", crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
    drop(mt);
    let own = open(&file);
    let who = pb::person();
    // Three alerts and a Log Out: the machine's is for whoever logs in next, the leaver's own for them alone, the card's goes.
    const MACHINE: &[u8] = b"Storage read-only";
    let aside = pathauth_core::FILES_ASIDE.title.as_bytes();
    let card = pathauth_core::CARD_IN_USE.title.as_bytes();
    dialog::fixture_clear();
    let mut asked = who != 0 && dialog::notice(card, b"of the first session");
    dialog::open_now();
    asked &= dialog::notice_kept(who, aside, b"of the first session") && dialog::pending(card);
    dialog::session_end();
    asked &= !dialog::pending(card) && until(5_000, &mut || { dialog::service(); dialog::is_up() && dialog::pending(aside) });
    asked &= dialog::notice_kept(0, MACHINE, b"of the first session") && dialog::is_up();
    prtscr::request();
    let shooting = until(30_000, &mut || prtscr::capturing());
    let late = post(b"Late"); // in the queue as the session closes
    let (epoch, _) = deskprog::epochs();
    login::reopen_after_logout();
    let (rows, posts, waiting) = (layers::open_rows(), mine(), pb::queued());
    let ended = asked && !dialog::is_up() && !dialog::pending(MACHINE) && dialog::kept() == 2;
    let nobody = crate::fs::pathauth::Actor::person().is_err();
    let out = rows == 0 && wmcap::holder().is_none() && posts == 0 && waiting == 0 && !deskprog::session_open() && login::is_open();
    let order = deskprog::epochs().1 == epoch && deskprog::epochs().0 != epoch; // ended while its session was still open
    // The logout ended the capture (QUARRYPRINCIPAL C6): it runs no further, and one that had just finished is the person's who pressed.
    let whose = pb::waiting_for(b"Screenshot saved");
    let shot = shooting && !prtscr::capturing() && whose.is_none_or(|w| w == who) && who != 0;
    pb::fixture_crossed(who, b"ellogin", b"Crossed");
    let second = login::sign_in(B.0, B.1);
    let again = second && until(90_000, &mut || running()) && deskprog::life().1 == 1;
    let machines = until(5_000, &mut || { dialog::service(); dialog::pending(MACHINE) });
    dialog::answer(dialog::Answer::Default);
    dialog::service();
    let dialogs = ended && machines && !dialog::pending(aside) && dialog::kept() == 1;
    dialog::fixture_clear();
    let kept = until(3_000, &mut || mine() != 0 || layers::open_rows() != 0);
    let others = open(&file);
    let denied = |r: &Option<alloc::string::String>| r.as_deref() == Some("vfs-eacces");
    let stored = put && own.is_some() && !denied(&own) && nobody && denied(&others);
    facet::close();
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = slow == "ok" && inflight == "ok" && first && start && cards && late && out && order && dialogs && shot && second && again && !kept && stored;
    serial_println!(
        ":: ELESSAR-LOGIN: slow={} inflight={} login={} start={} cards={} logout={} order={} dialogs={} shot={} relogin={} restart={} kept={} stored={} -> {} :: rows={} posts={} waiting={} shot_of={:?}/{} opens={:?}/{:?}",
        slow, inflight, w(first), w(start), w(cards), w(out), w(order), w(dialogs), w(shot), w(second), w(again), kept as u8, w(stored), if pass { "PASS" } else { "FAIL" },
        rows, posts, waiting, whose, who, own, others
    );
    let gone = crate::fs::users::delete_user(A.0).is_ok();
    serial_println!("[elessar] test account elother deleted={}", gone as u8);
    // The dock's fixtures, on a desktop: before a login they have none (`dock::no_desktop`).
    crate::video::dock::dockgone_selftest();
    crate::video::dock::dockrun_selftest();
    pb::strays(false); // after them: a card that opens takes a freed window's number under DOCKRUN's eyes
    users::logout(); // the fixtures after it expect nobody
    fixture_reset();
}
