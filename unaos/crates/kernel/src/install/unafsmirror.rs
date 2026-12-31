// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Amber Bytes — shared-core
//!
//! SELFINSTALL2 M2 (rmbp-ledger B310, ROADMAP SH-3): the UnaFS leg of `install ssd --write` — the
//! card's p2 (the UnaFS system volume UNAFSX86 laid) is mirrored onto the SSD's p2 by a BLOCK COPY of
//! the volume span ([`Recipher`]: out of the source's cipher and into the copy's own) described by an `amber_core::ClonePlan`, then the copy is mounted through the write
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
use ::unafs::storage::VolumeCipher;
use ::unafs::{BLOCK_SIZE, KeySlot, VolumeKey};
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

/// The running UnaFS volume, if the kernel has one bound (binding it lazily if nothing has yet).
pub fn source() -> Option<Source> {
    let h = match kunafs::mount_bound_handle() {
        Some(h) => h,
        None => {
            let _ = kunafs::bind_now();
            kunafs::mount_bound_handle()?
        }
    };
    let span = kunafs::locate_on(h).ok()?;
    Some(Source { handle: h, span })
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

/// A volume's slot and its key as they stand: neither on a volume of an older UnaOS that is not enciphered.
pub type Keys = (Option<KeySlot>, Option<VolumeKey>);

/// The running root's.
pub fn root_keys() -> Option<Keys> {
    kunafs::with_unafs_read(|fs| (fs.key_slot().cloned(), fs.volume_key().cloned())).ok()
}

/// DISKCIPHER: what makes the copy a volume of its own: every block is taken out of the source's cipher and put into the copy's,
/// whose volume key is drawn here. The copy's slot wraps that key under the source's slot key, so the same password and the same
/// words open it, and no slot anyone could open is written for a source that has a password. A source that is not enciphered is
/// copied enciphered.
pub struct Recipher<'a> {
    source: &'a dyn Fn() -> Option<Keys>,
    /// The source's slot that `slot` was made from.
    of: Option<KeySlot>,
    slot: KeySlot,
    key: VolumeKey,
    from: Option<VolumeCipher>,
    to: VolumeCipher,
}

fn draw(b: &mut [u8]) {
    let _ = crate::rand::drbg_fill(b);
}

impl<'a> Recipher<'a> {
    pub fn new(source: &'a dyn Fn() -> Option<Keys>) -> Option<Self> {
        let (of, held) = source()?;
        let (slot, key) = match (&of, &held) {
            (Some(s), Some(k)) => s.for_new_volume(k, None, &mut draw).ok()?,
            (None, _) => KeySlot::open(&mut draw).ok()?,
            _ => return None,
        };
        let from = match (&of, &held) {
            (Some(s), Some(k)) if s.enciphered() => Some(VolumeCipher::new(k).ok()?),
            _ => None,
        };
        let to = VolumeCipher::new(&key).ok()?;
        Some(Self { source, of, slot, key, from, to })
    }

    /// The copy's key: what it is checked and grown with.
    pub fn key(&self) -> &VolumeKey {
        &self.key
    }

    /// Whole blocks of the source from its block `first` on, made the copy's.
    pub fn blocks(&mut self, first: u64, b: &mut [u8]) -> Result<(), &'static str> {
        for (i, block) in b.chunks_exact_mut(BLOCK_SIZE as usize).enumerate() {
            let id = first + i as u64;
            if id == 0 {
                // The password may have changed since the last time block 0 was copied.
                let (now, held) = (self.source)().ok_or("the system's own key could not be read")?;
                if now != self.of {
                    if let (Some(s), Some(k)) = (&now, &held) {
                        self.slot = s.for_new_volume(k, Some(&self.key), &mut draw).map_err(|_| "the copy's key slot")?.0;
                    }
                    self.of = now;
                }
                let b0 = ::unafs::fs::block0_for_copy(block, &self.slot).map_err(|_| "the volume's first block")?;
                block.copy_from_slice(&b0);
                continue;
            }
            if let Some(c) = &self.from {
                c.open(id, 0, block).map_err(|_| "decipher")?;
            }
            let sealed = self.to.seal(id, 0, block).map_err(|_| "encipher")?.to_vec();
            block.copy_from_slice(&sealed);
        }
        Ok(())
    }
}

/// Execute `cp`: copy the source span onto `t` in 64-sector chunks, and again what the system wrote to it meanwhile. `said` is
/// told the sectors copied so far, between two commands: no disk is held then.
pub fn clone_span<T: InstallTarget>(t: &mut T, src: &Source, cp: &ClonePlan, re: &mut Recipher<'_>, said: &mut dyn FnMut(u64)) -> Result<Cloned, CloneError> {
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
        re.blocks((s - cp.src_first) / 8, b).map_err(|why| failed(why, s))?;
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

/// The volume at `first_lba` (`blocks` 4 KiB blocks) on the target, opened: a copy with the key of its own ([`Recipher::key`]), a
/// volume just made here, which has no password yet, without. One that is not enciphered is no system volume.
fn open<'a, T: InstallTarget>(t: &'a mut T, first_lba: u64, blocks: u64, key: Option<&VolumeKey>, said: &'a mut dyn FnMut(u64)) -> Result<::unafs::UnaFS<BlockAdapter<TargetSectors<'a, T>>>, &'static str> {
    use ::unafs::fs::FileSystemError::KeyRequired;
    let span = PartitionSpan { base_lba: first_lba, block_count: blocks };
    let adapter = BlockAdapter::for_partition(TargetSectors { t, said, read: 0 }, &span);
    let fs = match key {
        Some(k) => ::unafs::UnaFS::mount_with_key(adapter, k),
        None => ::unafs::UnaFS::mount(adapter),
    }
    .map_err(|e| if matches!(e, KeyRequired) { "the volume is locked, and its key is not at hand" } else { "the volume did not mount" })?;
    if !fs.enciphered() {
        return Err("the volume is not enciphered");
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

/// `tests selfinstall` (KEYCOPY): a file on the volume at `first_lba`, and the password on its slot.
#[cfg(feature = "witness")]
pub fn first_user<T: InstallTarget>(t: &mut T, first_lba: u64, blocks: u64, line: &[u8], password: &[u8]) -> Option<(KeySlot, ::unafs::RecoveryWords, VolumeKey)> {
    let mut quiet = |_: u64| {};
    let mut fs = open(t, first_lba, blocks, None, &mut quiet).ok()?;
    let root = fs.superblock().root_inode;
    fs.create_file(root, "f".into()).and_then(|id| fs.write_data(id, 0, line)).ok()?;
    let (slot, words, key) = fs.key_slot()?.lock(fs.volume_key()?, password, ::unafs::KdfParams::FLOOR, &mut draw).ok()?;
    fs.replace_key_slot(slot.clone(), &key).ok()?;
    Some((slot, words, key))
}

/// `tests selfinstall` (KEYCOPY): does the volume open with `key` and give the file back?
#[cfg(feature = "witness")]
pub fn reads<T: InstallTarget>(t: &mut T, first_lba: u64, blocks: u64, line: &[u8], key: &VolumeKey) -> bool {
    let mut quiet = |_: u64| {};
    open(t, first_lba, blocks, Some(key), &mut quiet).is_ok_and(|mut fs| fs.resolve_path("/f").and_then(|id| fs.read_data(id, 0, line.len() as u64)).is_ok_and(|d| d == line))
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
