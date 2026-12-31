// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core (the one name for "is it on the disk?")
//!
//! DISKFLUSH (LEDGER SR10842). [`run`] is what `fsync`, `fdatasync`, `sync`, `syncfs` and an `O_SYNC` write call (docs/dev/
//! QUEUE.md FSYNCFLUSH), and what anything else calls that must know its bytes will be there after the power goes.
//!
//! The contract:
//! * It covers every write that had ANSWERED before the call, by any program, on the disk named. A caller that holds pages
//!   of its own (a shared mapping) writes them first.
//! * The size and first cluster a FAT holds back for a file that grew are written first, then the disk's own flush is sent
//!   (ATA FLUSH CACHE EXT, NVMe Flush) and waited for.
//! * `Ok(Reached::Medium)`: it is on the medium. `Ok(Reached::Sent)`: every write reached the disk and the disk did not say
//!   that it left its cache (a USB stick, an Orin's SD card: neither is asked yet). Never read `Sent` as `Medium`.
//! * `Err(Failed::Busy)`: another program has the disk, NOTHING was asked of it; ask again for as long as the caller may wait.
//!   `Err(Failed::Io)`: the disk refused, or it did not answer and is being recovered: what was written since the last flush
//!   that answered may be gone. Asking again does not bring it back, so the error goes to the program.
//! * FLUSHDOUBT (SR10861): a disk that was reset with unflushed writes in it answers the next flush Ok, with those writes gone.
//!   [`run_since`] takes the caller's own mark ([`mark`], read when the file was opened) and gives `Io` once for each mark, so
//!   every program that has the file open hears of it. [`run`] has one mark for the machine: the first caller hears of it.
//! * It may take 30 s (`diskcmd::FLUSH_MS`), on a disk in trouble 48 s (`HELD_MS`). Call it from a task, with interrupts on and no lock held.

use crate::drivers::block::{self, Barrier, BlockError, BlockHandle};
use crate::fs::fat::{self, BlockSource};

/// Which disk.
#[derive(Clone, Copy)]
pub enum Which {
    /// The one `/` is on.
    Root,
    /// The one under a FAT volume (`ObjKey::Fat`'s `source`).
    Of(BlockSource),
    /// Every disk that is there: all are asked, and the first failure is the answer.
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reached {
    Medium,
    Sent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failed {
    Busy,
    Io,
    /// No such disk (any more).
    Gone,
}

fn one(h: BlockHandle) -> Result<Reached, Failed> {
    match block::barrier(h) {
        Ok(Barrier::Durable) => Ok(Reached::Medium),
        Ok(Barrier::IssueOrderOnly) => Ok(Reached::Sent),
        Err(BlockError::Busy) => Err(Failed::Busy),
        Err(BlockError::NotReady) => Err(Failed::Gone),
        Err(_) => Err(Failed::Io),
    }
}

fn of(src: BlockSource) -> Result<Reached, Failed> {
    match fat::settle_dirent(src) {
        Ok(()) => {}
        Err(fat::FatError::Busy) => return Err(Failed::Busy),
        Err(_) => return Err(Failed::Io),
    }
    if matches!(src, BlockSource::UsbN(n) if !block::usb_disk_present(n as usize)) {
        return Err(Failed::Gone); // the USB handle speaks for the first stick only
    }
    one(fat::handle_of(src))
}

#[cfg(feature = "unafs")]
fn root() -> Option<BlockHandle> {
    crate::fs::unafs::mount_bound_handle()
}
#[cfg(not(feature = "unafs"))]
fn root() -> Option<BlockHandle> {
    None
}

/// How often the disk(s) of `which` were reset with unflushed writes, so far.
pub fn mark(which: Which) -> u32 {
    let of = |s: BlockSource| block::losses(fat::handle_of(s));
    match which {
        Which::Root => root().map_or(0, block::losses),
        Which::Of(src) => of(src),
        Which::All => fat::live_sources().into_iter().map(of).chain(root().map(block::losses)).fold(0, u32::wrapping_add),
    }
}

/// [`run`] for a caller that has kept its own [`mark`] since before its writes. It is moved when the answer says so.
pub fn run_since(which: Which, seen: &mut u32) -> Result<Reached, Failed> {
    let r = ask(which);
    let now = mark(which);
    if r != Err(Failed::Busy) && now != *seen {
        *seen = now;
        return Err(Failed::Io);
    }
    r
}

pub fn run(which: Which) -> Result<Reached, Failed> {
    use core::sync::atomic::{AtomicU32, Ordering::{Acquire, Release}};
    /// The root, a FAT volume's disk (by its slot), all.
    static SEEN: [AtomicU32; 34] = [const { AtomicU32::new(0) }; 34];
    let cell = &SEEN[match which {
        Which::Root => 0,
        Which::Of(src) => 1 + fat::replace::slot_of(src).min(31),
        Which::All => 33,
    }];
    let mut seen = cell.load(Acquire);
    let r = run_since(which, &mut seen);
    cell.store(seen, Release);
    r
}

fn ask(which: Which) -> Result<Reached, Failed> {
    match which {
        Which::Root => one(root().ok_or(Failed::Gone)?),
        Which::Of(src) => of(src),
        Which::All => {
            let mut said = Ok(Reached::Medium);
            let all = fat::live_sources().into_iter().map(of).chain(root().map(one));
            for r in all {
                said = match (said, r) {
                    (Err(e), _) => Err(e),
                    (s, Err(Failed::Gone)) => s, // a slot of the list with no disk in it
                    (_, Err(e)) => Err(e),
                    (Ok(Reached::Sent), Ok(_)) | (Ok(_), Ok(Reached::Sent)) => Ok(Reached::Sent),
                    (s, Ok(Reached::Medium)) => s,
                };
            }
            said
        }
    }
}

// ───────────────────────────────────────────── `tests diskflush` ─────────────────────────────────────────────

/// Each SSD here is asked for a flush through [`run`]: the driver's own count of flushes that completed must move by one; a
/// flush whose completion never comes must be an error; UnaFS must send one for a save. A USB stick must answer `Sent`.
#[cfg(all(feature = "witness", target_arch = "x86_64"))]
pub fn selftest() {
    #[cfg(any(feature = "ahciroot", feature = "nvme"))]
    use crate::drivers::diskcmd::inject;
    let mut out = alloc::string::String::new();
    let mut pass = true;
    let mut note = |name: &str, ok: bool| {
        out.push_str(&alloc::format!(" {}={}", name, if ok { "ok" } else { "FAIL" }));
        pass &= ok;
    };
    let mut ssd = 0;
    // The tests before this one may have reset a disk: its callers have then heard of it.
    for w in fat::live_sources().into_iter().map(Which::Of).chain([Which::Root, Which::All]) {
        let _ = run(w);
    }
    let mut seen = mark(Which::All).wrapping_sub(1);
    let told = run_since(Which::All, &mut seen) == Err(Failed::Io) && run_since(Which::All, &mut seen).is_ok();
    note("loss_told_once", told);
    #[cfg(any(feature = "ahciroot", feature = "nvme"))]
    for src in fat::live_sources() {
        let name = match src {
            #[cfg(feature = "ahciroot")]
            BlockSource::Ahci(_) => "ahci",
            #[cfg(feature = "nvme")]
            BlockSource::Nvme if block::nvme_info().is_some() => "nvme",
            _ => continue,
        };
        ssd += 1;
        let n0 = block::flushes_done();
        let reached = run(Which::Of(src));
        let n1 = block::flushes_done();
        note(name, reached == Ok(Reached::Medium) && n1 > n0);
        let lost = inject::miss(2, false, || run(Which::Of(src)));
        note("lost_is_error", lost == Err(Failed::Io));
        note("after", run(Which::Of(src)) == Ok(Reached::Medium));
    }
    #[cfg(all(feature = "unafs", any(feature = "ahciroot", feature = "nvme")))]
    match root() {
        #[cfg(feature = "ahciroot")]
        Some(BlockHandle::Ahci { .. }) => note("root", run(Which::Root) == Ok(Reached::Medium)),
        #[cfg(feature = "nvme")]
        Some(BlockHandle::Nvme) => note("root", run(Which::Root) == Ok(Reached::Medium)),
        _ => {}
    }
    let usb = block::usb_disk_present(0);
    if usb {
        note("usb_not_confirmed", run(Which::Of(BlockSource::Usb)) == Ok(Reached::Sent));
        note("all_not_confirmed", run(Which::All) == Ok(Reached::Sent));
    } else {
        note("all", run(Which::All).is_ok());
    }
    if ssd == 0 && !usb {
        serial_println!(":: DISKFLUSH: -> SKIP reason=no-disk ::");
        return;
    }
    serial_println!(":: DISKFLUSH: ssd={} usb={}{} -> {} ::", ssd, usb as u8, out, if pass { "PASS" } else { "FAIL" });
}

/// `tests ejectsaid` (EJECTSAID, SR10843): the first stick is ejected twice, put back each time: with nothing written, and after a
/// write. The second may say `safe` only when the block layer has a real flush for USB; else `unconfirmed`, and the sentence does not
/// tell the person to remove it. `:: EJECTSAID: unwritten=safe written=unconfirmed told=ok back=ok -> PASS ::`
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub fn eject_selftest() {
    use crate::drivers::block::{barrier, publish_usb_geometry_lun, unpublish_usb_geometry, usb_disk, usb_publish_gen, Barrier, BlockHandle};
    use crate::fs::removable::{as_if_written, eject, ejected_says, mark_leg, mounted_names, service, unplug_target, Kept};
    service();
    let Some((name, disk)) = unplug_target().and_then(|(n, ix)| Some((n, usb_disk(ix)?))) else {
        serial_println!(":: EJECTSAID: -> SKIP reason=no-removable-fat-volume ::");
        return;
    };
    let mut back = true;
    let mut again = |written: bool| {
        if written {
            as_if_written(&name);
        }
        let kept = eject(&name);
        unpublish_usb_geometry(disk.info.slot_id, usb_publish_gen());
        service();
        publish_usb_geometry_lun(disk.info, disk.lun);
        let t = crate::arch::ms();
        while !mounted_names().iter().any(|n| *n == name) && crate::arch::ms() < t + 5_000 {
            service();
            crate::arch::sched::yield_now();
        }
        back &= mounted_names().iter().any(|n| *n == name);
        kept
    };
    let (dirty_mark, part_way) = mark_leg(&name);
    let unwritten = again(false);
    let written = again(true);
    let real = matches!(barrier(BlockHandle::Usb), Ok(Barrier::Durable));
    let want = if real { Kept::Safe } else { Kept::Unconfirmed };
    let told = written.is_some_and(|k| ejected_says(&name, k).contains("You can remove it") == (k == Kept::Safe));
    let pass = unwritten == Some(Kept::Safe) && written == Some(want) && told && back && dirty_mark != Some(false) && part_way;
    serial_println!(
        ":: EJECTSAID: unwritten={} written={} told={} back={} unread_mark={} part_way={} -> {} ::",
        unwritten.map_or("gone", |k| k.word()), written.map_or("gone", |k| k.word()),
        if told { "ok" } else { "FAIL" }, if back { "ok" } else { "FAIL" },
        match dirty_mark { Some(true) => "dirtied", Some(false) => "FAIL", None => "skip(nobody-signed-in)" }, if part_way { "owed" } else { "FAIL" }, if pass { "PASS" } else { "FAIL" }
    );
}
