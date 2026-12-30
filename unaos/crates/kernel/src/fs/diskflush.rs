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
//! * It may take 30 s (`diskcmd::bound_ms`). Call it from a task, with interrupts on and no lock held.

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

pub fn run(which: Which) -> Result<Reached, Failed> {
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
