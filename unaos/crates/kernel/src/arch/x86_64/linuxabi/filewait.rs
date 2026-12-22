// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LNXZEROPAGE (LEDGER SR10336) — the file reads of a page fill (`vm::AddrSpace::populate`), in one place, so the witness
//! can make them answer busy or fail; and `tests filewait`, which does.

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

/// A mapped file's size, for the write-back of its changed pages.
pub fn home_stat(pin: &ObjRef, w: Option<&mut Wait>) -> Result<u64, VfsError> {
    run_in(w, || openobj::stat_obj(pin)).map(|(_, size, _)| size)
}

/// One changed page to its file, all of it. `Err(true)` = the disk is busy, `Err(false)` = it refused.
pub fn home_write(pin: &ObjRef, off: u64, bytes: &[u8], mut w: Option<&mut Wait>) -> Result<(), bool> {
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
            Ok(0) => return Err(false),
            Ok(n) => done += n,
            Err(e) => return Err(is_busy(&e)),
        }
    }
    Ok(())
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

    /// Page write-backs still to answer busy; whether every one fails.
    static HOME_BUSY: AtomicU64 = AtomicU64::new(0);
    static HOME_BROKEN: AtomicBool = AtomicBool::new(false);

    pub fn refuse_home() -> Option<VfsError> {
        if HOME_BROKEN.load(Ordering::Acquire) {
            return Some(VfsError::Backend("unafs-write"));
        }
        HOME_BUSY.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok().then_some(VfsError::Backend("busy"))
    }

    pub fn selftest() {
        pages();
        homes();
    }

    /// Changed pages of a mapped file (MAP_SHARED) while the disk refuses them: `munmap` and `madvise(DONTNEED)` answer
    /// -EIO and keep the pages; a busy disk is waited for; a process's end asks once a pass and keeps them meanwhile.
    /// `:: MAPHOME: refused munmap=-5 madvise=-5 kept=3 | end_busy=true kept=3 | busy=25 munmap=0 left=0 saved=true -> PASS ::`
    fn homes() {
        use super::super::{selfbuild, vm, AddrSpace, LinuxProc, BRK_BASE, CANON_MAX, MMAP_BASE, PAGE};
        const N: usize = 3;
        if let Err(why) = selfbuild::fx_begin("MAPHOME") {
            serial_println!(":: MAPHOME: SKIP reason={} ::", why);
            return;
        }
        let who = super::super::sys::who();
        let path = crate::shell::vfs_path(&alloc::format!("{}maphome.tmp", selfbuild::fx_prefix()));
        let t = crate::shell::vfs_mount_table();
        let len = N * PAGE as usize;
        let made = t.put_file(&path, &alloc::vec![b'a'; len], &who).and_then(|_| crate::fs::openobj::open_obj(&path, true, true, &who));
        let pin = match made {
            Ok(p) => p,
            Err(e) => {
                serial_println!(":: MAPHOME: open={:?} -> FAIL ::", e);
                selfbuild::fx_end();
                return;
            }
        };
        let mut asp = AddrSpace::new();
        asp.vm.who = who.clone();
        let end = MMAP_BASE + len as u64;
        asp.vm.insert(vm::Vma { start: MMAP_BASE, end, r: true, w: true, x: false, shared: true, file: Some(pin.clone()), foff: 0 });
        let mut backed = 0;
        for i in 0..N as u64 {
            if let Ok((f, _)) = asp.populate_wait(MMAP_BASE + i * PAGE, true) {
                unsafe { core::ptr::write_bytes((f & super::super::ADDR) as *mut u8, b'b', PAGE as usize) };
                asp.mark_dirty(MMAP_BASE + i * PAGE);
                backed += 1;
            }
        }
        let mut p = LinuxProc {
            asp,
            brk: BRK_BASE,
            brk_mapped: BRK_BASE,
            mmap_next: MMAP_BASE,
            fds: alloc::vec::Vec::new(),
            fs_base: 0,
            cwd: alloc::string::String::from("/"),
            umask: 0o022,
            sleep_until: None,
            exe: alloc::string::String::new(),
            principal: who.clone(),
            exe_obj: None,
        };
        let kept = |p: &LinuxProc| p.asp.leaf_range(MMAP_BASE, end).len();
        HOME_BROKEN.store(true, Ordering::Release);
        let m1 = vm::munmap(&mut p, MMAP_BASE, len as u64);
        let a1 = vm::madvise(&mut p, MMAP_BASE, len as u64, 4);
        HOME_BROKEN.store(false, Ordering::Release);
        let k1 = kept(&p);
        HOME_BUSY.store(N as u64, Ordering::Release);
        let end_busy = matches!(p.asp.writeback(0, CANON_MAX, None), vm::Home::Busy(..));
        let k2 = kept(&p);
        HOME_BUSY.store(25, Ordering::Release);
        let m2 = vm::munmap(&mut p, MMAP_BASE, len as u64);
        let left_busy = HOME_BUSY.swap(0, Ordering::AcqRel);
        let left = kept(&p);
        let saved = crate::fs::diskwait::run(|| crate::fs::openobj::read_obj(&pin, 0, len)).is_ok_and(|b| b.len() == len && b.iter().all(|c| *c == b'b'));
        p.asp.free_frames();
        drop(p);
        drop(pin);
        selfbuild::fx_end();
        let ok = backed == N && m1 == -5 && a1 == -5 && k1 == N && end_busy && k2 == N && left_busy == 0 && m2 == 0 && left == 0 && saved;
        serial_println!(
            ":: MAPHOME: refused munmap={} madvise={} kept={} | end_busy={} kept={} | busy={} munmap={} left={} saved={} -> {} ::",
            m1, a1, k1, end_busy, k2, 25 - left_busy, m2, left, saved, if ok { "PASS" } else { "FAIL" }
        );
    }

    /// `/apps/PROBE.LNX echo pagefill` twice: with its first 25 page reads answered busy (it waits and prints its word),
    /// and with every page read failing (it ends by SIGBUS at a page of its own, having run no byte that is not its own).
    /// `:: LNXZEROPAGE: busy=25 exit=0 said=true | broken=1 ended=1 syscalls=0 at_page=true -> PASS ::`
    fn pages() {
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
