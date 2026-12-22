// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LNXZEROPAGE (LEDGER SR10336) — the file reads of a page fill (`vm::AddrSpace::populate`), in one place, and the write-back
//! of a mapped file's changed pages, so the witness can make them answer busy or fail; and `tests filewait`, which does.

use crate::fs::openobj::{self, ObjRef};
use crate::fs::diskwait::{run_in, Wait};
use crate::fs::vfs::{is_busy, VfsError};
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

/// Why a changed page did not reach its file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    Busy,
    /// The disk's own error, or no room: another try may land.
    Disk,
    /// No try can land: the file, its disk or the right to change it is gone, or the volume is read-only until it is
    /// checked.
    Gone,
}

impl Miss {
    pub fn of(pin: &ObjRef, e: &VfsError) -> Miss {
        let _ = pin;
        #[cfg(feature = "unafs")]
        if matches!(pin.key, openobj::ObjKey::Native(_)) && crate::fs::unafs::writes_latched() {
            return Miss::Gone;
        }
        match e {
            VfsError::Backend("gone") => Miss::Gone,
            VfsError::Backend(_) if is_busy(e) => Miss::Busy,
            VfsError::Backend(_) => Miss::Disk,
            _ => Miss::Gone,
        }
    }
}

/// A mapped file's size, for the write-back of its changed pages.
pub fn home_stat(pin: &ObjRef, w: Option<&mut Wait>) -> Result<u64, VfsError> {
    run_in(w, || openobj::stat_obj(pin)).map(|(_, size, _)| size)
}

/// One changed page to its file, all of it.
pub fn home_write(pin: &ObjRef, off: u64, bytes: &[u8], mut w: Option<&mut Wait>) -> Result<(), Miss> {
    let mut done = 0usize;
    while done < bytes.len() {
        let r = run_in(w.as_deref_mut(), || {
            #[cfg(feature = "witness")]
            if let Some(e) = wit::refuse_home() {
                return Err(e);
            }
            openobj::write_obj(pin, off + done as u64, &bytes[done..])
        });
        match r {
            Ok(0) => return Err(Miss::Disk),
            Ok(n) => done += n,
            Err(e) => return Err(Miss::of(pin, &e)),
        }
    }
    Ok(())
}

#[cfg(feature = "witness")]
pub use wit::{deny_homes, refuse_homes, selftest};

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

    /// Page write-backs still to answer busy; whether every one fails.
    static HOME_BUSY: AtomicU64 = AtomicU64::new(0);
    static HOME_BROKEN: AtomicBool = AtomicBool::new(false);
    static HOME_DENIED: AtomicBool = AtomicBool::new(false);

    pub fn refuse_home() -> Option<VfsError> {
        if HOME_DENIED.load(Ordering::Acquire) {
            return Some(VfsError::Denied);
        }
        if HOME_BROKEN.load(Ordering::Acquire) {
            return Some(VfsError::Backend("unafs-write"));
        }
        HOME_BUSY.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok().then_some(VfsError::Backend("busy"))
    }

    /// Every page write-back answers that the right to change the file is gone.
    pub fn deny_homes(on: bool) {
        HOME_DENIED.store(on, Ordering::Release);
    }

    /// The next `busy` page write-backs answer busy; `broken` = every one fails. Returns the busy answers still to give.
    pub fn refuse_homes(busy: u64, broken: bool) -> u64 {
        HOME_BROKEN.store(broken, Ordering::Release);
        HOME_BUSY.swap(busy, Ordering::AcqRel)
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
