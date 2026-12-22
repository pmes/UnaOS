// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LNXZEROPAGE (LEDGER SR10336) — the file reads of a page fill (`vm::AddrSpace::populate`), in one place, so the witness
//! can make them answer busy or fail; and `tests filewait`, which does.

use crate::fs::openobj::{self, ObjRef};
use crate::fs::vfs::VfsError;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Programs ended because a page could not be read.
pub static ENDED: AtomicU64 = AtomicU64::new(0);

pub fn stat_page(pin: &ObjRef) -> Result<(bool, u64, Option<u64>), VfsError> {
    openobj::stat_obj(pin)
}

pub fn read_page(pin: &ObjRef, off: u64, len: usize) -> Result<Vec<u8>, VfsError> {
    #[cfg(feature = "witness")]
    if let Some(e) = wit::refuse() {
        return Err(e);
    }
    openobj::read_obj(pin, off, len)
}

#[cfg(feature = "witness")]
pub use wit::selftest;

#[cfg(feature = "witness")]
mod wit {
    use super::ENDED;
    use crate::fs::vfs::VfsError;
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    /// Page reads still to answer busy; whether every page read fails; the refusals given.
    static BUSY: AtomicU64 = AtomicU64::new(0);
    static BROKEN: AtomicBool = AtomicBool::new(false);
    static GIVEN: AtomicU64 = AtomicU64::new(0);

    pub fn refuse() -> Option<VfsError> {
        if BROKEN.load(Ordering::Acquire) {
            GIVEN.fetch_add(1, Ordering::Relaxed);
            return Some(VfsError::Backend("unafs-read"));
        }
        if BUSY.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok() {
            GIVEN.fetch_add(1, Ordering::Relaxed);
            return Some(VfsError::Backend("busy"));
        }
        None
    }

    /// `/apps/PROBE.LNX echo pagefill` twice: with its first 25 page reads answered busy (it waits and prints its word),
    /// and with every page read failing (it ends by SIGBUS at a page of its own, having run no byte that is not its own).
    /// `:: LNXZEROPAGE: busy=25 exit=0 said=true | broken=1 ended=1 syscalls=0 at_page=true -> PASS ::`
    pub fn selftest() {
        const P: &str = "/apps/PROBE.LNX";
        let mut said = false;
        let run = |out: &mut dyn FnMut(&str)| super::super::run_path(P, &["busybox", "echo", "pagefill"], 20_000, false, out);
        GIVEN.store(0, Ordering::Relaxed);
        BUSY.store(25, Ordering::Release);
        let a = run(&mut |l| said |= l == "pagefill");
        BUSY.store(0, Ordering::Release);
        let busy = GIVEN.swap(0, Ordering::Relaxed);
        let a = match a {
            Err(e) if e.contains("-ENOENT") => {
                serial_println!(":: LNXZEROPAGE: SKIP reason=fixture-not-staged path={} ::", P);
                return;
            }
            Ok(r) => r.exit,
            Err(e) => e,
        };
        let e0 = ENDED.load(Ordering::Relaxed);
        BROKEN.store(true, Ordering::Release);
        let b = run(&mut |_| {});
        BROKEN.store(false, Ordering::Release);
        let broken = GIVEN.load(Ordering::Relaxed);
        let ended = ENDED.load(Ordering::Relaxed) - e0;
        let (nsys, at) = match b {
            // the fault is the program's own first page (its text), never address 0
            Ok(r) => (r.nsys, r.exit.starts_with("FAULT(vec=14 cr2=0x4")),
            Err(_) => (u64::MAX, false),
        };
        let ok = busy == 25 && a == "0" && said && broken == 1 && ended == 1 && nsys == 0 && at;
        serial_println!(
            ":: LNXZEROPAGE: busy={} exit={} said={} | broken={} ended={} syscalls={} at_page={} -> {} ::",
            busy, a, said, broken, ended, nsys, at, if ok { "PASS" } else { "FAIL" }
        );
    }
}
