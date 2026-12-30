// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10800) — what a Linux program finds under a name that is no file's, and the two things about a file no
//! volume here keeps.
//!
//! * `/dev/null` (reads end, writes vanish) and `/dev/zero`: std opens the first for every program started with no stdin.
//!   `/dev/urandom` only on a machine whose generator is seeded by the processor's own (`rand.rs`: rdseed, rdrand); where it has
//!   only timing to draw from the name is absent, and a program asks `getrandom` or says so. Nothing else is under `/dev`,
//!   and no program changes a name there.
//! * The execute bit: shown for a file that begins with an ELF header or `#!`, and `execve` and `access` go by the same answer
//!   (SR10881). A file named as text, a source, an object or a library archive is not opened to be asked: it has none.
//! * The two clocks: `CLOCK_REALTIME` and its kin read the kernel's wall clock (`clock.rs`: the RTC at boot, then SNTP), the
//!   clock file stamps are written by; every other clock is the time since boot. With no wall clock set, both are that.

use super::sys;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq)]
pub enum Dev {
    Null,
    Zero,
    Random,
}

/// The device at `path`, if it is one of ours.
pub fn at(path: &str) -> Option<Dev> {
    match path {
        "/dev/null" => Some(Dev::Null),
        "/dev/zero" => Some(Dev::Zero),
        "/dev/urandom" => {
            let mut b = [0u8; 1]; // the generator says its source once it has been asked
            let hardware = matches!(crate::rand::drbg_fill(&mut b), "rdseed" | "rdrand" | "rndr");
            hardware.then_some(Dev::Random)
        }
        _ => None,
    }
}

/// `/dev` and every name under it are the kernel's: no program makes, renames, replaces or removes one, whoever it runs as
/// (SR10807; a compiler told to write to `/dev/null` renames its finished file over the name).
pub fn ours(path: &str) -> bool {
    path == "/dev" || path.starts_with("/dev/")
}

pub fn read(d: Dev, n: usize) -> Vec<u8> {
    let mut v = alloc::vec![0u8; if d == Dev::Null { 0 } else { n.min(64 << 10) }];
    if d == Dev::Random {
        crate::rand::drbg_fill(&mut v);
    }
    v
}

/// `st_mode` of the name `path`, a folder or not, as `who` sees it.
pub fn mode(path: &str, dir: bool, who: &str) -> u32 {
    if at(path).is_some() {
        0o020666
    } else if dir {
        0o040755
    } else if runs(path, who) {
        0o100755
    } else {
        0o100644
    }
}

/// Would `execve` run the file? By its first bytes, asked once while the volume is unchanged.
fn runs(path: &str, who: &str) -> bool {
    let leaf = path.rsplit('/').next().unwrap_or("");
    let named = match leaf.rsplit_once('.') {
        None => true,
        Some((stem, ext)) => !stem.is_empty() && !["rs", "rlib", "rmeta", "o", "a", "d", "h", "c", "toml", "lock", "json", "txt", "md"].iter().any(|e| ext.eq_ignore_ascii_case(e)),
    };
    named && super::names::runs(path, who, || {
        let pin = sys::pin(|| crate::fs::openobj::open_obj(path, true, false, who)).ok()?;
        let head = sys::pin(|| crate::fs::openobj::read_obj(&pin, 0, 4)).ok()?;
        Some(head.starts_with(b"\x7fELF") || head.starts_with(b"#!"))
    })
}

/// Wall clock minus time since boot, ms, latched so that the wall clock never steps back by a fraction of a second.
static AHEAD: AtomicI64 = AtomicI64::new(0);

/// `tests keptpages`: the clock as one whose lock another task holds.
#[cfg(feature = "witness")]
pub static HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn ahead() -> i64 {
    #[cfg(feature = "witness")]
    if HELD.load(Relaxed) {
        return AHEAD.load(Relaxed);
    }
    let Some(unix) = crate::clock::try_unix_now() else { return AHEAD.load(Relaxed) };
    // `unix` is whole seconds: this is short of the truth by less than one, so the largest seen is the nearest.
    let seen = (unix * 1000) as i64 - crate::arch::ms() as i64;
    let old = AHEAD.load(Relaxed);
    if seen > old || old - seen > 1500 {
        AHEAD.store(seen, Relaxed); // the second case: the clock was set back
        return seen;
    }
    old
}

/// Is `clock` one of the wall clocks (REALTIME, REALTIME_COARSE, REALTIME_ALARM, TAI)?
fn wall(clock: u64) -> bool {
    matches!(clock, 0 | 5 | 8 | 11)
}

/// `clock` now, ms.
pub fn now_ms(clock: u64) -> u64 {
    let up = crate::arch::ms();
    if wall(clock) { (up as i64 + ahead()).max(0) as u64 } else { up }
}

/// The time since boot at which the wall clock reads `ms`.
pub fn up_of_wall(ms: u64) -> u64 {
    (ms as i64).saturating_sub(ahead()).max(0) as u64
}
