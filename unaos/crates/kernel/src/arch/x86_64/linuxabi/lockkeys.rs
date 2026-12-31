//! CHARTER: Kernel (tests). `tests lockkeys` (LEDGER SR10899): a key typed at a password field never reaches a running Linux program.
//!
//! Every key goes in where a keyboard's does (`pal::push_event`) and takes the desktop's whole road. `linux /apps/BUSYBOX.LNX wc -c` is typed
//! in the shell and reads its stdin. (1) `ab` and Enter reach it: 3 bytes. (2) The screen locks, the password is typed once: the screen opens
//! at the first try and the program was given 0 bytes. (3) Ctrl-D ends the program. (4) Again a program, then Log Out: name and password typed
//! at the sign-in screen sign in, and no program was given a byte. (5) Ctrl-C ends a program. `raw_took=` is step 2 on the old road, for
//! comparison; it is shown and not judged. The account is the lane's own test account; with any other person signed in the test does not run.
//!
//! `:: LOCKKEYS: typed=3 locked_took=0 first_try=1 eof_exit=0 signin_took=0 signed_in=1 ctrl_c=1 raw_took= -> PASS|FAIL ::`

use super::keys;
use crate::arch::{ms, sched::sleep_ms};
use crate::fs::users;
use crate::video::{crystal::login, lock};
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};

const ME: &[u8] = b"una";
const PW: &[u8] = b"correct-horse";

fn typed(s: &[u8]) {
    for &b in s {
        crate::pal::push_event(crate::pal::Event::Key(b));
        sleep_ms(15);
    }
}

fn wait(bound_ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = ms();
    while !f() && ms().saturating_sub(t0) < bound_ms {
        sleep_ms(5);
    }
    f()
}

fn me() -> bool {
    let mut nb = [0u8; users::NAME_MAX];
    matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == ME)
}

fn took() -> u64 {
    keys::TAKEN.load(Relaxed)
}

/// A program that reads its stdin, started from the shell window by typing.
fn start() -> bool {
    use crate::video::dock::PinnedApp;
    for _ in 0..3 {
        crate::video::dock::post_launch(PinnedApp::Shell); // opened, or raised with the keyboard
        sleep_ms(1500);
        typed(b"\x7f\x7f\x7f\x7flinux /apps/BUSYBOX.LNX wc -c\n");
        if wait(10_000, keys::open) {
            sleep_ms(300);
            return true;
        }
    }
    false
}

/// Lock, type the password, and say: did it open at the first try, and how many keys did the program get?
fn through_lock() -> (bool, u64) {
    let (wrong, t) = (lock::wrong_count(), took());
    if !login::lock() || !wait(5000, lock::active) {
        return (false, u64::MAX);
    }
    typed(PW);
    typed(b"\n");
    let open = wait(20_000, || !lock::active());
    (open && lock::wrong_count() == wrong, took() - t)
}

pub fn selftest() {
    if !me() || !users::verify(ME, PW) || lock::active() || login::is_open() {
        serial_println!(":: LOCKKEYS: -> SKIP reason=not-the-test-account ::");
        return;
    }
    let mut ok = start();
    let t = took();
    typed(b"ab\n");
    ok &= wait(3000, || took() - t >= 3);
    let n = took() - t;
    let (first, locked) = through_lock();
    keys::RAW.store(true, Release);
    let (_, raw) = through_lock();
    keys::RAW.store(false, Release);
    if lock::active() {
        typed(&[8; 24]);
        typed(PW);
        typed(b"\n");
        ok &= wait(20_000, || !lock::active());
    }
    typed(b"\x04");
    sleep_ms(500);
    typed(b"\x04"); // a half line that the old road left there took the first
    ok &= wait(10_000, || !keys::open());
    let eof = super::EXIT_CODE.load(Acquire);

    ok &= start();
    let t = took();
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    ok &= wait(5000, login::is_open);
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = wait(30_000, || me() && !login::is_open());
    let signin = took() - t;
    ok &= wait(10_000, || !keys::open());

    sleep_ms(3000);
    ok &= start();
    typed(b"\x03");
    let ctrl_c = wait(5000, || !keys::open());
    let pass = ok && n == 3 && first && locked == 0 && eof == 0 && signed && signin == 0 && ctrl_c;
    serial_println!(
        ":: LOCKKEYS: typed={} locked_took={} first_try={} eof_exit={} signin_took={} signed_in={} ctrl_c={} raw_took={} -> {} ::",
        n, locked, first as u8, eof, signin, signed as u8, ctrl_c as u8, raw, if pass { "PASS" } else { "FAIL" }
    );
}
