// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Amber Bytes — shared-core
//!
//! SELFINSTALL2 M2 (rmbp-ledger B310, ROADMAP SH-3): the UnaFS leg of `install ssd --write` — the
//! card's p2 (the UnaFS system volume UNAFSX86 laid) is mirrored onto the SSD's p2 by a SECTOR COPY of
//! the volume span described by an `amber_core::ClonePlan`, then the copy is mounted through the write
//! grant and checked with the unafs crate's own `fsck` (no_std, the same pass `tools/unafs fsck` runs).
//!
//! The partition arithmetic, the clone plan and its ETA live in the shared core (`amber_core`); this
//! file is only the kernel's I/O for them: reading the running volume through the very
//! `SdSectorDevice` the live mount reads through, and writing through the caller's granted
//! `InstallTarget`.
//!
//! CONSISTENCY OF A LIVE COPY. The source is the mounted root and the system saves to it while the copy runs (it does so by
//! itself about once a minute). `fs::copywatch` has what was written meanwhile copied again until nothing is left, so the copy is
//! the volume at one instant. Only a volume written faster than it is copied FAILS the clone; it is never reported as a mirror.

use super::{InstallError, InstallTarget};
use crate::drivers::block;
use crate::fs::readback::Sent;
use crate::fs::unafs as kunafs;
use ::unafs::VolumeKey;
use ::unafs::adapter::{BlockAdapter, PartitionSpan, SectorDevice, SectorError};
use amber_core::ClonePlan;
use alloc::format;

/// The running system's UnaFS volume: the disk the live mount rides and the span on it.
#[derive(Clone, Copy)]
pub struct Source {
    pub handle: block::BlockHandle,
    pub span: PartitionSpan,
}

impl Source {
    /// The volume's extent in 512-byte sectors (whole 4 KiB blocks).
    pub fn sectors(&self) -> u64 {
        self.span.block_count * 8
    }
    pub fn is_ahci(&self) -> bool {
        matches!(self.handle, block::BlockHandle::Ahci { .. })
    }
}

/// Short wire name of a handle (`sdhc`, `usb`, `ahci`, `global`).
pub fn handle_name(h: block::BlockHandle) -> &'static str {
    match h {
        block::BlockHandle::Global => "global",
        block::BlockHandle::Usb => "usb",
        block::BlockHandle::Ahci { .. } => "ahci",
        #[allow(unreachable_patterns)]
        _ => "sdhc",
    }
}

/// The running UnaFS volume, if the kernel has one bound (binding it lazily if nothing has yet) and it answers.
pub fn source() -> Option<Source> {
    source_now().ok().flatten()
}

/// The lane's fault: the next question finds the volume busy.
#[cfg(feature = "witness")]
pub static DEAF: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// [`source`], and whether the system has a volume that does not answer now (`Err`): that is not "no volume".
pub fn source_now() -> Result<Option<Source>, ()> {
    let mut h = kunafs::mount_bound_handle();
    if h.is_none() {
        let _ = kunafs::bind_now();
        h = kunafs::mount_bound_handle();
    }
    let Some(handle) = h else { return if crate::fs::sysleaf::active() { Err(()) } else { Ok(None) } };
    #[cfg(feature = "witness")]
    if DEAF.swap(false, core::sync::atomic::Ordering::Relaxed) {
        return Err(());
    }
    let mut tries = 0;
    loop {
        match kunafs::locate_on(handle) {
            Ok(span) => return Ok(Some(Source { handle, span })),
            Err(_) if tries < 5 => tries += 1,
            Err(_) => return Err(()),
        }
        crate::arch::sched::sleep_ms(20 * tries);
    }
}

/// Measured read rate of the source medium in bytes/s, over `sectors` sectors from the volume start.
pub fn measure_rate(src: &Source, sectors: u64) -> Option<u64> {
    let mut dev = kunafs::SdSectorDevice::open_on(src.handle).ok()?;
    let mut buf = [0u8; 512];
    let t0 = crate::arch::ticks();
    for i in 0..sectors {
        dev.read_sector(src.span.base_lba + i, &mut buf).ok()?;
    }
    let ms = crate::arch::ticks().wrapping_sub(t0).max(1);
    Some(sectors * 512 * 1000 / ms)
}

fn fence(dev: &mut kunafs::SdSectorDevice, base: u64) -> Result<[u8; 1024], InstallError> {
    let mut f = [0u8; 1024];
    let root = base + ::unafs::root::ROOT_BLOCK * 8;
    dev.read_sector(root, &mut f[..512]).map_err(|_| InstallError::Io)?;
    dev.read_sector(root + 1, &mut f[512..]).map_err(|_| InstallError::Io)?;
    Ok(f)
}

/// Why a clone did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneError {
    /// A read or write failed (no claim about what landed).
    Io,
    /// The source was written faster than it could be copied.
    SourceMoved,
}

/// What a finished clone took.
pub struct Cloned {
    pub ms: u64,
    /// The system saved to the source meanwhile.
    pub saved: bool,
    pub rounds: usize,
    /// Sectors copied again for it.
    pub again: u64,
}

/// Execute `cp`: copy the source span onto `t` in 64-sector chunks, and again what the system wrote to it meanwhile. `said` is
/// told the sectors copied so far, between two commands: no disk is held then.
pub fn clone_span<T: InstallTarget>(t: &mut T, src: &Source, cp: &ClonePlan, said: &mut dyn FnMut(u64)) -> Result<Cloned, CloneError> {
    use crate::fs::copywatch;
    const CHUNK: u64 = 64;
    let watch = copywatch::Watch::over(cp.src_first, cp.sectors).ok_or(CloneError::Io)?;
    // A device of its own each round: its read-ahead must not hold what was there before.
    let open = || kunafs::SdSectorDevice::open_on(src.handle).map_err(|_| CloneError::Io);
    let mut dev = open()?;
    let before = fence(&mut dev, src.span.base_lba).map_err(|_| CloneError::Io)?;
    let t0 = crate::arch::ticks();
    let mut buf = alloc::vec![0u8; (CHUNK as usize) * 512];
    let mut done = 0u64;
    let mut next_report = cp.sectors / 8;
    let mut one = |dev: &mut kunafs::SdSectorDevice, s: u64, d: u64, n: u64| {
        let b = &mut buf[..(n as usize) * 512];
        let failed = |what: &str, lba: u64| {
            serial_println!("[install] unafs mirror: {} failed at lba {}", what, lba);
            CloneError::Io
        };
        // The system reads and saves on the same disk meanwhile: one refusal is not the end of the install.
        (0..5).any(|i| {
            if i > 0 { crate::arch::sched::sleep_ms(20 * i); }
            dev.read_sectors(s, b).is_ok()
        }).then_some(()).ok_or_else(|| failed("read", s))?;
        t.write_sectors(d, b).map_err(|_| failed("write", d))
    };
    for (s, d, n) in cp.chunks(CHUNK) {
        one(&mut dev, s, d, n)?;
        done += n;
        said(done);
        if done >= next_report {
            serial_println!("[install] unafs mirror {}/{} MiB", amber_core::sectors_mib(done), amber_core::sectors_mib(cp.sectors));
            next_report = next_report.saturating_add(cp.sectors / 8).max(done + 1);
        }
    }
    let (rounds, again) = copywatch::settle(&watch, |stretches| {
        let mut dev = open()?;
        for &(at, len) in stretches {
            for off in (0..len).step_by(CHUNK as usize) {
                one(&mut dev, cp.src_first + at + off, cp.dst_first + at + off, CHUNK.min(len - off))?;
            }
        }
        Ok(())
    }).map_err(|e| match e {
        copywatch::Failed::Copy(e) => e,
        copywatch::Failed::Restless => CloneError::SourceMoved,
        copywatch::Failed::NoMemory => CloneError::Io,
    })?;
    let after = fence(&mut open()?, src.span.base_lba).map_err(|_| CloneError::Io)?;
    Ok(Cloned { ms: crate::arch::ticks().wrapping_sub(t0), saved: before != after, rounds, again })
}

/// A granted `InstallTarget` seen as the unafs crate's `SectorDevice`, so the crate can mount the copy.
struct TargetSectors<'a, T: InstallTarget> {
    t: &'a mut T,
    /// Told the bytes read so far.
    said: &'a mut dyn FnMut(u64),
    read: u64,
}

impl<T: InstallTarget> SectorDevice for TargetSectors<'_, T> {
    fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        self.read_sectors(lba, buf)
    }
    fn read_sectors(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        self.t.read_sectors(lba, buf).map_err(|e| SectorError::Io(format!("install target: {e:?}")))?;
        self.read += buf.len() as u64;
        (self.said)(self.read);
        Ok(())
    }
    fn write_sector(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        self.t.write_sectors(lba, buf).map_err(|e| SectorError::Io(format!("install target: {e:?}")))
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        self.write_sector(lba, buf) // a block is one write
    }
    fn sector_count(&self) -> u64 {
        self.t.capacity_sectors()
    }
}

/// A target whose writes are noted, to be read back (SR11116).
pub struct Noting<'a, T>(pub &'a mut T, pub &'a mut Sent);

impl<T: InstallTarget> InstallTarget for Noting<'_, T> {
    fn capacity_sectors(&self) -> u64 {
        self.0.capacity_sectors()
    }
    fn id(&self) -> alloc::string::String {
        self.0.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.0.read_sectors(lba, buf)
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        if !self.1.takes(lba, buf) {
            return Err(InstallError::BadArg);
        }
        self.0.write_sectors(lba, buf)?;
        self.1.note(lba, buf);
        Ok(())
    }
}

/// An empty volume of `mib` MiB at `first_lba` on the target; its 4 KiB blocks.
pub fn format_target<T: InstallTarget>(t: &mut T, first_lba: u64, mib: u64) -> Result<u64, &'static str> {
    let span = PartitionSpan { base_lba: first_lba, block_count: mib * 256 };
    let mut quiet = |_: u64| {};
    let adapter = BlockAdapter::for_partition(TargetSectors { t, said: &mut quiet, read: 0 }, &span);
    ::unafs::UnaFS::format(adapter, mib).map(|fs| fs.superblock().block_count).map_err(|_| "UnaFS::format failed")
}

/// The volume at `first_lba` (`blocks` 4 KiB blocks) on the target, opened; the copy of a keyed root with that root's key
/// (KEYCOPY, SR11117). A copy that is keyed where the root is not, or the other way about, is not a copy.
fn open<'a, T: InstallTarget>(t: &'a mut T, first_lba: u64, blocks: u64, key: Option<&VolumeKey>, said: &'a mut dyn FnMut(u64)) -> Result<::unafs::UnaFS<BlockAdapter<TargetSectors<'a, T>>>, &'static str> {
    use ::unafs::fs::FileSystemError::KeyRequired;
    let span = PartitionSpan { base_lba: first_lba, block_count: blocks };
    let adapter = BlockAdapter::for_partition(TargetSectors { t, said, read: 0 }, &span);
    let fs = match key {
        Some(k) => ::unafs::UnaFS::mount_with_key(adapter, k),
        None => ::unafs::UnaFS::mount(adapter),
    }
    .map_err(|e| if matches!(e, KeyRequired) { "the volume is keyed, and the system does not hold its key" } else { "the volume did not mount" })?;
    if fs.key_slot().is_some() != key.is_some() {
        return Err("the system's volume is keyed and the copy is not");
    }
    Ok(fs)
}

/// Mount the copy at `first_lba` (`block_count` 4 KiB blocks) on the target and run `fsck(false)`.
/// `Ok(true)` = clean. The mount is the target's own (another disk than the live mount's), dropped here.
pub fn fsck_target<T: InstallTarget>(t: &mut T, first_lba: u64, block_count: u64, key: Option<&VolumeKey>, said: &mut dyn FnMut(u64)) -> Result<bool, &'static str> {
    let mut fs = open(t, first_lba, block_count, key, said)?;
    let r = fs.fsck(false).map_err(|_| "fsck errored")?;
    Ok(r.is_clean())
}

/// UNAFSGROW (rmbp-ledger B347) M2: grow the volume at `first_lba` on the target — inside a partition
/// span of `span_blocks` 4 KiB blocks — to `want` blocks (never below its current size: a volume
/// already that large is left as it is), through the unafs crate's own `UnaFS::grow` (the function
/// `tools/unafs grow` calls), then `fsck(false)` the result. Returns `(from, to, clean)`.
pub fn grow_target<T: InstallTarget>(t: &mut T, first_lba: u64, span_blocks: u64, want: u64, key: Option<&VolumeKey>, said: &mut dyn FnMut(u64)) -> Result<(u64, u64, bool), &'static str> {
    let mut fs = open(t, first_lba, span_blocks, key, said)?;
    let from = fs.superblock().block_count;
    let r = fs.grow(want.max(from)).map_err(|_| "the grow was refused")?;
    let clean = fs.fsck(false).map(|rep| rep.is_clean()).unwrap_or(false);
    Ok((from, r.to, clean))
}

/// Does the system's own device tell the watch what it writes? The volume's first block is written with the bytes it has, by one
/// sector and by a run, with the mount held; a read marks nothing. `:: COPYWATCHDEV: sector=1 run=1 read=0 -> PASS ::`
#[cfg(feature = "witness")]
pub fn watched_leg() {
    let Some(src) = source() else {
        serial_println!(":: COPYWATCHDEV: -> SKIP reason=no-unafs-root ::");
        return;
    };
    let at = src.span.base_lba;
    let r = kunafs::with_unafs(|_| {
        let mut dev = kunafs::SdSectorDevice::open_on(src.handle).ok()?;
        let watch = crate::fs::copywatch::Watch::over(at, 8)?;
        let mut b = alloc::vec![0u8; 4096];
        dev.read_sectors(at, &mut b).ok()?;
        let read = watch.take()?.len();
        dev.write_sector(at, &b[..512]).ok()?;
        let sector = watch.take()?.len();
        dev.write_sectors(at, &b).ok()?;
        let run = watch.take()?.len();
        dev.flush().ok()?;
        Some((sector, run, read))
    }).ok().flatten();
    let (sector, run, read) = r.unwrap_or((9, 9, 9));
    serial_println!(":: COPYWATCHDEV: sector={} run={} read={} -> {} ::", sector, run, read, if r == Some((1, 1, 0)) { "PASS" } else { "FAIL" });
}
