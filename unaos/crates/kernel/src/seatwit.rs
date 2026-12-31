// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). Tests of the native desktop that type as a person does and sign out and in: `tests logoutdisk`, `tests compnodraw`.
//! The account is the lane's own test account; with any other person signed in they do not run. [`register`] takes the native tests that stood in the
//! Linux layer's folder until 2026-12-31: that folder holds tests of the Linux layer only.

#[cfg(feature = "unafs")]
use crate::fs::users;
use crate::arch::sched::sleep_ms;
#[cfg(feature = "unafs")]
use crate::video::{crystal::login, lock};
#[cfg(feature = "unafs")]
use core::sync::atomic::Ordering::Release;

pub const ME: &[u8] = b"una";
pub const PW: &[u8] = b"correct-horse";

pub fn typed(s: &[u8]) {
    for &b in s {
        crate::pal::push_event(crate::pal::Event::Key(b));
        sleep_ms(15);
    }
}

pub fn until(bound_ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while !f() && crate::arch::ms().saturating_sub(t0) < bound_ms {
        sleep_ms(5);
    }
    f()
}

pub fn me() -> bool {
    let mut nb = [0u8; crate::fs::users::NAME_MAX];
    matches!(crate::fs::users::whoami(&mut nb), Some(n) if &nb[..n] == ME)
}

pub fn register(f: fn(&'static str, fn())) {
    f("sleepwake", crate::arch::sleepwake::selftest);
    f("compnodraw", nodraw_selftest);
    #[cfg(feature = "unafs")]
    {
        f("logoutdisk", logoutdisk_selftest);
        f("ticketwait", crate::fs::ticketwit::ticketwait);
        f("ticketrace", crate::fs::ticketwit::ticketrace);
    }
}

/// `tests logoutdisk` (LEDGER SR11051): a UnaFS disk that is not the system's is open to the person who is signed in. After Log Out nobody has it, not
/// even by asking again, for three seconds; after the next sign-in it is there again. `old=` is the fault, made on purpose in the same Log Out.
/// `:: SIGNOUTGAP: disk=<handle> old=<open|closed> now=<open|closed> later=<open|closed> back=<0|1> signed_in=<0|1> -> PASS|FAIL|NOT RUN ::`
#[cfg(feature = "unafs")]
pub fn logoutdisk_selftest() {
    use crate::fs::sysdisk::gap;
    let Some(h) = gap::read_then_open() else {
        serial_println!(":: SIGNOUTGAP: disk=none -> NOT RUN :: reason=no-mounted-disk-that-is-not-the-system's ::");
        return;
    };
    if !me() || !users::verify(ME, PW) || lock::active() || login::is_open() {
        serial_println!(":: SIGNOUTGAP: disk={:?} -> SKIP reason=not-the-test-account ::", h);
        return;
    }
    gap::ON.store(true, Release);
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    let up = until(5000, login::is_open);
    let mut later = false;
    for _ in 0..30 {
        later |= gap::read_then_open().is_some();
        sleep_ms(100);
    }
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = until(30_000, || me() && !login::is_open());
    let back = until(10_000, || gap::read_then_open() == Some(h));
    let (old, now) = gap::seen();
    let w = |open: bool| if open { "open" } else { "closed" };
    let pass = up && old && !now && !later && signed && back;
    serial_println!(
        ":: SIGNOUTGAP: disk={:?} old={} now={} later={} back={} signed_in={} -> {} ::",
        h, w(old), w(now), w(later), back as u8, signed as u8, if pass { "PASS" } else { "FAIL" }
    );
}

/// `tests compnodraw` (LEDGER SR11066): in an idle shell window every key's timing ends, soon: ten bursts of four keys that are drawn together, and ten
/// Ctrl-Bs, which the line editor has no use for: they draw nothing and are counted apart.
/// `:: COMPNODRAW: burst=10/10 empty=10/10 nodraw=<n> longest_ms=<n> -> PASS|FAIL ::`
pub fn nodraw_selftest() {
    use crate::video::lag::{key_waits, nodraw};
    let ended = |longest: &mut u64| {
        let t0 = crate::arch::ms();
        let ok = until(1000, || !key_waits());
        *longest = (*longest).max(crate::arch::ms() - t0);
        ok as u32
    };
    let (mut burst, mut empty, mut longest) = (0, 0, 0);
    typed(b"\x15"); // Ctrl-U: whatever the test before left on the line
    until(3000, || !key_waits());
    for _ in 0..10 {
        for _ in 0..4 {
            crate::pal::push_event(crate::pal::Event::Key(b'z'));
        }
        sleep_ms(20); // the first is on its way
        burst += ended(&mut longest);
        typed(&[8; 4]);
        until(3000, || !key_waits());
    }
    typed(b"\x15");
    until(3000, || !key_waits());
    let n = nodraw();
    for _ in 0..10 {
        typed(b"\x02"); // Ctrl-B: the line editor has no use for it (Backspace on an empty line is drawn again)
        empty += ended(&mut longest);
    }
    let n = nodraw() - n;
    let pass = burst == 10 && empty == 10 && n == 10;
    serial_println!(":: COMPNODRAW: burst={}/10 empty={}/10 nodraw={} longest_ms={} -> {} ::", burst, empty, n, longest, if pass { "PASS" } else { "FAIL" });
}
