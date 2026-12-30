// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — fs-core (self-test)
//!
//! LISTBUSY (LEDGER SR10792) — `tests listbusy`: a listing made for a person asks about every entry, and the disk may be busy at
//! one of them. The listing is then whole or it answers busy; it never comes back with that name missing (rustc listed its own
//! library folder so and said `can't find crate for std`). Both doors: the whole listing and the ring-3 window.

use crate::fs::vfs::{inject, inject_clear, is_busy, VfsError};

const NAMES: [&str; 4] = ["a.txt", "b.txt", "c.txt", "d.txt"];

/// What a listing that met a busy entry was: `Ok(n)` names, or the refusal.
fn fair(r: &Result<usize, VfsError>) -> bool {
    match r {
        Ok(n) => *n == NAMES.len(),
        Err(e) => is_busy(e),
    }
}

/// The listing a Linux program gets while one entry is busy three times: its names, and how many entries were asked about. An
/// entry that answered is not asked again (SR10808). `None` = no such programs on this kernel.
fn program(_dir: &str, _who: &str, _busy: &str) -> Option<(usize, u32)> {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        use crate::arch::linuxabi::{names, sys};
        use core::sync::atomic::Ordering::Relaxed;
        names::forget();
        let before = sys::ASKS.load(Relaxed);
        inject(_busy, 3);
        let n = sys::list_dir(_dir, _who).map_or(0, |v| v.iter().filter(|(e, _)| NAMES.contains(&e.as_str())).count());
        inject_clear();
        return Some((n, sys::ASKS.load(Relaxed) - before));
    }
    #[allow(unreachable_code)]
    None
}

/// `:: LISTBUSY: names=4 list=<n|refusal> window=<n|refusal> program=<(n, asks)> cleared=4 -> PASS|FAIL|SKIP ::`
pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let Some((who, home)) = crate::fs::pathauth::session_principal().zip(crate::prefs::home()) else {
        serial_println!(":: LISTBUSY: -> SKIP reason=nobody-signed-in ::");
        return;
    };
    let mut fx = match crate::fs::fixture::Fx::open_as(&mt, &home, "LISTBUSY", &who) {
        Ok(fx) => fx,
        Err(why) => {
            serial_println!(":: LISTBUSY: -> SKIP reason={} ::", why);
            return;
        }
    };
    let made = NAMES.iter().filter(|n| fx.file(&mt, n, b"x").is_some()).count();
    let dir = alloc::string::String::from(fx.dir());
    let list = || mt.list_as(&dir, &who).map(|v| v.iter().filter(|e| NAMES.contains(&e.name.as_str())).count());
    let window = || mt.list_window_as(&dir, &who, 0, 4096).map(|b| b.split(|c| *c == b'\n').filter(|l| NAMES.iter().any(|n| n.as_bytes() == *l)).count());
    let busy = fx.at(NAMES[1]);
    inject(&busy, 1);
    let one = list();
    inject(&busy, 1);
    let two = window();
    inject_clear();
    let three = program(&dir, &who, &busy);
    let clear = (list(), window());
    let _ = fx.close(&mt);
    let whole = clear.0 == Ok(NAMES.len()) && clear.1 == Ok(NAMES.len());
    let pass = made == NAMES.len() && whole && fair(&one) && fair(&two) && three.is_none_or(|t| t == (NAMES.len(), NAMES.len() as u32));
    serial_println!(":: LISTBUSY: names={} list={:?} window={:?} program={:?} cleared={:?} -> {} ::", made, one, two, three, clear, if pass { "PASS" } else { "FAIL" });
}
