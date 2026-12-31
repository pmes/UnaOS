// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! BeFS-K4: read-WRITE kernel mount of a native UnaFS volume.
//!
//! Wires the kernel's 512 B block layer ([`crate::drivers::block`]) into the
//! `unafs` crate's K2 seam: [`SdSectorDevice`] implements
//! [`unafs::adapter::SectorDevice`] over the block layer,
//! `locate_unafs` finds the UnaFS partition by superblock magic, and [`mount`]
//! returns a live `UnaFS<BlockAdapter<SdSectorDevice>>`. Arch-neutral like
//! `fs::fat` — it builds on the generic block layer only — though today only
//! the Pi 4 media carries a UnaFS partition.
//!
//! **BeFS-K4 (writable) — the coherence keystone.** `write_sector` routes to
//! [`crate::drivers::block::write_block`] (emmc2 CMD24, R1/CMD13-hardened),
//! so the mount is read-write. K3 mounted per call, which is safe only while
//! the volume is immutable; writes make a per-call mount a COHERENCE HAZARD
//! (two live mounts = two independent in-RAM allocation maps, so a block one
//! frees the other can re-hand-out → corruption). Every access — read AND
//! write — therefore flows through the single, process-wide, IRQ-masked
//! mount [`with_unafs`] (one authoritative in-RAM refcount/inode map, all
//! operations serialized; modelled on the F3 `NAMESPACE` lock). Keeping one
//! mount live also means a pure read never triggers any drop-time write-back,
//! so reads stay genuinely read-only.
//!
//! **K8a — copy-on-write; the torn-write class is CLOSED BY FORMAT.** The
//! crate's write path never overwrites a committed block: every mutation
//! writes fresh blocks, then commits by flipping ONE 512 B root sector (A/B
//! generation-stamped slots — `unafs::root`), which
//! [`BlockAdapter::write_sector_in_block`] lowers to a single hardened
//! `write_sector` on the medium. The pre-K8 4096↔512 atomicity gap (one
//! `write_block` = eight non-atomic sector writes tearing a metadata swap)
//! no longer has a load-bearing write to tear: a power cut anywhere yields
//! the old committed tree or the new one, never a hybrid. The WAL is gone —
//! there is no dirty-mount state. See `docs/SECURITY.md` §K4 (ledger entry
//! RETIRED-PENDING-METAL by K8a) and the `K8a-cow` witness below.
//!
//! **SDSEAM — the device names its disk.** [`SdSectorDevice`] carries the
//! [`crate::drivers::block::BlockHandle`] it was opened on, and its reads, its
//! writes and its `sector_count` all dispatch on that one value; [`locate_on`]
//! and [`mount_on`] are the handle-named forms of [`locate`] / [`mount`], which
//! are now thin `BlockHandle::Global` wrappers. Before this, reads went to the
//! ambient backend and the size came from the ambient registry slot — two
//! independent answers to "which disk is this", and PI-FS-2 was the boot where
//! they disagreed. Every pi path still opens `Global`, whose arms are the
//! identical calls, so pi behaviour is unchanged; what changed is that a mount
//! can no longer be assembled from two devices.
//!
//! **UNAFSBIND — the mount cache names its disk too.** SDSEAM made a *device*
//! carry its handle; the process-wide [`MOUNT`] cache still assumed one: its
//! lazy bind called [`mount`] — a `BlockHandle::Global` wrapper — so a machine
//! whose unafs volume arrives on any OTHER handle (the orin's SdMmc card,
//! bound via SDSEAM's handle routing, is the motivating case) had a shell whose
//! [`with_unafs`] could never see its own volume. The cache entry is now a
//! [`BoundMount`] that STORES the [`block::BlockHandle`] its volume was mounted
//! from, and the lazy bind ([`bind_mount`]) discovers that handle: `Global` is
//! attempted first and wins whenever it holds a volume — every pi path is
//! byte-for-byte the old behaviour — and only when the global path demonstrably
//! has no unafs volume are the other handles probed, in enum order, gated by
//! the exhaustive [`bind_probe_admitted`]. One `[unafsbind]` witness line at
//! bind time names the handle the mount rode.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use ::unafs::inode::AttributeValue;

use crate::sync::Mutex;

use crate::drivers::block::{self, BlockError};
use ::unafs::adapter::{
    BlockAdapter, PartError, PartitionSpan, SectorDevice, SectorError, locate_unafs,
};
use ::unafs::fs::FileSystemError;
use ::unafs::UnaFS;

/// The kernel block layer as a 512 B [`SectorDevice`], bound to ONE named block handle.
///
/// Constructed by [`SdSectorDevice::open_on`] only when the named handle holds a registered device
/// whose logical block size is exactly 512 B, so `read_sector`'s LBA space is that device's native
/// one with no scaling.
///
/// ### SDSEAM: the handle is carried, not assumed
/// Before this arc the struct held only `sectors`, its reads went to the ambient
/// [`block::read_block`], and its SIZE came from the ambient [`block::info`] (plus the PI-FS-2
/// emmc2 override). That is two independent guesses at "which disk is this", and the PI-FS-2 bug
/// was exactly the moment they disagreed: the global registry slot had been clobbered by a USB
/// mass-storage enumeration while `read_block` still routed to the microSD, so the SIZE GUARD and
/// the DATA PATH named different devices and the SD's own partition was rejected as out of bounds.
///
/// PI-FS-2 fixed that by pinning the size to the card. This arc fixes the CLASS: the device carries
/// the [`block::BlockHandle`] it was opened on, and reads, writes AND sizing all dispatch on that
/// one value. There is no longer any way for the three to name different disks, because there is
/// only one name.
///
/// The dispatch below is EXHAUSTIVE — no wildcard arm anywhere. `BlockHandle` is
/// total-by-construction in the block layer, so a handle added there is a compile error here (E0004)
/// rather than a silent mis-route into whatever the ambient backend happened to be. That forcing
/// function is the whole point: it is what makes a future handle correct at this seam BY
/// CONSTRUCTION instead of by someone remembering.
///
/// **Tegra note (`orin-unafs-root.md` §3 item 4).** The reason the tegra sizing arm was skipped
/// during TEGRASD is that on a tegra build the ambient `read_block` reaches the USB stick, so sizing
/// from `tegra_sd_info()` would have guarded STICK reads with the CARD's capacity — the inverse of
/// PI-FS-2. With the handle carried, that premise is gone: a device opened on
/// `BlockHandle::SdMmc` reads the card AND is sized from the card; one opened on
/// `BlockHandle::Global` reads the stick AND is sized from the stick. Neither can be built wrong.
/// See [`handle_info`] / [`handle_read`] / [`handle_write`] for the arm each handle contributes.
pub struct SdSectorDevice {
    /// Which registry handle this device reads, writes and is sized from — the single name.
    handle: block::BlockHandle,
    sectors: u64,
    /// BOOT80 (B350): the read-ahead window (one multi-block command's worth of sectors) — armed on
    /// the SD card's handle only, where a command costs what a sector does; window 0 elsewhere.
    /// The last write was refused before a command was sent: nothing of it can be on the disk.
    unsent: bool,
    disk: Option<crate::fs::mountcache::DiskId>, /* SR10302: the USB disk it was opened on; it writes to no other */ ro: bool, /* SEATDISKS (SR10460): writes nothing */ phase: bool, /* FLUSHDOUBT (SR10861): the split commit's own device */ ra: RaSet, // VFSTXCOST (B522): sixteen such windows, LRU, write-through — see `RaSet` at this file's tail
}

/// SDSEAM: the live geometry row for `handle`.
///
/// Exhaustive on purpose (see [`SdSectorDevice`]): every handle the block layer defines contributes
/// exactly one arm, and the arm names the same registry slot its read/write arms below route to.
///
/// ### MERGE NOTE — the `SdMmc` arms, WRITTEN AT THE TRUNK LANDING
/// `BlockHandle::SdMmc` and its entry points (`tegra_sd_info`, `read_block_tegra_sd`,
/// `write_block_tegra_sd`) live in `drivers/block.rs` and arrived with the orin track's TEGRASD
/// commit; they did not exist on the pi branch, and `drivers/block.rs` was not that arc's lane, so
/// the arms could not be written there. They were not guesswork either — the totality of these
/// matches made the merge report each missing arm as an E0004, and each is the single line named
/// below under the TEGRASD cfg triple
/// `#[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]`. All four are now
/// applied verbatim, exactly as written here:
///
/// * [`handle_info`] — `BlockHandle::SdMmc => block::tegra_sd_info(),`
/// * [`handle_read`] — `BlockHandle::SdMmc => block::read_block_tegra_sd(lba, buf),`
/// * [`handle_write`] — `BlockHandle::SdMmc => block::write_block_tegra_sd(lba, buf),`
///   (which refuses in every cfg — the card is read-only outside `sdmmc_arm`, so a unafs write
///   attempt on it fails closed rather than reaching the medium)
/// * [`SdSectorDevice::open_on`] — `BlockHandle::SdMmc => dev.num_blocks,` (a dedicated slot;
///   no PI-FS-2 override, for the reason given there)
///
/// With those four lines the tegra sizing arm skipped during TEGRASD is correct BY CONSTRUCTION:
/// `dev` came from `tegra_sd_info()` and the reads it guards go to `read_block_tegra_sd`, so the
/// capacity and the bytes are the same card. That is precisely the property the ambient path could
/// not offer, and the reason the arm was right to be skipped until this seam existed.
fn handle_info(handle: block::BlockHandle) -> Option<block::BlockDeviceInfo> {
    match handle {
        block::BlockHandle::Global => block::info(),
        block::BlockHandle::Usb => block::usb_info(),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc => block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { port } => block::ahci_info_port(port), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => block::nvme_info(), // UNAFSX86: the SATA disk's own row
    }
}

/// SDSEAM: one absolute 512 B sector read, routed by handle.
///
/// `Global` keeps calling [`block::read_block`] — the ambient backend dispatcher — because that IS
/// what the global handle means: on the bare-metal Pi it routes to emmc2 for as long as the SD
/// backend is active, which is the behaviour every pi path depends on and which this arc preserves
/// unchanged. The other arms bypass the backend selector exactly as their block-layer twins do.
fn handle_read(
    handle: block::BlockHandle,
    lba: u64,
    buf: &mut [u8],
) -> Result<usize, BlockError> {
    match handle {
        block::BlockHandle::Global => block::read_block(lba, buf),
        block::BlockHandle::Usb => block::read_block_usb(lba, buf),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => block::read_block_sdhc(lba, buf),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc => block::read_block_tegra_sd(lba, buf), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { port } => block::read_block_ahci_port(port, lba, buf), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => block::read_sector_nvme(lba, buf), // UNAFSX86
    }
}

/// SDSEAM: one absolute 512 B sector write, routed by handle. The twin of [`handle_read`], and it
/// must stay the twin: a read arm and a write arm that reached different devices would be the
/// PI-FS-2 class again, one layer down.
fn handle_write(handle: block::BlockHandle, lba: u64, buf: &[u8]) -> Result<(), BlockError> {
    match handle {
        block::BlockHandle::Global => block::write_block(lba, buf),
        block::BlockHandle::Usb => block::write_block_usb(lba, buf),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => block::write_block_sdhc(lba, buf),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc => block::write_block_tegra_sd(lba, buf), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { port } => block::write_block_ahci_port(port, lba, buf), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => block::write_sector_nvme(lba, buf), // UNAFSX86: refuses unless ahci-write's grant path — the twin of the read arm
    }
}

impl SdSectorDevice {
    /// Open the GLOBAL block handle — the historical behaviour of this constructor, and what every
    /// in-tree caller means: on the Pi the global slot is the microSD once `register_sd` has run,
    /// and on x86 it is the boot stick. Kept as a named wrapper so the pi paths read exactly as
    /// before and the handle they mean is written down rather than inferred.
    pub fn open() -> Result<Self, MountError> {
        Self::open_on(block::BlockHandle::Global)
    }

    /// SDSEAM: open a specific block handle, if its geometry fits the seam.
    ///
    /// PI-FS-2: on the bare-metal Pi the native unafs store is the microSD (emmc2), and
    /// [`block::read_block`] routes SD reads to the emmc2 backend for as long as the SD backend is
    /// active — a state the USB storage bring-up never clears. But that bring-up DOES overwrite the
    /// shared `block::BLOCK_DEVICE` global with the USB stick's geometry, so sizing this device from
    /// the global would guard SD reads against the stick's block count. A 14 MiB "USB SD Reader"
    /// (num_blocks 29120) enumerated behind the shell then made `locate` reject the SD's own FAT
    /// partition (LBA 63, extent 109439 > 29120) as `Part(OutOfBounds(63))`, even though the reads
    /// themselves would have come off the SD. Bind the sector count to the SD card itself whenever the
    /// SD supplies the bytes, so the size guard and the data path name the same device.
    ///
    /// That override belongs to the GLOBAL handle specifically — it exists because the global slot's
    /// row can be clobbered while the global READ path still reaches the card. A handle with its own
    /// dedicated registry slot (`Usb`, `Sdhc`, and the tegra card when it arrives) cannot be
    /// clobbered by another device's enumeration, so its own row is already the right answer and it
    /// takes no override.
    pub fn open_on(handle: block::BlockHandle) -> Result<Self, MountError> {
        let disk = crate::fs::mountcache::disk_of(handle); let dev = handle_info(handle).ok_or(MountError::NoStorage)?; #[cfg(all(target_arch = "x86_64", feature = "nvme"))] if handle == block::BlockHandle::Nvme && dev.block_size != 512 { return nvme_lba_open(&dev); } // NVME4KN (zenbook-ledger Z31): a non-512 namespace as the 512 B sector view (body at the file tail; LINE-NEUTRAL fold)
        if dev.block_size != 512 {
            return Err(MountError::BadSectorSize(dev.block_size));
        }
        let sectors = match handle {
            // Prefer the SD card's own block count when the SD backend is live (emmc2 answers the
            // reads); the global `dev.num_blocks` may have been clobbered by a USB mass-storage
            // enumeration. Byte-for-byte the pre-SDSEAM computation, now scoped to the one handle
            // whose read path it describes.
            block::BlockHandle::Global => {
                #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
                {
                    crate::drivers::emmc2::card_num_blocks().unwrap_or(dev.num_blocks)
                }
                #[cfg(not(all(target_arch = "aarch64", feature = "baremetal")))]
                {
                    dev.num_blocks
                }
            }
            // A dedicated slot is sized from itself: `handle_info` read the same row that
            // `handle_read`/`handle_write` will address, so guard and data path agree by
            // construction with no override to get right.
            block::BlockHandle::Usb => dev.num_blocks,
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            block::BlockHandle::Sdhc => dev.num_blocks,
            #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
            block::BlockHandle::SdMmc => dev.num_blocks, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { .. } => dev.num_blocks, #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => dev.num_blocks, // UNAFSX86: a dedicated per-port row
        };
        Ok(Self { handle, sectors, unsent: false, disk, ro: false, phase: false, ra: RaSet::new(ra_window(handle)) })
    }

    /// The handle this device reads, writes and was sized from. Exposed so a caller that built a
    /// device can label its witnesses with the disk it actually names, rather than re-deciding.
    pub fn handle(&self) -> block::BlockHandle {
        self.handle
    } fn own_disk(&self) -> Result<(), SectorError> { if self.ro { return Err(SectorError::Io(String::from("read-only view"))); } if self.disk.is_some_and(|d| !d.here()) { return Err(SectorError::Io(String::from("the disk was replaced"))); } Ok(()) } // SR10302 (LINE-NEUTRAL)
}

impl SectorDevice for SdSectorDevice {
    fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        if buf.len() != 512 {
            return Err(SectorError::Io(format!(
                "read buffer {} != sector size 512",
                buf.len()
            )));
        } #[cfg(all(feature = "witness", feature = "tests-at-boot"))] writeheal::refuse(lba, 1, false)?;
        if self.ra.window_sectors() > 1 {
            return self.read_sectors(lba, buf); // BOOT80: through the read-ahead window
        } #[cfg(all(target_arch = "x86_64", feature = "wc"))] { if rawrote::warm_serve(self.handle, lba, buf) { return Ok(()); } } // F39UNAFSLOCKONE (B1125): WARM answers the windowless single-sector read too (LINE-NEUTRAL)
        match handle_read(self.handle, lba, buf) {
            Ok(512) => Ok(()),
            Ok(n) => Err(SectorError::Io(format!("short sector read: {n} bytes"))),
            Err(BlockError::BadLba) => Err(SectorError::OutOfBounds(lba)),
            Err(e) => {
                // UNAFSTXN: a `Busy` is TRANSIENT contention, not a medium fault — latch it for the
                // enclosing [`with_unafs`] hold before it collapses into the crate's opaque
                // `SectorError::Io`. See [`note_sector_busy`].
                note_sector_busy(&e);
                Err(SectorError::Io(format!("block layer: {e:?}")))
            }
        }
    }

    fn write_sector(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        // K4: the real write path. One 512 B sector -> one hardened block-layer
        // write (emmc2 CMD24 + R1/CMD13 status checks). `write_block` re-guards
        // the lba against the device's own num_blocks, so an out-of-range write
        // is refused (BadLba) before it touches the medium.
        if buf.len() != 512 {
            return Err(SectorError::Io(format!(
                "write buffer {} != sector size 512",
                buf.len()
            )));
        }
        self.unsent = false;
        self.own_disk()?; let _writing = super::copywatch::writing(lba, buf.len()); #[cfg(all(feature = "witness", feature = "tests-at-boot"))] writeheal::refuse(lba, 1, true).inspect_err(|_| self.unsent = writeheal::as_busy())?; let r = handle_write(self.handle, lba, buf);
        self.unsent = matches!(r, Err(BlockError::Busy)); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { rawrote::warm_drop(lba, 1); }
        if let Err(e) = &r { writeheal::refused(self.handle, e); writeheal::unsure(self.handle, e); }
        match &r { Ok(()) => self.ra.write_through(lba, buf), Err(_) => self.ra.invalidate() } // BOOT80: the window stays true to the medium
        match r {
            Ok(()) => Ok(()),
            Err(BlockError::BadLba) => Err(SectorError::OutOfBounds(lba)),
            Err(e) => {
                // UNAFSTXN: as on the read twin — latch a transient `Busy` for the enclosing
                // [`with_unafs`] hold. A `Busy` here means the CMD24 ladder never STARTED (the
                // claim was refused before any command issued), so this sector is untouched.
                note_sector_busy(&e);
                Err(SectorError::Io(format!("block layer: {e:?}")))
            }
        }
    }

    fn sector_count(&self) -> u64 {
        self.sectors
    }

    /// BOOT80 (B350): a 4 KiB block in one call. On the SD card: served from the read-ahead window, or
    /// ONE multi-block read of the window that holds it; without a window, one run read of the block (DISKRUN SR10848).
    fn read_sectors(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> { #[cfg(all(feature = "witness", feature = "tests-at-boot"))] writeheal::refuse(lba, buf.len() as u64 / 512, false)?; #[cfg(all(target_arch = "x86_64", feature = "wc"))] { if rawrote::warm_serve(self.handle, lba, buf) { return Ok(()); } } // F39UNAFSLOCKONE (B1125): WARM served at the head, before the windowless loop (moved from :345; LINE-NEUTRAL)
        if self.ra.window_sectors() <= 1 { TX_FILLS.fetch_add(1, Ordering::Relaxed);
            return handle_read_multi(self.handle, lba, buf);
        }
        let handle = self.handle;
        let sectors = self.sectors;
        self.ra.of_disk(handle);
        self.ra.read(lba, buf, sectors, |start, b| handle_read_multi(handle, start, b))
    }

    /// BOOT80 (B350): the write twin — ONE multi-block write (CMD25) on the SD card, synchronous to the
    /// medium like the single-sector path (the K8a ordering note on `flush` below holds unchanged);
    /// the read-ahead window is refreshed with what landed, and dropped if the write failed part-way.
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        self.unsent = false;
        self.own_disk()?;
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        if usbturn_wit::refuses(lba) {
            self.unsent = true;
            return Err(map_block_err(lba, BlockError::Busy));
        }
        let _writing = super::copywatch::writing(lba, buf.len()); #[cfg(all(feature = "witness", feature = "tests-at-boot"))] writeheal::refuse(lba, buf.len() as u64 / 512, true).inspect_err(|_| self.unsent = writeheal::as_busy())?; let r = self.write_run(lba, buf); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { rawrote::warm_drop(lba, (buf.len() as u64).div_ceil(512)); }
        match &r {
            Ok(()) => self.ra.write_through(lba, buf),
            Err(_) => self.ra.invalidate(),
        }
        r
    }

    fn write_unsent(&self) -> bool {
        self.unsent
    }

    /// LOAD-BEARING CONTRACT (K8a commit ordering, lens B, 2026-07-16): the commit calls `flush()` before its root flip and
    /// counts on every fresh block being on the medium by then: "old tree or new tree, never a hybrid". DISKFLUSH (SR10842):
    /// that is `block::barrier`. Where it answers `IssueOrderOnly` (a USB stick, an Orin's SD card) the promise does NOT hold
    /// over a lost power supply, and the log says so once ([`barrier_said`]).
    fn flush(&mut self) -> Result<(), SectorError> {
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        writeheal::refuse_flush()?;
        match block::barrier(self.handle).and_then(|b| self.not_lost().map(|()| b)) {
            Ok(b) => {
                barrier_said(self.handle, b);
                Ok(())
            }
            Err(e) => {
                self.flush_failed(&e);
                note_sector_busy(&e);
                writeheal::refused(self.handle, &e);
                Err(SectorError::Io(format!("the disk did not flush: {:?}", e)))
            }
        }
    }

    /// UNWINDPOISON (SR10338): the flush after a root record that landed. A busy port or controller is asked again within a
    /// bound (`block::landed`), then it is a failed flush. Never latched as busy: nothing is run again for it.
    fn flush_landed(&mut self) -> Result<(), SectorError> {
        #[cfg(target_arch = "x86_64")]
        {
            let handle = self.handle;
            block::landed(|| block::barrier(handle).map(|b| barrier_said(handle, b))).and_then(|()| self.not_lost()).map_err(|e| {
                self.flush_failed(&e);
                SectorError::Io(format!("the disk did not flush: {:?}", e))
            })
        }
        #[cfg(not(target_arch = "x86_64"))]
        self.flush()
    }
}

/// FLUSHDOUBT (SR10861): `block::losses` of a disk (an AHCI port, or the NVMe one) as the last failed flush of its mount left it.
/// One for the mount and for the split commit's device: a block the operation wrote through the one may be lost before the flush
/// of the other.
static LOSSES_SEEN: [core::sync::atomic::AtomicU32; 33] = [const { core::sync::atomic::AtomicU32::new(0) }; 33];

fn losses_seen(handle: block::BlockHandle) -> &'static core::sync::atomic::AtomicU32 {
    match handle {
        #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
        block::BlockHandle::Ahci { port } => &LOSSES_SEEN[(port & 31) as usize],
        _ => &LOSSES_SEEN[32], // the handles that are never reset count no loss
    }
}

impl SdSectorDevice {
    /// [`handle_write_multi`]. A block is one command on a USB, a SATA and an NVMe disk: `Busy` is said before it only.
    fn write_run(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        #[cfg(target_arch = "x86_64")]
        if buf.len() == 4096 {
            let r = match self.handle {
                block::BlockHandle::Global => Some(block::write_blocks(lba, buf)),
                block::BlockHandle::Usb => Some(block::write_blocks_usb(lba, buf)),
                #[cfg(feature = "ahci")]
                block::BlockHandle::Ahci { port } => Some(block::write_blocks_ahci_port(port, lba, buf)),
                #[cfg(feature = "nvme")]
                block::BlockHandle::Nvme => Some(block::write_sectors_nvme(lba, buf)),
                #[allow(unreachable_patterns)]
                _ => None,
            };
            if let Some(r) = r {
                self.unsent = matches!(r, Err(BlockError::Busy));
                return r.map_err(|e| map_write_err(self.handle, lba, e));
            }
        }
        handle_write_multi(self.handle, lba, buf)
    }

    /// Did the disk keep every write since the mount's last answer? A flush that says Ok after a reset has an empty cache to
    /// speak of, so the commit is refused and the root stays where it is.
    fn not_lost(&self) -> Result<(), BlockError> {
        if block::losses(self.handle) == losses_seen(self.handle).load(Ordering::Acquire) { Ok(()) } else { Err(BlockError::Io) }
    }

    /// A flush failed: nothing kept in memory may stand for the disk from here (the settle of a doubtful root reads the disk).
    /// The mount's own device has then heard of the loss; the split commit's leaves it for the mount to hear.
    fn flush_failed(&mut self, e: &BlockError) {
        self.ra.invalidate();
        if !matches!(e, BlockError::Busy | BlockError::BusyLanded) && !self.phase {
            let now = block::losses(self.handle);
            if block::losses(self.handle) != losses_seen(self.handle).swap(now, Ordering::AcqRel) {
                serial_println!("[unafs] this save failed: the disk was reset with unsaved writes in it; the last saved state stands");
            }
        }
    }
}

/// DISKFLUSH (SR10842): once a boot, the UnaFS disk whose cache is not flushed.
fn barrier_said(handle: block::BlockHandle, b: block::Barrier) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if b == block::Barrier::IssueOrderOnly && !SAID.swap(true, Ordering::Relaxed) {
        serial_println!("[unafs] disk {:?} is not asked to empty its cache: a save is in order on it, and may be lost if its power goes", handle);
    }
}

/// Why a UnaFS mount attempt failed.
#[derive(Debug)]
pub enum MountError {
    /// No block device registered yet.
    NoStorage,
    /// The block device's logical block size is not 512 B.
    BadSectorSize(u32),
    /// Partition-table parsing failed.
    Part(PartError),
    /// No partition carries a UnaFS superblock.
    NoVolume,
    /// The filesystem itself refused the mount.
    Fs(FileSystemError),
    /// UNAFSTXN: the storage device stayed loaned out to another context for the whole of
    /// [`with_unafs`]'s bounded restart budget, so the transaction could not be run to completion.
    ///
    /// TRANSIENT, and it says so honestly: nothing was mutated (the restart precondition is that no
    /// root ever flipped — see [`with_unafs_attempt`]'s durable-progress fence), the committed tree
    /// is exactly what it was, and the caller may simply try again. This is the unafs twin of
    /// `FatError::Busy`/`BlockError::Busy`, and the reason it is a variant rather than a `Fs(..)`
    /// or an `Io`: the WEDGE family's standing rule is that a refusal from CONTENTION must never be
    /// indistinguishable on the wire from a refusal by dead hardware.
    Busy,
    /// SR10695: another volume is bound at the root. It does not pass by waiting, so it is not `Busy`.
    OtherVolume,
}

/// A mounted read-only UnaFS volume over the kernel block layer.
pub type KernelUnaFS = UnaFS<BlockAdapter<SdSectorDevice>>;

/// Route the unafs crate's no_std warnings (e.g. the dirty-mount notice) to the
/// kernel serial console. Installed once, at the first mount attempt.
fn install_warn_hook() {
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if !INSTALLED.swap(true, Ordering::Relaxed) {
        ::unafs::warnlog::set_warn_hook(|msg| serial_println!("UNAFS: {}", msg));
    }
}

/// Locate the UnaFS partition on the GLOBAL block handle — the volume this kernel mounts.
pub fn locate() -> Result<PartitionSpan, MountError> {
    locate_on(block::BlockHandle::Global)
}

/// SDSEAM: locate a UnaFS partition on a NAMED block handle.
///
/// The scan runs through the device's own routed reads, so the partition table read, the superblock
/// probe and the bound the span is checked against all come off the same disk. That is the property
/// [`locate`] used to get only by luck of the ambient backend agreeing with the ambient registry.
pub fn locate_on(handle: block::BlockHandle) -> Result<PartitionSpan, MountError> {
    let mut dev = SdSectorDevice::open_on(handle)?; #[cfg(all(target_arch = "x86_64", feature = "nvme"))] if handle == block::BlockHandle::Nvme && block::nvme_sector_shift().unwrap_or(0) > 0 { return nvme_lba_locate(&mut dev); } // NVME4KN (zenbook-ledger Z31): the 4Kn GPT through amber_core (body at the file tail; LINE-NEUTRAL fold)
    locate_unafs(&mut dev)
        .map_err(MountError::Part)?
        .ok_or(MountError::NoVolume)
}

/// Locate and construct a FRESH UnaFS mount. Prefer [`with_unafs`] for all
/// real access — a fresh mount holds its own in-RAM allocation bitmap and
/// journal cursor, so two of them live at once (or one alongside the shared
/// [`MOUNT`]) is a K4 write-coherence hazard. This is the primitive
/// [`with_unafs`] and [`force_remount`] build on; direct callers must ensure
/// no other mount is live.
pub fn mount() -> Result<KernelUnaFS, MountError> {
    mount_on(block::BlockHandle::Global)
}

/// SDSEAM: the handle-named form of [`mount`]. Locate and mount on ONE disk end to end — the
/// partition scan, the span witness and the live adapter every subsequent read/write flows through
/// are all built on the same handle, so a mount can no longer be assembled from two disks.
pub fn mount_on(handle: block::BlockHandle) -> Result<KernelUnaFS, MountError> {
    install_warn_hook();
    crate::fs::unafstime::install_clock_hook(); // UNAFSTIME (B308): the kernel clock stamps inodes
    if crate::fs::mountcache::root_refused(handle) { return Err(MountError::NoVolume); } let span = locate_on(handle)?; // SR10302: another stick where the root was is not mounted as the root
    partition_witness(handle, &span); #[cfg(all(target_arch = "x86_64", feature = "wc"))] splitread::note_span(handle, &span); // HIDSTALL2 (B670): the span this handle's volume sits at, for the split read (LINE-NEUTRAL append, before this comment)
    let dev = SdSectorDevice::open_on(handle)?;
    let adapter = BlockAdapter::for_partition(dev, &span);
    keyboot_mount(handle, adapter).map(versions_armed).map_err(|e| { if let FileSystemError::Incompatible(bits) = &e { serial_println!("[unafs] mount refused incompat={:#x}", bits); } MountError::Fs(e) }) // ROOTINCOMPAT (SR159): an unknown INCOMPAT root bit is refused and said (LINE-NEUTRAL fold, before this comment). KEYBOOT (B688): the unlocked keyed root re-opens with the key its open mount carries (body at the tail); every other volume is `UnaFS::mount` as before
}

/// PARTITION (GR9): cross-check the located UnaFS span against the kernel block layer's own MBR
/// decode, once per boot.
///
/// There are TWO independent partition-table readers in this tree: the unafs crate's
/// `parse_partitions` (which `locate_unafs` uses to find this volume by superblock magic) and the
/// kernel block layer's [`block::decode_mbr`] (which the FAT mount uses to bind the ESP). They were
/// written at different times against the same spec, so "they agree on this medium" is a real,
/// falsifiable claim about the disk in the machine — and the one that matters, because if they
/// disagreed the ESP and the native volume could be bound to overlapping extents. This is the check
/// that makes the layout of record (p1 ESP, p2 UnaFS) an observed fact rather than an assumption.
///
/// Strictly read-only and strictly advisory: every outcome is a printed line, never an error. It
/// cannot change what gets mounted, so a wrong witness can mislead a reader but can never corrupt a
/// volume. The magic re-read goes through a [`block::PartitionRange`], i.e. through the bounded,
/// partition-RELATIVE addressing path — so a PASS also proves that path maps sector 0 of the
/// partition to the same bytes the crate's adapter reached by its own arithmetic.
///
/// INSTRUMENT NOTE (healthy-but-idle): the latch reads false until the first UnaFS mount of the boot
/// and true forever after; it gates printing only. On the layout of record the line reads
/// `slot=2 ... magic=ok fits=yes`, from the very first mount, and nothing about an idle system can
/// change any field on it — every value is a property of the medium, read at a moment when the
/// volume has just been located and is therefore defined.
fn partition_witness(handle: block::BlockHandle, span: &PartitionSpan) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // SDSEAM: the witness reads the disk the mount named, not the ambient one. On the Global handle
    // this is the identical call it made before (`block::info` / `block::read_block`), so the pi
    // line is unchanged; on any other handle it now describes the volume that was actually mounted
    // instead of silently describing the global slot's disk.
    let Some(dev) = handle_info(handle) else {
        serial_println!(":: PART: unafs span check — no block device ::");
        return;
    };
    let mut sec = [0u8; 512];
    if handle_read(handle, 0, &mut sec).is_err() {
        serial_println!(":: PART: unafs span check — LBA 0 unreadable ::");
        return;
    }
    // The census may already have printed for this handle (the FAT mount runs first on most boots);
    // calling it again is harmless and guarantees the raw bytes are in the log even on a boot where
    // no FAT volume was ever mounted.
    let Some(table) = block::mbr_census(handle, &sec, dev.num_blocks) else {
        serial_println!(
            ":: PART: unafs span check — no MBR at LBA 0; unafs span base={} blocks={} ::",
            span.base_lba, span.block_count
        );
        return;
    };

    // Which accepted primary contains the located span's base sector?
    let Some(p) = table.iter().find(|p| p.start_lba == span.base_lba) else {
        serial_println!(
            ":: PART: unafs span check — base LBA {} is NOT the start of any accepted MBR partition (blocks={}) ::",
            span.base_lba, span.block_count
        );
        return;
    };

    // PARTITION-FITS: re-read block 0 through the BOUNDED, partition-relative path — the magic AND
    // the volume's OWN declared block count, out of the same 512 bytes. The verdict, the witness
    // line and the overrun scream live in [`span_fit_report`] at EOF, because `panic::Location`
    // embeds source line numbers: growing a body HERE would rewrite every location string in the
    // ~2100 lines below it in this arch-neutral module, moving bytes in images (x86 included) that
    // see no behavioural change at all. This block is line-for-line the size of the one it replaced.
    //
    // WHY THE OLD `fits=` COULD NOT READ `NO`. It tested `span.block_count * 8 <= p.sector_count`.
    // `span.block_count` is set by the unafs crate's `locate_unafs` to `p.sector_count /
    // SECTORS_PER_BLOCK` off the SAME MBR entry (`libs/fs/unafs/src/adapter.rs`), so the test
    // reduced to `(n / 8) * 8 <= n` — true for every `n` under floor division. It could fire only
    // if the crate's `parse_mbr` and the kernel's `decode_mbr` returned different sector counts for
    // one slot, and both decode the same little-endian u32 at entry offset 12 of the same LBA 0. A
    // field named for a containment property was reporting a tautology, and it has been read as
    // evidence the volume was sound. [`span_fit_report`] compares the SUPERBLOCK's declared
    // `block_count` instead — written at format time, read back off the medium, an INDEPENDENT
    // source — which is the property `k3_mount_selftest` bit3 asserts and the only one this field's
    // name ever promised.
    let range = block::PartitionRange::new(handle, &p);
    let mut b0 = [0u8; 512];
    let read_ok = range.read_block(0, &mut b0).is_ok();
    let magic_ok =
        read_ok && b0[..::unafs::superblock::MAGIC.len()] == ::unafs::superblock::MAGIC;
    let sb0 = if magic_ok { Some(&b0) } else { None };
    span_fit_report(&p, span, sb0, magic_ok);
}

/// UNAFSBIND: the mount cache entry — the live mount PLUS the handle it was mounted from.
///
/// The handle is stored, not re-derived, for the same reason [`SdSectorDevice`] carries one: a cache
/// that answers "which disk is this mount" by assumption is the PI-FS-2 class one layer up. Every
/// sector the mount moves already routes through the adapter's carried handle (SDSEAM); this field
/// makes the BINDING itself inspectable — the `[unafsbind]` witness prints it, and
/// [`mount_bound_handle`] exposes it so any caller can label its own witnesses with the disk the
/// shared mount actually rides instead of re-deciding.
struct BoundMount {
    /// The [`block::BlockHandle`] every sector of `fs` reads and writes — the adapter inside `fs`
    /// was built by [`mount_on`] on exactly this value.
    handle: block::BlockHandle,
    fs: KernelUnaFS, _edge: crate::fs::mountcache::Edge, // PATHREADCOST (SR10302): its drop is a change the mount table is built from; the install into MOUNT declares itself
    /// MASKEDBIND (SR10299): an abandoned transaction is still in `fs`'s RAM. Set in the hold that abandoned it; the next
    /// attempt brings `fs` back to the committed state ([`mount_refresh`]) before anything reads it.
    stale: bool,
}

/// The single, process-wide UnaFS mount — the K4 coherence keystone.
///
/// Exactly ONE live mount for the volume, so there is one authoritative in-RAM
/// allocation bitmap and one journal cursor. Populated lazily on first use and
/// then kept (never dropped in steady state; `Drop`'s metadata write-back would
/// otherwise fire on a mere read). [`force_remount`] is the only thing that
/// clears it.
///
/// UNAFSBIND: the entry is a [`BoundMount`], and the lazy bind is [`bind_mount`] —
/// handle-DISCOVERING, not `Global`-assuming.
static MOUNT: Mutex<Option<BoundMount>> = Mutex::new(None);

/// UNAFSBIND: may the lazy mount bind PROBE this handle for a unafs volume when the GLOBAL path has
/// none? `Global` answers `false` because it is not a probe — it is the bind's first, default
/// attempt, and it wins outright whenever it holds a volume (the pi/x86 behaviour of record).
///
/// EXHAUSTIVE on purpose — no wildcard arm, the SDSEAM discipline applied to the BIND seam: a handle
/// added in the block layer is an E0004 here, forcing the semantic decision "should a shell whose
/// global path has no unafs volume discover one riding this handle?" to be made in the same commit
/// that adds the handle, instead of the handle silently staying invisible to [`with_unafs`] —
/// which is exactly the defect this arc removes.
///
/// ### MERGE NOTE — the SdMmc arm this seam is waiting for
/// When `BlockHandle::SdMmc` lands (orin's TEGRASD, `drivers/block.rs`), the totality of this
/// match reports it as an E0004 alongside [`handle_info`]'s trio. Its arm here is one line under the
/// TEGRASD cfg triple, and it is the whole point of this arc:
///
/// * [`bind_probe_admitted`] — `BlockHandle::SdMmc => true,` (the orin's unafs volume rides the
///   card's dedicated handle while `Global` is the USB stick; admitting the probe is what lets the
///   shell's `with_unafs` find the card's volume with no tegra-side shell wiring at all)
/// * [`bind_probe_candidates`] — add `block::BlockHandle::SdMmc` to the array (and grow its
///   length), in enum order; the array mirrors the enum and [`handle_kind_name`] gains
///   `BlockHandle::SdMmc => "tegra-sd",`.
fn bind_probe_admitted(handle: block::BlockHandle) -> bool {
    match handle {
        // Not a probe: the default first attempt of every bind (see above).
        block::BlockHandle::Global => false,
        // A unafs volume on a dedicated-handle USB device whose machine boots with a volume-less
        // global path is exactly the "volume arrives via a different handle" class; discover it.
        block::BlockHandle::Usb => true,
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => true,
        // TEGRASD merge arm — prescribed by the MERGE NOTE above: the orin's unafs volume rides
        // the card's dedicated handle while `Global` is the USB stick; admit the probe.
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc => true, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { .. } => false, #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => false, // UNAFSX86: NOT probed — the shared mount is read-write and this transport refuses ordinary writes; a SATA volume is reached by `mount_on` read-only, never by the lazy bind
    }
}

/// UNAFSBIND: every handle the block layer defines, in enum order — the bind's probe walk. The array
/// cannot itself be forced complete by the compiler; [`bind_probe_admitted`]'s exhaustive match is
/// the E0004 tripwire that drags a reader here (its MERGE NOTE names this array), and
/// [`handle_kind_name`] is a second, independent one.
fn bind_probe_candidates() -> impl Iterator<Item = block::BlockHandle> {
    [
        block::BlockHandle::Global,
        block::BlockHandle::Usb,
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc,
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc,
    ]
    .into_iter()
}

/// UNAFSBIND: the wire name of a handle kind, for the `[unafsbind]` witness. Exhaustive (E0004 on a
/// new handle); values match the block layer's `mbr-raw handle=` names so one `awk` finds a handle's
/// whole story across both layers.
fn handle_kind_name(handle: block::BlockHandle) -> &'static str {
    match handle {
        block::BlockHandle::Global => "global",
        block::BlockHandle::Usb => "usb",
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => "sdhc",
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        block::BlockHandle::SdMmc => "tegra-sd", #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { .. } => "ahci", #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => "nvme", // UNAFSX86
    }
}

/// Are these two names of one disk?
pub fn one_disk(a: block::BlockHandle, b: block::BlockHandle) -> bool {
    a == b || handle_info(a).zip(handle_info(b)).is_some_and(|(x, y)| crate::fs::fat::same_device(&x, &y))
}

/// UNAFSBIND: the handle the live cached mount is riding, or `None` if no mount is currently bound.
/// A read-only peek (masked, like every `MOUNT` touch); it never triggers the lazy bind.
pub fn mount_bound_handle() -> Option<block::BlockHandle> {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let _tk = lockcensus::Take::peek(&MOUNT); // F39UNAFSLOCKONE (B1125): the peek censused
    mount_look(|b| b.map(|b| b.handle)).flatten()
}

/// UNAFSBIND: the lazy bind — locate, mount and NAME the volume [`with_unafs`] will serve.
///
/// Order of proof, not of preference:
///
/// 1. **`Global` first, and it wins whenever it holds a volume.** On the pi the global handle IS the
///    SD/USB path and the volume of record lives there; this arm is call-for-call the pre-UNAFSBIND
///    `mount()`, so every machine whose volume rides `Global` binds exactly as before and the probes
///    below never run.
/// 2. **Probing happens only on proof of ABSENCE, never on ambiguity.** The probe walk runs only
///    when the global attempt failed with a verdict that says "no unafs volume can be reached
///    through the global path" (`NoStorage`, `BadSectorSize`, `Part`, `NoVolume`) AND no transient
///    `Busy` was latched during the attempt. A `Busy`-tainted or `Fs(_)`-refused global attempt
///    returns its error unprobed: the global volume may exist (mid-loan, or mount-refused), and
///    binding some OTHER handle's volume behind it would shadow the volume of record with a
///    plausible impostor — a mis-bind, which is worse than the honest error.
/// 3. **Probes walk the handles in enum order**, taking only those [`bind_probe_admitted`] admits,
///    and the first handle that mounts is the binding. A probe's own failure is discarded (a probe
///    that latched `Busy` also stops the walk — same taint rule); if nothing binds, the GLOBAL
///    error is returned, so a machine with no volume anywhere reports today's exact verdict.
///
/// The successful bind prints the `[unafsbind]` witness: `mount=native` (the native volume's VFS
/// name of record — vfs.rs mounts `NativeBackend::new("native")`), `handle=` the disk it rode.
fn bind_mount() -> Result<BoundMount, MountError> { bind_count(); bind_seen_reset(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] debug_assert!(crate::arch::sched::current_id().map_or(true, |t| !crate::lockowner::held_by(crate::lockowner::UNAFS, t)), "MOUNTSTACK (B846): bind_mount under the MOUNT hold"); // POISON2 (B846) MOUNTSTACK: with the ticket the bind runs BEFORE the masked hold (`prebind`, file tail); a bind under it is a bug. LINE-NEUTRAL append
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))] if let Some(port) = crate::install::ahciroot::root_port() { if let Ok(fs) = bind_try(block::BlockHandle::Ahci { port }) { return Ok(BoundMount { handle: block::BlockHandle::Ahci { port }, fs, stale: false, _edge: crate::fs::mountcache::Edge::new() }); } } #[cfg(all(target_arch = "x86_64", feature = "nvme"))] if block::nvme_root_grant().is_some() { if let Ok(fs) = bind_try(block::BlockHandle::Nvme) { return Ok(BoundMount { handle: block::BlockHandle::Nvme, fs, stale: false, _edge: crate::fs::mountcache::Edge::new() }); } } // AHCIROOT (B332) M4: the root-granted SSD binds FIRST — SSD root over card root; silent (the UNAFSX86 line names it)
    let global_shut = !crate::fs::sysdisk::may_bind(block::BlockHandle::Global);
    let global_err = match bind_unheld(block::BlockHandle::Global) {
        Ok(fs) => {
            serial_println!(
                ":: [unafsbind] mount=native handle={} ::",
                handle_kind_name(block::BlockHandle::Global)
            );
            return Ok(BoundMount { handle: block::BlockHandle::Global, fs, stale: false, _edge: crate::fs::mountcache::Edge::new() });
        }
        Err(e) => e,
    };
    // Busy taint: the global attempt was refused CONTENTION, not absence — the enclosing
    // `with_unafs_attempt` reads the latch and restarts; do not probe past a maybe-present volume.
    if TXN_BUSY.load(Ordering::Relaxed) {
        bind_seen(block::BlockHandle::Global, wholefile_core::presence::Answer::Busy); BIND_STOPPED.store(true, Ordering::Relaxed); // READSIDEFIX (SR10249): the walk stopped at Global (busy)
        return Err(global_err);
    }
    // BUSYLEFT (SR10242): a partition the global disk could not READ is not absence either — the volume of record may
    // be on it; probing past it could bind another handle's volume behind it (rule 2's impostor).
    // READSIDEFIX (SR10249): proven absence is the ONE test (`store_absent`) with ONE stated exception, `Fs(_)`: a
    // volume WAS located on Global and refused the mount (InvalidMagic included), so the walk never probes past it.
    if !store_absent(&global_err) || matches!(global_err, MountError::Fs(_)) || crate::fs::mountcache::native_root_refused() { // SR10302: no other card's volume is taken for a refused root's
        BIND_STOPPED.store(true, Ordering::Relaxed); // READSIDEFIX (SR10249): the walk stopped at Global
        verdict_note(&global_err);
        return Err(global_err);
    }
    for handle in bind_probe_candidates() {
        if !bind_probe_admitted(handle) {
            continue;
        }
        // BINDALIAS (SR10490): the system's disk may be chosen while this walk runs. A stick is `Global` and `Usb`: refused under the
        // first name and opened under the second, it would not be found again as the root's disk, and `/` would be the FAT. So the
        // walk begins again when `Global` may be opened now. Asked after `handle` was allowed: never one allowed and the other not.
        let allowed = crate::fs::sysdisk::may_bind(handle);
        if allowed && global_shut && crate::fs::sysdisk::may_bind(block::BlockHandle::Global) {
            serial_println!("[unafsbind] the system's disk was chosen meanwhile: asked again from the first");
            return bind_mount();
        }
        match if allowed { bind_try(handle) } else { bind_shut(handle) } {
            Ok(fs) => {
                serial_println!(
                    ":: [unafsbind] mount=native handle={} ::",
                    handle_kind_name(handle)
                );
                return Ok(BoundMount { handle, fs, stale: false, _edge: crate::fs::mountcache::Edge::new() });
            }
            // A probe that hit contention stops the walk untainted-result-first: the latch is set,
            // the enclosing attempt will restart, and the restart re-runs the whole discovery.
            Err(_) if TXN_BUSY.load(Ordering::Relaxed) => { bind_seen(handle, wholefile_core::presence::Answer::Busy); BIND_STOPPED.store(true, Ordering::Relaxed); return Err(global_err) }
            Err(_) => {}
        }
    }
    // Nothing anywhere: the global path's verdict is the machine's verdict, exactly as before.
    verdict_note(&global_err);
    Err(global_err)
}

/// MASKEDBIND (SR10299): every run of [`bind_mount`], and those run by a task with interrupts masked (a syscall). The
/// second stays 0: [`prebind`] refuses them.
static BINDS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static MASKED_BINDS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn bind_count() {
    BINDS.fetch_add(1, Ordering::AcqRel);
    if crate::arch::irqs_masked() && crate::arch::sched::current_id().is_some() {
        MASKED_BINDS.fetch_add(1, Ordering::AcqRel);
    }
}

/// The last bind's hard verdict, for a caller that may not bind: 0 = none stands, else its code in the low byte (1 no
/// storage, 2 sector size, 3 no volume, 4 key required) and the sector size above. Cleared by every install.
static VERDICT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The disks present when it was reached ([`disks_mark`]).
static VERDICT_DISKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The disk of the last installed mount. Leaf lock, taken masked.
static LAST_BOUND: Mutex<Option<block::BlockHandle>> = Mutex::new(None);

/// Which disks the block layer has, as one number: it changes when one comes, goes or is another size.
fn disks_mark() -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |i: Option<block::BlockDeviceInfo>| {
        for v in i.map_or([0, 0], |i| [i.num_blocks, i.block_size as u64]) {
            h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    bind_probe_candidates().for_each(|c| eat(handle_info(c)));
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
    eat(crate::install::ahciroot::root_port().and_then(block::ahci_info_port));
    #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
    eat(block::nvme_info());
    h ^ crate::fs::sysdisk::mark() // SR10485, SR10494: a verdict reached while disks were left out ends when one is chosen or a person signs in
}

/// Record a bind's failure. A busy disk is no verdict; a volume that refused the mount for another reason leaves none
/// standing, so a refused caller hears "busy" until a bind that runs says more.
fn verdict_note(e: &MountError) {
    if TXN_BUSY.load(Ordering::Relaxed) || matches!(e, MountError::Busy) {
        return;
    }
    let v = match e {
        MountError::NoStorage => 1,
        MountError::BadSectorSize(n) => 2 | (*n as u64) << 8,
        MountError::NoVolume => 3,
        MountError::Fs(FileSystemError::KeyRequired) => 4,
        _ => 0,
    };
    VERDICT_DISKS.store(disks_mark(), Ordering::Relaxed);
    VERDICT.store(v, Ordering::Release);
}

/// The verdict that stands, for a caller that may not bind. "No disk" and "no volume" stand only while the same disks are
/// there: a disk that has come since may hold the volume, and "nothing to clear" would then be wrong.
fn verdict_standing() -> Option<MountError> {
    let v = VERDICT.load(Ordering::Acquire);
    let e = match v & 0xff {
        1 => MountError::NoStorage,
        2 => MountError::BadSectorSize((v >> 8) as u32),
        3 => MountError::NoVolume,
        4 => return Some(MountError::Fs(FileSystemError::KeyRequired)),
        _ => return None,
    };
    (VERDICT_DISKS.load(Ordering::Relaxed) == disks_mark()).then_some(e)
}

/// Is the root on `h`: bound there, or not bound now and the last mount was there? A refused bind must not move `/` to
/// another volume (MASKEDBIND, SR10299).
pub fn root_rides(h: block::BlockHandle) -> bool {
    match mount_bound_handle() {
        Some(b) => b == h,
        None => crate::arch::without_interrupts(|| *LAST_BOUND.lock()) == Some(h),
    }
}

/// UNAFSTXN: a transient `BlockError::Busy` was refused to THIS `with_unafs` attempt by the block
/// layer — the storage device is loaned out to another context (WEDGE-8's xHCI controller mid-BOT,
/// WEDGE-10's microSD card mid-CMD17/CMD24 ladder) and the claim gave up rather than wait longer.
///
/// Set by [`note_sector_busy`] at the [`SdSectorDevice`] seam, and read/cleared by
/// [`with_unafs_attempt`] strictly INSIDE the same masked `MOUNT` hold that ran the attempt — the
/// [`MOUNT_DISCARD`] idiom exactly. Every producer (`read_sector`/`write_sector`) runs beneath a
/// caller that holds `MOUNT`, so this flag is serialized by that lock and can never leak from one
/// transaction into another.
///
/// WHY THE FLAG AND NOT THE ERROR VALUE. The `unafs` crate's seam is `SectorError`, which carries
/// no contention variant — a `Busy` therefore arrives at [`with_unafs`] already collapsed into
/// `SectorError::Io("block layer: Busy")` and, one layer further up, into whatever the closure
/// chose to make of a failed op (`FileSystemError::Storage`, a bare `false`, an `is_err()` that
/// silently reads as "absent"). Latching at the seam is what preserves the distinction the whole
/// WEDGE family exists to preserve: a refusal from CONTENTION must never be indistinguishable
/// from a refusal by DEAD HARDWARE.
static TXN_BUSY: AtomicBool = AtomicBool::new(false);

/// UNAFSTXN: latch a transient contention refusal for the enclosing transaction. Anything that is
/// not `Busy` is a real fault and passes through untouched.
#[inline]
fn note_sector_busy(e: &BlockError) {
    if matches!(e, BlockError::Busy) {
        TXN_BUSY.store(true, Ordering::Relaxed);
    }
}

/// UNAFSTXN: how many times one [`with_unafs`] call may run its closure before giving up with
/// [`MountError::Busy`]. The twin of `fs::fat`'s `RMW_BUSY_ATTEMPTS`, and paired the same way with a
/// wall-clock cap (`hw_wait_budget()`); both bounds are needed because the two backends refuse on
/// completely different time scales, and each bound is the binding one on exactly one of them:
///
/// * **The wall-clock cap binds the microSD backend.** Since WEDGE-10 a MASKED claimant on emmc2 —
///   and `with_unafs` is *always* masked, it runs the whole transaction inside `without_interrupts`
///   — does not get an instant refusal: it spins re-claiming for `MASKED_CLAIM_BUDGET_MS`, 2× the
///   driver's worst legitimate hold (~2.6 s), before the `Busy` is surfaced at all. So every attempt
///   that ends in `Busy` here has ALREADY absorbed a full bounded wait, and multiplying that by an
///   attempt count is the thing to prevent — the deadline stops us after roughly one such wait
///   rather than eight.
/// * **The attempt cap binds every near-instant-refusal backend.** xHCI (x86, Z62) spins a masked
///   claimant <= 10 ms only on a published holder RUNNING on another CPU, `Busy` at once otherwise
///   (`drivers/block.rs::claim_xhci_for_io`; aarch64 at once), so a USB attempt costs at most ~10 ms
///   plus the yield and the deadline would never fire. The count is what terminates the loop there.
///
/// EIGHT, not `fat.rs`'s sixty-four, and the difference is deliberate: a restarted FAT RMW re-runs
/// ONE sector read-modify-write, whereas a restarted unafs transaction re-runs a whole CoW
/// transaction — fresh data extents, a re-serialized inode map and refcount map, and a root flip —
/// off a mount that the abort has just discarded and must therefore re-read from the medium. The
/// retry is a NET for a handover race (the loan changing hands between the holder's release and our
/// claim), not a mechanism for out-waiting a wedged card; the block layer's own bounded wait is the
/// mechanism, exactly as WEDGE-10 states it. Eight is enough to survive several consecutive lost
/// handovers and small enough that the pathological case is bounded by the deadline instead.
const TXN_BUSY_ATTEMPTS: u32 = 8;

/// One attempt of [`with_unafs`]: the original masked `MOUNT` hold, plus the verdict on whether the
/// transaction may be restarted. See [`Attempt`].
enum Attempt<R> {
    /// The transaction reached an outcome that must be reported as-is.
    Settled(Result<R, MountError>),
    /// The transaction hit a transient `Busy` and left NOTHING durable behind; the cached mount has
    /// already been marked stale inside the hold, so a fresh attempt starts from the committed root.
    Restart,
    /// The volume is closed to saves and said so itself, without asking the disk: running the call again at once cannot help.
    Shut,
    /// Another task took the mount first: wait again. Nothing was touched.
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    Held,
}

/// Run `f` against the one coherent mount, mounting on demand.
///
/// IRQ-masked around the lock (the F3 `NAMESPACE` discipline): a timer preempt
/// of a holder followed by a same-core re-entry into a unafs sequence would
/// deadlock the non-reentrant spinlock, so the whole critical section runs with
/// IRQs masked. The aarch64 storage path is fully polled (no scheduler yield
/// under the lock), so holding across the bounded block I/O is sound — the same
/// reasoning the FAT-side `NAMESPACE`/`FAT_MUTATION` locks rest on. Returns
/// [`MountError`] if the volume cannot be mounted (the cache stays empty, so a
/// later call retries).
///
/// UNAFSTXN: `f` is `FnMut` rather than `FnOnce` because a transaction that dies on a transient
/// `Busy` is RESTARTED — see [`with_unafs`]'s restart loop and [`TXN_BUSY_ATTEMPTS`].
fn with_unafs_attempt<R>(f: &mut impl FnMut(&mut KernelUnaFS) -> R, arm: bool, #[cfg(all(target_arch = "x86_64", feature = "wc"))] tk: &lockcensus::Take) -> Attempt<R> {
    attempt_span(arm, || { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let _rel = tk.release(); // SAVEBOUND (SR10860): the caller waited for the mount BEFORE this mask (`renderwedge::Turn`); in here it is tried once, so nobody spins masked on it, and the render task never
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] let mut guard = match MOUNT.try_lock() { Some(g) => g, None => return Attempt::Held }; #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] let mut guard = MOUNT.lock(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); } let _own = crate::lockowner::own(crate::lockowner::UNAFS); #[cfg(all(target_arch = "x86_64", feature = "wc"))] if splitwrite::ticket_foreign() { return Attempt::Restart; } #[cfg(target_arch = "x86_64")] mount_poison_check(&mut *guard); // POISON2 (B846) MOUNTPOISON: a dead holder's mark discards the in-RAM instance before anything reads it (file tail; LINE-NEUTRAL, before this comment). UNAFSWRITE (B825): another task's commit is writing with MOUNT released — leave MOUNT untouched and restart (LINE-NEUTRAL, before this comment). STACKGUARD2 (B403): the holder, released if it overflows mid-transaction
        // UNAFSTXN: open the attempt's contention window, INSIDE the hold. Clearing it before the
        // acquire would be an SMP bug: a core waiting on `MOUNT` would wipe the latch belonging to
        // the transaction currently running under it. Under the lock the flag is serialized with
        // every producer that matters, because every `read_sector`/`write_sector` of a transaction
        // runs beneath this guard. (The two lock-free probes that also read sectors —
        // `locate().is_err()` in `vfs`/`syscall` — can still set it from outside; the cost of that
        // race is at worst one wasted restart, never a wrong answer, because an abort is clean.)
        TXN_BUSY.store(false, Ordering::Relaxed);
        if guard.is_none() {
            // UNAFSBIND: the lazy bind DISCOVERS its handle (Global first and unchanged; probes only
            // on proven global absence) instead of assuming `Global` — see [`bind_mount`].
            match bind_in_hold() {
                Ok(m) => { note_install(m.handle); *guard = Some(m); crate::fs::mountcache::changed(); } // HIDSTALL2 (B670): a new bound mount = a new epoch; a split read planned on the old one re-runs under the hold (LINE-NEUTRAL append, before this comment)
                Err(e) => {
                    // UNAFSTXN: the MOUNT itself reads sectors (`locate`, the superblock, the
                    // reclaim drain), so contention can defeat it before the closure ever runs.
                    // That failure is the same transient and gets the same restart; the cache is
                    // already empty, so there is nothing to discard.
                    return if TXN_BUSY.swap(false, Ordering::Relaxed) {
                        Attempt::Restart
                    } else {
                        Attempt::Settled(Err(e))
                    };
                }
            }
        }
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        if STALE_ASK.swap(false, Ordering::AcqRel) {
            mount_mark_stale(&mut guard);
        }
        if guard.as_ref().is_some_and(|b| b.stale) && !mount_refresh(&mut guard) {
            return Attempt::Restart;
        }
        let m = guard.as_mut().expect("mount just populated"); let guard_handle = m.handle; let fs = &mut m.fs;
        // UNAFSTXN: the durable-progress fence. `commits` counts ROOT FLIPS — the single atomic
        // point of a CoW transaction — so comparing it across the closure answers exactly one
        // question: did anything this closure did reach the medium irrevocably? Read from the same
        // mount instance on both sides, inside one hold, so the comparison is meaningful.
        writeheal::head(fs, guard_handle); let (gate0, doubt0) = (fs.gate_hits(), fs.root_write_in_doubt()); let commits_before = fs.commit_stats().commits; // UNWINDPOISON (SR10338): a mount one failed write closed asks the disk again before anything runs on it
        let r = f(fs);
        let busy = TXN_BUSY.swap(false, Ordering::Relaxed);
        let durable = fs.commit_stats().commits != commits_before; let clean = fs.ram_clean(); // UNWINDPOISON (SR10338): a busy READ left nothing in RAM: the mount is kept, only the call runs again
        // UNWINDPOISON (SR10338): a mount closed to writes is KEPT whatever failed on it: its RAM is the last saved state
        // (the crate put it back), a remount needs the very disk that does not answer, and reads go on meanwhile. A write
        // it refused only because the disk is busy runs again, as any call that met a busy disk.
        let unsure = writeheal::unsure_take() || (!doubt0 && fs.root_write_in_doubt()); let (shut, wait) = writeheal::after(fs, busy, durable, fs.gate_hits() != gate0);
        // K9-PARITY: mid-staging FAILURE discard (SECURITY.md §K1 K9). A staged ACL persist that
        // fails partway (`native_acl_write_on` -> `request_mount_discard`) leaves UNCOMMITTED in-flight
        // transaction state on this shared, cached mount — the root never flipped (K3 durable-first: the
        // committed tree is untouched), but a LATER persist's `commit()` would otherwise flush that
        // orphaned residue alongside its own row. Mark the cached mount STALE here, still inside the same
        // uninterrupted MOUNT hold that ran the failing op, so the discard is atomic w.r.t. every other
        // persister (no SMP window in which another core could observe or commit the dirty mount — a
        // discard AFTER releasing the hold, e.g. a bare `force_remount`, would race). The next
        // `with_unafs` reloads it from the committed root (MASKEDBIND, SR10299: it used to be dropped, and the next
        // syscall bound a new one on its own small stack); under CoW the orphaned blocks are a
        // power-cut-equivalent LEAK (never a dangle), the same residue class a real power cut mid-persist
        // would leave. This is the in-lane closure of the K9 lens-B deferred residual; it touches neither
        // the K5B fusion, the K4 IRQ-mask keystone, nor any committed durable state.
        if MOUNT_DISCARD.swap(false, core::sync::atomic::Ordering::Relaxed) && !shut {
            mount_mark_stale(&mut guard);
        }
        if wait && !busy && !durable && !unsure && clean {
            return Attempt::Shut;
        }
        if (busy || wait) && !durable && !unsure { // UNWINDPOISON (SR10338): a root record that may have landed is never written by a second run
            // UNAFSTXN — CLEAN ABORT. Nothing this transaction touched can be on the medium in a
            // half-applied form, and that is a property of the FORMAT, not of this code:
            //   * a `Busy` is produced ONLY by a refused claim (`emmc2::claim_for_io`,
            //     `block::claim_xhci_for_io`), which returns BEFORE any command is issued — so the
            //     sector that took the `Busy` was never written, not partially written;
            //   * under K8a copy-on-write no committed block is ever overwritten in place, and the
            //     transaction's single atomic point is one 512 B root-slot flip that only happens
            //     inside `commit()` — which the fence above has just proven did not run;
            //   * therefore the committed tree on disk is byte-for-byte what it was at entry, and
            //     any fresh blocks the dead transaction wrote are unreachable residue — the same
            //     power-cut-equivalent LEAK class the crate's own `txn_unwind` is built around
            //     ("the root never flipped on any failing path, so the on-disk committed tree is
            //     ground truth BY DEFINITION").
            // Marking the whole cached mount stale is the strictly stronger form of that unwind: the
            // next attempt re-derives root, inode map and refcount map from the medium and trusts
            // nothing left in RAM. Done HERE, inside the same uninterrupted hold, for the K9 reason
            // above.
            if !clean && !shut { mount_mark_stale(&mut guard); }
            return Attempt::Restart;
        }
        if busy {
            // UNAFSTXN: contention DID strike, but the closure also flipped a root — some of what it
            // did is durable. Re-running it could double-apply, so the restart is DECLINED and the
            // closure's own result stands. Counted for the census rather than silently ignored.
            note_txn_busy_durable();
        }
        Attempt::Settled(Ok(r))
    })
}

/// Run `f` against the one coherent mount, restarting the transaction on transient contention.
///
/// UNAFSTXN: `with_unafs` joins the WEDGE-8/WEDGE-10 `Busy`-aware callers. Before this, a `Busy`
/// raised inside a unafs transaction reached the closure as an opaque `SectorError::Io` and was
/// reported upward as a hard failure — a permanent verdict on a temporary condition, and on the
/// read paths that phrase "the op failed" as `is_err()` it could read as "the object is absent".
/// Now a `Busy` that left nothing durable behind ABORTS the transaction cleanly (the cached mount is
/// marked stale inside the hold, so the next attempt re-derives everything from the committed root) and
/// the whole closure is RUN AGAIN — bounded by [`TXN_BUSY_ATTEMPTS`] and by `hw_wait_budget()` of
/// wall clock, whichever comes first. Exhaustion returns [`MountError::Busy`], which is the honest
/// answer: nothing was mutated and the caller may retry.
///
/// The inter-attempt yield is the same one `fs::fat`'s RMW retry uses, with the one guard that
/// matters here: `with_unafs` may itself be called from an already-masked context, and a `hlt` with
/// interrupts masked never wakes. So we `hlt` (schedulable — it lets the loan holder run) only when
/// the caller left us unmasked, and spin-hint otherwise. Either way the wait is OUTSIDE the
/// attempt's own `without_interrupts` span: the F1–F4 rule that no masked span may wait on a driver
/// lock is not weakened by this loop, it is what the loop is built out of.
#[track_caller] pub fn with_unafs<R>(f: impl FnMut(&mut KernelUnaFS) -> R) -> Result<R, MountError> { with_unafs_arm(f, false) } #[track_caller] #[inline(always)] fn with_unafs_arm<R>(mut f: impl FnMut(&mut KernelUnaFS) -> R, read: bool) -> Result<R, MountError> { #[cfg(target_arch = "x86_64")] let _save = crate::drivers::diskcmd::saving(); loop { reset_waited(); #[cfg(target_arch = "x86_64")] if !read { usb_parked(); } match with_unafs_loop(&mut f, read) { Err(MountError::Busy) if reset_waited() => {} r => return r } } } #[track_caller] #[inline(always)] fn with_unafs_loop<R>(mut f: impl FnMut(&mut KernelUnaFS) -> R, read: bool) -> Result<R, MountError> { // UNAFSREADUNMASKED (B1035): with_unafs = the masked arm; with_unafs_read (file tail) = the same loop, read = true (LINE-NEUTRAL, code first)
    let start = crate::arch::now_cycles(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let turn = crate::video::renderwedge::Turn::new(); let _np = crate::drivers::block::NoPark::hold(); // BLKBUSY (SR10274): an attempt runs masked under MOUNT, so no claim inside it parks (its 8 restarts stay as before). LINE-NEUTRAL
    let budget = crate::arch::hw_wait_budget();
    let mut restarts: u32 = 0;
    loop {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] { let t0 = crate::arch::now_cycles(); let mine = splitwrite::ticket_wait(&turn); crate::drivers::diskcmd::drawing_waited(t0); crate::drivers::diskcmd::inject::note("ticket", 0, t0); if !mine { break; } } if let Err(e) = prebind() { note_txn_restarts(restarts, true); return Err(e); } match { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let t_wait = crate::hidstall::now_us(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { let t0 = crate::arch::now_cycles(); let free = turn.wait(&MOUNT, crate::video::renderwedge::W_UNAFS); crate::drivers::diskcmd::drawing_waited(t0); crate::drivers::diskcmd::inject::note("mount", 0, t0); if !free { break; } } #[cfg(target_arch = "x86_64")] let Some(usb) = disk_turn(read && restarts == 0) else { break }; let t_mask = crate::hidstall::now_us(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::open_at(t_wait);                                                                                                                                   let arm = attempt_arm(read); #[cfg(all(target_arch = "x86_64", feature = "wc"))] let a = with_unafs_attempt(&mut f, arm, &tk);                 #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] let a = with_unafs_attempt(&mut f, arm); #[cfg(target_arch = "x86_64")] drop(usb); note_attempt(arm, t_mask); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { drop(tk); }                                 a } { // HIDSTALL (B485): the attempt's IRQ-masked span, on the stall line as `masked_ms=`
            Attempt::Settled(out) => {
                if restarts > 0 {
                    note_txn_restarts(restarts, true);
                }
                let n = RELOADS.load(Ordering::Acquire);
                if n != RELOADS_SAID.load(Ordering::Relaxed) {
                    reload_say(n);
                }
                writeheal::tell();
                return out;
            }
            #[cfg(all(target_arch = "x86_64", feature = "wc"))]
            Attempt::Held if turn.over() => break,
            #[cfg(all(target_arch = "x86_64", feature = "wc"))]
            Attempt::Held => continue,
            Attempt::Shut => break, // not a restart: the volume comes back by its own task (`writeheal::ask`)
            Attempt::Restart => {}
        }
        restarts += 1;
        #[cfg(target_arch = "x86_64")]
        if crate::drivers::diskcmd::save_over() {
            break; // the disk is not asked any more for this save
        }
        if restarts >= TXN_BUSY_ATTEMPTS || crate::arch::now_cycles().wrapping_sub(start) >= budget {
            break;
        }
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        if turn.over() {
            break;
        }
        if crate::arch::irqs_masked() {
            core::hint::spin_loop();
        } else {
            crate::hlt(); // unmasked here — the attempt's mask ended with it; let the holder run
        }
    }
    note_txn_restarts(restarts, false);
    writeheal::tell(); // SR10443: on a disk nobody else reads, the refused save itself is what tells the person
    Err(MountError::Busy)
}

// -----------------------------------------------------------------------------------------------
// UNAFSTXN — the restart census.
//
// Behind `feature = "witness"` (UNAOS_WITNESS), the family's DEFAULT-QUIET gate: a boot/media build
// compiles the whole census away and the restart loop above is byte-identical without it. QUIET AT
// ZERO by construction — the line is emitted per `with_unafs` call that actually restarted, so a
// healthy boot (the expected reading, and the one WEDGE-10's gate produced: "the requeue arm fired
// zero times — the bounded wait is the mechanism, the requeue the net") prints nothing at all. When
// it does print, it prints the whole census: this call's restarts and verdict, plus the boot-
// cumulative totals, so one line is enough to tell a single unlucky handover from a contended run.
// COST WHEN ON: three relaxed atomics on a path that has already spent seconds inside the block
// layer's bounded wait. COST WHEN OFF: none.
// -----------------------------------------------------------------------------------------------

/// UNAFSTXN: `with_unafs` calls that restarted at least once this boot.
#[cfg(feature = "witness")]
static TXN_CALLS_RESTARTED: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
/// UNAFSTXN: total transaction restarts this boot (a call may contribute several).
#[cfg(feature = "witness")]
static TXN_RESTART_TOTAL: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// UNAFSTXN: transactions that took a `Busy` but had ALREADY flipped a root, so the restart was
/// declined to avoid double-applying durable work. Non-zero here is the honest admission that a
/// closure's result was built partly on a refused sector — the number worth watching, because it is
/// the one case this arc cannot repair from inside `with_unafs`.
#[cfg(feature = "witness")]
static TXN_DECLINED_DURABLE: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

/// UNAFSTXN: census one `with_unafs` call that restarted. `recovered` distinguishes a transaction
/// that went on to settle from one that exhausted the bound and returned [`MountError::Busy`].
#[cfg(feature = "witness")]
#[track_caller]
fn note_txn_restarts(restarts: u32, recovered: bool) {
    if restarts == 0 {
        return;
    }
    let calls = TXN_CALLS_RESTARTED.fetch_add(1, Ordering::Relaxed) + 1;
    let total = TXN_RESTART_TOTAL.fetch_add(restarts, Ordering::Relaxed) + restarts;
    serial_println!(
        ":: UNAFSTXN: unafs txn restarted on Busy — restarts={} verdict={} boot_txns_restarted={} boot_restarts={} declined_durable={}{} ::",
        restarts,
        if recovered { "recovered" } else { "EXHAUSTED" },
        calls,
        total,
        TXN_DECLINED_DURABLE.load(Ordering::Relaxed),
        restarted_by(),
    );
}

/// Whose call it was, and who had the USB controller.
#[cfg(feature = "witness")]
#[track_caller]
fn restarted_by() -> String {
    let at = core::panic::Location::caller();
    let by = format!(" by={}@{}:{}", crate::arch::sched::current_name().unwrap_or("-"), at.file().rsplit('/').next().unwrap_or("-"), at.line());
    #[cfg(target_arch = "x86_64")]
    {
        let (who, why) = block::usbturn::had();
        format!("{} who={} why={}", by, who, why)
    }
    #[cfg(not(target_arch = "x86_64"))]
    by
}

/// UNAFSTXN: default-quiet build — the census is compiled out.
#[cfg(not(feature = "witness"))]
#[inline(always)]
fn note_txn_restarts(_restarts: u32, _recovered: bool) {}

/// UNAFSTXN: census a `Busy` whose transaction had already committed, so the restart was declined.
#[cfg(feature = "witness")]
#[inline]
fn note_txn_busy_durable() {
    TXN_DECLINED_DURABLE.fetch_add(1, Ordering::Relaxed);
}

/// UNAFSTXN: default-quiet build — the census is compiled out.
#[cfg(not(feature = "witness"))]
#[inline(always)]
fn note_txn_busy_durable() {}

/// K9-PARITY: a staged ACL persist under an already-held [`with_unafs`] mount sets this to ask the
/// enclosing hold to DISCARD the cached mount (drop the dirty in-flight transaction, re-mount fresh from
/// the committed root on the next access). Set only on the FAILURE path of [`native_acl_write_on`]; the
/// enclosing [`with_unafs`] consumes it before releasing the lock, so it is set and cleared strictly
/// within one serialized hold and can never leak into a later or read-only hold.
static MOUNT_DISCARD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// K9-PARITY: request the enclosing [`with_unafs`] hold discard the cached mount (see [`MOUNT_DISCARD`]).
pub(crate) fn request_mount_discard() {
    MOUNT_DISCARD.store(true, core::sync::atomic::Ordering::Relaxed);
}

/// K9-PARITY (test only): when set, [`native_acl_stage_row`] aborts PARTWAY through a row — after the
/// inode + name/fc/owner attributes have staged but before the grants — to exercise the mid-staging-
/// failure discard path. Default off, set transiently by the `k9_parity_check` witness only; NO
/// production caller touches it (an always-false atomic load in the staging body, the K3_TEST_FAIL_PERSIST
/// idiom).
#[doc(hidden)]
pub static TEST_FAIL_MIDSTAGE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// MASKEDBIND (SR10299): what the bound mount holds in RAM is abandoned. Called with MOUNT held.
fn mount_mark_stale(g: &mut Option<BoundMount>) {
    if let Some(b) = g.as_mut() {
        b.stale = true;
    }
}

/// A split write that could not reach its second hold asks for the mark (`splitwrite::run`); consumed inside the next hold.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static STALE_ASK: AtomicBool = AtomicBool::new(false);

/// Reloads of a stale mount, and the last one's time in microseconds.
static RELOADS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static RELOAD_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// MASKEDBIND (SR10299): bring a stale mount back to the committed state, inside the attempt's own MOUNT hold and on
/// whatever stack it has: no partition walk, no key, no reclaim drain. `true` = fresh. `false` = restart the attempt: a
/// busy disk leaves it stale for the next one, a disk that does not answer drops it, so the next bind says why.
///
/// STACK: this runs under the deepest hold of a syscall. The limit is 3152 B on aarch64 for this frame and `UnaFS::reload`'s
/// two, so that it is no new worst case there (LEDGER SR10299). Off the ELF: 128 + 448 + 1408 = 1984 B; x86 136 + 432 + 1376
/// = 1944 B (limit about 4 KB). Nothing here prints.
#[inline(never)]
fn mount_refresh(g: &mut Option<BoundMount>) -> bool {
    let Some(b) = g.as_mut() else { return false };
    let t0 = crate::hidstall::now_us();
    let ok = b.fs.reload_after(|d| d.device_mut().ra.invalidate()).is_ok();
    if TXN_BUSY.swap(false, Ordering::Relaxed) {
        return false; // still stale
    }
    if !ok {
        *g = None;
        return false;
    }
    b.stale = false;
    let handle = b.handle;
    crate::arch::without_interrupts(|| note_install(handle)); // the read arm runs with interrupts on
    RELOAD_US.store(crate::hidstall::now_us().saturating_sub(t0), Ordering::Relaxed);
    RELOADS.fetch_add(1, Ordering::Release);
    true
}

/// Every install of a mount, and every reload of one, tells the split read (a new epoch: a read planned before it runs
/// again) and the read arm which disk is bound. MOUNT held.
fn note_install(handle: block::BlockHandle) {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    splitread::note_bound(handle);
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    readarm::note_bound(handle);
    crate::arch::without_interrupts(|| *LAST_BOUND.lock() = Some(handle));
    VERDICT.store(0, Ordering::Release); BIND_FAILS.store(0, Ordering::Release);
}

/// `[unafs] mount reloaded`: said after the hold by the call that finds a new one, at most once a second.
#[cold]
#[inline(never)]
fn reload_say(n: u32) {
    static SAID_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = crate::hidstall::now_us() / 1000;
    let last = SAID_MS.load(Ordering::Relaxed);
    if (last == 0 || now.saturating_sub(last) >= 1000) && SAID_MS.compare_exchange(last, now.max(1), Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        RELOADS_SAID.store(n, Ordering::Relaxed);
        serial_println!("[unafs] mount reloaded n={} last_us={} (MASKEDBIND SR10299: an abandoned change dropped, the mount kept)", n, RELOAD_US.load(Ordering::Relaxed));
    }
}
static RELOADS_SAID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Drop the cached live mount so the next [`with_unafs`] re-reads the volume
/// from disk with a fresh in-RAM bitmap/journal — a genuine remount, not a
/// RAM-cache re-read. The dropped instance's `Drop` flushes its
/// already-consistent metadata; the fresh mount then observes only what
/// actually reached the medium. This is the durability-proof primitive the K4
/// witness uses to prove a write survived being committed to the block device.
pub fn force_remount() { BIND_FAILS.store(0, Ordering::Release); // BINDPACE (SR10665): a remount somebody asked for is tried at once
    crate::arch::without_interrupts(|| { #[cfg(all(target_arch = "x86_64", feature = "wc"))] { if !crate::video::renderwedge::wait_unlocked(&MOUNT, crate::video::renderwedge::W_UNAFS) { return ; } } #[cfg(all(target_arch = "x86_64", feature = "wc"))] let _tk = lockcensus::Take::peek(&MOUNT); // F39UNAFSLOCKONE (B1125): the remount's hold (the instance's write-back) censused (:1017 untouched; LINE-NEUTRAL). TRASHLOCK (B523): RENDERWEDGE's bounded pre-wait (B520 :793's shape); past the bound the remount is skipped (nothing was touched). ⚠ SAME-LINE fold: :1017's `MOUNT.lock()` keeps its line and column
        *MOUNT.lock() = None;
    });
}

// =====================================================================================================
// K6: the NATIVE ACL SEAM — the U6 owner/grants ACL stored as native unafs TYPED ATTRIBUTES, retiring
// the FAT-bridge `UNAFS.ATR` sidecar. The unafs volume is a DEDICATED ATTRIBUTE volume this arc (VFS
// verdict 2): the kernel is its only client, there is NO user-visible unafs namespace.
// =====================================================================================================
//
// LAYOUT. Each owned FAT file has exactly one unafs file in the volume root, named `acl-<lba>-<off>`
// (hex of its FAT directory-slot identity `(dir_lba, dir_off)` — the same runtime key the in-RAM
// `OWNED_FILES` table uses, so a runtime persist/clear is an O(1) `resolve_path`, not a scan). The
// file carries typed attributes:
//   `name`  : String  — the FAT 8.3 name (the DURABLE rebuild key; a recycled slot is only a hint,
//                       so mount re-resolves BY NAME exactly like `atr_rebuild_into_owned`);
//   `fc`    : Int      — first_cluster (identity corroboration; 0 = unknown/0-length);
//   `owner` : String  — the owner principal's canonical native string (`principal_native_string`);
//   `grants:<grantee>` : String — one attribute per grant, KEY = `grant_native_key(grantee)`,
//                                  VALUE = `rights_native_value(rights)`.
// The owner/grant byte strings are pre-projected by the caller (`syscall.rs`, the K4-ready codec) so
// this module stays ACL-policy-agnostic: it carries opaque `&[u8]` key/value pairs and never derives
// a principal. The reverse projection (native string -> `PrincipalRecord`) lives with the codec.
//
// COHERENCE + ORDERING. Every access flows through the one process-wide, IRQ-masked [`with_unafs`]
// mount and each attribute mutation is a journaled `set_attribute`/`remove_attribute`/`unlink` (the K4
// write path — new-extents-first, single-block metadata swap, free-last: a power cut LEAKS, never
// dangles). K5B (2026-07-15, the NAMESPACE-unfreeze): the K3 two-phase (durable-first) and K5
// (anti-resurrection) orderings are PRESERVED by the callers in `syscall.rs` fusing on THIS mount lock —
// each persist site takes its OWNED_FILES snapshot, performs the journaled write (`native_acl_write_on`),
// and commits in-RAM all inside ONE `with_unafs` hold, so MOUNT itself serializes the persisters (the
// K5B invariant); the FAT `NAMESPACE` lock is no longer held across any ACL disk write, with ONE exception since
// MOVEWIN R2 (SR10271, M10): `FatBackend::rename` (fs/vfs.rs) and `FatFs::resolve_duplicates`' per-pair retire
// (fs/fat.rs `resolve_pair`) hold NAMESPACE (IRQ-masked) across the owner row's move and clear, so no EL0 path sees a
// relocated name without its row. Worst span per move or resolved pair: one journaled `native_acl_write` (owner and
// grants; plus one `native_acl_clear` if the RAM row then fails) and one `native_acl_clear` of the old slot, on top of
// the directory writes. Lock order:
// `NAMESPACE ⊃ MOUNT ⊃ OWNED_FILES` (no path ever takes MOUNT then NAMESPACE, nor OWNED_FILES then
// MOUNT; OWNED_FILES stays a take-and-release leaf).

/// K6: the volume-root file name for the ACL row of the FAT file at `(dir_lba, dir_off)`.
fn acl_file_name(dir_lba: u64, dir_off: u32) -> String {
    format!("acl-{:x}-{:x}", dir_lba, dir_off)
}

/// K6: one ACL row read back from the native attribute volume. Byte strings are the on-disk native
/// projections; the caller reverses them into principals. `name` is the durable FAT re-resolve key.
pub struct NativeAclRow {
    /// BUSYLEFT (SR10242): the row's key — the `(dir_lba, dir_off)` its ACL file is named by.
    pub dir_lba: u64,
    pub dir_off: u32,
    pub name: String,
    pub first_cluster: u32,
    pub owner: Vec<u8>,
    /// `(grant_native_key, rights_native_value)` byte strings, one per grant.
    pub grants: Vec<(Vec<u8>, Vec<u8>)>,
}

/// True iff `e` is the "absent" signal (a missing file/name), which the idempotent clear/read paths
/// treat as "nothing there", distinct from a real I/O error.
pub(crate) fn is_absent(e: &FileSystemError) -> bool {
    matches!(e, FileSystemError::NotFound | FileSystemError::RootMissing)
}

/// K6: write (create-or-replace) the ACL row for `(dir_lba, dir_off)` — the `atr_persist_row` /
/// `atr_write_grant_row_locked` native successor. Rewrites owner + grants WHOLESALE: stale `grants:*`
/// attributes not present in `grants` are removed first, so a revoke (a narrower grant set) durably
/// drops the revoked edge. `owner`/grant strings are the caller's pre-projected native bytes. Returns
/// `true` iff every journaled step committed; `false` on any mount or write error (the caller treats a
/// persist failure as non-fatal for a grow/re-persist, or fail-closed for a create).
#[track_caller] pub fn native_acl_write(
    dir_lba: u64,
    dir_off: u32,
    name: &str,
    first_cluster: u32,
    owner: &[u8],
    grants: &[(&[u8], &[u8])],
) -> bool {
    native_acl_write_r(dir_lba, dir_off, name, first_cluster, owner, grants).unwrap_or(false)
}

/// [`native_acl_write`] with the mount's own verdict: `Err(Busy)` = refused for now, nothing written.
#[track_caller] pub fn native_acl_write_r(
    dir_lba: u64,
    dir_off: u32,
    name: &str,
    first_cluster: u32,
    owner: &[u8],
    grants: &[(&[u8], &[u8])],
) -> Result<bool, MountError> {
    with_unafs_write(|fs| native_acl_write_on(fs, dir_lba, dir_off, name, first_cluster, owner, grants))
}

/// K5B: the body of [`native_acl_write`], against an ALREADY-HELD coherent mount. The persist sites
/// (`syscall.rs`) call this inside their single fused `with_unafs` hold — snapshot, THIS journaled write,
/// and the in-RAM commit all under one MOUNT hold (the K5B invariant) — so they must not re-enter
/// `with_unafs` (the MOUNT spinlock is non-reentrant). Same contract as the wrapper: `true` iff every
/// journaled step committed.
///
/// K9-MASKCUT (SECURITY.md §K1 K9): adopt the UNAFS-BATCH staged-transaction shape at this ACL-persist
/// choke point — stage the ENTIRE row (create/resolve + stale-grant removal + name/fc/owner/grant
/// rewrites) with autocommit OFF and land it in ONE root flip, instead of one flip per attribute. This
/// cuts the sector/flip count inside the K5B per-core IRQ-masked `with_unafs` window (the crate's own
/// batched-sync win, applied to the kernel ACL path). No change to WHAT is written, nor to the K5B fusion:
/// the caller's snapshot -> THIS write -> in-RAM commit still all run under the one MOUNT hold; only this
/// write's internal flip count shrinks. All three fused persist sites (`sys_fgrant_revoke_2phase`,
/// `native_persist_grants`, `native_persist_grow`, plus create/rename) funnel through here, so the cut is
/// uniform.
///
/// SCOPE-GUARD (the M1 requirement): the staging body ([`native_acl_stage_row`]) owns every early return;
/// this wrapper has NO early return between `set_autocommit(false)` and the unconditional
/// `set_autocommit(true)`, so a staging failure can never leak the autocommit-OFF state onto the
/// process-wide cached mount (which would silently drop a later writer's commit). Production always enters
/// autocommit-ON (the K8a witness is the only other toggler and never nests a persist inside its hold), so
/// restoring to ON is the invariant, not a guess.
///
/// DURABLE-FIRST (K3, preserved — strengthened on the success path): on staging success we commit ONCE, so
/// a crash lands EITHER the old row OR the whole new row, never a partial row (as the per-op path could).
/// On staging FAILURE we do NOT commit — no root flip, nothing durable changes, the old row stands, the
/// caller sees `false` -> `-EIO`, in-RAM intact. RESIDUAL (pre-existing and equal to the autocommit-ON
/// path, documented not introduced): a mid-op I/O/`NoSpace` failure leaves uncommitted in-flight blocks on
/// the shared cached mount that a later persist's commit would flush — the crate exposes no PUBLIC in-place
/// unwind (`txn_unwind` is private; `create_files_batch` cannot express create-or-replace-with-removal), so
/// the brief's "reload from committed root" is not expressible here. The autocommit-ON path shares this
/// exact class (a failed op's writes are also left uncommitted-in-flight). True closure = a crate-side
/// public rollback, out of the pi lane (see SECURITY.md §K1 K9 and the landing report).
pub fn native_acl_write_on(
    fs: &mut KernelUnaFS,
    dir_lba: u64,
    dir_off: u32,
    name: &str,
    first_cluster: u32,
    owner: &[u8],
    grants: &[(&[u8], &[u8])],
) -> bool {
    #[cfg(feature = "nsspan")] let _cs0 = fs.commit_stats(); fs.set_autocommit(false);
    let staged = native_acl_stage_row(fs, dir_lba, dir_off, name, first_cluster, owner, grants);
    // Commit ONLY on full staging success: a failed stage flips no root (durable-first — old row intact).
    let ok = staged && fs.commit().is_ok();
    // K9-PARITY: on FAILURE (staging aborted OR the single commit errored) the mount carries uncommitted
    // in-flight blocks — ask the enclosing `with_unafs` hold to discard the cached mount so no later
    // persist's commit flushes this orphaned residue. The root never flipped, so nothing durable changed
    // (K3); this only reloads the committed root. See `with_unafs` and SECURITY.md §K1 K9.
    if !ok {
        request_mount_discard();
    }
    fs.set_autocommit(true); #[cfg(feature = "nsspan")] { let cs1 = fs.commit_stats(); ACL_PERSIST_FLIPS.fetch_max(cs1.commits.wrapping_sub(_cs0.commits), core::sync::atomic::Ordering::Relaxed); ACL_PERSIST_BLOCKS.fetch_max(cs1.blocks_written.wrapping_sub(_cs0.blocks_written), core::sync::atomic::Ordering::Relaxed); }
    ok
}

/// K9-MASKCUT: the STAGING body — create-or-resolve the ACL file and (re)write its typed attributes as a
/// sequence of journaled `set_attribute`/`remove_attribute` ops. The caller ([`native_acl_write_on`]) holds
/// autocommit OFF around this and issues the SINGLE commit, so these ops stage into one transaction (one
/// root flip) rather than one flip apiece. Owns every early return; returns `true` iff every op staged
/// cleanly. Body is the pre-K9 `native_acl_write_on` verbatim — no change to what is written.
fn native_acl_stage_row(
    fs: &mut KernelUnaFS,
    dir_lba: u64,
    dir_off: u32,
    name: &str,
    first_cluster: u32,
    owner: &[u8],
    grants: &[(&[u8], &[u8])],
) -> bool {
    let owner_s = match core::str::from_utf8(owner) {
        Ok(s) => s,
        Err(_) => return false,
    };
    {
        let root = fs.superblock().root_inode;
        let fname = acl_file_name(dir_lba, dir_off);
        let id = match fs.resolve_path(&format!("/{}", fname)) {
            Ok(id) => id,
            Err(ref e) if is_absent(e) => match fs.create_file(root, fname) {
                Ok(id) => id,
                Err(_) => return false,
            },
            Err(_) => return false,
        };
        // Remove any stale grant attributes no longer in the caller's set (the revoke path).
        let stale: Vec<String> = match fs.read_inode(id) {
            Ok(ino) => ino
                .attributes
                .keys()
                .filter(|k| k.starts_with("grants:"))
                .filter(|k| !grants.iter().any(|(gk, _)| *gk == k.as_bytes()))
                .cloned()
                .collect(),
            Err(_) => return false,
        };
        for k in stale {
            if fs.remove_attribute(id, &k).is_err() {
                return false;
            }
        }
        // Refresh the durable key fields + owner + the current grant set (journaled writes).
        if fs
            .set_attribute(id, "name".to_string(), AttributeValue::String(name.to_string()))
            .is_err()
            || fs
                .set_attribute(id, "fc".to_string(), AttributeValue::Int(first_cluster as i64))
                .is_err()
            || fs
                .set_attribute(id, "owner".to_string(), AttributeValue::String(owner_s.to_string()))
                .is_err()
        {
            return false;
        }
        // K9-PARITY (test only): mid-staging failure injection. Fires HERE — after a fresh inode + the
        // name/fc/owner attributes have already staged into the autocommit-OFF transaction — so the abort
        // leaves a near-complete, UNCOMMITTED row (the worst-case residue the discard must swallow). Never
        // set in production; the `k9_parity_check` witness sets it transiently. See `with_unafs`.
        if TEST_FAIL_MIDSTAGE.load(core::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        for (gk, rv) in grants {
            let (ks, vs) = match (core::str::from_utf8(gk), core::str::from_utf8(rv)) {
                (Ok(k), Ok(v)) => (k, v),
                _ => return false,
            };
            if fs
                .set_attribute(id, ks.to_string(), AttributeValue::String(vs.to_string()))
                .is_err()
            {
                return false;
            }
        }
        true
    }
}

/// BUSYLEFT (SR10242): an ACL row read that did not answer — never "no row" (that made an owned file PUBLIC, and a
/// revoke's disk half skipped its write). `busy`: the storage-busy refusal (re-asked by the caller's `Deferred`).
#[derive(Clone, Copy, Debug)]
pub struct AclUnreadable {
    pub busy: bool,
    pub at: &'static str,
    /// READSIDEFIX (SR10249): the answer in the ONE absence test's words.
    pub answer: wholefile_core::presence::Answer,
    /// READSIDEFIX (SR10249): the failure came after the store's volume was LOCATED (a mount the crate refused, the root
    /// listing, a row): proof the store exists. A busy or a locate/partition error at mount is not.
    pub located: bool,
}

impl AclUnreadable {
    fn of(m: &MountError) -> Self {
        let answer = answer_of(m);
        AclUnreadable { busy: answer == wholefile_core::presence::Answer::Busy, at: "mount", answer, located: matches!(m, MountError::Fs(_)) }
    }

    /// A located volume's read that failed at `at` (the listing, a row, a name).
    pub const fn failed(at: &'static str) -> Self {
        AclUnreadable { busy: false, at, answer: wholefile_core::presence::Answer::Failed, located: true }
    }
}

/// READSIDEFIX (LEDGER SR10249): a mount failure in the ONE absence test's words — the kernel's four variants here, the
/// crate's partition and filesystem refusals through `unafs::presence` (host tested there). A block-layer busy that
/// reached the parser as a device error (outside `with_unafs`, nothing reads the latch) is Busy, never Failed.
pub fn answer_of(e: &MountError) -> wholefile_core::presence::Answer {
    use wholefile_core::presence::Answer;
    match e {
        MountError::NoStorage => Answer::NoDevice,
        MountError::BadSectorSize(_) | MountError::NoVolume => Answer::NoVolume,
        MountError::Busy | MountError::OtherVolume => Answer::Busy,
        MountError::Part(PartError::Device(d)) if sector_busy(d) => Answer::Busy,
        MountError::Part(p) => ::unafs::presence::of_part(p),
        MountError::Fs(f) => ::unafs::presence::of_fs(f),
    }
}

/// READSIDEFIX (SR10249): the words `SdSectorDevice` gives a block-layer `Busy` (written by [`map_block_err`] alone).
const SECTOR_BUSY: &str = "block layer: Busy";

/// READSIDEFIX (SR10249): is this sector error the block layer's busy refusal?
pub(crate) fn sector_busy(e: &SectorError) -> bool {
    matches!(e, SectorError::Io(m) if m == SECTOR_BUSY)
}

/// BUSYLEFT (SR10242): is this mount failure PROOF that no native ACL store exists (so no row can exist)? Only: no
/// block device, a sector size the store cannot have, no valid partition table, every partition's block 0 READ and
/// none UnaFS, or a superblock without the magic (a torn superblock on a volume whose block 0 carried it: SECURITY's
/// whole-volume doubt rule, revert to PUBLIC). Everything else — busy, a device error, a keyed volume before its key,
/// an incompatible or read-only volume, any nested storage error — is no answer, and the caller holds.
pub fn store_absent(e: &MountError) -> bool {
    wholefile_core::presence::is_absent(answer_of(e)) // READSIDEFIX (SR10249): the ONE absence test (the set is unchanged; it is shared now)
}

/// K6: read back the ACL row for `(dir_lba, dir_off)`: `Ok(Some)` the row, `Ok(None)` no row (or no native store at
/// all, proven by [`store_absent`]), `Err` the row could not be read (BUSYLEFT SR10242). The read is pure. Used by the
/// migration read-back verify and by a native single-row lookup.
#[track_caller] pub fn native_acl_read(dir_lba: u64, dir_off: u32) -> Result<Option<NativeAclRow>, AclUnreadable> {
    match with_unafs_read(|fs| native_acl_read_on(fs, dir_lba, dir_off)) {
        Ok(r) => r,
        Err(m) if store_absent(&m) => Ok(None),
        Err(m) => Err(AclUnreadable::of(&m)),
    }
}

/// K5B: the body of [`native_acl_read`], against an ALREADY-HELD coherent mount — for callers already
/// inside their fused `with_unafs` hold (re-entering the non-reentrant MOUNT spinlock would deadlock).
/// BUSYLEFT (SR10242): only a missing ACL file is `Ok(None)`; a resolve or inode read that fails is `Err`.
pub fn native_acl_read_on(fs: &mut KernelUnaFS, dir_lba: u64, dir_off: u32) -> Result<Option<NativeAclRow>, AclUnreadable> {
    let fname = acl_file_name(dir_lba, dir_off);
    let id = match fs.resolve_path(&format!("/{}", fname)) {
        Ok(id) => id,
        Err(ref e) if is_absent(e) => return Ok(None),
        Err(_) => return Err(AclUnreadable::failed("resolve")),
    };
    native_acl_row_of(fs, id, dir_lba, dir_off)
}

/// K6: extract a [`NativeAclRow`] from an already-resolved ACL-file inode. A row with no `owner` / `name`
/// attribute is `Ok(None)` (public / not an ACL: content that READ, SECURITY's doubt rule). An inode that does not
/// read is `Err` (BUSYLEFT SR10242). Shared by the single-row read and the scan.
fn native_acl_row_of(fs: &mut KernelUnaFS, id: u64, dir_lba: u64, dir_off: u32) -> Result<Option<NativeAclRow>, AclUnreadable> {
    let ino = fs.read_inode(id).map_err(|_| AclUnreadable::failed("row"))?;
    let owner = match ino.attributes.get("owner") {
        Some(AttributeValue::String(s)) => s.as_bytes().to_vec(),
        _ => return Ok(None),
    };
    let name = match ino.attributes.get("name") {
        Some(AttributeValue::String(s)) => s.clone(),
        _ => return Ok(None),
    };
    let first_cluster = match ino.attributes.get("fc") {
        Some(AttributeValue::Int(v)) => *v as u32,
        _ => 0,
    };
    let mut grants: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for (k, v) in ino.attributes.iter() {
        if let (true, AttributeValue::String(rv)) = (k.starts_with("grants:"), v) {
            grants.push((k.as_bytes().to_vec(), rv.as_bytes().to_vec()));
        }
    }
    Ok(Some(NativeAclRow { dir_lba, dir_off, name, first_cluster, owner, grants }))
}

/// BUSYLEFT (SR10242): the key of an ACL file name (`acl-<lba hex>-<off hex>`); `None` = not one of ours.
fn acl_key_of(name: &str) -> Option<(u64, u32)> {
    let rest = name.strip_prefix("acl-")?;
    let (l, o) = rest.split_once('-')?;
    Some((u64::from_str_radix(l, 16).ok()?, u32::from_str_radix(o, 16).ok()?))
}

/// K6: clear the ACL row for `(dir_lba, dir_off)` — the `atr_clear_row` native successor. Deletes the
/// unafs ACL file (journaled), reverting the FAT file to public. Idempotent: an absent row is already
/// clear (`true`); only a real mount/I-O error is `false`.
#[track_caller] pub fn native_acl_clear(dir_lba: u64, dir_off: u32) -> bool {
    clear_said(native_acl_clear_r(dir_lba, dir_off))
}

/// [`native_acl_clear`], only while `still` answers true, asked under the mount hold (a file created since in the freed
/// slot sets its RAM row before it writes its durable one).
#[track_caller] pub fn native_acl_clear_if(dir_lba: u64, dir_off: u32, still: impl Fn() -> bool) -> bool {
    clear_said(with_unafs_write(|fs| {
        if !still() {
            return true;
        }
        let root = fs.superblock().root_inode;
        let fname = acl_file_name(dir_lba, dir_off);
        match fs.unlink(root, &fname) {
            Ok(_) => true,
            Err(ref e) if is_absent(e) => true, // already public on disk
            Err(_) => false,
        }
    }))
}

/// A clear that found no store to clear counts as done.
fn clear_said(r: Result<bool, MountError>) -> bool {
    match r {
        Ok(ok) => ok,
        // Media without a unafs volume (or no block device) holds no native row — nothing persisted
        // to clear (benign, like the sidecar's NotFound). Only a real mount/parse failure is an error.
        Err(ref m) if store_absent(m) => true, // BUSYLEFT (SR10242): the one absence test
        Err(_) => false,
    }
}

/// [`native_acl_clear`] with the mount's own verdict: `Err(Busy)` = refused for now, nothing cleared.
#[track_caller] pub fn native_acl_clear_r(dir_lba: u64, dir_off: u32) -> Result<bool, MountError> {
    with_unafs_write(|fs| {
        let root = fs.superblock().root_inode;
        let fname = acl_file_name(dir_lba, dir_off);
        match fs.unlink(root, &fname) {
            Ok(_) => true,
            Err(ref e) if is_absent(e) => true, // already public on disk
            Err(_) => false,
        }
    })
}

/// The slots the stored owner rows are for (their file names say). `Ok(None)` = the store's folder could not be read.
#[track_caller] pub fn native_acl_slots_r() -> Result<Option<Vec<(u64, u32)>>, MountError> {
    with_unafs_read(|fs| {
        let root = fs.superblock().root_inode;
        let entries = fs.ls(root).ok()?;
        Some(
            entries
                .iter()
                .filter(|e| e.kind == ::unafs::FileKind::File)
                .filter_map(|e| {
                    let (l, o) = e.name.strip_prefix("acl-")?.split_once('-')?;
                    Some((u64::from_str_radix(l, 16).ok()?, u32::from_str_radix(o, 16).ok()?))
                })
                .collect(),
        )
    })
}

/// K6: every ACL row on the volume — the mount-time rebuild source (the native successor of `atr_rebuild_into_owned`
/// reads this and re-resolves each `name` on the FAT volume). Skips non-`acl-` files and rows without an owner.
/// BUSYLEFT (SR10242): `Ok(empty)` only when no native store exists ([`store_absent`]); a mount, listing or row read
/// that fails is `Err` — never an empty list (that installed no owner: every owned file PUBLIC).
#[track_caller] pub fn native_acl_scan() -> Result<Vec<NativeAclRow>, AclUnreadable> {
    let r = with_unafs_read(|fs| {
        let root = fs.superblock().root_inode;
        let mut out = Vec::new();
        let entries = fs.ls(root).map_err(|_| AclUnreadable::failed("ls"))?;
        for e in entries {
            if e.kind != ::unafs::FileKind::File {
                continue;
            }
            let Some((lba, off)) = acl_key_of(&e.name) else { continue };
            if let Some(row) = native_acl_row_of(fs, e.inode_id, lba, off)? {
                out.push(row);
            }
        }
        Ok(out)
    });
    match r {
        Ok(v) => v,
        Err(m) if store_absent(&m) => Ok(Vec::new()),
        Err(m) => Err(AclUnreadable::of(&m)),
    }
}

// =====================================================================
// K8c: the snapshot READ path under CURRENT-ACL enforcement.
//
// Ruling of record (Peter, 2026-07-16, "we want high security"): snapshot
// reads are governed by the LIVE object's CURRENT ACL, re-evaluated at read
// time. Revocation is total — a principal that cannot read the live object
// cannot read ANY snapshot of it. Snapshots preserve bytes, never authority.
//
// ONE evaluator at this layer ([`read_authz`]): every snapshot-read surface
// (`snap cat`, `snap ls`, [`snapshot_read`]) defers to it, keyed on the LIVE
// inode identity. HONESTY NOTE (lens A fold, 2026-07-16): this enforces the
// same SEMANTICS as the live syscall path — current-ACL, CAP_READ-equivalent
// grant rights (ONE decoder, [`rights_from_native`] below, which the syscall
// layer's grant machinery delegates to; the bit is const-asserted equal to
// CAP_READ — never a lookalike), fail-closed on a deleted object — but it is a
// kernel-verb-layer evaluator DISTINCT from the syscall layer's
// OwnedFile/FileGrant machinery. Unifying the two evaluators is a ledgered
// follow-up (SECURITY.md K8c entry). A native unafs object carries its ACL as
// its own typed attributes — `owner` (String) and one `grants:<principal>` per
// grantee holding an `rw`/`r`/`w` rights value (the K6 convention
// `rights_native_value` writes).
// =====================================================================

/// The principal a kernel-authority surface (the shell) presents. Kernel
/// authority reads any LIVE object; it is NOT a bypass of the deleted-object
/// fail-closed edge (see [`read_authz`]).
pub const KERNEL_PRINCIPAL: &str = "kernel";

/// The READ right bit of the capability model — BY DEFINITION equal to the
/// syscall layer's `CAP_READ` (1 << 0), const-asserted there so the two can
/// never drift (this module compiles in every aarch64 config; the syscall
/// layer is baremetal-gated, hence the bit lives here and the assert there).
pub(crate) const RIGHT_READ: u32 = 1 << 0;
/// The WRITE right bit — equal to the syscall layer's `CAP_WRITE` (1 << 1),
/// const-asserted there.
pub(crate) const RIGHT_WRITE: u32 = 1 << 1;

/// THE canonical decoder for a grant's native rights value (the K6 `rw`/`r`/
/// `w`/`-` encoding `rights_native_value` writes): `rw`->R|W, `r`->R, `w`->W;
/// anything else -> 0 (no rights = not a live grant). ONE implementation:
/// the syscall layer's mount-time ACL rebuild (`rights_from_native` in
/// `arch/aarch64/syscall.rs`) DELEGATES here, so the verb-layer authz and the
/// syscall-layer grant machinery decode rights through the same function.
pub(crate) fn rights_from_native(s: &[u8]) -> u32 {
    match s {
        b"rw" => RIGHT_READ | RIGHT_WRITE,
        b"r" => RIGHT_READ,
        b"w" => RIGHT_WRITE,
        _ => 0,
    }
}

/// A current-ACL read decision, traced honestly on the serial log so the
/// deleted-from-live fail-closed edge is visible, never silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAuthz {
    /// The principal may read (owner, grantee, kernel authority, or a public
    /// live object with no owner row).
    Permit,
    /// The live object exists but its current ACL admits neither this principal
    /// nor kernel authority — revocation of a formerly-granted principal lands
    /// here, and it withholds the snapshot bytes too (revocation reaches the past).
    DenyAcl,
    /// The live object is GONE (deleted from the live tree): there is no live
    /// ACL row, so the fail-closed default refuses — for EVERY principal,
    /// kernel authority included. Deletion is the ultimate revocation; the
    /// retained bytes survive on disk but no one reads them through this path.
    DenyNoLiveObject,
}

/// The current-ACL READ evaluator every snapshot-read surface defers to (K8c).
/// It consults ONLY the LIVE inode `live_id` (its `owner` + `grants:<principal>`
/// attributes), never a snapshot's, so a snapshot read inherits exactly the live
/// object's present-day authority. Same SEMANTICS as the syscall layer's live
/// read check; a distinct evaluator (see the section note above).
///
/// Order matters: the deleted-object check comes FIRST, before the kernel-
/// authority shortcut, so a deleted live object fails closed uniformly (the
/// brief's explicit ruling — no owner row = refuse; documented consequence:
/// even the kernel shell cannot read a snapshot of a deleted object through
/// this path). Then kernel authority permits; then a public object (no `owner`)
/// permits; then the owner permits; then a `grants:<principal>` row permits
/// ONLY if its rights value carries the READ right — decoded by
/// [`rights_from_native`], the ONE decoder the syscall layer's grant machinery
/// also uses (it delegates here), tested against [`RIGHT_READ`] == the syscall
/// layer's `CAP_READ` bit, const-asserted (lens A fix: a write-only `w` grant
/// reads NEITHER live NOR snapshot — the grant model's exact CAP_READ
/// semantics, not key-presence). Else DenyAcl.
pub fn read_authz(fs: &mut KernelUnaFS, live_id: u64, principal: &str) -> ReadAuthz {
    // Fail closed on a live object that no longer exists — checked before the
    // kernel shortcut so deletion is a total, uniform revocation.
    let ino = match fs.read_inode(live_id) {
        Ok(i) => i,
        Err(_) => return ReadAuthz::DenyNoLiveObject,
    };
    if principal == KERNEL_PRINCIPAL {
        return ReadAuthz::Permit;
    }
    read_verdict(fs, &ino, principal, None) // PATHAUTH3 R1b (SR10269): the effective row (own, else the nearest ancestor's); `read_authz_at` passes the path
    // (LINE-NEUTRAL: the old owner / public / grants rule moved into `read_verdict` at the file tail, over the row
    // that governs the object rather than the object's own row only.)
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
}

/// The result of a current-ACL snapshot read.
#[derive(Debug, Clone, PartialEq)]
pub enum SnapReadResult {
    /// Permitted — the retained bytes AS OF the snapshot.
    Ok(Vec<u8>),
    /// The path does not resolve within the snapshot (never existed there).
    NotInSnapshot,
    /// The current ACL refused the read; the decision (`DenyAcl` /
    /// `DenyNoLiveObject`) is carried so the caller can trace WHY.
    Refused(ReadAuthz),
    /// No retained root carries this generation (dropped or never taken).
    SnapshotMissing,
}

/// Read a file from a retained root under CURRENT-ACL enforcement (K8c). The
/// object is resolved in the SNAPSHOT (frozen bytes), but the authority is the
/// LIVE object of the same stable logical id, decided by [`read_authz`]
/// (live-read semantics: current-ACL, CAP_READ grant rights, fail-closed on a
/// deleted object). Permitted → the snapshot's bytes; refused → the traced
/// reason (an impostor or rights-lacking grantee is `DenyAcl`, a live-deleted
/// object is `DenyNoLiveObject`, fail-closed).
#[track_caller] pub fn snapshot_read(
    generation: u64,
    path: &str,
    principal: &str,
) -> Result<SnapReadResult, MountError> {
    with_unafs_read(|fs| {
        // Phase 1: resolve the object's logical id in the snapshot (frozen view
        // borrows fs; scope it so the ACL check below can re-borrow fs).
        let sid = {
            let mut view = match fs.open_snapshot(generation) {
                Ok(v) => v,
                Err(FileSystemError::SnapshotNotFound(_)) => {
                    return SnapReadResult::SnapshotMissing
                }
                Err(_) => return SnapReadResult::NotInSnapshot,
            };
            match view.resolve_path(path) {
                Ok(id) => id,
                Err(_) => return SnapReadResult::NotInSnapshot,
            }
        };

        // Phase 2: CURRENT-ACL — authorize against the LIVE inode of that id.
        match read_authz_at(fs, sid, principal, Some(path)) {
            ReadAuthz::Permit => {}
            deny => return SnapReadResult::Refused(deny),
        }

        // Phase 3: permitted — hand back the retained bytes (reopen the view;
        // the phase-1 borrow is released).
        let mut view = match fs.open_snapshot(generation) {
            Ok(v) => v,
            Err(FileSystemError::SnapshotNotFound(_)) => {
                return SnapReadResult::SnapshotMissing
            }
            Err(_) => return SnapReadResult::NotInSnapshot,
        };
        let size = match view.read_inode(sid) {
            Ok(i) => i.size,
            Err(_) => return SnapReadResult::NotInSnapshot,
        };
        match view.read_data(sid, 0, size) {
            Ok(bytes) => SnapReadResult::Ok(bytes),
            Err(_) => SnapReadResult::NotInSnapshot,
        }
    })
}

/// The K3HELLO.TXT fixture contents, byte-pinned against what `arroyo kernel8`
/// stages into the unafs volume.
const K3_HELLO: &[u8] = b"Hello from native UnaFS on the Pi 4!\n";
/// K3PAT.BIN: 12 KiB, byte i = (i*7+3)&0xFF — three unafs blocks, so reading it
/// walks extents, not just a single block.
const K3_PAT_LEN: u64 = 12288;

/// K3-mount witness (locate + mount + superblock sanity + seam bound-check;
/// root `ls` + byte-verified reads through resolve/extent walking).
///
/// bit5 (root `ls`) requires the two staged fixture files present + readable and
/// every other root entry to be a legitimate native ACL row file (`acl-*`, the
/// on-disk sidecar successor that boot migration + `native_acl_write` place in
/// this root) — NOT an exact count of two, which dropped the bit (`w=0x1df`) on
/// any metal card carrying a live owner row. A leaked scratch fixture still fails
/// the bit, so the self-clean discipline stays protected.
///
/// Called at the tail of the aarch64 `u7_launcher` fixture chain (the
/// `k4_ready_selftest` idiom): one-shot, read-only, and its serial evidence is
/// the uncounted `:: K3-mount: … ::` line — never a `-> PASS` fixture line, so
/// the 23-PASS battery stays byte-equivalent. On media without a UnaFS
/// partition it reports a skip, not a failure.
///
/// K4 update: the read path now runs through the coherent [`with_unafs`] mount
/// (no per-call mount → no `Drop`-time metadata write on this pure read), and
/// bit4 no longer writes to the volume (K3 relied on the RO seam refusing a
/// write to `base_lba`; with real writes that would zero the superblock).
/// bit4 instead proves the now-live write seam is bound-checked: a write to an
/// out-of-range LBA is refused before it can touch the medium. Writes proper
/// are proven by the `K4-write` witness.
pub fn k3_mount_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    // No unafs partition staged (e.g. an old card): honest skip, not a FAIL.
    let span = match locate() {
        Ok(span) => span,
        Err(e) => {
            serial_println!(":: K3-mount: no unafs volume ({:?}) — skipped ::", e);
            return;
        }
    };

    let mut w = 0u32;

    // bit0: the partition span is sane (non-empty, on-device).
    if span.block_count > 0 {
        w |= 1 << 0;
    }

    // The read bits, computed against the ONE coherent mount (a pure read: it
    // never mutates, so it never triggers a metadata write-back).
    let read_bits = with_unafs(|fs| {
        let mut r = 0u32;
        // bit1: superblock magic is the frozen on-disk signature.
        if fs.superblock().magic == ::unafs::superblock::MAGIC {
            r |= 1 << 1;
        }
        // bit2: version + block size are the pinned format constants.
        if (::unafs::superblock::MIN_SUPPORTED_VERSION..=::unafs::superblock::VERSION).contains(&fs.superblock().version)
            && fs.superblock().block_size as u64 == ::unafs::BLOCK_SIZE
        {
            r |= 1 << 2;
        }
        // bit3: the volume fits the partition that carries it.
        if fs.superblock().block_count <= span.block_count {
            r |= 1 << 3;
        }

        // bit5: `ls /` finds the two staged fixture FILES, and every OTHER root entry
        // is a legitimate native ACL row file (`acl-<lba>-<off>`, see `acl_file_name`).
        //
        // The native ACL store — the sidecar's on-disk successor (K6/K7) — writes its
        // rows AS FILES into THIS root: boot-time `native_migrate_from_sidecar` (run at
        // the head of `u7_launcher`, BEFORE this witness) materialises a real owned
        // file's committed row into an `acl-*` file the moment a metal card carries one.
        // That row is durable, by-design security state (never residue), so an exact
        // `entries.len() == 2` was over-strict against legitimate volumes and dropped
        // this bit (`w=0x1df`) on any card with a live owner row. The honest assertion:
        // both fixtures present + readable, and no UNEXPECTED entry — a leaked scratch
        // fixture (K4TEST/K8CUT/…, none `acl-`-prefixed) still fails this bit, so the
        // fixtures' self-clean discipline stays genuinely protected.
        if let Ok(entries) = fs.ls(fs.superblock().root_inode) {
            let hello = entries
                .iter()
                .find(|e| e.name == "K3HELLO.TXT" && e.kind == ::unafs::FileKind::File);
            let pat = entries
                .iter()
                .find(|e| e.name == "K3PAT.BIN" && e.kind == ::unafs::FileKind::File);
            let only_fixtures_and_acl = entries.iter().all(|e| {
                e.name == "K3HELLO.TXT" || e.name == "K3PAT.BIN" || e.name.starts_with("acl-")
            });
            if hello.is_some() && pat.is_some() && only_fixtures_and_acl {
                r |= 1 << 5;
            }
        }

        // bit6: resolve + read K3HELLO.TXT — every byte matches the pinned text.
        if let Ok(id) = fs.resolve_path("/K3HELLO.TXT") {
            if let (Ok(inode), Ok(data)) =
                (fs.read_inode(id), fs.read_data(id, 0, K3_HELLO.len() as u64 + 8))
            {
                if inode.size == K3_HELLO.len() as u64 && data == K3_HELLO {
                    r |= 1 << 6;
                }
            }
        }

        // bit7: K3PAT.BIN — all 12 KiB match the (i*7+3)&0xFF pattern, so the
        // read crossed unafs block (and extent) boundaries intact.
        if let Ok(id) = fs.resolve_path("/K3PAT.BIN") {
            if let (Ok(inode), Ok(data)) = (fs.read_inode(id), fs.read_data(id, 0, K3_PAT_LEN)) {
                if inode.size == K3_PAT_LEN
                    && data.len() as u64 == K3_PAT_LEN
                    && data
                        .iter()
                        .enumerate()
                        .all(|(i, &b)| b == ((i * 7 + 3) & 0xFF) as u8)
                {
                    r |= 1 << 7;
                }
            }
        }

        // bit8: a missing name refuses to resolve (negative witness).
        if fs.resolve_path("/K3NOPE.TXT").is_err() {
            r |= 1 << 8;
        }
        r
    });
    match read_bits {
        Ok(r) => w |= r,
        Err(e) => {
            serial_println!(":: K3-mount: located but mount FAILED ({:?}) ::", e);
            return;
        }
    }

    // bit4: the write seam is bound-checked — a write to an out-of-range LBA is
    // refused (BadLba) before it reaches the medium. This touches NO real data
    // (the target sector does not exist); it replaces the K3 base_lba write,
    // which with a live write path would have zeroed the superblock.
    if let Ok(mut dev) = SdSectorDevice::open() {
        let sector = [0u8; 512];
        let oob = dev.sector_count().saturating_add(1024);
        if dev.write_sector(oob, &sector).is_err() {
            w |= 1 << 4;
        }
    }

    let verdict = if w == 0x1ff { "PASS" } else { "FAIL" };
    serial_println!(
        ":: K3-mount: native unafs volume located (base_lba={}, {} blocks) + superblock v{} mounted + ls/cat byte-verified {} [w={:#05x}] ::",
        span.base_lba,
        span.block_count,
        ::unafs::superblock::VERSION,
        verdict,
        w
    );
}

/// K4-write scratch fixture: a small file the witness creates, writes, remounts,
/// byte-verifies, then deletes — leaving the volume as it found it (the K2
/// self-cleaning idiom), so `K3-mount`'s exact-two-entries `ls` still holds on
/// the next boot.
const K4_NAME: &str = "K4TEST.TXT";
const K4_PATH: &str = "/K4TEST.TXT";
/// Payload spans one 512 B sector (well under a 4096 B block), so the durability
/// proof rides the single-sector, atomic-swap-clean case.
const K4_PAYLOAD: &[u8] = b"K4 journaled write on native UnaFS -- durable across a remount.\n";

/// K4-write witness: prove the kernel can WRITE the native unafs volume and that
/// the write is DURABLE across a genuine remount, all through the one coherent
/// mount. Runs last in the `u7_launcher` chain (after `k3_mount_selftest`);
/// self-cleaning (create then delete + journal reset), so a card that carries
/// the write-back is left with only the staged K3 fixtures.
///
/// Sequence (7 bits):
///   bit0 create /K4TEST.TXT + write the payload;
///   bit1 force a real remount (fresh in-RAM maps, re-read from disk);
///   bit2 resolve + read back — exact bytes match (WRITE DURABILITY);
///   bit3 delete it (one atomic CoW transaction);
///   bit4 remount again — the name no longer resolves (DELETE DURABILITY);
///   bit5 a missing nested path resolves to Err (negative path);
///   bit6 the fresh mount is refcount-CONSISTENT (fsck clean — the K8
///        successor of the old clean-journal check) and root `ls` is back to
///        the staged fixtures (no K4TEST leak).
///
/// On media without a unafs partition it skips, like `k3_mount_selftest`.
pub fn k4_write_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    if let Err(e) = locate() {
        serial_println!(":: K4-write: no unafs volume ({:?}) — skipped ::", e);
        return;
    }

    let mut w = 0u32;

    // bit0: create + write through the coherent mount. Clear any stale scratch
    // from a prior interrupted run first (idempotent).
    if let Some(n) = fixture_root_taken(&[K4_NAME], false) {
        serial_println!(":: K4-write: -> SKIP reason=name-exists name={} (yours, or left by a stopped run: remove it to run this test) ::", n);
        return;
    }
    let created = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        match fs.create_file(root, String::from(K4_NAME)) {
            Ok(id) => fs.write_data(id, 0, K4_PAYLOAD).is_ok(),
            Err(_) => false,
        }
    });
    if matches!(created, Ok(true)) {
        w |= 1 << 0;
    }

    // bit1: a genuine remount — the next access re-reads the volume from disk.
    force_remount();

    // bit2: the file is present after the remount, with the exact bytes — proof
    // the write reached the block device (not a RAM cache).
    let verified = with_unafs(|fs| match fs.resolve_path(K4_PATH) {
        Ok(id) => match (fs.read_inode(id), fs.read_data(id, 0, K4_PAYLOAD.len() as u64)) {
            (Ok(inode), Ok(data)) => {
                inode.size == K4_PAYLOAD.len() as u64 && data == K4_PAYLOAD
            }
            _ => false,
        },
        Err(_) => false,
    });
    if matches!(verified, Ok(true)) {
        // bit1 credits the successful fresh mount; bit2 the byte-verify.
        w |= 1 << 1;
    }
    if matches!(verified, Ok(true)) {
        w |= 1 << 2;
    }

    // bit3: delete the scratch file — under K8a one atomic CoW transaction
    // (catalog scrub + directory rewrite + block release, one root flip).
    let deleted = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        fs.unlink(root, K4_NAME).is_ok()
    });
    if matches!(deleted, Ok(true)) {
        w |= 1 << 3;
    }

    // bit4: remount; the delete is durable (the name no longer resolves).
    force_remount();
    let gone = with_unafs(|fs| fs.resolve_path(K4_PATH).is_err());
    if matches!(gone, Ok(true)) {
        w |= 1 << 4;
    }

    // bit5: negative path — a write/resolve of a missing nested parent is Err,
    // never a silent success.
    let neg = with_unafs(|fs| fs.resolve_path("/K4NOPE/DEEP.TXT").is_err());
    if matches!(neg, Ok(true)) {
        w |= 1 << 5;
    }

    // bit6: the fresh mount is refcount-CONSISTENT (a full reachability-vs-
    // refcount fsck dry run — the K8 successor of the clean-journal check)
    // and the root is back to exactly the staged fixtures — no K4TEST leak.
    let clean = with_unafs(|fs| {
        let consistent = fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false);
        let no_leak = fs
            .ls(fs.superblock().root_inode)
            .map(|entries| entries.iter().all(|d| d.name != K4_NAME))
            .unwrap_or(false);
        consistent && no_leak
    });
    if matches!(clean, Ok(true)) {
        w |= 1 << 6;
    }

    let verdict = if w == 0x7f { "PASS" } else { "FAIL" };
    serial_println!(
        ":: K4-write: create+write {} + remount byte-verify + delete + remount + negative + clean-tree {} [w={:#04x}] ::",
        K4_PATH,
        verdict,
        w
    );
}

/// K8a scratch fixture: created, crash-simulated, re-created, deleted — the
/// volume is left exactly as found (self-cleaning, K2 idiom).
const K8_NAME: &str = "K8CUT.TXT";
const K8_PATH: &str = "/K8CUT.TXT";
const K8_PAYLOAD: &[u8] = b"K8a copy-on-write commit -- old tree or new tree, never a hybrid.\n";

/// K8a-cow witness (uncounted): prove the copy-on-write commit discipline on
/// the live kernel mount, benchmark-instrumented (CNTPCT ticks per commit +
/// blocks written — the vaire ruling's before/after numbers).
///
/// Sequence (7 bits):
///   bit0 a mutation ADVANCES the root generation (create scratch → gen+);
///   bit1 CoW: the old tree stays intact until the flip — a mutation with
///        autocommit OFF (fresh blocks written, root NEVER flipped) followed
///        by a genuine remount lands on the OLD tree: the file is absent
///        (POWER-CUT-MID-COMMIT CONVERGENCE, the crash-simulation seam);
///   bit2 the post-"cut" volume is refcount-consistent (fsck clean);
///   bit3 the same mutation WITH the commit is durable across a remount
///        (byte-verified) — new tree wins once the root flips;
///   bit4 REFCOUNT PERSISTENCE: after the remount the freshly loaded
///        refcount map agrees with recomputed reachability (fsck clean on
///        the persisted map);
///   bit5 delete + remount: gone, consistent, no leak (self-cleaning);
///   bit6 commit stats live: commits > 0 and blocks-written > 0 recorded.
///
/// Skips honestly on media without a unafs partition.
///
/// Tick source: `CNTPCT_EL0` on aarch64; on x86 (UNAFSX86) the TSC through
/// `arch::now_cycles()` — a real counter, never a 0 that reads as "free".
fn bench_ticks() -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::timer::cntpct()
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        crate::arch::now_cycles()
    }
}

pub fn k8a_cow_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    if let Err(e) = locate() {
        serial_println!(":: K8a-cow: no unafs volume ({:?}) — skipped ::", e);
        return;
    }

    let mut w = 0u32;
    let t0 = bench_ticks();

    // bit0: generation advances on a committed mutation.
    if let Some(n) = fixture_root_taken(&[K8_NAME], false) {
        serial_println!(":: K8a-cow: -> SKIP reason=name-exists name={} (yours, or left by a stopped run: remove it to run this test) ::", n);
        return;
    }
    let gen_adv = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let g0 = fs.root_generation();
        match fs.create_file(root, String::from(K8_NAME)) {
            Ok(_) => fs.root_generation() > g0,
            Err(_) => false,
        }
    });
    if matches!(gen_adv, Ok(true)) {
        w |= 1 << 0;
    }
    // Remove the committed scratch again so the crash-sim leg starts clean.
    let _ = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let _ = fs.unlink(root, K8_NAME);
    });

    // bit1: the crash-simulation seam — mutate with autocommit OFF (fresh
    // blocks written to the medium, the root sector NEVER flipped), then a
    // genuine remount. The next mount must land on the OLD tree: the file
    // absent, nothing torn. This is a power cut between the data writes and
    // the root flip, exercised on the real block device.
    let _ = with_unafs(|fs| {
        fs.set_autocommit(false);
        let root = fs.superblock().root_inode;
        if let Ok(id) = fs.create_file(root, String::from(K8_NAME)) {
            let _ = fs.write_data(id, 0, K8_PAYLOAD);
        }
        // Deliberately NO commit: drop the mount state via force_remount.
    });
    force_remount();
    let old_tree = with_unafs(|fs| fs.resolve_path(K8_PATH).is_err());
    if matches!(old_tree, Ok(true)) {
        w |= 1 << 1;
    }

    // bit2: the post-"cut" volume is internally consistent.
    let consistent = with_unafs(|fs| fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false));
    if matches!(consistent, Ok(true)) {
        w |= 1 << 2;
    }

    // bit3: the same mutation, committed, survives a remount byte-for-byte.
    let created = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        match fs.create_file(root, String::from(K8_NAME)) {
            Ok(id) => fs.write_data(id, 0, K8_PAYLOAD).is_ok(),
            Err(_) => false,
        }
    });
    force_remount();
    let durable = with_unafs(|fs| match fs.resolve_path(K8_PATH) {
        Ok(id) => match (fs.read_inode(id), fs.read_data(id, 0, K8_PAYLOAD.len() as u64)) {
            (Ok(inode), Ok(data)) => inode.size == K8_PAYLOAD.len() as u64 && data == K8_PAYLOAD,
            _ => false,
        },
        Err(_) => false,
    });
    if matches!(created, Ok(true)) && matches!(durable, Ok(true)) {
        w |= 1 << 3;
    }

    // bit4: refcount persistence — the map the remount just loaded from disk
    // agrees with recomputed reachability.
    let refs_persist = with_unafs(|fs| fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false));
    if matches!(refs_persist, Ok(true)) {
        w |= 1 << 4;
    }

    // bit5: self-clean — delete, remount, gone + consistent + no leak.
    // Capture the commit counters HERE, from the mount instance that did the
    // work (stats are per-instance; the remount below starts a fresh one).
    let stats = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let _ = fs.unlink(root, K8_NAME);
        fs.commit_stats()
    })
    .unwrap_or_default();
    force_remount();
    let cleaned = with_unafs(|fs| {
        fs.resolve_path(K8_PATH).is_err()
            && fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false)
            && fs
                .ls(fs.superblock().root_inode)
                .map(|es| es.iter().all(|d| d.name != K8_NAME))
                .unwrap_or(false)
    });
    if matches!(cleaned, Ok(true)) {
        w |= 1 << 5;
    }

    // bit6 + the bench numbers (vaire ruling): CNTPCT ticks across the whole
    // witness and the crate's commit counters captured above.
    let ticks = bench_ticks().wrapping_sub(t0);
    if stats.commits > 0 && stats.blocks_written > 0 {
        w |= 1 << 6;
    }

    let verdict = if w == 0x7f { "PASS" } else { "FAIL" };
    serial_println!(
        ":: K8a-cow: CoW commit (gen-advance) + power-cut-mid-commit converges to OLD tree + refcounts persist + self-clean {} [w={:#04x}] bench: commits={} blocks={} last={} ticks={} ::",
        verdict,
        w,
        stats.commits,
        stats.blocks_written,
        stats.last_commit_blocks,
        ticks
    );
}

/// K8b scratch fixture: a file the witness snapshots, overwrites, and finally
/// deletes — the volume is left exactly as found (self-cleaning, K2 idiom), so
/// the STATEFUL card never accumulates residue and `K3-mount`'s fixture `ls`
/// still holds next boot.
const K8B_NAME: &str = "K8BSNAP.TXT";
const K8B_PATH: &str = "/K8BSNAP.TXT";
/// Two payloads that each span multiple 4096 B blocks (real data extents to
/// share and to reclaim). OLD = what the snapshot must keep reading; NEW = the
/// live overwrite.
const K8B_OLD: &[u8] = &[0xA1u8; 3 * 4096];
const K8B_NEW: &[u8] = &[0xB2u8; 3 * 4096];

/// The physical data blocks a file's extents currently occupy (heap-staged
/// Vec — no large kernel-stack array; the >4 KiB-array wild-jump hazard).
fn k8b_data_blocks(fs: &mut KernelUnaFS, id: u64) -> alloc::vec::Vec<u64> {
    let mut out = alloc::vec::Vec::new();
    if let Ok(inode) = fs.read_inode(id) {
        for e in &inode.chunks {
            for i in 0..e.length.div_ceil(::unafs::BLOCK_SIZE) {
                out.push(e.physical_block + i);
            }
        }
    }
    out
}

/// K8b-snap witness (uncounted): prove retained roots (snapshots) + reclamation
/// on the live kernel mount, benchmark-instrumented (CNTPCT ticks + the crate's
/// snapshot counters).
///
/// Sequence (7 bits):
///   bit0 `snapshot_create` retains the committed tree (index gains the entry);
///   bit1 after overwriting the LIVE file with NEW bytes, the snapshot's OLD
///        data blocks STILL hold the OLD bytes (read raw off the device — the
///        never-overwrite + block-sharing core) AND the live file reads NEW;
///   bit2 the two-root volume is refcount-consistent (fsck clean);
///   bit3 the allocator never hands out a block the live snapshot holds — a
///        churn of fresh allocations avoids the retained block set entirely;
///   bit4 drop → reclamation drains eagerly to empty, freeing the snapshot-
///        only blocks (free count rises), fsck clean, the freed blocks are
///        re-allocatable;
///   bit5 POWER-CUT-MID-DRAIN: a second snapshot dropped via the enqueue-only
///        half + a genuine remount — the mount's eager drain RESUMES and
///        converges (queue empty, fsck clean);
///   bit6 self-clean (delete + remount: gone, consistent, no leak) AND the
///        snapshot bench counters are live (created > 0 and dropped > 0).
///
/// Skips honestly on media without a unafs partition. Self-cleaning.
pub fn k8b_snap_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    if let Err(e) = locate() {
        serial_println!(":: K8b-snap: no unafs volume ({:?}) — skipped ::", e);
        return;
    }

    let mut w = 0u32;
    let t0 = bench_ticks();

    // Start clean: drop any stray snapshots and scratch from a prior run.
    if let Some(n) = fixture_root_taken(&[K8B_NAME], true) {
        serial_println!(":: K8b-snap: -> SKIP reason=name-exists name={} (yours, or left by a stopped run: this test needs a volume with no snapshot and no such file) ::", n);
        return;
    }

    // bit0: create the scratch file with OLD bytes + retain it.
    let (created_gen, old_blocks) = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let id = match fs.create_file(root, String::from(K8B_NAME)) {
            Ok(id) => id,
            Err(_) => return (None, alloc::vec::Vec::new()),
        };
        if fs.write_data(id, 0, K8B_OLD).is_err() {
            return (None, alloc::vec::Vec::new());
        }
        let blocks = k8b_data_blocks(fs, id);
        match fs.snapshot_create(String::from("k8b-before"), String::from("kernel"), bench_ticks()) {
            Ok(g) => (Some(g), blocks),
            Err(_) => (None, alloc::vec::Vec::new()),
        }
    })
    .unwrap_or((None, alloc::vec::Vec::new()));
    let snap_gen = match created_gen {
        Some(g) => g,
        None => {
            serial_println!(":: K8b-snap: setup failed (create/retain) FAIL [w=0x00] ::");
            return;
        }
    };
    let has_entry = with_unafs(|fs| {
        fs.snapshot_index()
            .map(|s| s.iter().any(|e| e.generation == snap_gen))
            .unwrap_or(false)
    })
    .unwrap_or(false);
    if has_entry && !old_blocks.is_empty() {
        w |= 1 << 0;
    }

    // bit1: overwrite the LIVE file with NEW bytes; the snapshot's OLD blocks
    // must be untouched (read them raw), and the live file must read NEW.
    let old_intact_and_live_new = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let id = match fs.resolve_path(K8B_PATH) {
            Ok(id) => id,
            Err(_) => return false,
        };
        let _ = root;
        if fs.write_data(id, 0, K8B_NEW).is_err() {
            return false;
        }
        // The snapshot's OLD blocks still hold the OLD bytes (never-overwrite).
        let mut block = alloc::vec![0u8; ::unafs::BLOCK_SIZE as usize];
        for (i, &pb) in old_blocks.iter().enumerate() {
            if fs.read_block_raw(pb, &mut block).is_err() {
                return false;
            }
            let base = i * ::unafs::BLOCK_SIZE as usize;
            let want = &K8B_OLD[base..base + ::unafs::BLOCK_SIZE as usize];
            if block[..] != want[..] {
                return false;
            }
        }
        // And the LIVE file reads the NEW bytes.
        matches!(fs.read_data(id, 0, K8B_NEW.len() as u64), Ok(d) if d == K8B_NEW)
    })
    .unwrap_or(false);
    if old_intact_and_live_new {
        w |= 1 << 1;
    }

    // bit2: two-root refcount consistency.
    let consistent = with_unafs(|fs| fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false));
    if matches!(consistent, Ok(true)) {
        w |= 1 << 2;
    }

    // bit3: the allocator never reuses a retained snapshot's blocks. Churn a
    // few fresh allocations and confirm none land on the old set.
    let no_reuse = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let mut clean = true;
        for i in 0..4u8 {
            let name = alloc::format!("K8BCHURN{}.BIN", i);
            if let Ok(cid) = fs.create_file(root, name.clone()) {
                let _ = fs.write_data(cid, 0, &alloc::vec![i; 2 * 4096]);
                for b in k8b_data_blocks(fs, cid) {
                    if old_blocks.contains(&b) {
                        clean = false;
                    }
                }
                let _ = fs.unlink(root, &name);
            }
        }
        clean
    })
    .unwrap_or(false);
    if no_reuse {
        w |= 1 << 3;
    }

    // bit4: drop → eager reclamation frees the snapshot-only blocks and the
    // freed blocks re-allocate; fsck clean.
    let reclaimed = with_unafs(|fs| {
        let free_before = fs.free_blocks();
        if fs.snapshot_drop(snap_gen).is_err() {
            return false;
        }
        let drained = fs.reclaim_queue().map(|q| q.is_empty()).unwrap_or(false);
        let freed = fs.free_blocks() > free_before;
        let clean = fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false);
        drained && freed && clean
    })
    .unwrap_or(false);
    if reclaimed {
        w |= 1 << 4;
    }

    // bit5: power-cut-mid-drain. Retain again, enqueue the drop WITHOUT
    // draining, then a genuine remount — the mount's eager drain must resume.
    // Capture the bench counters HERE, from the working instance (the counters
    // are per-instance and reset on the remount below), after this instance has
    // done its create (bit0) + drop (bit4) + this create + enqueue.
    let (enq, stats) = with_unafs(|fs| {
        let ok = match fs.snapshot_create(
            String::from("k8b-cut"),
            String::from("kernel"),
            bench_ticks(),
        ) {
            Ok(g) => fs.snapshot_drop_enqueue(g).is_ok(),
            Err(_) => false,
        };
        (ok, fs.commit_stats())
    })
    .unwrap_or((false, Default::default()));
    force_remount();
    let resumed = with_unafs(|fs| {
        fs.reclaim_queue().map(|q| q.is_empty()).unwrap_or(false)
            && fs.snapshot_index().map(|s| s.is_empty()).unwrap_or(false)
            && fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false)
    })
    .unwrap_or(false);
    if enq && resumed {
        w |= 1 << 5;
    }

    // bit6: self-clean. Delete the scratch + remount and confirm no leak.
    let _ = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let _ = fs.unlink(root, K8B_NAME);
    });
    force_remount();
    let cleaned = with_unafs(|fs| {
        fs.resolve_path(K8B_PATH).is_err()
            && fs.snapshot_index().map(|s| s.is_empty()).unwrap_or(false)
            && fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false)
            && fs
                .ls(fs.superblock().root_inode)
                .map(|es| es.iter().all(|d| d.name != K8B_NAME))
                .unwrap_or(false)
    })
    .unwrap_or(false);
    if cleaned && stats.snapshots_created > 0 && stats.snapshots_dropped > 0 {
        w |= 1 << 6;
    }

    let ticks = bench_ticks().wrapping_sub(t0);
    let verdict = if w == 0x7f { "PASS" } else { "FAIL" };
    serial_println!(
        ":: K8b-snap: retain+overwrite -> snapshot reads OLD bytes + retention-safe alloc + drop reclaims + power-cut-mid-drain converges + self-clean {} [w={:#04x}] bench: snaps_created={} snaps_dropped={} blocks={} ticks={} ::",
        verdict,
        w,
        stats.snapshots_created,
        stats.snapshots_dropped,
        stats.blocks_written,
        ticks
    );
}

/// K8c scratch fixture — an OWNED native object the witness snapshots, revokes,
/// and deletes; self-cleaning (K2 idiom) so the STATEFUL card never accrues.
const K8C_NAME: &str = "K8CSNAP.TXT";
const K8C_PATH: &str = "/K8CSNAP.TXT";
/// Multi-block payloads: OLD is what the snapshot must keep serving to the
/// permitted principals; NEW is the live divergence the snapshot never shows.
const K8C_OLD: &[u8] = &[0xC3u8; 3 * 4096];
const K8C_NEW: &[u8] = &[0xD4u8; 3 * 4096];

/// K8c-snapread witness (uncounted): prove the snapshot READ path enforces the
/// LIVE object's CURRENT ACL — the "high security" ruling (revocation reaches
/// the past). Snapshots preserve bytes, never authority.
///
/// A native object carries its ACL as its own attributes (`owner` + one
/// `grants:<p>` per grantee holding an `rw`/`r`/`w` rights value). The witness
/// sets owner=alice, grants bob `r` and carol `w` (write-only), retains the
/// tree, overwrites the live file, then reads the SNAPSHOT as several
/// principals — every decision routed through the SAME [`read_authz`] every
/// snapshot-read surface uses.
///
/// Sequence (8 bits):
///   bit0 setup: create the owned scratch (owner=alice, grants:bob=r,
///        grants:carol=w) with OLD bytes, retain it, overwrite the LIVE file
///        with NEW — snapshot present;
///   bit1 the OWNER (alice) reads the snapshot -> the OLD bytes (permit + faithful);
///   bit2 the READ-GRANTEE (bob) reads the snapshot -> the OLD bytes (grant honored);
///   bit3 an IMPOSTOR (mallory) is REFUSED from the snapshot (DenyAcl) AND
///        refused the LIVE object by the same evaluator (refused live <=> refused snapshot);
///   bit4 RIGHTS-AWARE (lens A): the WRITE-ONLY grantee (carol, `w`) is REFUSED
///        the snapshot read (DenyAcl) AND refused live — a grant without the
///        READ right (CAP_READ) reads neither, matching the syscall layer;
///   bit5 REVOCATION: drop bob's live grant; bob now REFUSED from the snapshot
///        he could read a moment ago (DenyAcl) — the money line: revocation
///        reaches the past;
///   bit6 DELETED-OBJECT EDGE: unlink the live object; even the OWNER (alice)
///        is REFUSED (DenyNoLiveObject) — no live ACL row, fail closed, traced;
///   bit7 self-clean: drop the snapshot + remount, no leak, fsck clean.
///
/// Skips honestly on media without a unafs partition. Self-cleaning.
pub fn k8c_snapread_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    if let Err(e) = locate() {
        serial_println!(":: K8c-snapread: no unafs volume ({:?}) — skipped ::", e);
        return;
    }

    let mut w = 0u32;
    let t0 = bench_ticks();

    // Start clean: drop stray snapshots + scratch from a prior run.
    if let Some(n) = fixture_root_taken(&[K8C_NAME], true) {
        serial_println!(":: K8c-snapread: -> SKIP reason=name-exists name={} (yours, or left by a stopped run: this test needs a volume with no snapshot and no such file) ::", n);
        return;
    }

    // bit0: create the owned scratch (owner=alice, grants:bob) with OLD bytes,
    // retain, then diverge the live file to NEW.
    let (created_gen, live_id) = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let id = match fs.create_file(root, String::from(K8C_NAME)) {
            Ok(id) => id,
            Err(_) => return (None, 0),
        };
        if fs.write_data(id, 0, K8C_OLD).is_err() {
            return (None, 0);
        }
        if fs
            .set_attribute(id, String::from("owner"), AttributeValue::String(String::from("alice")))
            .is_err()
        {
            return (None, 0);
        }
        if fs
            .set_attribute(id, String::from("grants:bob"), AttributeValue::String(String::from("r")))
            .is_err()
        {
            return (None, 0);
        }
        // carol: WRITE-ONLY grant — the rights-aware negative (bit4).
        if fs
            .set_attribute(id, String::from("grants:carol"), AttributeValue::String(String::from("w")))
            .is_err()
        {
            return (None, 0);
        }
        let g = match fs.snapshot_create(String::from("k8c-before"), String::from("alice"), bench_ticks()) {
            Ok(g) => g,
            Err(_) => return (None, 0),
        };
        if fs.write_data(id, 0, K8C_NEW).is_err() {
            return (None, 0);
        }
        (Some(g), id)
    })
    .unwrap_or((None, 0));
    let snap_gen = match created_gen {
        Some(g) => g,
        None => {
            serial_println!(":: K8c-snapread: setup failed (create/own/retain) FAIL [w=0x00] ::");
            return;
        }
    };
    if with_unafs(|fs| {
        fs.snapshot_index()
            .map(|s| s.iter().any(|e| e.generation == snap_gen))
            .unwrap_or(false)
    })
    .unwrap_or(false)
    {
        w |= 1 << 0;
    }

    // bit1: the OWNER reads the snapshot -> OLD bytes.
    if matches!(
        snapshot_read(snap_gen, K8C_PATH, "alice"),
        Ok(SnapReadResult::Ok(ref b)) if b.as_slice() == K8C_OLD
    ) {
        w |= 1 << 1;
    }

    // bit2: the GRANTEE reads the snapshot -> OLD bytes.
    if matches!(
        snapshot_read(snap_gen, K8C_PATH, "bob"),
        Ok(SnapReadResult::Ok(ref b)) if b.as_slice() == K8C_OLD
    ) {
        w |= 1 << 2;
    }

    // bit3: an IMPOSTOR is refused from the snapshot AND refused the LIVE object
    // by the same predicate (refused live <=> refused snapshot).
    let refused_snapshot = matches!(
        snapshot_read(snap_gen, K8C_PATH, "mallory"),
        Ok(SnapReadResult::Refused(ReadAuthz::DenyAcl))
    );
    let refused_live = with_unafs(|fs| read_authz(fs, live_id, "mallory") == ReadAuthz::DenyAcl)
        .unwrap_or(false);
    if refused_snapshot && refused_live {
        w |= 1 << 3;
    }

    // bit4: RIGHTS-AWARE (lens A fix) — the WRITE-ONLY grantee (carol, `w`)
    // holds a grant row but NOT the READ right: refused from the snapshot AND
    // refused live, by the same evaluator (CAP_READ semantics, not key-presence).
    let carol_refused_snapshot = matches!(
        snapshot_read(snap_gen, K8C_PATH, "carol"),
        Ok(SnapReadResult::Refused(ReadAuthz::DenyAcl))
    );
    let carol_refused_live = with_unafs(|fs| read_authz(fs, live_id, "carol") == ReadAuthz::DenyAcl)
        .unwrap_or(false);
    if carol_refused_snapshot && carol_refused_live {
        w |= 1 << 4;
    }

    // bit5: REVOCATION reaches the past — drop bob's live grant; bob, who read
    // the snapshot at bit2, is now refused from the very same snapshot.
    let revoked = with_unafs(|fs| fs.remove_attribute(live_id, "grants:bob").is_ok())
        .unwrap_or(false);
    if revoked
        && matches!(
            snapshot_read(snap_gen, K8C_PATH, "bob"),
            Ok(SnapReadResult::Refused(ReadAuthz::DenyAcl))
        )
    {
        w |= 1 << 5;
    }

    // bit6: DELETED-OBJECT EDGE — unlink the live object; even the OWNER is
    // refused (no live ACL row -> DenyNoLiveObject, fail closed, traced).
    let deleted = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        fs.unlink(root, K8C_NAME).is_ok()
    })
    .unwrap_or(false);
    let owner_refused_after_delete = matches!(
        snapshot_read(snap_gen, K8C_PATH, "alice"),
        Ok(SnapReadResult::Refused(ReadAuthz::DenyNoLiveObject))
    );
    if deleted && owner_refused_after_delete {
        w |= 1 << 6;
    } else if deleted {
        // Trace the edge honestly whether or not it scored.
        serial_println!(":: K8c-snapread: deleted-object edge did not fail closed as expected ::");
    }

    // bit7: self-clean — drop the snapshot + remount; no leak, fsck clean.
    let _ = with_unafs(|fs| fs.snapshot_drop(snap_gen));
    force_remount();
    let cleaned = with_unafs(|fs| {
        fs.resolve_path(K8C_PATH).is_err()
            && fs.snapshot_index().map(|s| s.is_empty()).unwrap_or(false)
            && fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false)
    })
    .unwrap_or(false);
    if cleaned {
        w |= 1 << 7;
    }

    let ticks = bench_ticks().wrapping_sub(t0);
    let verdict = if w == 0xff { "PASS" } else { "FAIL" };
    serial_println!(
        ":: K8c-snapread: current-ACL snapshot reads (owner+grantee read OLD, impostor refused live<->snap, write-only grant refused, revocation reaches the past, deleted-object fails closed) + self-clean {} [w={:#04x}] ticks={} ::",
        verdict,
        w,
        ticks
    );
}

/// F2 scratch fixtures: created, renamed, stripped, unlinked — the volume is
/// left exactly as found (self-cleaning, K2 idiom).
const F2_SRC: &str = "F2SRC.TXT";
const F2_DST: &str = "F2DST.TXT";
const F2_OTHER: &str = "F2OTHER.TXT";
const F2_SRC_PATH: &str = "/F2SRC.TXT";
const F2_DST_PATH: &str = "/F2DST.TXT";
const F2_PAYLOAD: &[u8] = b"F2: a rename moves a name, never the bytes.\n";

/// F2-mutations witness (uncounted): prove the full mutation set — `rename`,
/// `remove_attribute`, `unlink` — on the LIVE kernel mount, each a single
/// atomic CoW transaction through the one IRQ-masked `with_unafs` hold, and
/// each DURABLE across a genuine remount.
///
/// Sequence (7 bits):
///   bit0 stage: create the scratch file with bytes + two typed attributes;
///   bit1 RENAME durability: rename src -> dst, genuine remount, the OLD name
///        is negative, the NEW name resolves to the SAME inode id, and the
///        bytes are byte-identical (no data copy — the name moved, not the
///        extents);
///   bit2 collision REFUSED cleanly: a rename onto an existing name returns
///        FileExists and disturbs NOTHING (both names still resolve);
///   bit3 REMOVE_ATTRIBUTE: the targeted attribute is gone after a remount
///        while the sibling attribute on the same inode is untouched;
///   bit4 UNLINK durability: unlink + genuine remount — the name is negative
///        and the stale inode id fails NotFound (never aliases another file);
///   bit5 negative paths: a missing source refuses BOTH rename and unlink
///        (NotFound) — refusals, not silent successes. (The IsADirectory
///        refusal is pinned host-side, not here: the crate has no `rmdir`, so
///        a directory made by this witness could never be cleaned up.)
///   bit6 self-clean: the fresh mount is refcount-consistent (fsck) and no F2
///        scratch name survives in the root.
///
/// Skips honestly on media without a unafs partition. Runs AFTER the K8
/// witnesses, so its churn can never perturb their block accounting.
pub fn f2_mutations_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    if let Err(e) = locate() {
        serial_println!(":: F2-mutations: no unafs volume ({:?}) — skipped ::", e);
        return;
    }

    let t0 = bench_ticks();
    let mut w = 0u32;

    // bit0: stage. Clear any stale scratch from an interrupted run first.
    if let Some(n) = fixture_root_taken(&[F2_SRC, F2_DST, F2_OTHER], false) {
        serial_println!(":: F2-mutations: -> SKIP reason=name-exists name={} (yours, or left by a stopped run: remove it to run this test) ::", n);
        return;
    }
    let staged = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let id = match fs.create_file(root, String::from(F2_SRC)) {
            Ok(id) => id,
            Err(_) => return 0,
        };
        if fs.write_data(id, 0, F2_PAYLOAD).is_err() {
            return 0;
        }
        if fs
            .set_attribute(id, String::from("f2kind"), AttributeValue::String(String::from("scratch")))
            .is_err()
        {
            return 0;
        }
        if fs
            .set_attribute(id, String::from("f2keep"), AttributeValue::Int(1))
            .is_err()
        {
            return 0;
        }
        // A second file, so the collision refusal below has a real target.
        if fs.create_file(root, String::from(F2_OTHER)).is_err() {
            return 0;
        }
        id
    })
    .unwrap_or(0);
    if staged != 0 {
        w |= 1 << 0;
    }

    // bit1: rename + genuine remount — same inode, same bytes, old name gone.
    let renamed = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        fs.rename(root, F2_SRC, root, F2_DST).is_ok()
    });
    force_remount();
    let rename_durable = matches!(renamed, Ok(true))
        && with_unafs(|fs| {
            let moved = match fs.resolve_path(F2_DST_PATH) {
                Ok(id) => id,
                Err(_) => return false,
            };
            let bytes_ok = match (fs.read_inode(moved), fs.read_data(moved, 0, F2_PAYLOAD.len() as u64)) {
                (Ok(inode), Ok(data)) => inode.size == F2_PAYLOAD.len() as u64 && data == F2_PAYLOAD,
                _ => false,
            };
            // The name moved, NOT the inode: the id is the one we staged.
            moved == staged && bytes_ok && fs.resolve_path(F2_SRC_PATH).is_err()
        })
        .unwrap_or(false);
    if rename_durable {
        w |= 1 << 1;
    }

    // bit2: a rename onto an EXISTING name is refused, and nothing moves.
    let collision_refused = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let refused = matches!(
            fs.rename(root, F2_DST, root, F2_OTHER),
            Err(FileSystemError::FileExists)
        );
        // Both names survive the refusal, untouched.
        refused
            && fs.resolve_path(F2_DST_PATH).is_ok()
            && fs.resolve_path("/F2OTHER.TXT").is_ok()
    })
    .unwrap_or(false);
    if collision_refused {
        w |= 1 << 2;
    }

    // bit3: remove_attribute — the target goes, the sibling stays, durably.
    let attr_removed = with_unafs(|fs| {
        let id = match fs.resolve_path(F2_DST_PATH) {
            Ok(id) => id,
            Err(_) => return false,
        };
        fs.remove_attribute(id, "f2kind").is_ok()
    })
    .unwrap_or(false);
    force_remount();
    let attr_durable = attr_removed
        && with_unafs(|fs| {
            let id = match fs.resolve_path(F2_DST_PATH) {
                Ok(id) => id,
                Err(_) => return false,
            };
            let gone = matches!(fs.get_attribute(id, "f2kind"), Ok(None));
            let kept = matches!(
                fs.get_attribute(id, "f2keep"),
                Ok(Some(AttributeValue::Int(1)))
            );
            gone && kept
        })
        .unwrap_or(false);
    if attr_durable {
        w |= 1 << 3;
    }

    // bit4: unlink + genuine remount — the name is negative and the STALE
    // inode id fails NotFound (logical ids are never recycled).
    let unlinked = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        fs.unlink(root, F2_DST).is_ok() && fs.unlink(root, F2_OTHER).is_ok()
    });
    force_remount();
    let unlink_durable = matches!(unlinked, Ok(true))
        && with_unafs(|fs| {
            fs.resolve_path(F2_DST_PATH).is_err()
                && fs.resolve_path(F2_SRC_PATH).is_err()
                && fs.read_inode(staged).is_err()
        })
        .unwrap_or(false);
    if unlink_durable {
        w |= 1 << 4;
    }

    // bit5: negative paths — a missing source refuses BOTH rename and unlink.
    // Refusals, never silent successes.
    //
    // The IsADirectory refusal is deliberately NOT exercised here: the crate
    // has no `rmdir`, so any directory this witness created would leak into
    // the root forever and break `k3_mount_selftest`'s no-unexpected-entry
    // bit on every later boot. Self-cleaning outranks coverage — that refusal
    // is pinned host-side instead, by the crate's
    // `unlink_refuses_directories_and_missing_names`.
    let negatives = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let rename_refused = matches!(
            fs.rename(root, "F2GHOST.TXT", root, "F2REAL.TXT"),
            Err(FileSystemError::NotFound)
        );
        let unlink_refused = matches!(fs.unlink(root, "F2GHOST.TXT"), Err(FileSystemError::NotFound));
        rename_refused && unlink_refused
    })
    .unwrap_or(false);
    if negatives {
        w |= 1 << 5;
    }

    // bit6: self-clean — fsck consistent and no F2 scratch name in the root.
    force_remount();
    let clean = with_unafs(|fs| {
        let root = fs.superblock().root_inode;
        let consistent = fs.fsck(false).map(|r| r.is_clean()).unwrap_or(false);
        let no_leak = fs
            .ls(root)
            .map(|entries| {
                entries
                    .iter()
                    .all(|d| d.name != F2_SRC && d.name != F2_DST && d.name != F2_OTHER)
            })
            .unwrap_or(false);
        consistent && no_leak
    })
    .unwrap_or(false);
    if clean {
        w |= 1 << 6;
    }

    let ticks = bench_ticks().wrapping_sub(t0);
    let verdict = if w == 0x7f { "PASS" } else { "FAIL" };
    serial_println!(
        ":: F2-mutations: rename (durable, same inode, bytes intact) + collision refused + remove_attribute (sibling intact) + unlink (stale id NotFound) + negatives + self-clean {} [w={:#04x}] ticks={} ::",
        verdict,
        w,
        ticks
    );
}

// K9-MASKCUT WATCH (nsspan-gated, EOF so knob-off adds/moves nothing above): worst-case flip + block
// count of a SINGLE ACL row persist through `native_acl_write_on`, captured across the K3/K5 fixtures.
// `nsspan_report` (syscall.rs) emits these next to the per-site tick spans. Post-K9 `flips` = 1 (the
// staged batch's one commit) vs the pre-K9 per-op regime's ~(4 + stale + grants) flips — the sector/flip
// reduction the arc exists to prove, QEMU-observable (unlike the TCG-blind tick number). No lock, no heap.
#[cfg(feature = "nsspan")]
pub static ACL_PERSIST_FLIPS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "nsspan")]
pub static ACL_PERSIST_BLOCKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PARTITION-FITS: the containment verdict, the `unafs span check` witness line, and the overrun
/// scream — the tail half of [`partition_witness`].
///
/// AT EOF ON PURPOSE. `panic::Location` embeds source line numbers, so a body grown mid-file
/// rewrites every location string below it in this arch-neutral module and moves bytes in images
/// that see no behavioural change at all. Appending here moves nothing above it — the same
/// discipline the K9-MASKCUT statics above follow.
///
/// WHAT IT COMPARES, AND WHY THAT IS THE FIX. `span.block_count` is the unafs crate's own
/// `p.sector_count / SECTORS_PER_BLOCK`, so testing it back against `p.sector_count` was a
/// tautology (see [`partition_witness`]). The superblock's `block_count` is a SECOND, INDEPENDENT
/// source: it is written at format time and read back off the medium here, through the bounded
/// partition-relative path. Comparing the two is exactly `k3_mount_selftest` bit3 — which runs on
/// NEITHER board's flashed image, for two DIFFERENT reasons: on tegra its spawn site sits below
/// `tegra_early_stop`'s `-> !`; on the Pi it is `witness`-gated and the media `K8_FEATS` omits it.
/// So on ANY card that boots THIS is the only check; every board, first mount attempt, pass or fail.
///
/// `sb0` is `Some` only when the magic just verified on that same read, and that gate is
/// load-bearing: the `Superblock` record (unafs-records.md §R2) is all fixed-width, so a decode of
/// arbitrary bytes SUCCEEDS with garbage. A non-UnaFS or unreadable block 0 therefore yields
/// `sb_blocks=? fits=?` and never a scream. The decode is prefix-only (trailing block padding is
/// ignored) and deliberately skips `Superblock::from_bytes`, whose `validate` would also reject a
/// version this build does not know — a format bump must not be reported as a containment breach.
///
/// `sb_blocks=` prints on AGREEMENT too, not only on failure. A guard whose input never appears in
/// the log cannot be read, only trusted, and a trusted field is what this replaced.
///
/// SCREAM, NOT REFUSE. `BlockAdapter::for_partition` already bounds every access at
/// `span.block_count`, so an over-declaring volume is enforced against STRUCTURALLY — it gets
/// `OutOfBounds`, never a cross-partition access. What was missing was visibility, so an overrun
/// gets its own line ending `=> FAIL ::`, a builtin mbench FORBID (`scripts/mbench.py`,
/// `DEFAULT_FORBIDS`): a violation reddens every spec on every board with no spec edit anywhere.
/// The witness stays advisory about the mount itself, exactly as its own docs promise.
fn span_fit_report(
    p: &block::PartitionEntry,
    span: &PartitionSpan,
    sb0: Option<&[u8; 512]>,
    magic_ok: bool,
) {
    let declared = sb0.and_then(|b| {
        ::unafs::codec::deserialize_block::<::unafs::Superblock>(b)
            .ok()
            .map(|sb| sb.block_count)
    });
    match declared {
        Some(n) => serial_println!(
            ":: PART: unafs span check — slot={} type=0x{:02x} part=[{}..{}) span_base={} span_blocks={} sb_blocks={} fits={} magic={} ::",
            p.slot,
            p.type_byte,
            p.start_lba,
            p.end_lba(),
            span.base_lba,
            span.block_count,
            n,
            if n <= span.block_count { "yes" } else { "NO" },
            if magic_ok { "ok" } else { "MISSING" }
        ),
        None => serial_println!(
            ":: PART: unafs span check — slot={} type=0x{:02x} part=[{}..{}) span_base={} span_blocks={} sb_blocks=? fits=? magic={} ::",
            p.slot,
            p.type_byte,
            p.start_lba,
            p.end_lba(),
            span.base_lba,
            span.block_count,
            if magic_ok { "ok" } else { "MISSING" }
        ),
    }
    if let Some(n) = declared {
        if n > span.block_count {
            serial_println!(
                ":: PART: unafs span check — volume declares {} blocks but MBR slot {} carries only {} => FAIL ::",
                n,
                p.slot,
                span.block_count
            );
        }
    }
}

/// UNAFSX86 M4 (rmbp-ledger B298): `tests unafs` — the whole seam on the ROOT the boot bound.
///
/// Walks the path a real program's file takes and then checks it from underneath: (1) `create` a file
/// under `/home` through the MOUNT TABLE (so it lands on whichever backend owns `/`), (2) `write` it
/// through the table, (3) `force_remount` and re-read it through [`with_unafs`] (the bytes reached the
/// medium, not a RAM cache), (4) set and get the `owner` attribute through the crate's existing API (no
/// VFS attribute method — ATTRSURF owns that surface), (5) `unlink` through the table and confirm it is
/// gone. SKIP when `/` is not the native volume (a FAT-only card) — the fixture never invents a volume.
#[cfg(feature = "unafs")]
pub fn unafsx86_selftest() {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    const DIR: &str = "/home";
    const PATH: &str = "/home/unafsx86.tst";
    const BODY: &[u8] = b"UNAFSX86 seam: create, write, remount, attr, unlink";
    const OWNER: &str = "user:unafsx86";
    let mt = crate::shell::vfs_mount_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    if root != "native" {
        serial_println!(":: UNAFSX86-T: root={} (not unafs) -> SKIP ::", root);
        return;
    }
    let _ = mt.stat(DIR).or_else(|_| mt.create(DIR, NodeKind::Dir, KERNEL_PRINCIPAL));
    if crate::fs::fixture::taken(&mt, PATH) {
        serial_println!(":: UNAFSX86-T: root={} -> SKIP reason={} ::", root, crate::fs::fixture::taken_why(&mt, PATH));
        return;
    }
    let create = mt.create(PATH, NodeKind::File, KERNEL_PRINCIPAL).is_ok();
    let write = create && mt.write(PATH, 0, BODY, KERNEL_PRINCIPAL).map(|n| n == BODY.len()).unwrap_or(false);
    force_remount(); let kat = bind_now_kat(); // BINDNOWGATE (B1061): the KAT's word joins `pass` below. UNAFSBINDTRIGGER (B1058): the mount was just dropped — bind_now binds it with no masked MOUNT attempt by this task (file tail; LINE-NEUTRAL, before this comment)
    let reread = matches!(
        with_unafs(|fs| match fs.resolve_path(PATH) {
            Ok(id) => fs.read_data(id, 0, BODY.len() as u64).map(|d| d == BODY).unwrap_or(false),
            Err(_) => false,
        }),
        Ok(true)
    );
    let owner = matches!(
        with_unafs(|fs| {
            let id = fs.resolve_path(PATH).ok()?;
            fs.set_attribute(id, String::from("owner"), AttributeValue::String(String::from(OWNER))).ok()?;
            match fs.get_attribute(id, "owner").ok()? {
                Some(AttributeValue::String(v)) => Some(v == OWNER),
                _ => Some(false),
            }
        }),
        Ok(Some(true))
    );
    let unlink = mt.unlink(PATH, KERNEL_PRINCIPAL).is_ok() && mt.stat(PATH).is_err();
    let w = |b: bool| if b { "ok" } else { "no" };
    let pass = create && write && reread && owner && unlink && kat; // BINDNOWGATE (B1061): a kat=FAIL reds UNAFSX86-T (the replay's `-> FAIL ::`); skip is not red
    serial_println!(
        ":: UNAFSX86-T: root=unafs create={} write={} remount-read={} owner={} unlink={} -> {} ::",
        w(create), w(write), w(reread), w(owner), w(unlink),
        if pass { "PASS" } else { "FAIL" }
    );
    #[cfg(target_arch = "x86_64")] // aarch64 runs it at the end of its own chain (`u7_launcher`)
    crate::arch::syscall::maskedbind_run(); // MASKEDBIND (SR10299)
}

// =================================================================================================
// BOOT80 (rmbp-ledger B350) — multi-block I/O and the read-ahead window for the one mount's device.
// Boot 21's 60 s: every 4 KiB block was eight single-sector commands, and every commit rewrote the
// whole refcount map. The crate now hands the device a block per call (`read_sectors` /
// `write_sectors`) and writes only dirty map leaves; this is the device's half.
// =================================================================================================

/// The read-ahead window for `handle`, in sectors: the SD card's multi-block bound, clamped to the block
/// layer's per-op cap; 0 (off) on every other handle.
fn ra_window(handle: block::BlockHandle) -> u64 {
    match handle {
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        block::BlockHandle::Sdhc => (crate::drivers::sdhc::MB_MAX_BLOCKS as u64).min(block::MAX_BLOCKS_PER_OP as u64),
        #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
        block::BlockHandle::Ahci { .. } => block::MAX_BLOCKS_PER_OP as u64, // DISKRUN (SR10848): one READ DMA EXT fills the window
        #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => (crate::drivers::nvme::xfer_sectors() as u64).min(block::MAX_BLOCKS_PER_OP as u64), _ => 0, // NVMEBATCHREAD (zenbook-ledger Z24): the NVMe window is the MDTS span, so one window fill is ONE READ command; 0 on a non-512 namespace (SAME-LINE fold)
    }
}

fn map_block_err(at: u64, e: BlockError) -> SectorError {
    match e {
        BlockError::BadLba => SectorError::OutOfBounds(at),
        e => {
            note_sector_busy(&e);
            if matches!(e, BlockError::Busy) {
                return SectorError::Io(SECTOR_BUSY.into()); // the one spelling its readers compare with (SR10695)
            }
            SectorError::Io(format!("block layer: {e:?}"))
        }
    }
}

/// `buf.len() / 512` consecutive sectors from `lba`, by the block layer's own run read (DISKRUN SR10848: one command for each
/// run the device takes, on every disk of the x86 machines). `Err`: at which sector.
fn read_runs(handle: block::BlockHandle, lba: u64, buf: &mut [u8]) -> Result<(), (u64, BlockError)> {
    #[cfg(target_arch = "x86_64")]
    {
        let run: fn(block::BlockHandle, u64, &mut [u8]) -> Result<usize, BlockError> = |h, at, c| match h {
            block::BlockHandle::Global => block::read_blocks(at, c),
            block::BlockHandle::Usb => block::read_blocks_usb(at, c),
            #[cfg(feature = "sdhcblk")]
            block::BlockHandle::Sdhc => block::read_blocks_sdhc(at, c),
            #[cfg(feature = "ahci")]
            block::BlockHandle::Ahci { port } => block::read_blocks_ahci_port(port, at, c),
            #[cfg(feature = "nvme")]
            block::BlockHandle::Nvme => block::read_sectors_nvme(at, c).map(|_| c.len()), // NVMEBATCHREAD, NVME4KN: its own chunks
        };
        let per = match handle {
            #[cfg(feature = "ahci")]
            block::BlockHandle::Ahci { .. } => crate::drivers::ahci::RUN_BYTES,
            _ => block::MAX_BLOCKS_PER_OP * 512,
        };
        for (i, c) in buf.chunks_mut(per).enumerate() {
            let at = lba + (i * (per / 512)) as u64;
            match run(handle, at, c) {
                Ok(n) if n == c.len() => {}
                Ok(_) => return Err((at, BlockError::Io)),
                Err(e) => return Err((at, e)),
            }
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    for (i, c) in buf.chunks_mut(512).enumerate() {
        let at = lba + i as u64;
        match handle_read(handle, at, c) {
            Ok(512) => {}
            Ok(_) => return Err((at, BlockError::Io)),
            Err(e) => return Err((at, e)),
        }
    }
    Ok(())
}

/// [`read_runs`] for the mount's device.
fn handle_read_multi(handle: block::BlockHandle, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
    read_runs(handle, lba, buf).map_err(|(at, e)| map_block_err(at, e))
}

/// UNWINDPOISON (SR10338): the native volume is read-only until it is mounted anew.
#[allow(dead_code)] // x86 `linuxabi`
pub fn writes_latched() -> bool {
    writeheal::latched()
}

/// [`map_block_err`] for a write of whole blocks. They are fresh blocks no root reaches yet (or block 0, whose
/// second writing is the same bytes), so one that stayed busy half-way is a busy disk like any other: the operation runs
/// again and writes them anew (UNWINDPOISON SR10338). "Busy" does not mean "nothing written" here.
fn map_write_err(handle: block::BlockHandle, at: u64, e: BlockError) -> SectorError {
    writeheal::refused(handle, &e);
    map_block_err(at, if e == BlockError::BusyLanded { BlockError::Busy } else { e })
}

/// The write twin of [`handle_read_multi`]: `write_blocks_sdhc` (one CMD25 under `sdw`) on the SD card.
fn handle_write_multi(handle: block::BlockHandle, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
    if buf.len() % 512 != 0 {
        return Err(SectorError::Io(format!("write span {} not whole sectors", buf.len())));
    } #[cfg(all(target_arch = "x86_64", feature = "nvme"))] if handle == block::BlockHandle::Nvme { return block::write_sectors_nvme(lba, buf).map_err(|e| map_write_err(handle, lba, e)); } // NVMEBATCH (zenbook-ledger Z22): a 4 KiB block is ONE granted run on the NVMe (one WRITE, one read-back), never eight 512 B writes (LINE-NEUTRAL fold, before this comment)
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    if let block::BlockHandle::Sdhc = handle {
        let per = block::MAX_BLOCKS_PER_OP * 512;
        for (i, c) in buf.chunks(per).enumerate() {
            let at = lba + (i * block::MAX_BLOCKS_PER_OP) as u64;
            block::write_blocks_sdhc(at, c).map_err(|e| map_write_err(handle, at, e))?;
        }
        return Ok(());
    }
    // DISKRUN (SR10848): one command for each run on the SATA disk and on USB.
    #[cfg(target_arch = "x86_64")]
    {
        let run: Option<(usize, fn(block::BlockHandle, u64, &[u8]) -> Result<(), BlockError>)> = match handle {
            #[cfg(feature = "ahci")]
            block::BlockHandle::Ahci { .. } => Some((crate::drivers::ahci::RUN_BYTES, |h, at, c| match h {
                block::BlockHandle::Ahci { port } => block::write_blocks_ahci_port(port, at, c),
                _ => Err(BlockError::NotReady),
            })),
            block::BlockHandle::Global => Some((block::MAX_BLOCKS_PER_OP * 512, |_, at, c| block::write_blocks(at, c))),
            block::BlockHandle::Usb => Some((block::MAX_BLOCKS_PER_OP * 512, |_, at, c| block::write_blocks_usb(at, c))),
            #[allow(unreachable_patterns)]
            _ => None,
        };
        if let Some((per, write)) = run {
            for (i, c) in buf.chunks(per).enumerate() {
                let at = lba + (i * (per / 512)) as u64;
                write(handle, at, c).map_err(|e| map_write_err(handle, at, e))?;
            }
            return Ok(());
        }
    }
    for (i, c) in buf.chunks(512).enumerate() {
        let at = lba + i as u64;
        handle_write(handle, at, c).map_err(|e| map_write_err(handle, at, e))?;
    }
    Ok(())
}

/// BOOT80: the read-ahead window the bound handle's device runs with (0 = none; the `tests boot80` line).
pub fn ra_window_bound() -> u64 {
    mount_bound_handle().map(ra_window).unwrap_or(0)
}

// ── STACKGUARD2 (rmbp-ledger B403): the mount a stack-overflowed transaction took with it ─────────────────

/// Force-release `MOUNT` and LEAK the bound instance — only from the overflow path, when `lockowner` names the
/// dead task its holder. Not dropped: `Drop` writes the in-RAM metadata back, and a transaction that died mid-way
/// leaves that metadata half-done. Copy-on-write: the medium is consistent at the last root flip, so the next
/// `with_unafs` re-binds from it.
pub fn lockowner_release() -> bool { let poisoned = MOUNT.mark_poison(); // POISON2 (B846) MOUNTPOISON: MARKED before the force-unlock, so a taker that wins the window below sees it (`true` = marked)
    unsafe { MOUNT.force_unlock() };
    crate::arch::without_interrupts(|| { #[cfg(all(target_arch = "x86_64", feature = "wc"))] { if !crate::video::renderwedge::wait_unlocked(&MOUNT, crate::video::renderwedge::W_UNAFS) { return ; } } #[cfg(all(target_arch = "x86_64", feature = "wc"))] { lockcensus::death(); } // F39UNAFSLOCKDEATHPATH (rmbp-ledger B1131): the overflow-path take COUNTED (`deaths=` on the holds line; no Take, :2881 untouched; LINE-NEUTRAL, before this comment). TRASHLOCK (B523): RENDERWEDGE's bounded pre-wait (B520 :793's shape); past the bound the leak is left to the next `with_unafs` (the lock was force-released above). ⚠ SAME-LINE fold: :2881's `MOUNT.lock()` keeps its line and column
        if let Some(m) = MOUNT.lock().take() {
            core::mem::forget(m); crate::fs::mountcache::changed(); // SR10302: forgotten, so its `Edge` never drops
        }
    });
    TXN_BUSY.store(false, Ordering::Relaxed); poisoned
}

// =================================================================================================
// VFSTXCOST (rmbp-ledger B522) — the read-ahead window becomes a SET of windows.
//
// SMALLFIX8 (B516) measured a FIXED 76–103 ms per JOBSCAN chunk (one `with_unafs` transaction:
// `resolve_path` + `ls`) whatever the record count. The cost is the device, not the walk: every
// `ls_via` step reads the directory's INODE block and then its DATA blocks (`unafs/src/fs.rs`
// `ls_via` -> `read_inode_via` + `read_data_via`), and `resolve_path` runs one `ls_via` per path
// component from the root — so `/jobs/ledger/<track>` touches root inode, root data, `/jobs` inode,
// `/jobs` data, `ledger` inode, `ledger` data, the target's inode and (non-empty) its data: 7–8
// distinct metadata blocks, scattered by copy-on-write. BOOT80's cache held ONE 64-sector window, so
// every one of those blocks was a miss and every miss a whole 32 KiB CMD18 on a 1-bit, 25 MHz PIO bus
// (`drivers/sdhc.rs` §"1-bit bus, no high-speed"): ~11 ms each — BOOT80's own line on flight 28 reads
// `mount_ms=120 mount_cmds=11`, 10.9 ms per window. 7 × 10.9 = 76 ms, 9 × 10.9 = 98 ms: the measured
// band. And nothing survived to the next transaction, so the NEXT chunk re-read the same root and
// `/jobs` blocks from the card again.
//
// The fix keeps sixteen windows (512 KiB at most, grown only as touched), most recent first; a hit in
// any of them is served from RAM and moves it to the front, a miss refills the least recent. The
// shared ancestors a listing walks (root, `/jobs`, `/jobs/ledger`) stay resident across transactions,
// so a chunk costs its own directory's blocks and nothing else.
//
// COHERENCE — the same rule as BOOT80's one window, unchanged: the set lives inside the ONE mount's
// device (two live mounts are already forbidden), every write the device issues is mirrored into
// every window it overlaps (`write_through`), a failed write drops all of them, a failed fetch caches
// nothing; a reload of a stale mount drops the windows and a `force_remount` builds a fresh device. It is a
// mirror of the MEDIUM, so it is never a second writer and never older than the card; under K8a
// copy-on-write a committed block is never rewritten in place, so the only blocks whose bytes change
// under it are the ones this device itself writes (fresh CoW blocks, the 512 B root-slot flip) — and
// those pass through `write_through`. A generation key would invalidate strictly MORE (every commit,
// i.e. every bootlog flush) and cover nothing this does not.
// =================================================================================================

/// VFSTXCOST: windows kept per device.
const RA_SLOTS: usize = 16;

/// VFSTXCOST: medium fetches by the mount's device (a read-ahead window fill on the SD card; a whole
/// block read on a windowless handle). Read as deltas by `fs::vfs`'s `[vfs] tx` line.
static TX_FILLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// VFSTXCOST: block reads served from a resident window without touching the medium.
static TX_HITS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// VFSTXCOST: `(fills, hits)` so far this boot — the `blocks=` / `hits=` of `[vfs] tx`.
pub fn tx_io() -> (u64, u64) {
    (TX_FILLS.load(Ordering::Relaxed), TX_HITS.load(Ordering::Relaxed))
}

/// VFSTXCOST: up to [`RA_SLOTS`] read-ahead windows, most recently used first. The API is
/// `ReadAheadCache`'s, so `SdSectorDevice`'s BOOT80 call sites are unchanged.
pub struct RaSet {
    window: u64,
    /// `block::losses` when the windows were filled (FLUSHDOUBT SR10861).
    losses: u32,
    slots: alloc::vec::Vec<unafs::readahead::ReadAheadCache>, #[cfg(all(target_arch = "x86_64", feature = "wc"))] seen: u64, // UNAFSWRITE (B825): the `splitwrite::RA_GEN` these windows were filled under
}

impl RaSet {
    fn new(window: u64) -> Self {
        Self { window, losses: 0, slots: alloc::vec::Vec::new(), #[cfg(all(target_arch = "x86_64", feature = "wc"))] seen: 0 }
    }

    fn window_sectors(&self) -> u64 {
        self.window
    }

    fn invalidate(&mut self) {
        self.slots.iter_mut().for_each(|s| s.invalidate());
    }

    /// FLUSHDOUBT (SR10861). A write replaces its sectors in every window (or empties them all, when it failed); a reset of the
    /// disk with unflushed writes in it, and a failed flush, empty them all: what is read next comes from the disk.
    fn of_disk(&mut self, handle: block::BlockHandle) {
        let now = block::losses(handle);
        if now != self.losses {
            self.losses = now;
            self.invalidate();
        }
    }

    fn write_through(&mut self, lba: u64, data: &[u8]) {
        self.slots.iter_mut().for_each(|s| s.write_through(lba, data));
    }

    fn read<F>(&mut self, lba: u64, out: &mut [u8], dev_sectors: u64, mut fetch: F) -> Result<(), SectorError>
    where
        F: FnMut(u64, &mut [u8]) -> Result<(), SectorError>,
    {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] splitwrite::ra_sync(self); if let Some(i) = self.slots.iter().position(|s| s.lookup(lba, out)) { // UNAFSWRITE (B825): a split commit wrote blocks past this device — its windows drop first
            TX_HITS.fetch_add(1, Ordering::Relaxed);
            let s = self.slots.remove(i);
            self.slots.insert(0, s);
            return Ok(());
        }
        let mut s = if self.slots.len() >= RA_SLOTS {
            self.slots.pop().expect("RA_SLOTS > 0")
        } else {
            unafs::readahead::ReadAheadCache::new(self.window)
        };
        let r = s.read(lba, out, dev_sectors, |start, b| {
            TX_FILLS.fetch_add(1, Ordering::Relaxed);
            fetch(start, b)
        });
        self.slots.insert(0, s);
        r
    }
}

// =================================================================================================
// HIDSTALL2 (rmbp-ledger B670) — MOUNT guards the bound mount; a file's DATA is read outside it.
// TAIL-APPENDED (this file's panic Locations are line-pinned). The two hooks are same-line folds at
// :449 (`note_span`, in `mount_on`) and :807 (`note_bound`, the lazy bind in `with_unafs_attempt`),
// both under this module's cfg, so an image without `wc` is byte-identical.
//
// THE WIRE (flight 36 boot 3): `[vfs] tx what=read path=/apps/AETHER.ELF list_ms=1092 blocks=101`
// (f36-boot3.log:1945). `NativeBackend::read` (fs/vfs.rs:1813-1824) runs `resolve_path`, `read_inode`
// and `read_data` (3.2 MB: 101 32 KiB windows on the 1-bit SD) inside ONE `with_unafs` closure, i.e.
// MOUNT (:567) taken at :794 with IRQs masked (:793) for 1092 ms. LOCKREG: `held_max_ms=1091 …
// held_max_at=unafs.rs:567`; HIDSTALL: `masked_max_ms=1092` (the attempt's masked span, :900). The
// waiter the capture names is the render task (`spin-wait name=unafs.rs:567 at=unafs.rs:639
// waiter=9@cpu7`, f36-boot3.log:219).
//
// THE SPLIT. A committed block is never rewritten in place (K8a, this file's header): the bytes of a
// committed file change only after a commit that unreferences them flips the root (generation + 1),
// and the inode's extents name every byte a read needs. So:
//   1. PLAN under MOUNT: resolve, read the inode, copy its extents; note the root generation and the
//      bound mount's identity (epoch, handle, partition span).
//   2. READ the data blocks with MOUNT released, through the block-layer calls the mount's own device
//      makes (`handle_read`, `read_blocks_sdhc` on the card), unmasked unless the caller is masked.
//   3. CHECK under MOUNT that the generation and the epoch are unchanged. Then no commit ran and no
//      other volume was bound, the extents still name those bytes, and the result is what the one
//      long hold would have returned.
// A changed generation or epoch, an unaligned extent, a block past the volume or any device error
// (a `Busy` loan included) runs the read again the old way, in one hold (`fallbacks=` counts these).
// Writes stay whole transactions under MOUNT: the allocator and the refcount map sit behind the
// crate's `&mut self`, and K5B's persisters serialise on this lock.
// =================================================================================================
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod splitread {
    use super::*;
    use core::sync::atomic::AtomicU64;

    /// The bound mount's identity, as the split read plans against it.
    #[derive(Clone, Copy)]
    struct Bound {
        epoch: u64,
        handle: block::BlockHandle,
        span: PartitionSpan,
    }

    /// The span `mount_on` located per handle (a property of the medium, not of one mount).
    static SPANS: crate::drivers::masklock::MaskedMutex<Vec<(block::BlockHandle, PartitionSpan)>> = crate::drivers::masklock::MaskedMutex::new(Vec::new());
    /// The live bound mount's identity; written only inside the MOUNT hold (the :807 fold).
    static BOUND: crate::drivers::masklock::MaskedMutex<Option<Bound>> = crate::drivers::masklock::MaskedMutex::new(None);
    static EPOCH: AtomicU64 = AtomicU64::new(0); pub(super) fn bound_now() -> Option<(block::BlockHandle, PartitionSpan)> { BOUND.lock().as_ref().map(|b| (b.handle, b.span)) } // UNAFSWRITE (B825): the bound mount's medium, for the split commit's write phase (LINE-NEUTRAL)

    /// Split reads this boot, the longest MOUNT hold one of them took (us), the medium fetches made
    /// under MOUNT by a fallback, and the fallbacks.
    static OPS: AtomicU64 = AtomicU64::new(0);
    static HELD_MAX_US: AtomicU64 = AtomicU64::new(0);
    static IO_UNDER_LOCK: AtomicU64 = AtomicU64::new(0);
    static FALLBACKS: AtomicU64 = AtomicU64::new(0);

    /// One block-layer op per this many 4 KiB blocks of a contiguous run (64 KiB).
    const RUN_BLOCKS: u64 = 16;
    /// A split read slower than this prints its `[unafslock]` line.
    const LINE_MS: u64 = 100;

    /// :449 fold — `mount_on` located `span` on `handle`.
    pub fn note_span(handle: block::BlockHandle, span: &PartitionSpan) {
        crate::arch::without_interrupts(|| {
            let mut t = SPANS.lock();
            match t.iter_mut().find(|(h, _)| *h == handle) {
                Some(e) => e.1 = *span,
                None => t.push((handle, *span)),
            }
        });
    }

    /// :807 fold — the lazy bind just bound a mount on `handle` (inside the masked MOUNT hold).
    pub fn note_bound(handle: block::BlockHandle) {
        let span = SPANS.lock().iter().find(|(h, _)| *h == handle).map(|e| e.1);
        let epoch = EPOCH.fetch_add(1, Ordering::Relaxed) + 1;
        *BOUND.lock() = span.map(|span| Bound { epoch, handle, span }); super::readarm::note_bound(handle); super::rawrote::warm_clear(); // UNAFSREADUNMASKED (B1035): every install records whether its medium takes the read arm
    }

    /// Why a split read returned no bytes (the caller maps these to its own error type).
    #[derive(Debug)]
    pub enum ReadMiss {
        NoSuchPath,
        IsADirectory,
        Failed,
        Mount(MountError),
    }

    impl ReadMiss {
        /// BUSYKERNEL (SR10235), LNXZEROPAGE (SR10336): a resolve / inode miss. The absent-object answers are absence; every other
        /// failure (a name or a record the disk did not give, a mount that must be opened again) is a failed read.
        pub fn of(e: ::unafs::fs::FileSystemError) -> ReadMiss {
            match e {
                ::unafs::fs::FileSystemError::NotFound | ::unafs::fs::FileSystemError::RootMissing | ::unafs::fs::FileSystemError::NotADirectory => ReadMiss::NoSuchPath, // READSIDE (SR10244): `resolve_path`'s miss is `RootMissing`
                _ => ReadMiss::Failed,
            }
        }
    }

    struct Plan {
        root_gen: u64,
        bound: Bound,
        chunks: ::unafs::ExtentList,
        size: u64, hold: super::execread::PlanHold, // F39UNAFSEXECMEASURE (B1138): the plan hold's fills / warm, for `[unafs] exec read` (LINE-NEUTRAL)
    }

    /// Read `len` bytes at `offset` of the file at absolute unafs `path`: the plan and the check hold
    /// MOUNT, the data blocks are read without it. Same bytes and same refusals as the one-hold
    /// `resolve_path` + `read_inode` + `read_data` it replaces.
    pub fn read(path: &str, offset: u64, len: u64) -> Result<Vec<u8>, ReadMiss> { read_with(path, offset, len).0 }
    /// One split try's outcome (UNAFSLOCKHOLD, B1015): bytes or a refusal, the plan went stale, or no split at all.
    enum Try { Done(Result<Vec<u8>, ReadMiss>), Stale, Whole }

    /// UNAFSLOCKHOLD (B1015): the split read RETRIED with a fresh plan while the check finds the generation or the
    /// epoch moved (at most `lockhold::TRIES`), then the fallback CHUNKED (`locked`): no hold reads more than one run.
    pub(super) fn read_with(path: &str, offset: u64, len: u64) -> (Result<Vec<u8>, ReadMiss>, super::lockhold::Stats) {
        OPS.fetch_add(1, Ordering::Relaxed);
        let mut st = super::lockhold::Stats { how: "split", ..Default::default() };
        let (t0, mut data_us, mut out) = (crate::hidstall::now_us(), 0u64, None);
        while out.is_none() && st.tries < super::lockhold::TRIES {
            st.tries += 1;
            match try_split(path, offset, len, &mut st, &mut data_us) { Try::Done(r) => out = Some(r), Try::Stale => {} Try::Whole => break }
        }
        let out = match out { Some(r) => r, None => locked(path, offset, len, &mut st) };
        let t3 = crate::hidstall::now_us();
        if t3.saturating_sub(t0) >= LINE_MS * 1000 || st.tries > 1 || st.how != "split" {
            serial_println!(
                "[unafslock] read path={} bytes={} held_us={} data_ms={} total_ms={} tries={} how={} chunks={} restarts={} hold_max_us={} -> {}",
                path, out.as_ref().map(|d| d.len()).unwrap_or(0), st.held_split_us, data_us / 1000, t3.saturating_sub(t0) / 1000,
                st.tries, st.how, st.chunks, st.restarts, st.hold_max_us, if st.how == "split" { "split" } else { "fallback" });
        }
        (out, st)
    }

    /// One split try (the B670 body): plan under MOUNT, the data blocks off it, the check under MOUNT.
    fn try_split(path: &str, offset: u64, len: u64, st: &mut super::lockhold::Stats, data_us: &mut u64) -> Try {
        let planned = with_unafs_read(|fs| {
            let h0 = crate::hidstall::now_us(); let pw = super::execread::PlanHold::open(); // F39UNAFSEXECMEASURE (B1138): the two existing counters snapshotted inside the plan hold (LINE-NEUTRAL)
            let r = (|| -> Result<Option<Plan>, ReadMiss> {
                let id = fs.resolve_path(path).map_err(ReadMiss::of)?;
                let ino = fs.read_inode(id).map_err(ReadMiss::of)?;
                if ino.kind == ::unafs::FileKind::Directory {
                    return Err(ReadMiss::IsADirectory);
                }
                if fs.key_slot().is_some_and(|k| k.cipher == ::unafs::keyslot::CIPHER_AES256_XTS) { return Ok(None); } let root_gen = fs.root_generation(); // crawl B 1: a CIPHERED root's raw sectors are XTS ciphertext — the one-hold read goes through the mount's VolumeCipher (LINE-NEUTRAL fold, code first)
                Ok(BOUND.lock().as_ref().copied().map(|bound| Plan { root_gen, bound, chunks: ino.chunks, size: ino.size, hold: pw.close() }))
            })();
            (r, crate::hidstall::now_us().saturating_sub(h0))
        });
        let (plan, held_plan) = match planned { Ok(p) => p, Err(e) => return Try::Done(Err(ReadMiss::Mount(e))) };
        st.split_hold(held_plan); HELD_MAX_US.fetch_max(held_plan, Ordering::Relaxed);
        let plan = match plan { Ok(Some(p)) => p, Ok(None) => return Try::Whole, Err(e) => return Try::Done(Err(e)) }; // no bound identity noted, or a ciphered root: the fallback
        let t1 = crate::hidstall::now_us(); let data = read_extents(&plan, offset, len);
        *data_us += crate::hidstall::now_us().saturating_sub(t1); super::lockhold::kat_inject(); // `tests unafslock` KAT only: a commit between the data and the check
        let checked = with_unafs_read(|fs| {
            let h0 = crate::hidstall::now_us();
            let same = fs.root_generation() == plan.root_gen && BOUND.lock().as_ref().map(|b| b.epoch) == Some(plan.bound.epoch);
            (same, crate::hidstall::now_us().saturating_sub(h0))
        });
        let (same, held_check) = match checked { Ok(c) => c, Err(e) => return Try::Done(Err(ReadMiss::Mount(e))) };
        st.split_hold(held_check); HELD_MAX_US.fetch_max(held_check, Ordering::Relaxed);
        match data { Some(d) if same => Try::Done(Ok(d)), Some(_) => Try::Stale, None => Try::Whole }
    }

    /// The fallback (UNAFSLOCKHOLD, B1015): the one-hold read CHUNKED — `lockhold::chunked` takes MOUNT once per run of
    /// `RUN_BLOCKS` blocks, the root generation re-checked in each hold. Counted; its holds feed `HELD_MAX_US`.
    fn locked(path: &str, offset: u64, len: u64, st: &mut super::lockhold::Stats) -> Result<Vec<u8>, ReadMiss> {
        FALLBACKS.fetch_add(1, Ordering::Relaxed);
        let (f0, _) = tx_io();
        let r = super::lockhold::chunked(path, offset, len, RUN_BLOCKS * ::unafs::BLOCK_SIZE, st);
        IO_UNDER_LOCK.fetch_add(tx_io().0.wrapping_sub(f0), Ordering::Relaxed);
        HELD_MAX_US.fetch_max(st.hold_max_us, Ordering::Relaxed);
        r
    }

    /// The crate's extent walk (`unafs::fs::read_from_extents_via`), step for step, with the block
    /// fetches batched into contiguous runs and issued with MOUNT released. `None` = take the one-hold
    /// path (it reproduces the crate's own refusal, if there is one).
    fn read_extents(p: &Plan, offset: u64, len: u64) -> Option<Vec<u8>> {
        let bs = ::unafs::BLOCK_SIZE; let mut er = super::execread::Runs::start(p.hold); // F39UNAFSLOCKDEATHPATH (B1131): the runs' landing stamps for `[unafs] exec read` (`execread` at the tail; F39UNAFSEXECMEASURE B1138: with the plan hold's fills / warm; LINE-NEUTRAL)
        if p.size > p.bound.span.block_count.saturating_mul(bs) {
            return None;
        }
        let total = len.min(p.size.saturating_sub(offset));
        let end = offset.checked_add(total)?;
        let mut out = Vec::new();
        out.try_reserve_exact(usize::try_from(total).ok()?).ok()?;
        let mut buf = alloc::vec![0u8; (RUN_BLOCKS * bs) as usize];
        let mut cur = offset;
        while cur < end {
            let mut hit = None;
            let mut next = u64::MAX;
            for e in &p.chunks {
                let e_end = e.logical_offset.checked_add(e.length)?;
                if cur >= e.logical_offset && cur < e_end {
                    hit = Some((e, e_end));
                    break;
                }
                if e.logical_offset > cur && e.logical_offset < next {
                    next = e.logical_offset;
                }
            }
            let Some((e, e_end)) = hit else {
                let gap = (end - cur).min(next.saturating_sub(cur));
                out.resize(out.len() + gap as usize, 0);
                cur += gap;
                continue;
            };
            if e.logical_offset % bs != 0 {
                return None;
            }
            let first = e.physical_block.checked_add((cur - e.logical_offset) / bs)?;
            // The run: blocks first.. while the walk stays in this extent and under `end`.
            let mut n = 0u64;
            let mut c = cur;
            while c < end && c < e_end && n < RUN_BLOCKS {
                c = (c / bs + 1) * bs;
                n += 1;
            }
            if first.checked_add(n)? > p.bound.span.block_count {
                return None;
            }
            let lba = p.bound.span.base_lba.checked_add(first.checked_mul(8)?)?;
            let run = &mut buf[..(n * bs) as usize];
            if !read_run(p.bound.handle, lba, run) {
                return None;
            }
            er.landed(); for i in 0..n {
                let off = (cur % bs) as usize;
                let take = (bs as usize - off).min((end - cur) as usize);
                let at = (i * bs) as usize + off;
                out.extend_from_slice(&run[at..at + take]);
                cur += take as u64;
            }
        }
        er.done(offset, &out); Some(out)
    }

    /// `buf.len() / 512` sectors from `lba` on `handle`, the device's own calls, no `TXN_BUSY` latch
    /// (no transaction is open: a `Busy` here only sends this read to the one-hold path).
    fn read_run(handle: block::BlockHandle, lba: u64, buf: &mut [u8]) -> bool {
        read_runs(handle, lba, buf).is_ok()
    }

    /// `(ops, held_max_us, io_under_lock, fallbacks)` this boot.
    pub fn census() -> (u64, u64, u64, u64) {
        (
            OPS.load(Ordering::Relaxed),
            HELD_MAX_US.load(Ordering::Relaxed),
            IO_UNDER_LOCK.load(Ordering::Relaxed),
            FALLBACKS.load(Ordering::Relaxed),
        )
    }

    // ── `tests unafslock`: a ≤ 4 MiB split read on a worker core against a metadata loop here ────────

    static T_PATH: Mutex<String> = Mutex::new(String::new());
    static T_LEN: AtomicU64 = AtomicU64::new(0);
    static T_DONE: AtomicBool = AtomicBool::new(false);
    static T_OK: AtomicBool = AtomicBool::new(false);
    static T_HASH: AtomicU64 = AtomicU64::new(0);
    static T_BYTES: AtomicU64 = AtomicU64::new(0);
    static T_MS: AtomicU64 = AtomicU64::new(0);

    fn fnv(h: u64, d: &[u8]) -> u64 {
        d.iter().fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    }
    const FNV0: u64 = 0xcbf2_9ce4_8422_2325;

    fn worker(_: usize) {
        let path = crate::arch::without_interrupts(|| T_PATH.lock().clone());
        let t0 = crate::hidstall::now_us();
        let r = read(&path, 0, T_LEN.load(Ordering::Relaxed));
        T_MS.store(crate::hidstall::now_us().saturating_sub(t0) / 1000, Ordering::Relaxed);
        if let Ok(d) = r {
            T_BYTES.store(d.len() as u64, Ordering::Relaxed);
            T_HASH.store(fnv(FNV0, &d), Ordering::Relaxed);
            T_OK.store(true, Ordering::Relaxed);
        }
        T_DONE.store(true, Ordering::Release);
    }

    /// `tests unafslock` (HIDSTALL2, B670): the largest file in `/apps`, up to 4 MiB, read split on a
    /// worker core while this task runs metadata ops (`resolve_path` + `read_inode`) on the same mount.
    /// PASS = every MOUNT hold of both ≤ 5 ms, no fetch under MOUNT by the read, at least one
    /// metadata op completed while the read ran, and the bytes equal a reference read taken first.
    pub fn selftest() { super::splitwrite::write_leg(); super::bind_leg(); // HEAPREGION (B854) BINDSTACK: the sized bind task's leg (file tail). UNAFSWRITE (B825): the write leg runs first and prints its own line
        const CAP: u64 = 4 << 20;
        let pick = with_unafs(|fs| -> Option<(String, u64)> {
            let dir = fs.resolve_path("/apps").ok()?;
            let mut best: Option<(String, u64)> = None;
            for e in fs.ls(dir).ok()? {
                if e.kind != ::unafs::FileKind::File {
                    continue;
                }
                if let Ok(i) = fs.read_inode(e.inode_id) {
                    if best.as_ref().map_or(true, |b| i.size > b.1) {
                        best = Some((e.name, i.size));
                    }
                }
            }
            best
        });
        let Ok(Some((name, size))) = pick else {
            serial_println!(":: UNAFSLOCK: SKIP (no native unafs volume, or no file in /apps) ::");
            return;
        };
        let path = format!("/apps/{}", name);
        let len = size.min(CAP);
        // The reference: the same bytes in 32 KiB holds (also warms the metadata windows the plan walks).
        let mut want = FNV0;
        let mut at = 0u64;
        while at < len {
            let n = (len - at).min(32 << 10);
            let p = path.as_str();
            match with_unafs(|fs| fs.resolve_path(p).and_then(|id| fs.read_data(id, at, n))) {
                Ok(Ok(d)) if d.len() as u64 == n => want = fnv(want, &d),
                _ => {
                    serial_println!(":: UNAFSLOCK: ops=0 held_max_ms=0 io_under_lock=0 -> FAIL :: why=reference-read path={} at={}", path, at);
                    return;
                }
            }
            at += n;
        }
        let (_, _, io0, fb0) = census(); let tk0 = super::lockcensus::takes(); // F39UNAFSLOCKONE (B1125): every hold the probe makes must reach the census (LINE-NEUTRAL)
        HELD_MAX_US.store(0, Ordering::Relaxed);
        crate::arch::without_interrupts(|| *T_PATH.lock() = path.clone());
        T_LEN.store(len, Ordering::Relaxed);
        T_OK.store(false, Ordering::Relaxed);
        T_DONE.store(false, Ordering::Release);
        let here = crate::arch::percpu::this_cpu().cpu_index as usize;
        let cpu = crate::arch::smp::worker_cpu(0).unwrap_or(here);
        crate::arch::sched::spawn("unafslock-read", worker, 0, cpu, crate::arch::sched::PRIO_NORMAL);
        let (mut ops, mut meta_held_max, mut meta_wait_max) = (0u64, 0u64, 0u64);
        let t0 = crate::arch::ms();
        while !T_DONE.load(Ordering::Acquire) && crate::arch::ms().saturating_sub(t0) < 30_000 {
            let s = crate::hidstall::now_us();
            let h = with_unafs(|fs| {
                let h0 = crate::hidstall::now_us();
                let _ = fs.resolve_path("/apps").and_then(|d| fs.read_inode(d));
                crate::hidstall::now_us().saturating_sub(h0)
            });
            let total = crate::hidstall::now_us().saturating_sub(s);
            if let Ok(h) = h {
                if !T_DONE.load(Ordering::Acquire) {
                    ops += 1;
                }
                meta_held_max = meta_held_max.max(h);
                meta_wait_max = meta_wait_max.max(total.saturating_sub(h));
            }
            let until = crate::hidstall::now_us() + 2000;
            while crate::hidstall::now_us() < until {
                if crate::arch::irqs_masked() { core::hint::spin_loop() } else { crate::hlt() }
            }
        }
        let done = T_DONE.load(Ordering::Acquire);
        let (_, read_held, io1, fb1) = census();
        let held_us = read_held.max(meta_held_max);
        let io_under = io1.wrapping_sub(io0);
        let fallbacks = fb1.wrapping_sub(fb0);
        let same = T_OK.load(Ordering::Relaxed) && T_BYTES.load(Ordering::Relaxed) == len && T_HASH.load(Ordering::Relaxed) == want; let (retry, chunked, kat_hold) = super::lockhold::kat(&path, len, |d: &[u8]| fnv(FNV0, d) == want); super::lockcensus::say("tests"); // UNAFSLOCKHOLD (B1015): the retry + chunked-fallback KAT, after the census (file tail; LINE-NEUTRAL, before this comment)
        let takes = super::lockcensus::takes().wrapping_sub(tk0); let pass = done && same && held_us <= 5000 && io_under == 0 && fallbacks == 0 && ops >= 1 && retry && chunked && takes >= ops; // F39UNAFSLOCKONE (B1125): the census saw every metadata op's attempt (LINE-NEUTRAL)
        serial_println!(
            ":: UNAFSLOCK: ops={} held_max_ms={} io_under_lock={} retry={} chunked={} hold_max_us={} -> {} :: path={} bytes={} read_ms={} read_held_us={} meta_held_us={} meta_wait_max_ms={} fallbacks={} match={} done={} takes={}",
            ops,
            held_us.div_ceil(1000),
            io_under, if retry { "ok" } else { "FAIL" }, if chunked { "ok" } else { "FAIL" }, kat_hold,
            if pass { "PASS" } else { "FAIL" },
            path,
            len,
            T_MS.load(Ordering::Relaxed),
            read_held,
            meta_held_max,
            meta_wait_max / 1000,
            fallbacks,
            if same { "yes" } else { "no" },
            if done { "yes" } else { "no" }, takes
        ); super::lockcensus::death_leg(); // F39UNAFSWARMSINCEBOOT (rmbp-ledger B1143): the overflow path reached by a REAL guard death, after the verdict (`lockcensus` tail; LINE-NEUTRAL, before this comment)
    }
}

// =================================================================================================
// KEYBOOT (rmbp-ledger B688) — the PRE-BOOT UNLOCK of a keyed root. TAIL-APPENDED: this module's panic
// Locations are line-pinned (see `partition_witness`'s note), and nothing above changes. `mount_on` (:452)
// already refuses a keyed volume with `Fs(KeyRequired)` through `UnaFS::mount` (the crate's gate reads block 0
// and stops before `load_committed`), so every lazy bind of a locked root refuses and binds nothing.
//
// [`keyboot_probe`] names the ROOT CANDIDATE — the first handle, in the bind's own order (the AHCI root grant,
// then `Global`, then the admitted probes), whose partition table carries a UnaFS volume — and says whether its
// block 0 carries a key slot (§R2a), reading two sectors and mounting nothing. [`keyboot_unwrap`] + [`keyboot_bind`] (KEYBOOT2) open THAT volume
// with the typed secret — `KeySlot::unwrap` (the Argon2id, UNMASKED, on the login worker), then, on the render task,
// `UnaFS::mount_with_key` — and only then takes the masked `MOUNT` hold to install it as the bound mount. Building the
// mount outside the hold is sound for exactly this volume: while it is keyed and locked every other bind stops at
// block 0, so no second live mount of it exists (K4). The unwrapped data key stays with the open root (below).
//
// THE REBIND (seat, wave 36). A `force_remount` (not a K9 discard or a contention restart, since SR10299) drops the mount and the
// next `with_unafs` rebinds through `mount_on` (:452), which for THE unlocked root hands the crate the unwrapped data
// key (`UnaFS::mount_with_key`, [`keyboot_mount`]) instead of refusing `KeyRequired`. That key ([`KB_KEY`]) is the
// open root's: it exists only from the unlock while the root is open, in RAM, wiped on drop — never in a store, on
// a disk or on the wire (BP-security-11 as security.md now states it; M2's cipher needs the same key in the mount).
// `bootdisk::survey` does not cache an answer while [`root_locked`] (the hold) is true.
// =================================================================================================

/// KEYBOOT: the root candidate [`keyboot_probe`] named (the volume [`keyboot_unwrap`] opens).
static KB_HANDLE: crate::drivers::masklock::MaskedMutex<Option<block::BlockHandle>> = crate::drivers::masklock::MaskedMutex::new(None);
/// KEYBOOT: the probe saw a key slot on the root candidate.
static KB_KEYED: crate::fs::mountcache::Fact = crate::fs::mountcache::Fact::new(0);
/// KEYBOOT: the keyed root was opened with its key this boot.
static KB_UNLOCKED: crate::fs::mountcache::Fact = crate::fs::mountcache::Fact::new(0);
/// KEYBOOT: the OPEN root's unwrapped data key (wiped on drop) — what a rebind of that root opens it with.
static KB_KEY: crate::drivers::masklock::MaskedMutex<Option<::unafs::VolumeKey>> = crate::drivers::masklock::MaskedMutex::new(None);

/// KEYBOOT: `mount_on`'s open — with the open root's key for THE unlocked root's handle, `UnaFS::mount` otherwise.
fn keyboot_mount(handle: block::BlockHandle, adapter: BlockAdapter<SdSectorDevice>) -> Result<KernelUnaFS, FileSystemError> {
    if *KB_HANDLE.lock() == Some(handle) {
        // AHCIREGLOCK (SR10337): copied out first: a mount reads and can write the disk, and this lock masks interrupts.
        let key = KB_KEY.lock().clone();
        if let Some(k) = key {
            return UnaFS::mount_with_key(adapter, &k);
        }
    }
    UnaFS::mount(adapter)
}

/// KEYCOPY (SR11117): the key of the open keyed root, if that root is on `handle`: the installer opens its copy with it. Wiped when
/// the caller drops it.
pub fn root_key(handle: block::BlockHandle) -> Option<::unafs::VolumeKey> {
    if *KB_HANDLE.lock() == Some(handle) { KB_KEY.lock().clone() } else { None }
}

/// KEYBOOT: every handle the bind may take the root from, in the bind's order ([`bind_mount`]).
fn keyboot_candidates() -> Vec<block::BlockHandle> {
    let mut v = Vec::new();
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
    if let Some(port) = crate::install::ahciroot::ensure_root_grant() {
        v.push(block::BlockHandle::Ahci { port });
    } #[cfg(all(target_arch = "x86_64", feature = "nvme"))] if ensure_nvme_root_grant() { v.push(block::BlockHandle::Nvme); } // NVMEBOOT (Z9): the root-granted NVMe after the SSD, before the probe walk (LINE-NEUTRAL append)
    for h in bind_probe_candidates() {
        if h == block::BlockHandle::Global || bind_probe_admitted(h) {
            v.push(h);
        }
    }
    v
}



// KEYBOOT2 (rmbp-ledger B810) — the unlock SPLIT IN PLACE (it was `unlock_root`, one fn on the login worker). FLIGHT 37
// §6: Enter on the metal form hung the machine twice. The boot's FIRST mount (`locate_on`, the first
// `partition_witness`, `mount_with_key`) ran on the 16 KiB `login-submit` stack (sched.rs `TASK_STACK_SIZE`), where an
// overflow inside a masked driver hold leaves CARD or the heap lock held (stackguard.rs: the task halts, its locks stay),
// and the bind's MOUNT take had no bound off the render task (RENDERWEDGE's wait is a no-op there). Now TWO halves:
// [`keyboot_unwrap`] — the WORKER half: the slot read off the medium through the block layer's normal path (no masked
// hold of ours), then the ONE Argon2id with interrupts live; the key parked in [`KB_PENDING`] (wiped on drop);
// [`keyboot_bind`] — the RENDER half (`login::kb_apply`): the mount built outside any hold of ours on the render stack,
// where every bind ran before, then RENDERWEDGE's bounded wait and a short masked MOUNT install. Every masked span the
// two halves take goes through [`kb_masked`] (`masked_max_us=`). `tests keyboot` lends a RAM volume
// ([`keyboot_lend_ram`]) and drives the same two halves through the form's own dispatch (`login::kb_leg_submit`).

/// KEYBOOT2: what the unlock opens — the probed root, or a RAM volume a fixture lent ([`keyboot_lend_ram`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KbTarget {
    Root(block::BlockHandle),
    Ram,
}

/// KEYBOOT2: one unlock's measures — the `[keyboot] unlock …` line and the fixture's.
#[derive(Clone, Copy)]
pub struct KbReport {
    pub target: &'static str,
    pub via: &'static str,
    pub read_ms: u64,
    pub kdf_ms: u64,
    pub bind_ms: u64,
    pub masked_max_us: u64,
    pub kdf_if: &'static str,
    /// `unwrapped` / `mac` / `words` / `error` from the worker half, then `ok` / `busy` / `disk` from the bind.
    pub outcome: &'static str,
}

const KB_REPORT0: KbReport = KbReport { target: "-", via: "-", read_ms: 0, kdf_ms: 0, bind_ms: 0, masked_max_us: 0, kdf_if: "na", outcome: "-" };
/// KEYBOOT2: the key the worker unwrapped, until the render task binds with it (or drops it: wiped).
static KB_PENDING: Mutex<Option<(KbTarget, ::unafs::VolumeKey)>> = Mutex::new(None);
/// KEYBOOT2: the last unlock's measures.
static KB_REPORT: Mutex<KbReport> = Mutex::new(KB_REPORT0);
/// KEYBOOT2: a RAM volume `tests keyboot` lent as the unlock target (never set on a real boot).
static KB_RAM: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// KEYBOOT2: where the lent RAM volume's bind lands (the fixture takes it back).
static KB_RAM_MOUNT: Mutex<Option<UnaFS<::unafs::MemDevice>>> = Mutex::new(None);
/// KEYBOOT2: the longest masked span the unlock's two halves took (µs), since the last unwrap began.
static KB_MASKED_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// KEYBOOT2: `without_interrupts` for the unlock path, its span folded into [`KB_MASKED_MAX_US`].
fn kb_masked<R>(f: impl FnOnce() -> R) -> R {
    let t0 = crate::hidstall::now_us();
    let r = crate::arch::without_interrupts(f);
    KB_MASKED_MAX_US.fetch_max(crate::hidstall::now_us().saturating_sub(t0), Ordering::Relaxed);
    r
}

/// KEYBOOT2: interrupts live at this instant (`1`/`0`; `na` where the arch has no cheap read).
fn kb_if_word() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        if x86_64::instructions::interrupts::are_enabled() { "1" } else { "0" }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        "na"
    }
}

fn kb_report(f: impl FnOnce(&mut KbReport)) {
    kb_masked(|| f(&mut *KB_REPORT.lock()));
}

/// KEYBOOT2: the last unlock's measures (the wire line's and the fixture's).
pub fn keyboot_report() -> KbReport {
    let mut r = kb_masked(|| *KB_REPORT.lock());
    r.masked_max_us = KB_MASKED_MAX_US.load(Ordering::Relaxed);
    r
}

/// KEYBOOT2 — the WORKER half (`login::kb_compute`, on `login-submit`): read the target's key slot (the root's two
/// sectors through `handle_read`, before the KDF; the lent RAM volume's first 1 KiB), run the ONE Argon2id (or the
/// words' HKDF) with interrupts live, and park the unwrapped key for [`keyboot_bind`]. `Fs(KeySlot(KeyRefused))` for a
/// wrong key (the slot's MAC), `Fs(KeySlot(BadRecovery))` for words that fail their checksum. `mine` is asked under the
/// parked key's lock: a submit that was dropped parks nothing (`Busy`, the key wiped here) and takes no newer one's key.
pub fn keyboot_unwrap(u: &::unafs::Unlock<'_>, mine: &dyn Fn() -> bool) -> Result<(), MountError> {
    KB_MASKED_MAX_US.store(0, Ordering::Relaxed);
    kb_report(|r| *r = KB_REPORT0);
    let stale = kb_masked(|| { let mut g = KB_PENDING.lock(); if mine() { g.take() } else { None } });
    drop(stale); // a key a released submit never bound: wiped
    let t = crate::arch::ms();
    let ram = kb_masked(|| {
        KB_RAM.lock().as_ref().map(|b| {
            let mut s = [0u8; 1024];
            let n = b.len().min(1024);
            s[..n].copy_from_slice(&b[..n]);
            s
        })
    });
    let (target, b0) = match ram {
        Some(s) => (KbTarget::Ram, s),
        None => {
            let handle = kb_masked(|| *KB_HANDLE.lock()).ok_or(MountError::NoVolume)?;
            let span = locate_on(handle)?;
            let mut b = [0u8; 1024];
            if let Err(e) = handle_read(handle, span.base_lba, &mut b[..512]).and_then(|_| handle_read(handle, span.base_lba + 1, &mut b[512..])) {
                return Err(if matches!(e, BlockError::Busy) { MountError::Busy } else { MountError::NoVolume });
            }
            (KbTarget::Root(handle), b)
        }
    };
    let read_ms = crate::arch::ms().saturating_sub(t);
    let via = match u {
        ::unafs::Unlock::Password(_) => "password",
        ::unafs::Unlock::Recovery(_) => "words",
    };
    let tw = match target {
        KbTarget::Root(h) => handle_kind_name(h),
        KbTarget::Ram => "ram",
    };
    kb_report(|r| {
        r.target = tw;
        r.via = via;
        r.read_ms = read_ms;
    });
    let slot = ::unafs::KeySlot::parse(&b0).map_err(|e| MountError::Fs(FileSystemError::KeySlot(e)))?.ok_or(MountError::NoVolume)?;
    let kdf_if = kb_if_word();
    let t = crate::arch::ms();
    let key = slot.unwrap(u);
    let kdf_ms = crate::arch::ms().saturating_sub(t);
    let outcome = match &key {
        Ok(_) => "unwrapped",
        Err(::unafs::KeySlotError::KeyRefused) => "mac",
        Err(::unafs::KeySlotError::BadRecovery) => "words",
        Err(_) => "error",
    };
    kb_report(|r| {
        r.kdf_ms = kdf_ms;
        r.kdf_if = kdf_if;
        r.outcome = outcome;
    });
    let key = key.map_err(|e| MountError::Fs(FileSystemError::KeySlot(e)))?;
    let mut parked = Some((target, key));
    kb_masked(|| { let mut g = KB_PENDING.lock(); if mine() { *g = parked.take(); } });
    if parked.is_some() {
        serial_println!("[keyboot] key dropped reason=submit-gone");
        return Err(MountError::Busy);
    }
    Ok(())
}

/// KEYBOOT2 — the RENDER half (`login::kb_apply`): bind the target with the parked key. The root: the mount is built
/// first (its sector reads outside any hold of ours), then RENDERWEDGE's bounded wait and ONE short masked MOUNT
/// install. `Ok(true)` bound now, `Ok(false)` already bound (moot), `Busy` when MOUNT stayed held past the bound or
/// when the disk was in use; `OtherVolume` when another volume is bound at the root. On `Busy` alone the key stays parked ([`keyboot_pending_drop`] wipes it).
pub fn keyboot_bind() -> Result<bool, MountError> {
    let t = crate::arch::ms();
    let Some((target, key)) = kb_masked(|| KB_PENDING.lock().take()) else {
        return Err(MountError::NoVolume);
    };
    let again = matches!(target, KbTarget::Root(_)).then(|| key.clone());
    let r = match target {
        KbTarget::Ram => kb_bind_ram(key),
        KbTarget::Root(h) => kb_bind_root(h, key).map_err(|e| if met_busy(&e) { MountError::Busy } else { e }),
    };
    // UNLOCKBUSY (SR10666): a busy disk says nothing about the key: it stays parked for the caller's next try.
    if let (Err(MountError::Busy), Some(k)) = (&r, again) {
        let spare = kb_masked(|| { let mut g = KB_PENDING.lock(); if g.is_none() { *g = Some((target, k)); None } else { Some(k) } });
        drop(spare);
    }
    let bind_ms = crate::arch::ms().saturating_sub(t);
    let outcome = match &r {
        Ok(_) => "ok",
        Err(MountError::Busy) => "busy",
        Err(MountError::OtherVolume) => "other",
        Err(_) => "disk",
    };
    kb_report(|rep| {
        rep.bind_ms = bind_ms;
        rep.outcome = outcome;
    });
    r
}

/// KEYBOOT2: the root's bind (the bind half of the former `unlock_root`, moved, not copied).
fn kb_bind_root(handle: block::BlockHandle, key: ::unafs::VolumeKey) -> Result<bool, MountError> {
    install_warn_hook();
    crate::fs::unafstime::install_clock_hook();
    let span = locate_on(handle)?;
    partition_witness(handle, &span);
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    splitread::note_span(handle, &span);
    let dev = SdSectorDevice::open_on(handle)?;
    let mut fs = Some(UnaFS::mount_with_key(BlockAdapter::for_partition(dev, &span), &key).map(versions_armed).map_err(|e| { if let FileSystemError::Incompatible(bits) = &e { serial_println!("[unafs] mount refused incompat={:#x}", bits); } MountError::Fs(e) })?); // ROOTINCOMPAT (SR159): the keyed mount says the refusal too
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    if !crate::video::renderwedge::wait_unlocked(&MOUNT, crate::video::renderwedge::W_UNAFS) {
        return Err(MountError::Busy); // RENDERWEDGE's bounded pre-wait: this half runs on the render task, where it is armed
    }
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let turn = crate::video::renderwedge::Turn::new();
    let prev = kb_masked(move || KB_KEY.lock().replace(key)); // crawl B 8 + 7: the open root's key parked BEFORE the bind (a rebind right after it opens WITH the key, `keyboot_mount`)
    // SAVEBOUND (SR10860): the mount is tried, never waited for in the mask: this is the task that draws. `None`: it was taken.
    let mut install = || kb_masked(|| { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::try_open(); // F39UNAFSLOCKONE (B1125): the install censused (LINE-NEUTRAL)
        let mut g = MOUNT.try_lock()?; #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); }
        if let Some(b) = g.as_ref() {
            return Some(if b.handle == handle { Some(false) } else { None }); // crawl B 4: this root already bound = moot; ANOTHER volume bound = refused below
        }
        if let Some(m) = fs.take() {
            note_install(handle);
            *g = Some(BoundMount { handle, fs: m, stale: false, _edge: crate::fs::mountcache::Edge::new() }); crate::fs::mountcache::changed();
        }
        Some(Some(true))
    });
    let bound = loop {
        if let Some(b) = install() {
            break b;
        }
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        if !turn.wait(&MOUNT, crate::video::renderwedge::W_UNAFS) && crate::drivers::diskcmd::on_render() {
            let k = kb_masked(|| core::mem::replace(&mut *KB_KEY.lock(), prev));
            drop((k, fs));
            return Err(MountError::Busy); // the key stays parked for the next try
        }
        core::hint::spin_loop();
    };
    drop(fs);
    let Some(bound) = bound else {
        let k = kb_masked(|| core::mem::replace(&mut *KB_KEY.lock(), prev));
        drop(k); // crawl B 4: another volume holds MOUNT — the key goes (wiped, BP-security-11); the boot never releases onto the wrong root
        return Err(MountError::OtherVolume); // SR10695: said at once, not tried again as a busy disk
    };
    drop(prev);
    KB_UNLOCKED.set(1); // SR10302: LAST, after the bind above: a build before this line answered for the locked root
    serial_println!(
        "[keyboot] root unlocked handle={} via={} bound={} (the data key lives only with the open root, in RAM, wiped on drop)",
        handle_kind_name(handle),
        keyboot_report().via,
        if bound { "now" } else { "already" }
    );
    Ok(bound)
}

/// KEYBOOT2: the lent RAM volume's bind — the same key, `UnaFS::mount_with_key` on its bytes, the mount kept for the
/// fixture ([`keyboot_ram_take`]).
fn kb_bind_ram(key: ::unafs::VolumeKey) -> Result<bool, MountError> {
    let Some(bytes) = kb_masked(|| KB_RAM.lock().take()) else {
        return Err(MountError::NoVolume);
    };
    let m = UnaFS::mount_with_key(::unafs::MemDevice::from_bytes(bytes), &key).map_err(MountError::Fs)?;
    let old = kb_masked(move || KB_RAM_MOUNT.lock().replace(m));
    drop(old);
    Ok(true)
}

/// KEYBOOT2: drop a parked key no bind will take (INPUTSTALL's 15 s release of a submit): wiped.
pub fn keyboot_pending_drop() {
    let k = kb_masked(|| KB_PENDING.lock().take());
    drop(k);
}

/// KEYBOOT2 (`tests keyboot`): lend a keyed RAM volume as the unlock target. `false` (nothing lent) while the root's
/// hold is open or a volume is already lent.
pub fn keyboot_lend_ram(bytes: Vec<u8>) -> bool {
    if root_locked() {
        return false;
    }
    let refused = kb_masked(move || {
        let mut g = KB_RAM.lock();
        if g.is_some() {
            return Some(bytes);
        }
        *g = Some(bytes);
        None
    });
    let ok = refused.is_none();
    drop(refused);
    ok
}

/// KEYBOOT2 (`tests keyboot`): take back the lent volume — its bound mount, if the unlock bound it — and end the lend.
pub fn keyboot_ram_take() -> Option<UnaFS<::unafs::MemDevice>> {
    let (m, b) = kb_masked(|| (KB_RAM_MOUNT.lock().take(), KB_RAM.lock().take()));
    drop(b);
    m
}

/// KEYBOOT: the keyed root was opened with its key this boot.
pub fn root_unlocked() -> bool {
    KB_UNLOCKED.is()
}

/// KEYBOOT: the root candidate is keyed and not opened yet — a bind now would refuse it (`KeyRequired`).
pub fn root_locked() -> bool {
    KB_KEYED.is() && !KB_UNLOCKED.is()
}

/// DISKFULL (rmbp-ledger B699; BP-storage-21, BP-bar-26; research B §6: a full disk must never wedge the OS or lose the
/// file being written) — the ONE place a UnaFS write that found the volume full becomes `-ENOSPC`.
///
/// - **The mapping.** [`write_or_full`] is the only caller of `UnaFS::write_data` on the VFS write path: the crate's
///   `FileSystemError::NoSpace` (`unaos/libs/fs/unafs/src/fs.rs:94`, raised by `alloc_block` at `fs.rs:1104` and the
///   span check at `fs.rs:1540-1541`) becomes `VfsError::Backend(NOSPACE)`, which `attrsys::errno_of` — the one VFS
///   refusal -> errno table every path syscall reads (`SYS_PATH_WRITE`'s `path_write_as`) — renders `-ENOSPC`. Every
///   other write failure keeps its old spelling (`unafs-write` -> `-EIO`). Never a panic: no unwrap on the path.
/// - **The rollback, read in the crate.** A failed `write_data` (`fs.rs:1594`) returns `write_data_inner`'s error
///   BEFORE `maybe_commit`: the root never flips, so the committed tree is untouched (K8a CoW: `write_data_inner`
///   writes only fresh blocks, `fs.rs:1569-1570`, and the inode last, `fs.rs:1584`) — but unlike `create_files_batch`
///   (`fs.rs:1941`/`:1950`) and `commit_inner` (`fs.rs:968-971`) it does NOT call `txn_unwind` (only `nospace_room`'s versioned retry does), so the allocations
///   it made stay in the mount's in-RAM refcount view. A later commit on the same mount would persist that residue
///   as leaked blocks. So the KERNEL rolls it back: on the root mount [`write_root`] asks the enclosing `with_unafs`
///   hold to discard the cached mount ([`request_mount_discard`], consumed inside the same hold above), which
///   re-mounts from the committed root — the crate's own `txn_unwind` semantics (reload from disk, trust nothing in
///   RAM), done one layer up. The fixture does the same on its RAM volume by re-mounting the device.
/// - **The user sees it once.** [`after_hold`] (outside any hold) posts `Disk full: <volume> - <n> MB free` with an
///   `Open Trash` action at most once per [`TOAST_EVERY_MS`]; [`low_pct`] is the status model's disk fact (free under
///   [`LOW_PCT`] % of the root volume, published by every root write).
///
/// Wire: `[fs] full vol=<name> free_kb=<n> op=write -> ENOSPC`, `[fs] full toast vol=<name> free_mb=<n> ->
/// posted|dropped|headless|suppressed`, `tests diskfull` -> `:: DISKFULL: enospc=1 panics=0 tx_rolled=1
/// after_delete=ok toasts=1 -> PASS :: …`.
pub mod diskfull {
    use crate::fs::vfs::VfsError;
    use ::unafs::fs::FileSystemError;
    use core::sync::atomic::{AtomicU64, Ordering};

    /// The `VfsError::Backend` spelling of a full volume (`attrsys::errno_of` -> `-ENOSPC`).
    pub const NOSPACE: &str = "nospace";
    /// The toast's floor: one per minute.
    pub const TOAST_EVERY_MS: u64 = 60_000;
    /// The status bar's disk item shows below this much free (percent of the volume).
    pub const LOW_PCT: u64 = 5;
    const KB_PER_BLOCK: u64 = ::unafs::storage::BLOCK_SIZE / 1024;

    static ENOSPC: AtomicU64 = AtomicU64::new(0);
    static TOASTS: AtomicU64 = AtomicU64::new(0);
    static SUPPRESSED: AtomicU64 = AtomicU64::new(0);
    /// `crate::arch::ms()` of the last toast; `u64::MAX` = never.
    static LAST_TOAST_MS: AtomicU64 = AtomicU64::new(u64::MAX);
    /// A full event waiting for [`after_hold`]: its `free_kb`, `u64::MAX` = none.
    static PEND_KB: AtomicU64 = AtomicU64::new(u64::MAX);
    static PEND_VOL: crate::drivers::masklock::MaskedMutex<([u8; 24], usize)> = crate::drivers::masklock::MaskedMutex::new(([0; 24], 0));
    /// The root volume's free/total blocks as the last root write left them (0 total = not yet measured).
    static ROOT_FREE: AtomicU64 = AtomicU64::new(0);
    static ROOT_TOTAL: AtomicU64 = AtomicU64::new(0);

    /// `Some(free %)` when `free` is under [`LOW_PCT`] % of `total` (pure: the fixture and [`low_pct`] share it).
    pub fn low_of(free: u64, total: u64) -> Option<u8> {
        if total == 0 || free.saturating_mul(100) >= total.saturating_mul(LOW_PCT) {
            return None;
        }
        Some((free.saturating_mul(100) / total) as u8)
    }

    /// The status model's read: the root volume is under [`LOW_PCT`] % free (relaxed loads only — paint-path legal).
    pub fn low_pct() -> Option<u8> {
        low_of(ROOT_FREE.load(Ordering::Relaxed), ROOT_TOTAL.load(Ordering::Relaxed))
    }

    /// `(enospc, toasts, suppressed)` since boot (or the fixture's reset).
    pub fn counts() -> (u64, u64, u64) {
        (ENOSPC.load(Ordering::Relaxed), TOASTS.load(Ordering::Relaxed), SUPPRESSED.load(Ordering::Relaxed))
    }

    /// Fixture hook: zero the counters and forget the last toast (so the once-per-minute floor starts fresh).
    pub fn reset() {
        ENOSPC.store(0, Ordering::Relaxed);
        TOASTS.store(0, Ordering::Relaxed);
        SUPPRESSED.store(0, Ordering::Relaxed);
        LAST_TOAST_MS.store(u64::MAX, Ordering::Relaxed);
        PEND_KB.store(u64::MAX, Ordering::Relaxed);
    }

    /// THE write: `write_data`, with a full volume mapped to `Backend(NOSPACE)` and said on the wire. The caller
    /// rolls the failed transaction back (see the module docs): [`write_root`] on the root, a re-mount in the fixture.
    pub fn write_or_full<D: ::unafs::BlockDevice>(fs: &mut ::unafs::UnaFS<D>, vol: &str, id: u64, off: u64, data: &[u8]) -> Result<(), VfsError> {
        let free_kb = fs.free_blocks().saturating_mul(KB_PER_BLOCK);
        match fs.write_data(id, off, data) {
            Ok(()) => Ok(()),
            Err(FileSystemError::NoSpace) => Err(note_full(vol, free_kb, "write")),
            Err(_) => Err(VfsError::Backend("unafs-write")),
        }
    }

    /// A refused write on a full volume: counted, said on the wire, the toast left for [`after_hold`]. The errno's spelling.
    fn note_full(vol: &str, free_kb: u64, op: &str) -> VfsError {
        ENOSPC.fetch_add(1, Ordering::Relaxed);
        serial_println!("[fs] full vol={} free_kb={} op={} -> ENOSPC", vol, free_kb, op);
        {
            let mut p = PEND_VOL.lock();
            let n = vol.len().min(p.0.len());
            p.0[..n].copy_from_slice(&vol.as_bytes()[..n]);
            p.1 = n;
        }
        PEND_KB.store(free_kb, Ordering::Relaxed);
        VfsError::Backend(NOSPACE)
    }

    /// UNAFSPERMIT (SR10262, L4): the root mount's whole-file replace ([`::unafs::UnaFS::replace_data`]: one transaction, the
    /// inode, its attributes and its versions kept; the replaced contents a version while the volume keeps them). A failure
    /// discards the cached mount as [`write_root`] does. `Unknown` (the commit's fate not settled) is answered as a failure:
    /// the caller's text stays unsaved in its hands (FOR-S3.md section 2 has the finer answer the kernel does not give yet).
    pub fn replace_root(fs: &mut super::KernelUnaFS, vol: &str, id: u64, data: &[u8]) -> Result<(), VfsError> {
        use ::unafs::Replaced;
        let (free0, keep) = (fs.free_blocks(), fs.versioning());
        let r = match fs.replace_data(id, data, keep) {
            Replaced::Landed(()) | Replaced::Staged(()) | Replaced::RunAgain => Ok(()),
            Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => Err(note_full(vol, free0.saturating_mul(KB_PER_BLOCK), "replace")),
            Replaced::NotLanded { .. } | Replaced::Unknown { .. } => Err(VfsError::Backend("unafs-replace")),
        };
        publish_free(fs, free0, r.is_err());
        r
    }

    /// UNLINKRING-SAVE (SR10262): the root mount's [`::unafs::UnaFS::rename_over`]: `from` (parent, leaf) lands on `to`
    /// and inherits the versions of a file there, its contents added with `keep` while the volume keeps versions. `rows` are
    /// set or removed on the moved file in the same transaction. Failures as [`replace_root`].
    pub fn rename_root(
        fs: &mut super::KernelUnaFS,
        vol: &str,
        from: (u64, &str),
        to: (u64, &str),
        rows: &[(super::String, Option<::unafs::inode::AttributeValue>)],
        keep: bool,
    ) -> Result<(), VfsError> {
        use ::unafs::Replaced;
        let (free0, keep) = (fs.free_blocks(), keep && fs.versioning());
        let kb = free0.saturating_mul(KB_PER_BLOCK);
        let r = match fs.rename_over(from.0, from.1, to.0, to.1, keep, rows) {
            Replaced::Landed(_) | Replaced::Staged(_) | Replaced::RunAgain => Ok(()),
            Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => Err(note_full(vol, kb, "rename-over")),
            Replaced::NotLanded { .. } | Replaced::Unknown { .. } => Err(VfsError::Backend("unafs-rename")),
        };
        publish_free(fs, free0, r.is_err());
        r
    }

    /// After a write op inside the hold: a failure discards the cached mount, and the free count goes to the status bar.
    fn publish_free(fs: &super::KernelUnaFS, free0: u64, failed: bool) {
        let free = if failed {
            super::request_mount_discard();
            free0 // the committed free count the discard restores
        } else {
            fs.free_blocks()
        };
        ROOT_FREE.store(free, Ordering::Relaxed);
        ROOT_TOTAL.store(fs.superblock().block_count, Ordering::Relaxed);
    }

    /// The root mount's write (`NativeBackend::write`, inside the `with_unafs` hold): [`write_or_full`], then ANY
    /// failure discards the cached mount inside this same hold (the crate left the failed write's allocations in
    /// RAM; the discard re-mounts from the committed root), and the free count is published for the status bar.
    pub fn write_root(fs: &mut super::KernelUnaFS, vol: &str, id: u64, off: u64, data: &[u8]) -> Result<(), VfsError> {
        let free0 = fs.free_blocks();
        let r = write_or_full(fs, vol, id, off, data);
        publish_free(fs, free0, r.is_err());
        r
    }

    /// After the hold (never inside it: the toast reads the session's Trash path): post the pending full event's
    /// toast, at most once per [`TOAST_EVERY_MS`]. `true` when a toast was posted by this call.
    pub fn after_hold() -> bool {
        let kb = PEND_KB.swap(u64::MAX, Ordering::Relaxed);
        if kb == u64::MAX {
            return false;
        }
        let (buf, n) = *PEND_VOL.lock();
        let vol = core::str::from_utf8(&buf[..n]).unwrap_or("volume");
        let now = crate::arch::ms();
        let last = LAST_TOAST_MS.load(Ordering::Relaxed);
        if last != u64::MAX && now.saturating_sub(last) < TOAST_EVERY_MS {
            SUPPRESSED.fetch_add(1, Ordering::Relaxed);
            serial_println!("[fs] full toast vol={} free_mb={} -> suppressed last_ms_ago={}", vol, kb / 1024, now.saturating_sub(last));
            return false;
        }
        LAST_TOAST_MS.store(now, Ordering::Relaxed);
        TOASTS.fetch_add(1, Ordering::Relaxed);
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        let how = if crate::video::notify::disk_full(vol, kb / 1024, &crate::fs::trash::trash_dir()) { "posted" } else { "dropped" };
        #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
        let how = "headless";
        serial_println!("[fs] full toast vol={} free_mb={} -> {}", vol, kb / 1024, how);
        true
    }
}

// =================================================================================================
// FILEVERSIONS (rmbp-ledger B714) — TAIL-APPENDED. The file system keeps the previous contents of a file
// when a write replaces them (the unafs crate's `fs::versions`, unafs-records.md §R17): BP-bar-14 / research B
// §6 — an overwrite is never the only copy; local, no cloud, no app support. The kernel's part is the policy
// and three calls:
//
// * the policy: every mount this file builds — `mount_on` (the lazy bind and every rebind) and the keyed
//   root's `keyboot_bind` (KEYBOOT2) — keeps versions ([`versions_armed`], folded onto those lines);
// * [`versions_on`] lists a file's versions newest first and prints `[fs] version inode=<n> kept=<n>
//   bytes=<n>` (bytes = the blocks they cost x 4096); [`read_version_on`] reads one whole;
//   [`restore_version_on`] makes one the contents again (itself a write that keeps the current contents).
//
// The `_on` forms take any mount (the RAM volume of `tests fileversions`); the bare forms run on THE mount
// under [`with_unafs`]. Paths are the native volume's (the VFS strips its mount prefix).
// =================================================================================================

pub use ::unafs::VersionInfo;

/// FILEVERSIONS (B714): the kernel's versioning policy on a mount (on).
pub fn versions_arm<D: ::unafs::BlockDevice>(fs: &mut UnaFS<D>) {
    fs.set_versioning(true);
}

/// FILEVERSIONS (B714): `mount_on` / `keyboot_bind`'s fold — the bound mount keeps versions.
fn versions_armed(mut fs: KernelUnaFS) -> KernelUnaFS {
    versions_arm(&mut fs); rowcache_new_mount(); // PATHAUTH3 R1b: a new mount voids the row cache
    fs
}

/// FILEVERSIONS (B714): the versions of the file at `path`, newest first; prints the `[fs] version` line.
pub fn versions_on<D: ::unafs::BlockDevice>(fs: &mut UnaFS<D>, path: &str) -> Result<Vec<VersionInfo>, FileSystemError> {
    let id = fs.resolve_path(path)?;
    let v = fs.versions(id)?;
    let blocks = v.iter().fold(0u64, |a, i| a.saturating_add(i.kept_blocks));
    serial_println!("[fs] version inode={} kept={} bytes={}", id, v.len(), blocks.saturating_mul(::unafs::BLOCK_SIZE));
    Ok(v)
}

/// FILEVERSIONS (B714): the whole contents of version `n` (0 = newest) of the file at `path`.
pub fn read_version_on<D: ::unafs::BlockDevice>(fs: &mut UnaFS<D>, path: &str, n: usize) -> Result<Vec<u8>, FileSystemError> {
    let id = fs.resolve_path(path)?;
    let size = fs.versions(id)?.get(n).map(|i| i.size).ok_or(FileSystemError::NotFound)?;
    fs.read_version(id, n, 0, size)
}

/// FILEVERSIONS (B714): make version `n` (0 = newest) the contents of the file at `path` again.
pub fn restore_version_on<D: ::unafs::BlockDevice>(fs: &mut UnaFS<D>, path: &str, n: usize) -> Result<(), FileSystemError> {
    let id = fs.resolve_path(path)?;
    let r = fs.restore_version(id, n);
    serial_println!("[fs] version restore inode={} n={} ok={}", id, n, r.is_ok() as u8);
    r
}

/// FILEVERSIONS (B714): [`versions_on`] on THE mount (`None`: no volume, or no such file).
#[track_caller] pub fn versions(path: &str) -> Option<Vec<VersionInfo>> {
    with_unafs_read(|fs| versions_on(fs, path).ok()).ok().flatten()
}

/// FILEVERSIONS (B714): [`read_version_on`] on THE mount.
#[track_caller] pub fn read_version(path: &str, n: usize) -> Option<Vec<u8>> {
    with_unafs_read(|fs| read_version_on(fs, path, n).ok()).ok().flatten()
}

/// FILEVERSIONS (B714): [`restore_version_on`] on THE mount (`Ok` once committed). RESTORERESULT (SR161): the ONE
/// restore path, and it keeps the reason — the crate's refusal comes back whole (`ReadOnly`, `CorruptVolume`, ...)
/// for the caller's classifier (Quarry's `ops::restore_refusal`); a mount that never ran the restore (no volume, the
/// device `Busy` past the restart budget) is a `Storage(Io("mount: <MountError>"))`, never an `Ok`.
#[track_caller] pub fn restore_version(path: &str, n: usize) -> Result<(), FileSystemError> {
    match with_unafs(|fs| restore_version_on(fs, path, n).map_err(|e| { request_mount_discard(); e })) { // crawl B 10: a failed restore's in-RAM references are discarded inside the hold, as `diskfull::write_root` does
        Ok(r) => r,
        Err(MountError::Fs(e)) => Err(e),
        Err(m) => Err(FileSystemError::Storage(::unafs::storage::Error::Io(format!("mount: {:?}", m)))),
    }
}

/// KEYBOOT (crawl B 2, TAIL-APPENDED): `users::keyboot_key_root`'s hand-off — the first administrator just keyed THE
/// bound root on `handle` (`set_key_slot`), so this boot's rebinds of it (a
/// `force_remount`, a disk that did not answer a reload) open it with `key` through [`keyboot_mount`] instead of refusing `KeyRequired`.
/// Parked BEFORE the slot is written (an unkeyed volume opens with a key as without one); `None` takes it back when
/// the write failed. IRQ-masked, as every KB_* write (crawl B 7).
pub fn keyboot_adopt(handle: block::BlockHandle, key: Option<::unafs::VolumeKey>) {
    let on = key.is_some();
    crate::arch::without_interrupts(|| {
        *KB_HANDLE.lock() = Some(handle);
        *KB_KEY.lock() = key;
    });
    KB_UNLOCKED.set(on as u32);
}

// =================================================================================================
// GEODEBACKUP (rmbp-ledger B740, BP-storage-28) — TAIL-APPENDED, so no line above moves. The record read seam the
// kernel's `.geode` writer (`fs::geodew`) archives: an inode's WHOLE attribute set — its small `attributes` and
// every spilled `large_attributes` value read back (the host crate's `entry_of` rule, handlers/geode). GEODEMOD
// (SR157): the module is `fs::geodew`, declared in `fs/mod.rs` under this file's cfg (GEODEDEP SR160: no re-export).
// =================================================================================================

/// GEODEBACKUP (B740): every attribute of inode `id` (`ino` = its record), small and spilled, keys ascending.
pub fn record_attrs_on<D: ::unafs::BlockDevice>(fs: &mut UnaFS<D>, id: u64, ino: &::unafs::Inode) -> Result<alloc::collections::BTreeMap<String, AttributeValue>, FileSystemError> {
    let mut a = ino.attributes.clone();
    for key in ino.large_attributes.keys() {
        match fs.get_attribute(id, key)? {
            Some(v) => {
                a.insert(key.clone(), v);
            }
            None => return Err(FileSystemError::InvalidAttributeData),
        }
    }
    Ok(a)
}

// =================================================================================================
// UNAFSWRITE (rmbp-ledger B825; storage.md BP-storage-8, unafs-records.md §R16) — a commit's card WRITES leave the
// IRQ-masked MOUNT hold. TAIL-APPENDED (this file's panic Locations are line-pinned); the hooks are same-line folds
// under this module's cfg — :794 (`ticket_foreign`, inside the hold), :900 (`ticket_wait`, before each attempt),
// :2938/:2943/:2962 (`RaSet`'s generation), :3028 (`splitread::bound_now`), :3266 (the `tests unafslock` write leg)
// — so an image without `wc` is byte-identical and its write ops reach `with_unafs` through the alias below.
//
// THE WIRE THAT OWED IT (FILETYPES3 B820, flight 37 boot 3): every UnaFS commit's card writes ran inside the masked
// MOUNT hold (~40 ms per commit on the rMBP card, `[filetypes] … masked_ms=44` for one key), the floor under the
// registry build's `masked_max_ms`.
//
// THE SPLIT (the crate's `stage` / `StagedCommit::write_staged` / `flip`):
//   1. HOLD 1 (MOUNT): the op runs with autocommit off, then `stage` relocates the maps and captures their blocks.
//   2. WRITE (MOUNT released, IRQs as the caller left them): the captured blocks through a device of their own on
//      the bound mount's medium and partition, then the barrier. They are free in the committed tree (K8a), so a
//      cut here leaves the old tree whole. `RA_GEN` moves after it: the mount device's read-ahead never saw them.
//   3. HOLD 2 (MOUNT): `flip` writes the one root sector if nothing moved since the stage; else `Restage` (a whole
//      commit lands everything) or `Lost` (another mount: the op runs again on it, at most twice).
// THE TWO-WRITER RULE: from the ticket's take to its give the holder is the volume's only writer — every
// `with_unafs` waits for the ticket before an attempt (:900), and one that took MOUNT after the ticket was taken
// leaves it untouched and restarts (:794). The holder's own holds pass by task id. Lock order TICKET ⊃ MOUNT.
//
// TICKETOWNER (rmbp-ledger B844; cores.md BP-cores-14): the ticket dies with its holder. `sync::release_task` ->
// `lockowner::release_dead` -> [`splitwrite::release_dead`] (after lockowner's UNAFS case): the bound mount is LEAKED
// (lockowner_release's take + forget, without its force_unlock — in the write phase the dead holder does not hold MOUNT
// and another core may), then the ticket is given back; `[lock] released-on-death name=unafs-ticket …`. The dead op's
// staged RAM leaves with the mount — the next `with_unafs` re-binds a new instance, so a flip of the dead stage is
// `Lost` — and its written blocks are free space in the committed tree (K8a). MOUNT still held by another core past the
// 1500 ms bound: the ticket stays held and `[lock] kept-on-death name=unafs-ticket … why=mount-busy` says so.
// TICKETPREEMPT (B844): a caller with IRQs MASKED that meets a foreign ticket answers Busy at once (`pause`): the holder
// may be preempted on this very core and cannot run until it unmasks. Only an unmasked caller waits (bounded).
// UNAFSWRITE2 first half (B844; storage.md BP-storage-8): HOLD 1 runs the op under `FreshHold` (autocommit off +
// the crate's `hold_fresh`): the op's own write_fresh blocks (inode, extents, data) are held in RAM and travel in the
// `StagedCommit` (`fresh_blocks`), written with MOUNT released like the map blocks. UNAFSWRITE2 second half (B861): the
// btree store's node writes (catalog, name index, attribute index) are held too (`node_blocks`): an op writes nothing
// under MOUNT. `write`/`truncate` split too (vfs.rs): `nospace_room`'s version drop runs in a split op that is its own
// attempt, the drop's commit whole (a full versioned volume only; DROPSPLIT owed), the retried write staged.
// UNAFSWRITE3 (rmbp-ledger B872): a split op may return BEFORE it is done (`OpAgain`): the version drop on a full volume
// is a staged commit of its own (DROPSPLIT) and a write past `CHUNK_BLOCKS` lands in chunks (HELDCAP), each a staged
// commit; `run` flips each and reruns the op (the rerun-on-Lost extended), the ticket held across all of them.
// =================================================================================================
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub use splitwrite::with_unafs_write;
/// UNAFSWRITE (B825): without `wc` (and on aarch64) a write op's commit stays whole under MOUNT — the same call.
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub use with_unafs as with_unafs_write;

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod splitwrite {
    use super::*;
    use ::unafs::fs::{FlipOutcome, OpAgain, StagedCommit};
    use core::sync::atomic::AtomicU64;

    /// The commit ticket: the holder's task id, 0 = free.
    pub(super) static TICKET: AtomicU64 = AtomicU64::new(0);
    /// Moves after every write phase; a `RaSet` filled under an older value drops its windows (`ra_sync`).
    static RA_GEN: AtomicU64 = AtomicU64::new(0);

    /// Census: commits flipped after an off-MOUNT write; commits whose card writes ran under MOUNT (ciphered root,
    /// no bound span, a failed write phase, a restage); restages; lost stages; the longest hold (us); the longest
    /// write phase (ms).
    static SPLIT: AtomicU64 = AtomicU64::new(0);
    static WHOLE: AtomicU64 = AtomicU64::new(0);
    static RESTAGED: AtomicU64 = AtomicU64::new(0);
    static LOST: AtomicU64 = AtomicU64::new(0);
    static HELD_MAX_US: AtomicU64 = AtomicU64::new(0);
    static WRITE_MS_MAX: AtomicU64 = AtomicU64::new(0);
    /// UNAFSWRITE2 (B844): the op's own write_fresh blocks carried by flipped split commits (`fresh_blocks`).
    static DATA_STAGED: AtomicU64 = AtomicU64::new(0);
    /// UNAFSWRITE2 second half (B861): the op's btree node blocks carried by flipped split commits (`node_blocks`).
    static NODE_STAGED: AtomicU64 = AtomicU64::new(0);
    /// UNAFSWRITE3 (B872): version drops landed by a split op's own staged commit (DROPSPLIT) / landed whole (ciphered
    /// root, no bound span, a failed write phase, a restage); and chunk commits of a chunked write that owed more (HELDCAP).
    static DROPS_STAGED: AtomicU64 = AtomicU64::new(0);
    static DROPS_WHOLE: AtomicU64 = AtomicU64::new(0);
    static CHUNKS: AtomicU64 = AtomicU64::new(0);
    /// UNAFSWRITE3 (B872): the most chunk reruns one op may ask for (4096 x 4 MiB = 16 GiB); past it the op answers Busy.
    const CHUNK_RUNS: u32 = 4096;

    /// The bound on any wait for the ticket: RENDERWEDGE's `MOUNT_BOUND_MS` (`video/renderwedge.rs`, 1500 ms — not
    /// re-exported by that module, so its value is restated here), past which the caller answers `Busy`.
    const TICKET_BOUND_MS: u64 = 1_500;
    /// Runs of the op when its stage is `Lost` (another mount bound during the write phase).
    const LOST_RUNS: u32 = 2;
    /// A split commit whose write phase took this long prints its `[unafs] commit` line.
    const LINE_MS: u64 = 20;

    fn now_us() -> u64 {
        crate::hidstall::now_us()
    }

    /// TICKETPREEMPT (B844): `false` = IRQs are masked — the holder may be preempted on THIS core and cannot run
    /// until the caller unmasks, so the caller answers Busy at once instead of spinning its bound masked.
    fn pause() -> bool {
        if crate::arch::irqs_masked() {
            return false;
        }
        crate::hlt(); // unmasked: let the holder run
        true
    }

    /// :794 fold — the ticket is held by another task (read inside the MOUNT hold).
    pub(super) fn ticket_foreign() -> bool {
        let t = TICKET.load(Ordering::Acquire);
        t != 0 && crate::arch::sched::current_id() != Some(t)
    }

    /// :900 fold — wait (bounded) until no other task holds the ticket; `false` = the bound passed.
    pub(super) fn ticket_wait(turn: &crate::video::renderwedge::Turn) -> bool {
        if !ticket_foreign() {
            return true;
        }
        let t0 = now_us();
        let left = drawing_ms();
        while ticket_foreign() {
            if turn.over() || now_us().saturating_sub(t0) >= left.saturating_mul(1000) {
                return drawing_gone(left); // SAVEBOUND (SR10860): the render task's one bound
            }
            if now_us().saturating_sub(t0) >= TICKET_BOUND_MS * 1000 {
                return false;
            }
            if !pause() {
                return false; // TICKETPREEMPT (B844): masked — Busy now
            }
        }
        true
    }

    /// DRAWCLOCK (LEDGER SR11149): what the task that draws may still wait in this call, for all of its waits together; the others
    /// have [`TICKET_BOUND_MS`].
    fn drawing_ms() -> u64 {
        #[cfg(feature = "witness")]
        if super::usbturn_wit::OLD_CLOCK.load(Ordering::Relaxed) {
            return u64::MAX;
        }
        if crate::drivers::diskcmd::on_render() { crate::drivers::diskcmd::drawing_left() } else { u64::MAX }
    }

    fn drawing_gone(left: u64) -> bool {
        if left != 0 {
            crate::drivers::diskcmd::drawing_refused(); // it waited: the rest of this frame does not
        }
        false
    }

    pub(super) fn ticket_take(me: u64) -> bool {
        let (t0, c0, left) = (now_us(), crate::arch::now_cycles(), drawing_ms());
        loop {
            if TICKET.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                crate::drivers::diskcmd::drawing_waited(c0);
                crate::drivers::diskcmd::inject::note("ticket", 0, c0);
                return true;
            }
            if now_us().saturating_sub(t0) >= left.saturating_mul(1000) {
                return drawing_gone(left);
            }
            if now_us().saturating_sub(t0) >= TICKET_BOUND_MS * 1000 {
                return false;
            }
            if !pause() {
                return false; // TICKETPREEMPT (B844): masked — Busy now
            }
        }
    }

    /// TICKETOWNER (B844): `lockowner::release_dead`'s ticket case — `tid` will never run again. `true` = the ticket was
    /// its and is free now (named by `sync::release_task` as `unafs-ticket`). First, while the ticket still keeps every
    /// other writer out, the bound mount is LEAKED (taken and forgotten, never dropped: its drop frees heap memory and
    /// the heap's lock may still be the dead task's until the registry walk) — the dead op's staged RAM goes with it.
    /// MOUNT is taken by a masked `try_lock` spin bounded by `TICKET_BOUND_MS`; never force-unlocked (another core may
    /// hold it legitimately: a `with_unafs` that met the ticket and is restarting). Past the bound the ticket STAYS
    /// held — the dead op's RAM may not be handed to the next writer — and `why=mount-busy` is printed.
    pub fn release_dead(tid: u64) -> bool {
        if tid == 0 || TICKET.load(Ordering::Acquire) != tid {
            return false;
        }
        let t0 = now_us(); let tk = super::lockcensus::Take::open(); // F39UNAFSLOCKONE (B1125): the leak take censused, a timeout all wait (LINE-NEUTRAL)
        let leaked = crate::arch::without_interrupts(|| loop {
            if let Some(mut g) = MOUNT.try_lock() { tk.took();
                if let Some(m) = g.take() {
                    core::mem::forget(m); crate::fs::mountcache::changed(); // SR10302: forgotten, so its `Edge` never drops
                }
                break true;
            }
            if now_us().saturating_sub(t0) >= TICKET_BOUND_MS * 1000 {
                break false;
            }
            core::hint::spin_loop();
        }); drop(tk);
        if !leaked {
            serial_println!(
                "[lock] kept-on-death name=unafs-ticket at=lockowner by={}@cpu? why=mount-busy ms={} (TICKETOWNER B844: MOUNT held past the bound — the ticket stays held, never a force_unlock)",
                tid,
                now_us().saturating_sub(t0) / 1000
            );
            return false;
        }
        TICKET.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    /// UNAFSWRITE2 (B844): HOLD 1's op shape — autocommit off and the crate's `hold_fresh` on for exactly the op's
    /// run; both turned back on/off by `Drop`, so no exit of the closure leaves the hold armed (an armed hold would make
    /// the NEXT op's write_fresh blocks wait silently for a commit).
    struct FreshHold<'a>(&'a mut KernelUnaFS);

    impl<'a> FreshHold<'a> {
        fn on(fs: &'a mut KernelUnaFS) -> Self {
            fs.set_autocommit(false);
            fs.hold_fresh(true);
            FreshHold(fs)
        }
    }

    impl Drop for FreshHold<'_> {
        fn drop(&mut self) {
            self.0.hold_fresh(false);
            self.0.set_autocommit(true);
        }
    }

    /// :2962 fold — drop the windows of a `RaSet` filled before the last write phase.
    pub(super) fn ra_sync(ra: &mut RaSet) {
        let g = RA_GEN.load(Ordering::Acquire);
        if ra.seen != g {
            if !super::rawrote::narrow(ra, g) { ra.invalidate(); } // F39UNAFSLOCK (B1098): only the windows the write phases' spans overlap drop (file tail)
            ra.seen = g;
        }
    }

    enum Stage {
        Done,
        Whole(Result<(), FileSystemError>),
        Split(StagedCommit, block::BlockHandle, PartitionSpan, Option<crate::fs::mountcache::DiskId>),
    }

    enum Flip {
        Ok,
        Restaged(Result<(), FileSystemError>),
        Whole(Result<(), FileSystemError>),
        Lost,
        Err(FileSystemError),
    }

    /// Run the write op `f` against the one coherent mount with its commit split (see the banner). Same contract
    /// as [`with_unafs`]; a commit that fails is `MountError::Fs`, and a `Busy` leaves nothing landed.
    #[track_caller] pub fn with_unafs_write<R>(mut f: impl FnMut(&mut KernelUnaFS) -> R) -> Result<R, MountError> {
        let Some(me) = crate::arch::sched::current_id() else {
            return with_unafs(f); // no task identity to hold the ticket by: the whole commit
        };
        if TICKET.load(Ordering::Acquire) == me {
            return with_unafs(f); // already this task's (never nested in practice: `f` runs under MOUNT)
        }
        let _save = crate::drivers::diskcmd::saving(); // SAVEBOUND (SR10860): all its commits are one save
        loop {
            super::reset_waited(); // before the ticket is taken
            match ticketed(me, &mut f) {
                Err(MountError::Busy) if super::reset_waited() => {} // nothing landed: once more on the disk that is back
                r => return r,
            }
        }
    }

    #[track_caller] fn ticketed<R>(me: u64, f: &mut impl FnMut(&mut KernelUnaFS) -> R) -> Result<R, MountError> {
        if !ticket_take(me) {
            return Err(MountError::Busy);
        }
        let _np = crate::drivers::block::NoPark::hold(); // BLKBUSY (SR10274): no park while this task owns the commit ticket (`write_phase` runs outside `with_unafs_arm`'s own hold); a refused write phase answers as before (`Flip::Whole`)
        let out = run(f);
        TICKET.store(0, Ordering::Release);
        out
    }

    /// UNAFSWRITE3 (rmbp-ledger B872): the op may return before it is done — `take_again` after it, `resume_again` before
    /// its rerun: a version drop (DROPSPLIT) or a chunk (HELDCAP) lands as its own split commit, then the op runs again.
    /// The ticket is held across ALL of the op's commits; a death between them is TICKETOWNER's release (`release_dead`:
    /// the staged RAM goes with the leaked instance; a drop or chunk already flipped stays landed — correct by K8a, and a
    /// landed chunk is a shorter file, never a torn one). Never an `Ok` for an op that owed more: past the bound, Busy.
    #[track_caller] fn run<R>(f: &mut impl FnMut(&mut KernelUnaFS) -> R) -> Result<R, MountError> {
        let (mut lost, mut again, mut drops, mut chunks) = (0u32, None::<OpAgain>, 0usize, 0u32); // UNAFSWRITE3 (B872)
        while lost < LOST_RUNS {
            // HOLD 1: the op, then the stage.
            let (r, stage, held1, next) = with_unafs(|fs| {
                let h0 = now_us();
                let r = {
                    let mut hold = FreshHold::on(fs); // UNAFSWRITE2 (B844): autocommit off + hold_fresh on, both undone by Drop
                    if let Some(a) = again {
                        hold.0.resume_again(a); // UNAFSWRITE3 (B872): the cursor of the op's last landed chunk
                    }
                    f(&mut *hold.0)
                };
                let next = fs.take_again(); // UNAFSWRITE3 (B872): the op returned before it was done
                let stage = if MOUNT_DISCARD.load(Ordering::Relaxed) || !fs.has_staged() {
                    Stage::Done // a K9 discard marks the mount stale after this closure; or nothing to commit
                } else if fs.key_slot().is_some_and(|k| k.cipher == ::unafs::keyslot::CIPHER_AES256_XTS) {
                    Stage::Whole(fs.commit()) // the write device would need the mount's cipher
                } else {
                    match super::splitread::bound_now() {
                        None => Stage::Whole(fs.commit()),
                        Some((handle, span)) => match fs.stage() {
                            Ok(Some(s)) => Stage::Split(s, handle, span, fs.device().sector_device().disk), // SR10302: the mount's own disk goes with its stage
                            Ok(None) => Stage::Whole(Ok(())), // the v6 -> v7 migration committed whole
                            Err(e) => Stage::Whole(Err(e)),
                        },
                    }
                };
                (r, stage, now_us().saturating_sub(h0), next)
            })?;
            let (s, handle, span, disk) = match stage {
                Stage::Done => return if next.is_some() { Err(MountError::Busy) } else { Ok(r) }, // UNAFSWRITE3 (B872): never a short Ok
                Stage::Whole(Ok(())) => {
                    WHOLE.fetch_add(1, Ordering::Relaxed);
                    match again_after(next, false, &mut drops, &mut chunks) {
                        Next::Done => return Ok(r),
                        Next::Again(a) => {
                            again = Some(a); // UNAFSWRITE3 (B872): landed whole — run the op again
                            continue;
                        }
                        Next::Bound => return Err(MountError::Busy),
                    }
                }
                Stage::Whole(Err(e)) => return Err(MountError::Fs(e)),
                Stage::Split(s, handle, span, disk) => (s, handle, span, disk),
            };

            // WRITE: MOUNT released; the ticket keeps every other writer out.
            let t1 = now_us();
            let wrote = write_phase(&s, handle, &span, disk);
            RA_GEN.fetch_add(1, Ordering::Release);
            let write_ms = now_us().saturating_sub(t1) / 1000;

            // HOLD 2: the flip.
            let (flip, held2) = match with_unafs(|fs| {
                let h0 = now_us();
                let o = if !wrote {
                    if fs.holds_staged(&s) { Flip::Whole(fs.commit()) } else { Flip::Lost }
                } else {
                    match fs.flip(&s) {
                        Ok(FlipOutcome::Landed) => Flip::Ok,
                        Ok(FlipOutcome::Restage) => Flip::Restaged(fs.commit()),
                        Ok(FlipOutcome::Lost) => Flip::Lost,
                        Err(e) => Flip::Err(e),
                    }
                };
                (o, now_us().saturating_sub(h0))
            }) {
                Ok(v) => v,
                Err(e) => {
                    // The staged RAM goes: a Busy never lands later. The ticket is still ours, so every other attempt
                    // restarts until it is given back, and the next one after that sees this first. No take of MOUNT.
                    // UNWINDPOISON (SR10338): a closed mount has undone it already, and is kept.
                    if !writeheal::shut() {
                        super::STALE_ASK.store(true, Ordering::Release);
                    }
                    return Err(e);
                }
            };
            let held = held1.max(held2);
            HELD_MAX_US.fetch_max(held, Ordering::Relaxed);
            WRITE_MS_MAX.fetch_max(write_ms, Ordering::Relaxed);
            let (name, out) = match flip {
                Flip::Ok => {
                    SPLIT.fetch_add(1, Ordering::Relaxed);
                    DATA_STAGED.fetch_add(s.fresh_blocks() as u64, Ordering::Relaxed);
                    NODE_STAGED.fetch_add(s.node_blocks() as u64, Ordering::Relaxed); // UNAFSWRITE2 (B861)
                    ("ok", Some(Ok(())))
                }
                Flip::Restaged(res) => {
                    RESTAGED.fetch_add(1, Ordering::Relaxed);
                    WHOLE.fetch_add(1, Ordering::Relaxed);
                    ("restaged", Some(res))
                }
                Flip::Whole(res) => {
                    WHOLE.fetch_add(1, Ordering::Relaxed);
                    ("whole", Some(res))
                }
                Flip::Lost => {
                    LOST.fetch_add(1, Ordering::Relaxed);
                    ("lost", None)
                }
                Flip::Err(e) => return Err(MountError::Fs(e)), // the root did not land and was unwound, or it landed and the flush after it failed: never run again
            };
            if write_ms >= LINE_MS || name != "ok" {
                serial_println!("[unafs] commit staged_blocks={} write_ms={} held_us={} flip={}", s.blocks(), write_ms, held, name);
            }
            match out {
                Some(Ok(())) => match again_after(next, name == "ok", &mut drops, &mut chunks) {
                    Next::Done => return Ok(r),
                    Next::Again(a) => again = Some(a), // UNAFSWRITE3 (B872): landed — run the op again
                    Next::Bound => return Err(MountError::Busy),
                },
                Some(Err(e)) => return Err(MountError::Fs(e)),
                None => lost += 1, // Lost: run the op again on the mount that is bound now (`again` stays the last landed answer)
            }
        }
        Err(MountError::Busy)
    }

    /// UNAFSWRITE3 (B872): what `run` does after a commit LANDED.
    enum Next {
        Done,
        Again(OpAgain),
        Bound,
    }

    /// UNAFSWRITE3 (B872): the op asked to run again (`take_again`) and its commit landed (`staged` = split): count it,
    /// say a drop on the wire, and bound the reruns — drops by the version ring (`RING_MAX`), chunks by `CHUNK_RUNS`.
    fn again_after(next: Option<OpAgain>, staged: bool, drops: &mut usize, chunks: &mut u32) -> Next {
        let Some(a) = next else {
            return Next::Done;
        };
        if a.drop {
            if *drops >= ::unafs::RING_MAX {
                return Next::Bound;
            }
            *drops += 1;
            if staged { DROPS_STAGED.fetch_add(1, Ordering::Relaxed) } else { DROPS_WHOLE.fetch_add(1, Ordering::Relaxed) };
            serial_println!("[unafs] drop staged={}", staged as u8);
        } else {
            if *chunks >= CHUNK_RUNS {
                return Next::Bound;
            }
            *chunks += 1;
            CHUNKS.fetch_add(1, Ordering::Relaxed);
        }
        Next::Again(a)
    }

    /// The staged blocks through a device of their own on the bound mount's medium — the constructors `mount_on`
    /// uses (`SdSectorDevice::open_on`, `BlockAdapter::for_partition`). `false` on any refusal, also when it opened another disk than the mount's.
    fn write_phase(s: &StagedCommit, handle: block::BlockHandle, span: &PartitionSpan, disk: Option<crate::fs::mountcache::DiskId>) -> bool {
        match SdSectorDevice::open_on(handle) {
            Ok(dev) if dev.disk != disk => false, Ok(dev) => super::rawrote::write_noted(s, SdSectorDevice { phase: true, ..dev }, span, RA_GEN.load(Ordering::Acquire) + 1), // F39UNAFSLOCK (B1098): the phase's sector spans noted for ra_sync (file tail)
            Err(_) => false,
        }
    }

    /// `tests mountcache`, `stage`: a commit staged by the mount of one disk is not written through another. The stage is
    /// offered under the mount's own disk one publish later, must be refused, and then lands whole through the mount.
    /// `Err` says why it could not be asked.
    #[cfg(feature = "witness")]
    pub fn foreign_leg() -> Result<bool, &'static str> {
        const LEAF: &str = "stage-fx.tmp";
        let me = crate::arch::sched::current_id().ok_or("no task")?;
        with_unafs(|fs| fs.device().sector_device().disk).ok().ok_or("no mount")?.ok_or("the root is no USB disk")?;
        let made = with_unafs_write(|fs| fs.resolve_path("/").and_then(|dir| fs.create_file(dir, String::from(LEAF))));
        let Ok(Ok(id)) = made else { return Err("no scratch file") };
        if !ticket_take(me) {
            return Err("ticket busy");
        }
        let ok = {
            let _np = crate::drivers::block::NoPark::hold(); // as `with_unafs_write`
            let staged = with_unafs(|fs| {
                let set = FreshHold::on(fs).0.set_attribute(id, String::from("stage"), AttributeValue::Int(1)).is_ok();
                let disk = fs.device().sector_device().disk;
                match (set, fs.stage()) {
                    (true, Ok(Some(s))) => super::splitread::bound_now().map(|(h, span)| (s, h, span, disk)),
                    _ => None,
                }
            });
            match staged {
                Ok(Some((s, h, span, Some(d)))) => {
                    let other = crate::fs::mountcache::DiskId { attach: d.attach + 1, ..d };
                    let refused = !write_phase(&s, h, &span, Some(other));
                    let landed = matches!(with_unafs(|fs| fs.commit()), Ok(Ok(())));
                    serial_println!("[mountcache] stage of {} blocks under another disk: refused={} then landed={}", s.blocks(), refused, landed);
                    refused && landed
                }
                _ => false,
            }
        };
        TICKET.store(0, Ordering::Release);
        let _ = with_unafs_write(|fs| fs.resolve_path("/").and_then(|dir| fs.unlink(dir, LEAF)));
        Ok(ok)
    }

    /// `(split, whole, restaged, lost, held_max_us, write_ms_max)` this boot.
    pub fn census() -> (u64, u64, u64, u64, u64, u64) {
        (
            SPLIT.load(Ordering::Relaxed),
            WHOLE.load(Ordering::Relaxed),
            RESTAGED.load(Ordering::Relaxed),
            LOST.load(Ordering::Relaxed),
            HELD_MAX_US.load(Ordering::Relaxed),
            WRITE_MS_MAX.load(Ordering::Relaxed),
        )
    }

    /// UNAFSWRITE2 second half (B861): `op` through `with_unafs_write` landed as exactly ONE split commit (none whole).
    fn staged_once(mut op: impl FnMut(&mut KernelUnaFS) -> bool) -> bool {
        let (s0, w0, _, _, _, _) = census();
        let r = with_unafs_write(|fs| op(fs));
        let (s1, w1, _, _, _, _) = census();
        matches!(r, Ok(true)) && s1.wrapping_sub(s0) == 1 && w1 == w0
    }

    /// `tests unafslock` write leg (:3266 fold): 8 attribute commits on a scratch file under `/var`, each through
    /// `with_unafs_write`. ok = 8 commits, all split, none under MOUNT, none lost, every hold <= 20 ms. UNAFSWRITE2 second
    /// half (B861): then a 3-block `write` and a `truncate` to 5000, each ONE split commit read back; ok also needs a node
    /// block per attribute commit in the stages and `under_mount_writes` (whole commits + held spills) 0. UNAFSWRITE3 (B872):
    /// then the file is extended at its EOF by 2 x `CHUNK_BLOCKS` + 1 blocks — ok also needs 3 chunks, each one split commit,
    /// none whole, none spilled, read back off MOUNT — and no version drop this boot landed whole (`drop_staged`).
    pub fn write_leg() {
        const LEAF: &str = "unafslock.tmp";
        const PATH: &str = "/var/unafslock.tmp";
        const N: u64 = 8;
        let made = with_unafs_write(|fs| -> Result<u64, (bool, &'static str)> {
            if fs.key_slot().is_some_and(|k| k.cipher == ::unafs::keyslot::CIPHER_AES256_XTS) {
                return Err((true, "ciphered root"));
            }
            let var = fs.resolve_path("/var").map_err(|_| (true, "no /var"))?;
            match fs.resolve_path(PATH) {
                Ok(_) => Err((true, "name-exists /var/unafslock.tmp (FIXTURESAFE: left as it is)")),
                Err(_) => fs.create_file(var, String::from(LEAF)).map_err(|_| (false, "create")),
            }
        });
        let id = match made {
            Ok(Ok(id)) => id,
            Ok(Err((true, why))) => {
                serial_println!("[unafslock] write -> SKIP ({})", why);
                return;
            }
            Ok(Err((false, why))) => {
                serial_println!("[unafslock] write commits=0 -> FAIL why={}", why);
                return;
            }
            Err(_) => {
                serial_println!("[unafslock] write -> SKIP (no native unafs volume)");
                return;
            }
        };
        let (s0, w0, r0, l0, _, _) = census();
        let d0 = DATA_STAGED.load(Ordering::Relaxed);
        let n0 = NODE_STAGED.load(Ordering::Relaxed); // UNAFSWRITE2 (B861)
        let hd0 = with_unafs(|fs| fs.commit_stats().held_direct).unwrap_or(0);
        HELD_MAX_US.store(0, Ordering::Relaxed);
        WRITE_MS_MAX.store(0, Ordering::Relaxed);
        let mut commits = 0u64;
        for i in 0..N {
            let r = with_unafs_write(|fs| fs.set_attribute(id, String::from("unafslock"), AttributeValue::Int(i as i64)));
            if matches!(r, Ok(Ok(()))) {
                commits += 1;
            }
        }
        // UNAFSWRITE2 second half (B861): `write` and `truncate` through the same staged path, read back.
        const WBYTES: usize = 3 * 4096;
        let wbuf = alloc::vec![0x5au8; WBYTES]; // heap, not the 16 KiB task stack
        let write_ok = staged_once(|fs| fs.write_data(id, 0, &wbuf).is_ok())
            && with_unafs(|fs| fs.read_data(id, 0, WBYTES as u64)).ok().and_then(|r| r.ok()).is_some_and(|d| d == wbuf);
        let trunc_ok = staged_once(|fs| fs.truncate_data(id, 5000).is_ok())
            && with_unafs(|fs| (fs.read_inode(id).map(|i| i.size), fs.read_data(id, 0, 5000)))
                .ok()
                .is_some_and(|(size, d)| matches!(size, Ok(5000)) && d.is_ok_and(|d| d[..] == wbuf[..5000]));
        let (s1, w1, r1, l1, held, wms) = census();
        let data = DATA_STAGED.load(Ordering::Relaxed).wrapping_sub(d0); // UNAFSWRITE2 (B844): each attribute commit's inode travels in its stage
        let node = NODE_STAGED.load(Ordering::Relaxed).wrapping_sub(n0); // UNAFSWRITE2 (B861): each attribute commit's index path travels too
        let spilled = with_unafs(|fs| fs.commit_stats().held_direct).unwrap_or(0).wrapping_sub(hd0);
        // UNAFSWRITE3 HELDCAP (B872): a write past the hold's cap, extending the file at its EOF (5000), lands in chunks.
        const CBYTES: usize = (2 * ::unafs::fs::CHUNK_BLOCKS as usize + 1) * 4096;
        let cbuf = alloc::vec![0xa5u8; CBYTES]; // heap, not the task stack
        let (cs0, cw0, _, _, _, _) = census();
        let ch0 = CHUNKS.load(Ordering::Relaxed);
        let chd0 = with_unafs(|fs| fs.commit_stats().held_direct).unwrap_or(0);
        let cwrote = matches!(with_unafs_write(|fs| fs.write_data(id, 5000, &cbuf).is_ok()), Ok(true));
        let (cs1, cw1, _, _, _, _) = census();
        let chunks = CHUNKS.load(Ordering::Relaxed).wrapping_sub(ch0) + cwrote as u64; // the reruns, plus the last chunk
        let cspill = with_unafs(|fs| fs.commit_stats().held_direct).unwrap_or(0).wrapping_sub(chd0);
        let cread = super::splitread::read(PATH, 5000, CBYTES as u64).is_ok_and(|d| d == cbuf);
        let chunk_ok = cwrote && chunks == 3 && cs1.wrapping_sub(cs0) == 3 && cw1 == cw0 && cspill == 0 && cread;
        let drops = DROPS_STAGED.load(Ordering::Relaxed).wrapping_add(DROPS_WHOLE.load(Ordering::Relaxed));
        let drop_ok = DROPS_WHOLE.load(Ordering::Relaxed) == 0; // DROPSPLIT: no drop this boot landed whole
        let _ = with_unafs_write(|fs| fs.resolve_path("/var").and_then(|var| fs.unlink(var, LEAF)));
        let (split, whole, restaged, lost) = (s1.wrapping_sub(s0), w1.wrapping_sub(w0), r1.wrapping_sub(r0), l1.wrapping_sub(l0));
        let under = whole.wrapping_add(spilled); // UNAFSWRITE2 (B861): card writes under MOUNT — whole commits + held spills
        let ok = commits == N && split >= N && whole == 0 && lost == 0 && held <= 20_000 && data >= N && node >= N && under == 0 && write_ok && trunc_ok && chunk_ok && drop_ok;
        serial_println!(
            "[unafslock] write commits={} split={} write_held_us={} write_ms_max={} io_under_lock={} restaged={} lost={} data_blocks_staged={} node_blocks_staged={} under_mount_writes={} write_staged={} truncate_staged={} drop_staged={} drops={} chunks={} -> {}",
            commits,
            split,
            held,
            wms,
            whole,
            restaged,
            lost,
            data,
            node,
            under,
            if write_ok { "ok" } else { "FAIL" },
            if trunc_ok { "ok" } else { "FAIL" },
            if drop_ok { "ok" } else { "FAIL" },
            drops,
            chunks,
            if ok { "ok" } else { "FAIL" }
        );
    }
}

// ── POISON2 (rmbp-ledger B846, BP-storage-8) — the MOUNT's death mark CHECKED (MOUNTPOISON) and the lazy bind moved
// BEFORE the masked hold (MOUNTSTACK). STACKGUARD3 (B832) left the mount's death recovery to lockowner's leak: its
// `lockowner_release` force-unlocked MOUNT and only THEN took it to forget the instance, so a taker that won that window
// ran its transaction on the dead holder's half-applied in-RAM state. Now the release MARKS the lock first (the POISON
// table, `sync::Mutex::mark_poison`) and every `with_unafs` take checks it (`mount_poison_check`). And the lazy bind —
// which mounts, reads the root and COMMITS the reclaim drain — ran inside the masked MOUNT hold on whatever stack the
// caller had; with the commit ticket (x86 `wc`) it runs off the hold (`prebind`, `kb_bind_root`'s install shape), the
// ticket making it the volume's only writer. At the tail: no line above moves. ──

/// Poisoned MOUNT takes found (a dead holder's mark checked). Written under MOUNT.
#[cfg(target_arch = "x86_64")]
static MPOISON_CHECKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// MOUNTPOISON — run by every `with_unafs` take of MOUNT (the attempt's :794; the pre-bind's peek and install) with MOUNT
/// held: a dead holder's mark DISCARDS the in-RAM instance by `mem::forget`, never `Drop` (its write-back would flush the
/// half-applied transaction). The leak is deliberate (`dropped=1`; 0 = lockowner already leaked it): the medium is
/// consistent at the last root flip and the bind that follows re-reads it.
#[cfg(target_arch = "x86_64")]
fn mount_poison_check(g: &mut Option<BoundMount>) {
    if MOUNT.take_poison() {
        let dropped = g.take().map(core::mem::forget).is_some(); crate::fs::mountcache::changed(); // SR10302: forgotten, so its `Edge` never drops
        MPOISON_CHECKS.fetch_add(1, Ordering::AcqRel);
        serial_println!("[unafs] mount poisoned -> rebind dropped={} (POISON2 B846: the dead holder's in-RAM instance leaked, never written back)", dropped as u8);
    }
}

/// MOUNTSTACK — the bind the attempt's hold would run (:806). With a task identity the bind belongs to [`prebind`] (off
/// the hold; the ticket held on x86 `wc`, the [`BIND`] latch elsewhere — HEAPREGION B854 extended it to every build), so a
/// hold that finds no mount latches contention and the attempt RESTARTS (the next attempt pre-binds). With no task identity
/// it binds here as before — where no ticket exists, only under the [`BIND`] latch (one binder at a time).
fn bind_in_hold() -> Result<BoundMount, MountError> {
    if crate::arch::sched::current_id().is_some() || bind_live() {
        TXN_BUSY.store(true, Ordering::Relaxed); // a task pre-binds; a bind task past its bound still runs: never a second bind
        return Err(MountError::Busy);
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        let Some(_bind) = BIND.try_lock() else {
            TXN_BUSY.store(true, Ordering::Relaxed);
            return Err(MountError::Busy);
        };
        bind_mount()
    }
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        bind_mount()
    }
}

/// MOUNTSTACK — the lazy bind BEFORE the masked hold (`with_unafs`, each attempt): MOUNT unbound -> become THE binder (x86
/// `wc`: take the commit ticket, or it is already this task's inside `with_unafs_write`; elsewhere: win the [`BIND`]
/// latch), look again, bind UNMASKED with no MOUNT hold, install under one short masked take, give the ticket/latch back.
/// `Err` = the bind's own verdict (not contention), returned as the hold's bind returned it; contention (Busy, the ticket's
/// bound, a held MOUNT, another binder) answers `Ok` and the attempt restarts.
///
/// THE RACE RULE (HEAPREGION B854): the bind COMMITS the volume's reclaim drain, so two binds must never run at once. One
/// binder at a time — the ticket on x86 `wc`, [`BIND`] elsewhere, and on a no-ticket build the in-hold binder of a caller
/// with no task identity takes [`BIND`] too; a bind task that outlives its bounded join keeps the next bind out until it
/// ends ([`BIND_LIVE`]). The binder installs under one short masked MOUNT take; a mount found there wins and the binder's
/// instance is dropped.
fn prebind() -> Result<(), MountError> {
    let Some(me) = crate::arch::sched::current_id() else { return Ok(()) };
    if !mount_unbound() {
        return Ok(());
    }
    if let Some(e) = bind_held() {
        return Err(e); // BINDPACE (SR10665): a locked root's answer stands, a bind that keeps failing waits its turn
    }
    if crate::arch::irqs_masked() {
        return Err(bind_refused()); // MASKEDBIND (SR10299): a syscall never binds, whatever room its stack has
    }
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        let mine = splitwrite::TICKET.load(Ordering::Acquire) == me;
        if !mine && !splitwrite::ticket_take(me) {
            return Ok(());
        }
        let out = if mount_unbound() { prebind_now() } else { Ok(()) };
        if !mine {
            splitwrite::TICKET.store(0, Ordering::Release);
        }
        out
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        let Some(_bind) = BindLatch::take(me) else { return Ok(()) };
        if mount_unbound() { prebind_now() } else { Ok(()) }
    }
}

// ── MASKEDBIND (LEDGER SR10299): a task with interrupts masked (every syscall, on both arches) never binds. It cannot park
// for `unafs-bind`, and the bind does not fit the stack it has. Since the reload ([`mount_refresh`]) it seldom meets an
// unbound mount: before the first bind, after a disk that did not answer a reload, after a fixture's `force_remount`, on x86
// after a holder died. Then it is refused at once, holding no latch of ours, and asks for `unafs-rebind`: a kernel task that
// binds the ordinary way ([`bind_now`]). The refusal is the standing verdict when there is one, else Busy (-EAGAIN). ──

/// Refused callers this boot.
static REFUSALS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// When the running rebind was asked for, in ms (0 = none). Holds others off for twice [`BIND_BOUND_MS`] at most: a task
/// that died before it wrote [`REBIND_TID`] clears nothing.
static REBIND_AT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static REBIND_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// No other before this time, in ms.
static REBIND_NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The pause after a rebind: short, and long while a verdict stands (a disk that comes later is still found).
const REBIND_GAP_MS: u64 = 100;
const REBIND_VERDICT_GAP_MS: u64 = 2_000;

fn now_ms() -> u64 {
    (crate::hidstall::now_us() / 1000).max(1)
}

/// Refuse a bind to a masked task. The wire says the first, then a count at most once a second.
#[cold]
#[inline(never)]
fn bind_refused() -> MountError {
    static SAID_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let n = REFUSALS.fetch_add(1, Ordering::AcqRel) + 1;
    let kick = rebind_ask();
    let now = now_ms();
    let last = SAID_MS.load(Ordering::Relaxed);
    if (last == 0 || now.saturating_sub(last) >= 1000) && SAID_MS.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        serial_println!("[unafs] bind refused why=masked task={} kick={} n={} (MASKEDBIND SR10299)", crate::arch::sched::current_name().unwrap_or("-"), kick as u8, n);
    }
    verdict_standing().unwrap_or(MountError::Busy)
}

/// Ask for a rebind on a task of its own. `true` = this call started it.
fn rebind_ask() -> bool {
    let now = now_ms();
    let at = REBIND_AT.load(Ordering::Acquire);
    if at != 0 && now.saturating_sub(at) < 2 * BIND_BOUND_MS || now < REBIND_NEXT.load(Ordering::Acquire) {
        return false;
    }
    if REBIND_AT.compare_exchange(at, now, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return false;
    }
    #[cfg(target_arch = "aarch64")]
    crate::arch::sched::spawn("unafs-rebind", rebind_task, now as usize, crate::arch::sched::CPU_AUTO);
    #[cfg(target_arch = "x86_64")]
    crate::arch::sched::spawn("unafs-rebind", rebind_task, now as usize, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL);
    true
}

/// `unafs-rebind`: one [`bind_now`]. A Busy end is not retried here: the next refused caller asks again.
fn rebind_task(at: usize) {
    REBIND_TID.store(crate::arch::sched::current_id().unwrap_or(0), Ordering::Release);
    #[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
    root_rebind();
    let _ = bind_now(); // its verdict is recorded by the bind itself
    let missed = { #[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))] { ROOT_MISSED.load(Ordering::Acquire) } #[cfg(not(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme"))))] { false } };
    let gap = if missed || VERDICT.load(Ordering::Acquire) != 0 { REBIND_VERDICT_GAP_MS } else { REBIND_GAP_MS };
    REBIND_NEXT.store(now_ms() + gap, Ordering::Release);
    REBIND_TID.store(0, Ordering::Release);
    let _ = REBIND_AT.compare_exchange(at as u64, 0, Ordering::AcqRel, Ordering::Acquire);
}

/// The pre-bind's peek: MOUNT free (`try_lock`, masked — it never spins) and empty after its poison check. A held MOUNT
/// answers `false` (its holder may be binding or bound; the attempt waits on it).
fn mount_unbound() -> bool { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::try_open(); // F39UNAFSLOCKONE (B1125): a try censused only when it took (LINE-NEUTRAL)
    crate::arch::without_interrupts(|| match MOUNT.try_lock() {
        #[allow(unused_mut)]
        Some(mut g) => { #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); }
            #[cfg(target_arch = "x86_64")]
            mount_poison_check(&mut *g);
            g.is_none()
        }
        None => false,
    })
}

/// The binder's turn held: bind ([`bind_sized`] — on a sized task when the caller's own stack is small), then install
/// under one short masked take (x86 `wc`: RENDERWEDGE's bounded pre-wait first; a mount bound meanwhile wins and ours is
/// dropped — `kb_bind_root`'s shape).
fn prebind_now() -> Result<(), MountError> {
    match bind_sized() {
        Ok(m) => {
            #[cfg(all(target_arch = "x86_64", feature = "wc"))]
            if !crate::video::renderwedge::wait_unlocked(&MOUNT, crate::video::renderwedge::W_UNAFS) {
                drop(m);
                return Ok(());
            }
            let lost = crate::arch::without_interrupts(|| { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::open(); // F39UNAFSLOCKONE (B1125): the install censused (LINE-NEUTRAL)
                let mut g = MOUNT.lock(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); }
                #[cfg(target_arch = "x86_64")]
                mount_poison_check(&mut *g);
                if g.is_none() {
                    note_install(m.handle);
                    *g = Some(*m); crate::fs::mountcache::changed();
                    None
                } else {
                    Some(m)
                }
            });
            drop(lost);
            Ok(())
        }
        Err(e) => {
            let busy = TXN_BUSY.load(Ordering::Relaxed) || matches!(e, MountError::Busy);
            bind_failed(&e, busy);
            if busy {
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

/// `tests lockreg`'s mount leg (sync.rs `mount_leg`): the bound mount is marked as a dead holder's release marks it (under
/// this task's own MOUNT hold, then a normal release), and one `with_unafs` must check it, discard the instance and re-bind.
/// `ok` = the check ran, the call answered, a mount is bound again. Costs one leaked mount per run, by design.
#[cfg(target_arch = "x86_64")]
pub fn poison_leg() -> &'static str {
    let bound = || crate::arch::without_interrupts(|| MOUNT.lock().is_some());
    if !bound() {
        return "skip(unbound)";
    }
    let c0 = MPOISON_CHECKS.load(Ordering::Acquire);
    let marked = crate::arch::without_interrupts(|| { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::open(); // F39UNAFSLOCKONE (B1125): the mark hold censused (:4607 test peek left out; LINE-NEUTRAL)
        let g = MOUNT.lock(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); }
        let m = MOUNT.mark_poison();
        drop(g);
        m
    });
    if !marked {
        return "table-full";
    }
    let ok = with_unafs(|_| ()).is_ok();
    if MPOISON_CHECKS.load(Ordering::Acquire) <= c0 {
        "not-checked"
    } else if !ok || !bound() {
        "no-rebind"
    } else {
        "ok"
    }
}

// ── HEAPREGION (rmbp-ledger B854) BINDSTACK: the bind off a small caller's stack. `bind_mount` (the volume probe, the
// superblock, the reclaim drain) is deep; a 16 KiB task that reaches the pre-bind parks in a JOIN while the bind runs on a
// sized `unafs-bind` task (`sched::spawn_joinable_stack`), its result handed back through [`BIND_OUT`] (gen-checked). The
// caller keeps the ticket/latch across the join (the bind task holds no lock, so `bind_mount`'s MOUNTSTACK assert holds);
// the join is BOUNDED (`BIND_BOUND_MS`, splitwrite's TICKET_BOUND_MS figure): a bind task killed by its guard never posts,
// so past the bound the caller answers Busy `why=bind-died` and gives the ticket/latch back, and [`BIND_LIVE`] keeps any
// new bind out until that task ends (its late result is installed by the next pre-bind, never a second concurrent bind).
// At the tail: no line above moves. ──

/// The bind task's usable stack: 64 KiB until measured; its rule (BINDLIVE B873) is [`bind_stack_rule`] of the printed `high_kib`.
const BIND_STACK: usize = 64 * 1024;
/// THE RULE (STACKFIX, LEDGER SR10277; both arches): a task with IRQs OPEN never starts a bind with less than
/// [`BIND_STACK`] of stack below it. A task with that much ROOM left (its stack pointer to its usable floor, not its stack's size) binds on
/// its own stack; every other task binds on `unafs-bind` and waits. What decides it is the bind chain, not the caller's
/// name: on aarch64 `prebind` to `mount_keyed` is 24240 B of frames before the first sector read; on x86 a keyed bind
/// overflowed the 32 KiB `render` at high=36904 (UNLOCKSTACK, B1092). So no
/// 16, 32 or 64 KiB task binds on itself, whoever it is; the 160 KiB decoders do. A caller with no task identity (the boot
/// stack, [`bind_in_hold`]) binds where it is. A task with IRQs MASKED, which every syscall is on both arches, NEVER binds,
/// however much room it has (MASKEDBIND, LEDGER SR10299): it is refused ([`bind_refused`]) and a task binds for it.
#[cfg(target_arch = "x86_64")]
const BIND_SMALL: usize = 32 * 1024; // the `tests unafslock` / `tests lockreg` legs' worker stack: a size the rule sends to the task
/// The join's bound: splitwrite's `TICKET_BOUND_MS` (the ticket's own bound), the same 1500 ms.
const BIND_BOUND_MS: u64 = 1_500;

/// The no-ticket builds' binder latch (non-`wc` x86, aarch64). TRY-locked only — never spun on — so holding it across the
/// unmasked bind and the join park is sound; `try_lock` records no order edge (no inversion under MOUNT), and a
/// holder's death releases it: x86's registry, aarch64's [`bind_release_dead`] by [`BIND_BY`].
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
static BIND: Mutex<()> = Mutex::new(());
/// aarch64 (STACKFIX, SR10277): the task holding [`BIND`] (0 = none, or a caller with no task identity, which cannot die).
#[cfg(target_arch = "aarch64")]
static BIND_BY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// [`BIND`] held by a task. On aarch64 the holder's id is set and cleared in the same masked span as the latch, so a kill
/// (taken at a tick or a yield) never finds one without the other.
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
struct BindLatch(Option<crate::sync::MutexGuard<'static, ()>>);
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
impl BindLatch {
    #[track_caller]
    fn take(me: u64) -> Option<Self> {
        crate::arch::without_interrupts(|| {
            let g = BIND.try_lock()?;
            #[cfg(target_arch = "aarch64")]
            BIND_BY.store(me, Ordering::Release);
            #[cfg(not(target_arch = "aarch64"))]
            let _ = me;
            Some(Self(Some(g)))
        })
    }
}
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
impl Drop for BindLatch {
    fn drop(&mut self) {
        crate::arch::without_interrupts(|| {
            #[cfg(target_arch = "aarch64")]
            BIND_BY.store(0, Ordering::Release);
            drop(self.0.take());
        });
    }
}
/// The last bind task's generation, and whether one is still running (set by the spawner, cleared by the task).
static BIND_GEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static BIND_LIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The bind task's result, tagged with its generation; a result of a superseded generation is dropped.
static BIND_OUT: Mutex<Option<(u64, Result<alloc::boxed::Box<BoundMount>, MountError>)>> = Mutex::new(None);

/// `(usable span, room)` of the calling task's stack in bytes: `room` = this frame down to the usable floor.
fn caller_stack() -> Option<(usize, usize)> {
    let mark = 0u8;
    let sp = core::hint::black_box(&mark) as *const u8 as u64;
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        let (_, lo, top) = crate::video::panicscreen::log_stack(); // F27 (SR10465): a panic's log runs on a stack of its own
        if (lo..top).contains(&sp) {
            return Some(((top - lo) as usize, (sp - lo) as usize));
        }
    }
    let (lo, hi) = crate::arch::without_interrupts(crate::arch::sched::current_stack_bounds)?;
    Some((hi.saturating_sub(lo) as usize, sp.saturating_sub(lo) as usize))
}

/// `Some(usable KiB)` when the caller must bind on the task (THE RULE at [`BIND_STACK`]): a scheduled task with less than
/// [`BIND_STACK`] of room left. Its IRQs are open: [`prebind`] refused it otherwise.
fn small_caller() -> Option<usize> {
    crate::arch::sched::current_id()?;
    let (span, room) = caller_stack()?;
    (room < BIND_STACK).then_some(span >> 10)
}

/// Take the result of generation `bgen` (the generation) (masked short take; a stale result is dropped outside the hold).
fn bind_take(bgen: u64) -> Option<Result<alloc::boxed::Box<BoundMount>, MountError>> {
    let got = crate::arch::without_interrupts(|| BIND_OUT.lock().take());
    match got {
        Some((g, r)) if g == bgen => Some(r),
        other => {
            drop(other);
            None
        }
    }
}

/// Spawn `entry(arg)` on a [`BIND_STACK`] task and join it, bounded by [`BIND_BOUND_MS`]. `false` = the bound passed (the
/// task never posted: killed, or still running). The one spawn+join of the bind and of its `tests unafslock` leg.
fn run_sized(name: &'static str, entry: fn(usize), arg: usize) -> bool {
    let h = crate::arch::sched::spawn_joinable_stack(name, entry, arg, crate::arch::sched::CPU_AUTO, BIND_STACK);
    #[cfg(target_arch = "x86_64")]
    {
        h.join_timeout(crate::arch::ms_to_ticks(BIND_BOUND_MS)) == crate::arch::sched::JoinResult::Completed
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        // aarch64's JoinHandle has no bounded join: poll the task's own done flag (`RUN_DONE`, set as its last act) on the
        // clock that runs through a masked span, napping a tick between looks; the handle is dropped unjoined (its Arc
        // keeps the semaphore alive until the task posts). STACKFIX (SR10277): where the timer is not live (QEMU raspi4b)
        // a tick sleeper never wakes, so the look is a yield there (`sys_sleep_ms`'s shape) and the bound still holds.
        let t0 = crate::hidstall::now_us();
        loop {
            if RUN_DONE.swap(false, Ordering::AcqRel) {
                drop(h);
                return true;
            }
            if crate::hidstall::now_us().saturating_sub(t0) >= BIND_BOUND_MS * 1000 {
                drop(h);
                return false;
            }
            if crate::arch::timer::is_live() {
                crate::arch::sched::sleep_ticks(1);
            } else {
                crate::arch::sched::yield_now();
            }
        }
    }
}

/// aarch64's bounded-join flag (see [`run_sized`]); set by the sized task's entry as its last act.
#[cfg(not(target_arch = "x86_64"))]
static RUN_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[inline]
fn run_done() {
    #[cfg(not(target_arch = "x86_64"))]
    RUN_DONE.store(true, Ordering::Release);
}

/// The bind, its result boxed. Never inlined (STACKFIX, SR10277): the by-value mount moves of [`bind_mount`] cost a
/// 9392 B frame in [`prebind`] that a caller paid even when the bind ran on the task; here only the binding stack pays.
#[inline(never)]
fn bind_boxed() -> Result<alloc::boxed::Box<BoundMount>, MountError> {
    bind_mount().map(alloc::boxed::Box::new)
}

/// How long the last bind itself took, in microseconds (its caller's wait for a core not counted).
static BIND_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// [`bind_boxed`], timed into [`BIND_US`].
fn bind_timed() -> Result<alloc::boxed::Box<BoundMount>, MountError> {
    let t0 = crate::hidstall::now_us();
    let r = bind_boxed();
    BIND_US.store(crate::hidstall::now_us().saturating_sub(t0), Ordering::Release);
    r
}

/// The bind, on the caller or on a sized task. Wire once per bind: `[unafs] bind on=<task|caller> stack_kib=<n> ..
/// task=<the caller>`.
fn bind_sized() -> Result<alloc::boxed::Box<BoundMount>, MountError> {
    let bgen = BIND_GEN.load(Ordering::Acquire);
    if let Some(r) = bind_take(bgen) {
        bind_high_say(); // its real time, past the bound its caller gave up at
        return r; // a task that outlived its join finished meanwhile: its bind is this bind
    }
    if bind_live() {
        TXN_BUSY.store(true, Ordering::Relaxed);
        return Err(MountError::Busy); // that task still runs: never a second concurrent bind
    }
    let Some(kib) = small_caller() else {
        let (span, room) = caller_stack().unwrap_or((0, 0));
        let why = if room >= BIND_STACK { "room" } else { "no-task" };
        serial_println!("[unafs] bind on=caller stack_kib={} room_kib={} task={} why={} (HEAPREGION B854)", span >> 10, room >> 10, crate::arch::sched::current_name().unwrap_or("-"), why);
        let r = bind_timed();
        serial_println!("[unafs] bind on=caller ms={} ok={}", BIND_US.load(Ordering::Relaxed) / 1000, r.is_ok());
        return r;
    };
    let bgen = BIND_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    BIND_LIVE.store(true, Ordering::Release); BIND_ASKED.store(bind_asked(bgen), Ordering::Release);
    #[cfg(not(target_arch = "x86_64"))]
    RUN_DONE.store(false, Ordering::Release);
    serial_println!("[unafs] bind on=task stack_kib={} caller_kib={} task={} (HEAPREGION B854)", BIND_STACK >> 10, kib, crate::arch::sched::current_name().unwrap_or("-"));
    if !run_sized("unafs-bind", bind_task, bgen as usize) {
        serial_println!("[unafs] bind on=task why=bind-died bound_ms={} gen={} -> Busy (HEAPREGION B854: the ticket/latch given back; no new bind until the task ends)", BIND_BOUND_MS, bgen);
        TXN_BUSY.store(true, Ordering::Relaxed);
        return Err(MountError::Busy);
    }
    bind_high_say(); bind_take(bgen).unwrap_or(Err(MountError::Busy))
}

/// `unafs-bind`: one `bind_mount` on the sized stack, the result posted under its generation.
fn bind_task(bgen: usize) {
    if !bind_claim(bgen as u64) { return; } let r = bind_timed(); bind_high_note();
    let stale = crate::arch::without_interrupts(|| BIND_OUT.lock().replace((bgen as u64, r)));
    drop(stale);
    BIND_TID.store(0, Ordering::Release); BIND_LIVE.store(false, Ordering::Release);
    run_done();
}

// ── `tests unafslock`'s bind leg (x86 `wc`, folded on `splitread::selftest`'s first line): a 16 KiB `unafslock-bind`
// worker asks `small_caller` and runs a probe through the SAME `run_sized` on a `BIND_STACK` task. ──
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static LEG_CALLER_KIB: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static LEG_TASK_KIB: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static LEG_WORD: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn bind_leg() {
    use core::sync::atomic::Ordering::{Acquire, Release};
    let word = if crate::arch::sched::current_id().is_none() || crate::arch::irqs_masked() {
        "no-task"
    } else {
        LEG_WORD.store(0, Release);
        LEG_CALLER_KIB.store(0, Release);
        LEG_TASK_KIB.store(0, Release);
        let h = crate::arch::sched::spawn_joinable_stack("unafslock-bind", bind_leg_worker, 0, crate::arch::sched::CPU_AUTO, BIND_SMALL);
        if h.join_timeout(crate::arch::ms_to_ticks(2 * BIND_BOUND_MS)) != crate::arch::sched::JoinResult::Completed {
            "no-task"
        } else {
            match LEG_WORD.load(Acquire) {
                1 => "ok",
                2 => "caller-not-small",
                3 => "not-sized",
                _ => "no-task",
            }
        }
    };
    serial_println!(
        "[unafslock] bind_task={} on=task stack_kib={} caller_kib={} high_kib={}",
        word,
        LEG_TASK_KIB.load(Acquire),
        LEG_CALLER_KIB.load(Acquire), BindHigh
    );
}

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn bind_leg_worker(_: usize) {
    use core::sync::atomic::Ordering::Release;
    let Some(kib) = small_caller() else {
        LEG_WORD.store(2, Release);
        return;
    };
    LEG_CALLER_KIB.store(kib, Release);
    let ran = run_sized("unafs-bind", bind_leg_probe, 0);
    let task_kib = LEG_TASK_KIB.load(core::sync::atomic::Ordering::Acquire);
    LEG_WORD.store(if ran && task_kib >= BIND_STACK >> 10 { 1 } else { 3 }, Release);
}

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn bind_leg_probe(_: usize) {
    let kib = crate::arch::without_interrupts(crate::arch::sched::current_stack_bounds).map_or(0, |(lo, hi)| (hi.saturating_sub(lo) >> 10) as usize);
    LEG_TASK_KIB.store(kib, core::sync::atomic::Ordering::Release);
    run_done();
}

// ── BINDLIVE (rmbp-ledger B873): the bind task's death and its measured stack. BINDBUSYLIVE: the `unafs-bind` task
// publishes its task id first thing ([`BIND_TID`]) and clears it before [`BIND_LIVE`]; a task killed by its guard never
// clears either, so `lockowner::release_dead` (the ONE death release, `sync::release_task`) calls [`bind_release_dead`],
// which CAS-clears the id and gives `BIND_LIVE` back — named `[lock] released-on-death name=unafs-bind`. BINDSTACKHIGH:
// the task reads its own slab's high-water (`sched::slab_high`, the `witness` paint) as its last act before posting,
// and the joined caller prints it with the sizing rule ([`bind_stack_rule`]). `tests lockreg`'s `bind_dead=` leg kills a
// stand-in bind task in its guard page with the bind's serialiser held (the ticket on x86 `wc`, [`BIND`] elsewhere).
// At the tail: no line above moves. ──

/// The running bind task's id (0 = none): set by the task, cleared by it or by its death release.
static BIND_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The last bind task's stack high-water in bytes (0 = no bind measured yet, `usize::MAX` = no paint in this build).
static BIND_HIGH: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// Bind tasks released on death (the `bind_dead=` leg reads it rise).
#[cfg(target_arch = "x86_64")]
static BIND_DEATHS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The sizing rule for [`BIND_STACK`]: twice the measured high-water, rounded up to 16 KiB.
pub const fn bind_stack_rule(high: usize) -> usize {
    (2 * high).div_ceil(16 << 10) * (16 << 10)
}

/// The bind task's first act: publish its id for the death release.
fn bind_live_own() {
    BIND_TID.store(crate::arch::sched::current_id().unwrap_or(0), Ordering::Release);
}

/// `lockowner::release_dead`'s `unafs-bind` case: `tid` will never run again. `true` = it was the bind task, and
/// `BIND_LIVE` is given back (its result never posts; the next pre-bind binds afresh). Atomics only: it runs on the dying
/// core's slab inside `release_task`. aarch64 calls it from both of its death paths (`sched::exit`, `sched::retire_killed`)
/// and there it frees the [`BIND`] latch too, when `tid` held it: a caller killed in its join would else leave every later
/// bind Busy for the rest of the boot.
pub fn bind_release_dead(tid: u64) -> bool {
    #[cfg(target_arch = "aarch64")]
    if tid != 0 && BIND_BY.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        // SAFETY: the recorded holder never runs again, so its guard is never used or dropped.
        unsafe { BIND.force_unlock() };
        serial_println!("[lock] released-on-death name=unafs-bind-latch tid={}", tid);
    }
    if tid != 0 && REBIND_TID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        REBIND_AT.store(0, Ordering::Release); // `unafs-rebind` died: the next refused caller asks again
    }
    if tid == 0 || BIND_TID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    BIND_DEATHS.fetch_add(1, Ordering::AcqRel);
    BIND_LIVE.store(false, Ordering::Release);
    true
}

/// The bind task's own stack high-water (masked read of this core's current slab; no paint = unknown).
fn bind_high_note() {
    #[cfg(target_arch = "x86_64")]
    let h = crate::arch::without_interrupts(|| {
        let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
        let (_, base, len) = crate::arch::sched::current_named_slab(cpu)?;
        crate::arch::sched::slab_high(base, len)
    });
    #[cfg(not(target_arch = "x86_64"))]
    let h: Option<usize> = crate::arch::without_interrupts(crate::arch::sched::current_stack_high);
    BIND_HIGH.store(h.map_or(usize::MAX, |b| b.max(1)), Ordering::Release);
}

/// The joined caller's line: `[unafs] bind on=task ms=<n> stack_kib=<n> high_kib=<n|?> rule_kib=<n>`; `ms` is the bind itself.
fn bind_high_say() {
    let h = BIND_HIGH.load(Ordering::Acquire); let ms = BIND_US.load(Ordering::Acquire) / 1000;
    if h == 0 || h == usize::MAX {
        serial_println!("[unafs] bind on=task ms={} stack_kib={} high_kib=? (BINDLIVE B873: no paint — a build without witness)", ms, BIND_STACK >> 10);
    } else {
        serial_println!("[unafs] bind on=task ms={} stack_kib={} high_kib={} rule_kib={} (BINDLIVE B873: the rule is 2x high, rounded up to 16 KiB)", ms, BIND_STACK >> 10, h.div_ceil(1024), bind_stack_rule(h) >> 10);
    }
}

/// The last bind's high-water for `tests unafslock`: `none` (no bind ran), `?` (no paint), else KiB.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
struct BindHigh;
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
impl core::fmt::Display for BindHigh {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match BIND_HIGH.load(Ordering::Acquire) {
            0 => f.write_str("none"),
            usize::MAX => f.write_str("?"),
            h => write!(f, "{}", h.div_ceil(1024)),
        }
    }
}

#[cfg(target_arch = "x86_64")]
static LEG_DEAD_TOOK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(target_arch = "x86_64")]
static LEG_DEAD_RET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// `tests lockreg`'s `bind_dead=` leg (sync.rs `bind_leg`): with the bind's serialiser held (a real bind in the window
/// is refused as any second binder is), a 16 KiB `lockreg-bind` task becomes the bind task and recurses into its guard
/// page — a REAL guard death (`stackguard::overflow_exit` -> `release_task`). `ok` = `BIND_LIVE` came back within
/// 1000 ms through the death release.
#[cfg(target_arch = "x86_64")]
pub fn bind_dead_leg() -> &'static str {
    let Some(me) = crate::arch::sched::current_id() else { return "skip(no-task)" };
    #[cfg(feature = "wc")]
    {
        let mine = splitwrite::TICKET.load(Ordering::Acquire) == me;
        if !mine && !splitwrite::ticket_take(me) {
            return "skip(ticket-busy)";
        }
        let word = bind_dead_run();
        if !mine {
            splitwrite::TICKET.store(0, Ordering::Release);
        }
        word
    }
    #[cfg(not(feature = "wc"))]
    {
        let _ = me;
        let Some(_bind) = BIND.try_lock() else { return "skip(bind-busy)" };
        bind_dead_run()
    }
}

#[cfg(target_arch = "x86_64")]
fn bind_dead_run() -> &'static str {
    if BIND_LIVE.swap(true, Ordering::AcqRel) {
        return "skip(bind-live)";
    }
    LEG_DEAD_TOOK.store(false, Ordering::Release);
    LEG_DEAD_RET.store(false, Ordering::Release);
    let n0 = BIND_DEATHS.load(Ordering::Acquire);
    crate::arch::sched::spawn_stack("lockreg-bind", bind_dead_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, BIND_SMALL);
    let t0 = crate::arch::ms();
    while BIND_LIVE.load(Ordering::Acquire) && crate::arch::ms().saturating_sub(t0) <= 1000 {
        crate::arch::sched::sleep_ms(1);
    }
    if BIND_LIVE.load(Ordering::Acquire) {
        BIND_TID.store(0, Ordering::Release); // a failed leg never leaves binds refused
        BIND_LIVE.store(false, Ordering::Release);
        return if LEG_DEAD_TOOK.load(Ordering::Acquire) { "still-live" } else { "no-task" };
    }
    if LEG_DEAD_RET.load(Ordering::Acquire) {
        "returned"
    } else if BIND_DEATHS.load(Ordering::Acquire) <= n0 {
        "not-hooked"
    } else {
        "ok"
    }
}

/// `lockreg-bind`: the bind task's first act, then the guard leg's recursion (`stackguard::scratch_deep`).
#[cfg(target_arch = "x86_64")]
fn bind_dead_task(_: usize) {
    bind_live_own();
    LEG_DEAD_TOOK.store(true, Ordering::Release);
    let n = crate::arch::stackguard::scratch_deep(0);
    LEG_DEAD_RET.store(true, Ordering::Release);
    serial_println!("[unafs] lockreg-bind returned depth={} (the guard did not fire)", n);
    BIND_TID.store(0, Ordering::Release);
    BIND_LIVE.store(false, Ordering::Release);
}

// =================================================================================================
// NVMEBOOT (zenbook-ledger Z9) — the NVMe namespace's UnaFS volume as `/`, in AHCIROOT's shape.
//
// TAIL-APPENDED; every change above is a LINE-NEUTRAL fold. The block layer owns the grant SLOT
// (`drivers/block.rs` tail: one inclusive range, -EPERM outside it, never cleared); this section owns the
// JUDGMENT that fills it, and the one rebind both roots use:
//
// * [`ensure_nvme_root_grant`] — the one UnaFS volume `locate_on(BlockHandle::Nvme)` finds (the FIRST
//   partition carrying UnaFS magic: the very extent `mount_on` will ride) gets the boot's NVMe root grant,
//   exactly that extent and nothing else; a foreign partition beside it (the Zenbook's Windows) stays
//   outside it. Silent (R80): the `:: UNAFSX86: root=unafs src=nvme … ::` line is the boot's one line.
//   Called from `bootdisk::unafs_state` and [`keyboot_candidates`] BEFORE the bind, with no lock of ours
//   held; [`bind_mount`] only reads the slot.
// * [`bind_root_on`] — make the shared mount ride `want` (AHCIROOT's rebind; `install::ahciroot::bind_ssd_root`
//   is this function for `Ahci { port }`).

/// NVMEBOOT: the negative answer, cached (DONGLEBOOT B658's idea): the namespace was read and carries no UnaFS
/// volume (NVME4KN Z31: any LBA size 512..4096 is served). Never set on an I/O error, nor while no namespace is published.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
static NVME_ROOT_NONE: crate::fs::mountcache::Fact = crate::fs::mountcache::Fact::new(0);

/// NVMEBOOT: mint and hold the boot's NVMe root grant over the namespace's UnaFS volume. Idempotent; silent.
/// `true` when the grant is live.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
pub fn ensure_nvme_root_grant() -> bool {
    if block::nvme_root_grant().is_some() {
        return true;
    }
    // `UNAOS_ROOT_PREFER=sdhc` is the operator's way to boot the card's root over an installed disk (AHCIROOT).
    if NVME_ROOT_NONE.is() || cfg!(feature = "root-prefer-sdhc") {
        return false;
    }
    if block::nvme_info().is_none() {
        return false; // no namespace published (yet): never remembered as absent
    }
    let span = match locate_on(block::BlockHandle::Nvme) {
        Ok(span) => span,
        Err(ref e) if store_absent(e) => { // READSIDEFIX (SR10249): the ONE absence test — a blank namespace (no MBR: NoSignature) is absent too
            NVME_ROOT_NONE.set(1);
            return false;
        }
        Err(ref e) => { nvme_answer_note(answer_of(e)); crate::fs::mountcache::changed(); return false; } // READSIDEFIX (SR10249): a namespace that is there and did not read. SR10302: not an answer; the next ask reads again
    };
    // TWINROOT (SR11118): the root is on the disk the computer was started from. Asked of a namespace that has a system.
    match crate::fs::bootdisk::may_be_root(block::BlockHandle::Nvme) {
        Some(true) => {}
        Some(false) => { NVME_ROOT_NONE.set(1); return false; }
        None => { nvme_answer_note(wholefile_core::presence::Answer::Busy); crate::fs::mountcache::changed(); return false; }
    }
    // A UnaFS block is 8 view sectors; the grant is in the namespace's OWN LBAs (NVME4KN Z31: `nvme_grant_lbas`, file tail).
    let Some((first, last)) = nvme_grant_lbas(&span) else {
        nvme_answer_note(wholefile_core::presence::Answer::Foreign); // READSIDEFIX (SR10249, D2): a volume laid out where this build cannot address a grant (4Kn misaligned): this build cannot open it
        return false;
    };
    if !nvme_root_one(&span) { if !NVME_ROOT_NONE.is() { nvme_answer_note(wholefile_core::presence::Answer::Failed); } crate::fs::mountcache::changed(); return false; } if block::hold_nvme_root_grant(first, last) { true } else { nvme_answer_note(wholefile_core::presence::Answer::Busy); crate::fs::mountcache::changed(); false } // READSIDEFIX (SR10249, D2): the second-volume read that failed is a read error; a hold refused (the slot held) is busy, asked again. NVMEROOTONE (zenbook-ledger Z22): a namespace with a second UnaFS volume gets no grant (body at the file tail; LINE-NEUTRAL fold)
}

/// NVMEBOOT: make the shared UnaFS mount ride `want` — drop a mount bound elsewhere (an earlier lazy bind),
/// then bind ([`bind_mount`] tries the root-granted handles first). `true` when the live mount is on `want`.
/// The ONE rebind: `install::ahciroot::bind_ssd_root` forwards here for `Ahci { port }`.
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
#[track_caller] pub fn bind_root_on(want: block::BlockHandle) -> bool {
    bind_root_try(want) == RootBind::Rides
}

/// [`bind_root_on`]'s answer in three: the root is on that disk, it is not, or the bind was refused for now.
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootBind {
    Rides,
    No,
    Refused,
}

/// The disk `unafs-rebind` moves the mount to (MASKEDBIND, SR10299), and whether its last try ended on another one.
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
static ROOT_WANT: Mutex<Option<block::BlockHandle>> = Mutex::new(None);
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
static ROOT_MISSED: AtomicBool = AtomicBool::new(false);

/// A masked caller does not drop a mount it may not bind again: it asks the rebind task for the move and is refused. Once
/// that task has tried and landed elsewhere the answer is `No`, as it is for a caller that tried itself, and it is asked
/// again only every [`REBIND_VERDICT_GAP_MS`].
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
#[track_caller] pub fn bind_root_try(want: block::BlockHandle) -> RootBind {
    if mount_bound_handle().is_some_and(|h| h != want) {
        if crate::arch::irqs_masked() && crate::arch::sched::current_id().is_some() {
            crate::arch::without_interrupts(|| *ROOT_WANT.lock() = Some(want));
            rebind_ask();
            return if ROOT_MISSED.load(Ordering::Acquire) { RootBind::No } else { RootBind::Refused };
        }
        force_remount();
    }
    let r = bind_now();
    if mount_bound_handle() != Some(want) { crate::fs::mountcache::changed(); } // SR10302: the root disk is granted and not bound: this table is not held
    if root_rides(want) {
        RootBind::Rides
    } else if mount_bound_handle().is_none() && matches!(r, Ok(()) | Err(MountError::Busy)) {
        RootBind::Refused
    } else {
        RootBind::No
    }
}

/// The rebind task's half of [`bind_root_try`].
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
fn root_rebind() {
    let Some(want) = crate::arch::without_interrupts(|| ROOT_WANT.lock().take()) else { return };
    let missed = bind_root_try(want) == RootBind::No;
    ROOT_MISSED.store(missed, Ordering::Release);
}

// =================================================================================================
// NVMEROOTONE (zenbook-ledger Z22) — the NVMe root grant only over a namespace with exactly ONE UnaFS volume.
//
// TAIL-APPENDED; the call is a LINE-NEUTRAL fold in `ensure_nvme_root_grant`. AHCIROOT's rule ("exactly one UnaFS
// partition: two would make the root a guess", `install::ahciroot::ours_unafs_part`) for the NVMe, through the SAME
// locate the grant rides: the crate's `locate_unafs` is asked a second time over [`HideVolume`], a read-only view of
// the namespace in which the found volume's superblock sectors read as zeros. Same parser, same magic probe as
// `locate_on`, so the counted set contains the granted volume by construction; no copy of the locate loop.

/// NVMEROOTONE: the namespace as `locate_unafs` sees it, with the 8 sectors of block 0 at `at` (the volume
/// already found) reading as zeros. Read-only: every write is refused.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
struct HideVolume<'a> {
    dev: &'a mut SdSectorDevice,
    at: u64,
}

#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
impl SectorDevice for HideVolume<'_> {
    fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        if lba >= self.at && lba < self.at.saturating_add(8) {
            buf.fill(0);
            return Ok(());
        }
        self.dev.read_sector(lba, buf)
    }

    fn write_sector(&mut self, _lba: u64, _buf: &[u8]) -> Result<(), SectorError> {
        Err(SectorError::Io(alloc::string::String::from("NVMEROOTONE: read-only view")))
    }

    fn sector_count(&self) -> u64 {
        self.dev.sector_count()
    }
}

/// NVMEROOTONE: `true` when the namespace carries no UnaFS volume besides `span`. A second one is refused ONCE on
/// the wire and cached in `NVME_ROOT_NONE` (a content verdict, as NoVolume is); an I/O error is `false`, never cached.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_root_one(span: &PartitionSpan) -> bool {
    let Ok(mut dev) = SdSectorDevice::open_on(block::BlockHandle::Nvme) else { return false }; if block::nvme_sector_shift().unwrap_or(0) > 0 { return nvme_lba_one(&mut dev, span); } // NVME4KN (zenbook-ledger Z31): the 4Kn namespace counts its volumes from the same list it located from (LINE-NEUTRAL fold)
    let mut view = HideVolume { dev: &mut dev, at: span.base_lba };
    match locate_unafs(&mut view) {
        Ok(None) => true,
        Ok(Some(second)) => {
            serial_println!("[nvme] root grant refused why=two-volumes first={} second={}", span.base_lba, second.base_lba);
            NVME_ROOT_NONE.set(1);
            false
        }
        Err(_) => false,
    }
}

// =================================================================================================
// NVMEBATCHREAD (zenbook-ledger Z24) — the NVMe read path through the BOOT80 read-ahead window.
// TAIL-APPENDED (no line above moves). `ra_window`'s Nvme arm (the MDTS span, `drivers::nvme::xfer_sectors`)
// sends `SdSectorDevice::read_sectors` through the existing `RaSet` (its coherence `splitwrite::ra_sync` is
// handle-agnostic), and `handle_read_multi`'s Nvme fold lands the window fill here: ONE `block::read_blocks_nvme`
// per MAX_BLOCKS_PER_OP chunk, which `drivers::nvme::transfer` issues as ONE READ when it fits `max_xfer`.
// =================================================================================================

/// NVMEBATCHREAD: `tests nvme`'s `rpath` leg — read `out.len() / 512` sectors at `lba` through a FRESH mount-shaped
/// device on the NVMe (the read path a UnaFS root rides). `false` when the device has no read-ahead window or the
/// read fails; the caller counts the READ commands it cost.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
pub fn nvme_read_leg(lba: u64, out: &mut [u8]) -> bool {
    match SdSectorDevice::open_on(block::BlockHandle::Nvme) {
        Ok(mut dev) => dev.ra.window_sectors() > 1 && dev.read_sectors(lba << block::nvme_sector_shift().unwrap_or(0), out).is_ok(), // NVME4KN (Z31): the caller passes a namespace LBA; the device addresses 512 B view sectors
        Err(_) => false,
    }
}

// =================================================================================================
// NVME4KN (zenbook-ledger Z31) — a UnaFS volume on a namespace whose LBA is not 512 B (4Kn).
// TAIL-APPENDED; the calls are LINE-NEUTRAL folds in `open_on`, `locate_on` and `nvme_root_one`, and in-place token
// edits on the already-cfg'd Nvme arms. `SdSectorDevice` keeps its 512 B sector space on every handle (the crate's
// unit: `PartitionSpan.base_lba`, the RaSet window, `drivers::nvme::xfer_sectors`); on the NVMe it is the block layer's
// sector view (`block::read_sectors_nvme` / `write_sectors_nvme`, block.rs tail), LBA = sector >> k. The crate's
// `parse_gpt` reads a 512 B GPT only, so a k > 0 namespace is located through THE GPT reader, amber_core's
// `gpt::read_table_with`, over native LBAs, each entry magic-probed by the crate's own `BlockAdapter::read_block`
// (NVME4KN-CRATE owed: the crate's parser taking the LBA size retires this loop).
// =================================================================================================

/// NVME4KN: the NVMe namespace as a 512 B sector view (`num_blocks << k` sectors).
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_lba_open(dev: &block::BlockDeviceInfo) -> Result<SdSectorDevice, MountError> {
    let k = block::nvme_sector_shift().ok_or(MountError::BadSectorSize(dev.block_size))?;
    let sectors = dev.num_blocks.checked_shl(k).ok_or(MountError::BadSectorSize(dev.block_size))?;
    Ok(SdSectorDevice { handle: block::BlockHandle::Nvme, sectors, unsent: false, disk: None, ro: false, phase: false, ra: RaSet::new(ra_window(block::BlockHandle::Nvme)) })
}

/// NVME4KN: every UnaFS volume on a k > 0 namespace, in GPT entry order, as 512 B view spans.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_lba_spans(dev: &mut SdSectorDevice) -> Result<Vec<PartitionSpan>, MountError> {
    let k = block::nvme_sector_shift().ok_or(MountError::NoStorage)?;
    let total = dev.sectors >> k;
    let table = amber_core::gpt::read_table_with(total, |lba, buf: &mut [u8]| block::read_sectors_nvme(lba << k, buf).is_ok())
        .map_err(|e| match e {
            amber_core::gpt::GptError::Io => MountError::Part(PartError::Device(SectorError::Io(String::from("NVME4KN: GPT read failed")))),
            _ => MountError::Part(PartError::Malformed("NVME4KN: no valid GPT at LBA 1")),
        })?;
    let mut out = Vec::new();
    for (_slot, e) in table.entries.iter() {
        let Some(base) = e.first_lba.checked_shl(k) else { continue };
        let Some(sectors) = e.last_lba.checked_sub(e.first_lba).and_then(|d| d.checked_add(1)).and_then(|n| n.checked_shl(k)) else { continue };
        let block_count = sectors / ::unafs::adapter::SECTORS_PER_BLOCK;
        if block_count == 0 {
            continue;
        }
        let mut adapter = BlockAdapter::new(&mut *dev, base, block_count);
        let mut b = alloc::vec![0u8; ::unafs::BLOCK_SIZE as usize];
        if <_ as ::unafs::BlockDevice>::read_block(&mut adapter, 0, &mut b).is_ok() && b[..::unafs::superblock::MAGIC.len()] == ::unafs::superblock::MAGIC { // L2: the trait by path, as :2083 does (this file imports no `BlockDevice`)
            out.push(PartitionSpan { base_lba: base, block_count });
        }
    }
    Ok(out)
}

/// NVME4KN: `locate_on(Nvme)` on a k > 0 namespace — the first UnaFS volume.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_lba_locate(dev: &mut SdSectorDevice) -> Result<PartitionSpan, MountError> {
    nvme_lba_spans(dev)?.first().copied().ok_or(MountError::NoVolume)
}

/// NVME4KN: NVMEROOTONE on a k > 0 namespace — `true` when the list `nvme_lba_locate` took `span` from holds no other
/// volume; a second one is refused on the same wire line and cached, an I/O error is `false`, never cached.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_lba_one(dev: &mut SdSectorDevice, span: &PartitionSpan) -> bool {
    match nvme_lba_spans(dev) {
        Ok(v) => match v.iter().find(|s| s.base_lba != span.base_lba) {
            None => true,
            Some(second) => {
                serial_println!("[nvme] root grant refused why=two-volumes first={} second={}", span.base_lba, second.base_lba);
                NVME_ROOT_NONE.set(1);
                false
            }
        },
        Err(_) => false,
    }
}

/// NVME4KN: the NVMe root grant for `span` in the namespace's OWN LBAs, inclusive: `base >> k` ..
/// `+ (block_count << (3 - k)) - 1`. On a 512 B namespace (k = 0) this is NVMEBOOT's `base .. base + blocks*8 - 1`.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_grant_lbas(span: &PartitionSpan) -> Option<(u64, u64)> {
    let k = block::nvme_sector_shift()?;
    if span.base_lba & ((1u64 << k) - 1) != 0 {
        return None;
    }
    let first = span.base_lba >> k;
    let last = span.block_count.checked_shl(3 - k).and_then(|n| first.checked_add(n)).and_then(|e| e.checked_sub(1))?;
    Some((first, last))
}

// ── UNAFSLOCKHOLD (rmbp-ledger B1015, BP-storage-8) — the split read's fallback never reads more than ONE run under the
// masked MOUNT hold. Flight 38: the write leg's 8 MiB read-back (`splitread::read`, `tests unafslock`) lost its generation
// check to the desktop's commits during its 3.5 s data read, and the one-hold fallback (`splitread::locked`) read all of it
// under MOUNT (`[lock] held-too-long name=unafs.rs:567 at=unafs.rs:794 … ms=2939`; render's `wait-timeout what=unafs-mount`).
// Now `splitread::read_with` retries the split with a fresh plan (`TRIES`), and the fallback is `chunked`: one `with_unafs`
// hold per `RUN_BLOCKS` run through the crate's `read_data`, the root generation noted in the first hold and re-checked in
// every later one (a flip restarts from the first run, at most `RESTARTS` times, then `Busy`: never a short Ok). Same
// generation across every hold = no commit flipped = the bytes the one hold returned (K8a). At the tail: no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod lockhold {
    use super::*;
    use super::splitread::ReadMiss;
    use core::sync::atomic::{AtomicU32, AtomicU64};

    /// Split tries before the fallback (a try that meets a moved generation or epoch plans again).
    pub const TRIES: u32 = 3;
    /// Restarts of the chunked fallback on a generation that moved between its holds, then `Busy`.
    pub const RESTARTS: u32 = 3;
    /// The KAT's bound on any one hold of its chunked read (the write leg's bound, under lockreg's 50 ms line).
    const KAT_HOLD_MAX_US: u64 = 20_000;

    /// One read's witness (the `[unafslock] read` line's fields).
    #[derive(Clone, Copy, Default)]
    pub struct Stats {
        pub tries: u32,
        pub how: &'static str,
        pub chunks: u32,
        pub restarts: u32,
        pub run: u64,
        pub hold_max_us: u64,
        pub held_split_us: u64,
    }

    impl Stats {
        /// A split try's plan or check hold (`held_us=` on the line) — also a hold of this read.
        pub fn split_hold(&mut self, us: u64) {
            self.held_split_us = self.held_split_us.max(us);
            self.hold_max_us = self.hold_max_us.max(us);
        }
    }

    /// The fallback: `len` bytes at `offset` of `path`, `run` bytes per masked MOUNT hold.
    pub fn chunked(path: &str, offset: u64, len: u64, run: u64, st: &mut Stats) -> Result<Vec<u8>, ReadMiss> {
        st.how = "fallback-chunked";
        st.run = run;
        let run = run.max(::unafs::BLOCK_SIZE);
        loop {
            let mut out: Vec<u8> = Vec::new();
            let (mut id, mut gen0, mut end, mut at) = (0u64, 0u64, 0u64, offset);
            let mut first = true;
            let restart = loop {
                let held = with_unafs_read(|fs| {
                    let h0 = crate::hidstall::now_us();
                    let r = (|| -> Result<Option<Vec<u8>>, ReadMiss> {
                        if first {
                            id = fs.resolve_path(path).map_err(ReadMiss::of)?;
                            let ino = fs.read_inode(id).map_err(ReadMiss::of)?;
                            if ino.kind == ::unafs::FileKind::Directory {
                                return Err(ReadMiss::IsADirectory);
                            }
                            gen0 = fs.root_generation();
                            end = offset.saturating_add(len.min(ino.size.saturating_sub(offset)));
                        } else if fs.root_generation() != gen0 {
                            return Ok(None); // a commit flipped between two holds: restart from the first run
                        }
                        let n = run.min(end.saturating_sub(at));
                        if n == 0 {
                            return Ok(Some(Vec::new()));
                        }
                        super::rawrote::read_bounded(fs, id, at, n, first, h0).map(Some).map_err(|_| ReadMiss::Failed) // F39UNAFSLOCK (B1098): block steps, the hold time-bounded (file tail)
                    })();
                    (r, crate::hidstall::now_us().saturating_sub(h0))
                });
                let (r, us) = held.map_err(ReadMiss::Mount)?;
                st.hold_max_us = st.hold_max_us.max(us);
                match r? {
                    None => break true,
                    Some(d) => {
                        st.chunks += 1;
                        let was_first = core::mem::replace(&mut first, false); // F39UNAFSLOCK (B1098): the first hold may end over budget with no bytes
                        let got = d.len() as u64;
                        out.extend_from_slice(&d);
                        at = at.saturating_add(got);
                        if (got == 0 && !was_first) || at >= end { // F39UNAFSLOCK (B1098): an empty FIRST hold is not the end
                            break false;
                        }
                        kat_inject(); // `tests unafslock` KAT only: a commit between two holds
                    }
                }
            };
            if !restart {
                return Ok(out);
            }
            st.restarts += 1;
            if st.restarts > RESTARTS {
                st.how = "busy";
                return Err(ReadMiss::Mount(MountError::Busy));
            }
        }
    }

    // ── `tests unafslock` KAT: commits injected between a read's phases, in the reader's own task ──
    static INJECT: AtomicU32 = AtomicU32::new(0);
    static INJECT_TID: AtomicU64 = AtomicU64::new(0);
    const KAT_ATTR: &str = "unafslock.kat";

    /// A KAT commit at an injection point: one attribute commit on `/var` through the split commit path (the root
    /// generation moves). Only the KAT's own task, only while it armed `INJECT`; elsewhere one atomic load.
    pub fn kat_inject() {
        if INJECT.load(Ordering::Relaxed) == 0 || crate::arch::sched::current_id() != Some(INJECT_TID.load(Ordering::Relaxed)) {
            return;
        }
        INJECT.fetch_sub(1, Ordering::Relaxed);
        let v = crate::hidstall::now_us() as i64;
        let _ = super::splitwrite::with_unafs_write(|fs| fs.resolve_path("/var").and_then(|var| fs.set_attribute(var, String::from(KAT_ATTR), AttributeValue::Int(v))));
    }

    /// `(retry_ok, chunked_ok, hold_max_us)`: leg 1 injects ONE commit (the split must retry once and land split); leg 2
    /// injects one per split try plus one between the fallback's first two holds (the split must give up after `TRIES`,
    /// the chunked fallback restart once when the file spans more than one run, every hold <= `KAT_HOLD_MAX_US`). Both
    /// legs' bytes must equal the caller's reference (`same`).
    pub fn kat(path: &str, len: u64, same: impl Fn(&[u8]) -> bool) -> (bool, bool, u64) {
        let Some(me) = crate::arch::sched::current_id() else {
            serial_println!("[unafslock] kat -> FAIL why=no-task");
            return (false, false, 0);
        };
        INJECT_TID.store(me, Ordering::Relaxed);
        INJECT.store(1, Ordering::Relaxed);
        let (r, a) = super::splitread::read_with(path, 0, len);
        let a_same = r.is_ok_and(|d| same(&d[..]));
        let retry = a_same && a.tries == 2 && a.how == "split" && a.chunks == 0 && a.held_split_us <= KAT_HOLD_MAX_US; // F39UNAFSHOLDRELEASE (B1120): the plan hold right after a commit under the bound
        INJECT.store(TRIES + 1, Ordering::Relaxed);
        let (r, b) = super::splitread::read_with(path, 0, len);
        let b_same = r.is_ok_and(|d| same(&d[..]));
        let want_restarts = (len > b.run) as u32;
        let chunked = b_same && b.tries == TRIES && b.how == "fallback-chunked" && b.restarts == want_restarts && b.chunks >= 1 && b.hold_max_us <= KAT_HOLD_MAX_US;
        let left = INJECT.swap(0, Ordering::Relaxed);
        INJECT_TID.store(0, Ordering::Relaxed);
        let _ = super::splitwrite::with_unafs_write(|fs| fs.resolve_path("/var").and_then(|var| fs.remove_attribute(var, KAT_ATTR)));
        serial_println!(
            "[unafslock] kat retry tries={} how={} match={} split_hold_us={} -> {} · chunked tries={} how={} chunks={} restarts={} hold_max_us={} match={} left={} -> {}",
            a.tries,
            a.how,
            a_same, a.held_split_us,
            if retry { "ok" } else { "FAIL" },
            b.tries,
            b.how,
            b.chunks,
            b.restarts,
            b.hold_max_us,
            b_same,
            left,
            if chunked { "ok" } else { "FAIL" }
        );
        (retry, chunked, b.hold_max_us)
    }
}

// ── UNAFSREADUNMASKED (rmbp-ledger B1035, BP-storage-8 / BP-cores-23) — the MOUNT hold for READS runs preempt-off with interrupts
// ON. Measured: no ISR touches MOUNT (every take is task context), so its mask was holder non-preemption only (PREEMPTAUDIT class
// II) — what `preemptoff::scoped` gives. `with_unafs_read` is `with_unafs`'s own loop with `read = true` (`with_unafs_arm`, :895);
// each attempt picks its span ONCE (`attempt_arm`): preempt-off when the read arm is asked for and the bound medium takes it, else
// the mask exactly as before. The medium is recorded at every install (`splitread::note_bound`, :3057): the card, an AHCI port or
// the NVMe namespace take it; an xHCI-backed mount (Global / Usb) keeps the mask, because an UNMASKED `claim_xhci_for_io` waits in
// an `hlt` loop up to `hw_wait_budget()` and, under preempt-off, a preemptible loan holder on the same CPU could never run. The
// callers are the split read's plan/check holds and the chunked fallback's per-run holds (`splitread`, `lockhold`); writes and every
// other caller stay masked (UNAFS-WRITE-UNMASKED owed). A read attempt is not a masked span, so it feeds no masked meter; the first
// one over 10 ms says ONE `[unafs] hold` line. At the tail: no line above moves.

/// UNAFSREADUNMASKED: the attempt's span — preempt-off (interrupts as the caller had them) on the read arm, else the mask. The
/// `#[track_caller]` keeps CLOCKCORE's masked-span site at the call (`unafs.rs:793`).
#[track_caller]
#[inline(always)]
fn attempt_span<R>(arm: bool, f: impl FnOnce() -> R) -> R {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "baremetal")))]
    {
        if arm {
            return crate::arch::sched::preemptoff::scoped(f);
        }
    }
    let _ = arm;
    crate::arch::without_interrupts(f)
}

/// UNAFSREADUNMASKED: does this attempt take the read arm? Asked for (`read`) and the bound medium takes it; false off `wc`.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "baremetal")))]
#[inline(always)]
fn attempt_arm(read: bool) -> bool {
    read && readarm::irq_on()
}

/// UNAFSREADUNMASKED: off `wc` there is no read arm.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "baremetal"))))]
#[inline(always)]
fn attempt_arm(_read: bool) -> bool {
    false
}

/// UNAFSREADUNMASKED: the attempt's span ended — a masked one feeds HIDSTALL's meters at `with_unafs`'s caller (unchanged); a read
/// arm one is not masked and only says the once-a-boot hold line.
#[track_caller]
#[inline(always)]
fn note_attempt(arm: bool, t0_us: u64) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "baremetal")))]
    {
        if arm {
            readarm::note_hold(t0_us);
            return;
        }
    }
    let _ = arm; kat_masked_note();
    crate::hidstall::note_masked_since(t0_us)
}

/// UNAFSREADUNMASKED: run a READ-ONLY `f` against the one coherent mount — [`with_unafs`]'s loop (restart, RENDERWEDGE bound,
/// ticket, poison, lockowner unchanged) with the attempt preempt-off and interrupts ON when the bound medium takes the read arm.
/// PREEMPTAUDITUNAFSLEG (rmbp-ledger B1048): on EVERY build — off x86 `wc` `attempt_arm` is false, so this is `with_unafs` exactly.
#[track_caller]
pub fn with_unafs_read<R>(f: impl FnMut(&mut KernelUnaFS) -> R) -> Result<R, MountError> {
    with_unafs_arm(f, true)
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "baremetal")))]
pub mod readarm {
    use super::*;
    use core::sync::atomic::AtomicBool;

    /// The bound mount's medium takes the read arm. Written only inside a MOUNT hold (every install's `note_bound`); false until
    /// the first bind (the mask). Kept through a reload.
    static IRQ_ON: AtomicBool = AtomicBool::new(false);
    /// The `[unafs] hold` line is said (once a boot).
    static SAID: AtomicBool = AtomicBool::new(false);
    /// A read attempt longer than this says the hold line.
    pub const HOLD_LINE_MS: u64 = 10;

    /// `splitread::note_bound`'s fold: a mount was installed on `handle`.
    pub fn note_bound(handle: block::BlockHandle) {
        IRQ_ON.store(medium_irq_on(handle), Ordering::Relaxed);
    }

    /// The read arm may run with interrupts on (the bound medium is not xHCI-backed).
    pub fn irq_on() -> bool {
        IRQ_ON.load(Ordering::Relaxed)
    }

    /// EXHAUSTIVE on purpose (no wildcard, `bind_probe_admitted`'s discipline): a new handle is an E0004 here, so its read-arm
    /// verdict is decided in the commit that adds it. Global / Usb are xHCI BOT on x86 (`claim_xhci_for_io`): the mask.
    fn medium_irq_on(handle: block::BlockHandle) -> bool {
        match handle {
            #[cfg(target_arch = "x86_64")] block::BlockHandle::Global => false, #[cfg(target_arch = "aarch64")] block::BlockHandle::Global => crate::drivers::emmc2::card_num_blocks().is_some(),
            block::BlockHandle::Usb => false, #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))] block::BlockHandle::SdMmc => false,
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            block::BlockHandle::Sdhc => true,
            #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
            block::BlockHandle::Ahci { .. } => true,
            #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
            block::BlockHandle::Nvme => true,
        }
    }

    /// A read-arm attempt that began at `t0_us` ended; the first one over [`HOLD_LINE_MS`] says the line, at `with_unafs_read`'s caller.
    #[track_caller]
    pub fn note_hold(t0_us: u64) {
        let ms = crate::hidstall::now_us().saturating_sub(t0_us) / 1000;
        if ms > HOLD_LINE_MS && !SAID.swap(true, Ordering::Relaxed) {
            let site = core::panic::Location::caller();
            let file = site.file().rsplit('/').next().unwrap_or(site.file());
            serial_println!("[unafs] hold why=read masked=0 ms={} site={}:{} (UNAFSREADUNMASKED B1035)", ms, file, site.line());
        }
    }
}

// ── PREEMPTAUDITUNAFSLEG (rmbp-ledger B1048, BP-storage-8 / BP-cores-23) — `tests preemptaudit`'s UnaFS LEG. `converted_unafs=`
// was a constant; this is its witness, Z61's sdhc leg's checks (sched.rs `sdhc_audit_leg`) inside THE read arm: a
// `with_unafs_read` hold whose body is a stat of the root inode (harmless, read-only). Inside the hold, on a medium that takes the
// read arm (`readarm::irq_on`), interrupts must be on, this CPU's preempt-off count held by this task (`preemptoff::witness`), a
// tick must arrive on this CPU within 20 ms, and nothing may switch this task out (the CPU, the ACCT switch count through
// `core_load`, the current tid). An xHCI-backed mount keeps the mask by design: `skip(medium)`; no UnaFS volume: `skip(no-volume)`.
// Words: ok | skip(no-wc|medium|no-volume) | masked | not-held | stat | no-tick | switched | mount. At the tail: no line above moves.

/// PREEMPTAUDITUNAFSLEG: the `unafs_leg=` word of `tests preemptaudit` (sched.rs `audit_selftest`, the leg line).
#[cfg(all(target_arch = "x86_64", any(feature = "ahci", feature = "nvme"), not(feature = "wc")))]
pub fn unafs_leg() -> &'static str {
    "skip(no-wc)"
}

/// PREEMPTAUDITUNAFSLEG: on `wc`, the hold itself.
#[cfg(all(target_arch = "x86_64", any(feature = "ahci", feature = "nvme"), feature = "wc"))]
pub fn unafs_leg() -> &'static str {
    {
        let r = with_unafs_read(|fs| -> &'static str {
            if !readarm::irq_on() {
                return "skip(medium)";
            }
            if crate::arch::irqs_masked() {
                return "masked";
            }
            let (held, tid) = crate::arch::sched::preemptoff::witness();
            let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
            let tid0 = crate::arch::sched::current_task_id(cpu);
            let sw0 = crate::arch::sched::core_load(cpu).ctx_switches;
            if !held || tid0 != Some(tid) {
                return "not-held";
            }
            let root = fs.superblock().root_inode;
            if fs.stat(root).is_err() {
                return "stat";
            }
            let t0 = crate::arch::percpu::this_cpu().ticks.load(Ordering::Relaxed);
            let m0 = crate::arch::ms();
            while crate::arch::percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t0) < 2
                && crate::arch::ms().wrapping_sub(m0) < 20
            {
                core::hint::spin_loop();
            }
            let ticks = crate::arch::percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t0);
            let cpu1 = crate::arch::percpu::this_cpu().cpu_index as usize;
            let switched = (cpu1 != cpu) as u64
                + crate::arch::sched::core_load(cpu).ctx_switches.wrapping_sub(sw0)
                + (crate::arch::sched::current_task_id(cpu) != tid0) as u64;
            if ticks == 0 {
                "no-tick"
            } else if switched != 0 {
                "switched"
            } else {
                "ok"
            }
        });
        match r {
            Ok(w) => w,
            Err(MountError::NoVolume | MountError::NoStorage | MountError::BadSectorSize(_)) => "skip(no-volume)",
            Err(MountError::Busy) => "busy", // another task has the volume: nothing was held
            Err(_) => "mount",
        }
    }
}

// ── PREEMPTOFFARMUNAFS (zenbook-ledger Z79, BP-storage-8 / BP-cores-23) — the aarch64 read arm. B1035's `attempt_span` /
// `attempt_arm` / `note_attempt` / `readarm` are widened to `all(aarch64, baremetal)` (the Pi): a `with_unafs_read` attempt on
// the emmc2 card (`Global` with `emmc2::card_num_blocks()` Some, `open_on`'s own predicate) holds MOUNT preempt-off with
// PSTATE.I ON — every emmc2 wait is a CNTPCT-bounded spin (never wfi / yield) and `emmc2::claim_for_io` already treats a
// preempt-off holder as masked (Z67); no aarch64 ISR takes MOUNT. An xHCI-backed mount (Usb, or Global with no card) keeps the
// mask; the Orin's `SdMmc` keeps it (its read holds `SD_BLK`, a plain spin Mutex: PREEMPTOFF-ARM-UNAFS-TEGRASD owed). On a
// non-baremetal aarch64 build (QEMU virt) nothing here is armed. `tests preemptaudit` (aarch64 `audit_selftest`) reads the leg
// as `unafs_leg=` and counts the conversion in `converted=`. At the tail: no line above moves.

/// PREEMPTOFFARMUNAFS: the read arm counted in the aarch64 audit's `converted=` (1 where it is armed: baremetal).
#[cfg(target_arch = "aarch64")]
pub const CONVERTED_UNAFS_ARM: u32 = cfg!(feature = "baremetal") as u32;

/// PREEMPTOFFARMUNAFS: the aarch64 `unafs_leg=` word off the Pi — the only medium is xHCI, which keeps the mask.
#[cfg(all(target_arch = "aarch64", not(feature = "baremetal")))]
pub fn unafs_leg() -> &'static str {
    "skip(medium)"
}

/// PREEMPTOFFARMUNAFS: the aarch64 `unafs_leg=` word on the Pi — inside a `with_unafs_read` hold of a root stat, on a medium that
/// takes the read arm: PSTATE.I on and this core's preempt-off count held by this task (Z67's checks; a live tick and the
/// no-switch check are PREEMPTOFF-ARM-SELFTEST's, owed). Words: ok | skip(medium|no-volume) | masked | not-held | stat | mount.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn unafs_leg() -> &'static str {
    let r = with_unafs_read(|fs| -> &'static str {
        if !readarm::irq_on() {
            return "skip(medium)";
        }
        if crate::arch::irqs_masked() {
            return "masked";
        }
        let (held, tid) = crate::arch::sched::preemptoff::witness();
        if !held || crate::arch::sched::current_id() != Some(tid) {
            return "not-held";
        }
        let root = fs.superblock().root_inode;
        if fs.stat(root).is_err() {
            return "stat";
        }
        "ok"
    });
    match r {
        Ok(w) => w,
        Err(MountError::NoVolume | MountError::NoStorage | MountError::BadSectorSize(_)) => "skip(no-volume)",
        Err(_) => "mount",
    }
}

// ── UNAFSBINDTRIGGER (rmbp-ledger B1058): a named bind with no MOUNT attempt hold. UNAFSREADCENSUS (B1052) measured the
// empty-closure idiom `with_unafs(|_| ())` as a bind TRIGGER: a task's pre-bind already binds off the hold, then one EMPTY
// masked attempt still ran (a HIDSTALL span, a MASKCENSUS site at the caller). `bind_now` is [`with_unafs_arm`]'s sibling:
// its restart shape around [`prebind`] (the ONE bind path: `prebind_now` -> `bind_sized`), minus the attempt. At the tail:
// no line above moves. ──

/// Bind the UnaFS mount now if none is bound, with no MOUNT attempt hold: a task caller binds through [`prebind`] (the commit
/// ticket on x86 `wc`, the [`BIND`] latch elsewhere; one short masked install take) and looks again on contention, bounded
/// like [`with_unafs`] (`TXN_BUSY_ATTEMPTS`, `hw_wait_budget`). A caller with no task identity has no binder identity for an
/// off-hold bind: it binds in the hold exactly as before (`bind_in_hold`; BIND-NOW-NOTASK owed). `Err` = the bind's own
/// verdict, or `Busy` when contention outlasted the bound.
#[track_caller]
pub fn bind_now() -> Result<(), MountError> {
    if crate::arch::sched::current_id().is_none() {
        #[inline(never)] // STACKFIX (SR10277): the in-hold bind's frame stays off a task's [`bind_now`]
        fn no_task() -> Result<(), MountError> {
            with_unafs(|_| ())
        }
        return no_task();
    }
    let start = crate::arch::now_cycles();
    let budget = crate::arch::hw_wait_budget();
    #[cfg(target_arch = "x86_64")] let _save = crate::drivers::diskcmd::saving(); // SAVEBOUND (SR10860)
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let turn = crate::video::renderwedge::Turn::new();
    for _ in 0..TXN_BUSY_ATTEMPTS {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        if !splitwrite::ticket_wait(&turn) {
            break;
        }
        prebind()?;
        if mount_state() == Some(true) {
            return Ok(());
        }
        if crate::arch::now_cycles().wrapping_sub(start) >= budget {
            break;
        }
        if crate::arch::irqs_masked() {
            core::hint::spin_loop();
        } else {
            crate::hlt();
        }
    }
    Err(MountError::Busy)
}

/// `bind_now`'s look: `Some(bound)` with MOUNT free (masked `try_lock`, never spins; poison-checked as [`mount_unbound`]),
/// `None` while MOUNT is held (its holder may be binding).
fn mount_state() -> Option<bool> { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let tk = lockcensus::Take::try_open(); // F39UNAFSLOCKONE (B1125): a try censused only when it took (LINE-NEUTRAL)
    crate::arch::without_interrupts(|| match MOUNT.try_lock() {
        #[allow(unused_mut)]
        Some(mut g) => { #[cfg(all(target_arch = "x86_64", feature = "wc"))] { tk.took(); }
            #[cfg(target_arch = "x86_64")]
            mount_poison_check(&mut *g);
            Some(g.is_some())
        }
        None => None,
    })
}

/// The KAT's task (0 = unarmed) and its masked MOUNT attempts while armed.
static KAT_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static KAT_MASKED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// `note_attempt`'s masked path (its :5394 fold): count the attempt when it is the armed KAT task's own.
#[inline(always)]
fn kat_masked_note() {
    let t = KAT_TID.load(Ordering::Relaxed);
    if t != 0 && crate::arch::sched::current_id() == Some(t) {
        KAT_MASKED.fetch_add(1, Ordering::Relaxed);
    }
}

/// `tests unafs` (UNAFSX86-T, folded on its `force_remount` line): on the just-dropped mount, one `bind_now` must bind it
/// with NO masked MOUNT attempt by this task. Words: ok | FAIL | skip(no-task) | skip(bound). Returns false only on FAIL (BINDNOWGATE B1061).
#[cfg(feature = "unafs")]
fn bind_now_kat() -> bool {
    let Some(me) = crate::arch::sched::current_id() else {
        serial_println!("[unafs] bind_now kat=skip(no-task) (UNAFSBINDTRIGGER B1058)");
        return true;
    };
    if mount_bound_handle().is_some() {
        serial_println!("[unafs] bind_now kat=skip(bound) (UNAFSBINDTRIGGER B1058)");
        return true;
    }
    KAT_MASKED.store(0, Ordering::Release);
    KAT_TID.store(me, Ordering::Release);
    let r = bind_now();
    KAT_TID.store(0, Ordering::Release);
    let masked = KAT_MASKED.load(Ordering::Acquire);
    let bound = mount_bound_handle().is_some();
    let rw = match r {
        Ok(()) => "ok",
        Err(MountError::Busy) => "busy",
        Err(_) => "err",
    };
    let ok = r.is_ok() && bound && masked == 0; let word = if ok { "ok" } else { "FAIL" };
    serial_println!(
        "[unafs] bind_now kat={} r={} bound={} masked={} (UNAFSBINDTRIGGER B1058: a bind_now on an unbound mount takes no masked MOUNT attempt)",
        word, rw, bound as u8, masked
    ); ok
}

// ── F39UNAFSLOCK (rmbp-ledger B1098, BP-storage-8) — the chunked read's holds stay under the KAT's 20 ms bound. FLIGHT 39
// boot 1: `[unafslock] kat … chunked … chunks=59 restarts=1 hold_max_us=98188 -> FAIL`. Two card costs ran inside the hold
// (one 32 KiB window fill ~10.8 ms on the rMBP 1-bit bus). (1) The EVICTION: every split commit's write phase moved
// `splitwrite::RA_GEN` and the next hold's `ra_sync` dropped all sixteen read-ahead windows, so the hold after a commit
// walked the path cold (~9 fills = 98 ms) although the commit rewrote none of its blocks. Now the write phase records the
// sector spans it wrote (`Noting`, `write_noted`) and `ra_sync` drops only the windows they overlap (`narrow`); spans pruned
// or past the caps fall back to the full invalidate. K8a: the write phase's blocks are the only ones that change past the
// mount device, and every one of them passes through `Noting`. (2) The RUN: a cold 64 KiB run is 2-3 window fills. Now
// each chunked hold reads block steps through the crate's `read_data` and stops at `HOLD_BUDGET_US` (`read_bounded`): a
// step is at most one fill. `WROTE` is a leaf lock (TICKET ⊃ MOUNT ⊃ WROTE), taken masked; no ISR takes it.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod rawrote {
    use super::*;

    /// A chunked hold stops taking block steps once it has run this long (a step costs at most one window fill).
    const HOLD_BUDGET_US: u64 = 4_000;
    /// Spans kept between syncs, and the sectors they may name; past either the next sync invalidates everything.
    const SPANS_MAX: usize = 256;
    const SECTORS_MAX: u64 = 32_768;

    /// Sector spans the write phases wrote past the mount device, tagged with the `RA_GEN` each one moved to.
    struct Wrote {
        spans: Vec<(u64, u64, u64)>,
        sectors: u64,
        /// Spans with a tag at or below this are gone: a device synced at an older generation drops every window.
        pruned: u64,
    }

    static WROTE: Mutex<Wrote> = Mutex::new(Wrote { spans: Vec::new(), sectors: 0, pruned: 0 });

    /// The write phase's device: every write is the mount device's, its span noted (contiguous spans merged).
    struct Noting<'a> {
        dev: SdSectorDevice,
        spans: &'a mut Vec<(u64, u64)>,
        /// F39UNAFSHOLDRELEASE (B1120) WARM: each span's written bytes, index-aligned with `spans` (empty past `WARM_SPAN_SECTORS`).
        copies: &'a mut Vec<Vec<u8>>,
    }

    impl Noting<'_> {
        fn note(&mut self, lba: u64, sectors: u64, buf: &[u8]) {
            match self.spans.last_mut() {
                Some(l) if l.0.saturating_add(l.1) == lba => l.1 = l.1.saturating_add(sectors),
                _ => {
                    self.spans.push((lba, sectors));
                    self.copies.push(Vec::new());
                }
            }
            let n = self.spans.last().map(|l| l.1).unwrap_or(0);
            if let Some(c) = self.copies.last_mut() {
                if n > WARM_SPAN_SECTORS {
                    *c = Vec::new(); // file data, not the path's metadata: not kept
                } else {
                    c.extend_from_slice(buf);
                }
            }
        }
    }

    impl SectorDevice for Noting<'_> {
        fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
            self.dev.read_sector(lba, buf)
        }
        fn write_sector(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
            self.note(lba, 1, buf);
            self.dev.write_sector(lba, buf)
        }
        fn sector_count(&self) -> u64 {
            self.dev.sector_count()
        }
        fn flush(&mut self) -> Result<(), SectorError> {
            self.dev.flush()
        }
        fn read_sectors(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
            self.dev.read_sectors(lba, buf)
        }
        fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
            self.note(lba, (buf.len() as u64).div_ceil(512), buf);
            self.dev.write_sectors(lba, buf)
        }
    }

    /// `splitwrite::write_phase`'s write (:4340 fold): the staged blocks through `dev`, the spans tagged `tag` (the
    /// `RA_GEN` the phase moves to) published before the caller moves it. A failed phase's issued spans are noted too.
    pub(super) fn write_noted(s: &::unafs::fs::StagedCommit, dev: SdSectorDevice, span: &PartitionSpan, tag: u64) -> bool {
        let mut spans: Vec<(u64, u64)> = Vec::new();
        let mut copies: Vec<Vec<u8>> = Vec::new();
        let handle = dev.handle;
        let ok = s.write_staged(&mut BlockAdapter::for_partition(Noting { dev, spans: &mut spans, copies: &mut copies }, span)).is_ok();
        if ok {
            warm_keep(handle, &spans, copies); // F39UNAFSHOLDRELEASE (B1120) WARM: a failed phase keeps nothing
        }
        crate::arch::without_interrupts(|| {
            let mut w = WROTE.lock();
            let more: u64 = spans.iter().map(|e| e.1).sum();
            if w.spans.len() + spans.len() > SPANS_MAX || w.sectors.saturating_add(more) > SECTORS_MAX {
                w.spans.clear();
                w.sectors = 0;
                w.pruned = w.pruned.max(tag);
            } else {
                w.sectors += more;
                w.spans.extend(spans.iter().map(|&(lba, n)| (tag, lba, n)));
            }
        });
        ok
    }

    /// `splitwrite::ra_sync`'s narrow drop (:4150 fold), inside MOUNT: the windows the spans written since `ra.seen`
    /// overlap are dropped, the rest kept. `false` = the spans since `ra.seen` are gone: the caller drops every window.
    pub(super) fn narrow(ra: &mut RaSet, g: u64) -> bool {
        let seen = ra.seen;
        // F39UNAFSTRUESPAN (B1111) RA-RESIDENT: the live windows before the drops (an emptied slot stays in `slots`; a slot
        // drops at most once, since `lookup` refuses an empty one), so the census's `kept=` counts residents only.
        let live = ra.slots.iter().filter(|s| s.is_resident()).count();
        crate::arch::without_interrupts(|| {
            let mut w = WROTE.lock();
            let ok = seen >= w.pruned;
            if ok {
                for &(tag, lba, n) in w.spans.iter() {
                    if tag <= seen || tag > g {
                        continue;
                    }
                    for s in ra.slots.iter_mut() {
                        // A zero-length lookup compares only: true when `x` lies in the window (its end inclusive, an over-drop).
                        if (lba..lba.saturating_add(n)).any(|x| s.lookup(x, &mut [])) {
                            s.invalidate(); super::lockcensus::ra_drop();
                        }
                    }
                }
            }
            let before = w.spans.len();
            w.spans.retain(|e| e.0 > g);
            if w.spans.len() != before {
                w.sectors = w.spans.iter().map(|e| e.2).sum();
                w.pruned = w.pruned.max(g);
            }
            super::lockcensus::ra_synced(ok, live); ok
        })
    }

    /// `lockhold::chunked`'s per-hold read (:5250 fold): up to `n` bytes at `at` of inode `id` in block steps through the
    /// crate's `read_data`, stopping once the hold (opened at `h0`) has run `HOLD_BUDGET_US`. A later hold always takes
    /// its first step (progress); the `first` hold also resolved the path, so it checks the budget before every step.
    pub(super) fn read_bounded(fs: &mut KernelUnaFS, id: u64, at: u64, n: u64, first: bool, h0: u64) -> Result<Vec<u8>, FileSystemError> {
        let bs = ::unafs::BLOCK_SIZE;
        let end = at.saturating_add(n);
        let (mut out, mut cur) = (Vec::new(), at);
        while cur < end {
            if (first || !out.is_empty()) && crate::hidstall::now_us().saturating_sub(h0) >= HOLD_BUDGET_US {
                break;
            }
            let d = fs.read_data(id, cur, (bs - cur % bs).min(end - cur))?;
            if d.is_empty() {
                break;
            }
            cur += d.len() as u64;
            out.extend_from_slice(&d);
        }
        Ok(out)
    }

    // ── F39UNAFSHOLDRELEASE (rmbp-ledger B1120) WARM — the commit's own written blocks, served to the next plan hold from RAM.
    // A split commit is CoW: its btree path nodes, inode and map leaves land at NEW LBAs in the write phase, which no window
    // ever held, so the next `splitread` plan hold (`resolve_path` + `read_inode`) read each cold under MOUNT (one window fill
    // each). Their bytes pass through `Noting`: a successful phase keeps its small spans (<= `WARM_SPAN_SECTORS`, the path's
    // metadata; a longer span is file data) in `WARM`, at most `WARM_SECTORS_MAX` sectors, oldest dropped first. A copy is
    // exactly the medium's bytes at its LBA: kept only after write_staged's flush barrier; every later write through ANY
    // `SdSectorDevice` (:307/:353 folds) drops the entries it overlaps before a reader can run; every bind clears (:3057 fold).
    // K8a, as `narrow`: past the mount device only the write phase writes. `WARM` is a LEAF lock taken masked (TICKET ⊃ MOUNT ⊃
    // WARM, never with WROTE held, no ISR); no allocation under it (the merge runs outside, put back only if no drop moved
    // `drops`). Served on the window path only (`SdSectorDevice::read_sectors` :345 fold); counted by `lockcensus::warm_hit`.

    /// A span longer than this (one 32 KiB window) is file data: not kept.
    const WARM_SPAN_SECTORS: u64 = 64;
    /// Sectors kept in `WARM` (256 KiB); past it the oldest entries drop.
    const WARM_SECTORS_MAX: u64 = 512;

    struct Warm {
        ents: Vec<(block::BlockHandle, u64, Vec<u8>)>,
        /// Moves on every drop and clear: a merge built outside the lock is discarded if it moved meanwhile.
        drops: u64,
    }

    static WARM: Mutex<Warm> = Mutex::new(Warm { ents: Vec::new(), drops: 0 });

    /// `write_noted` (phase ok): keep the phase's small spans on `handle` (written in this order, newest last).
    fn warm_keep(handle: block::BlockHandle, spans: &[(u64, u64)], copies: Vec<Vec<u8>>) {
        let (mut ents, d0) = crate::arch::without_interrupts(|| {
            let mut w = WARM.lock();
            (core::mem::take(&mut w.ents), w.drops)
        });
        for (&(lba, n), c) in spans.iter().zip(copies) {
            if n == 0 || n > WARM_SPAN_SECTORS || c.len() as u64 != n * 512 {
                continue;
            }
            ents.retain(|e| e.1.saturating_add(e.2.len() as u64 / 512) <= lba || e.1 >= lba.saturating_add(n));
            ents.push((handle, lba, c));
        }
        let mut total: u64 = ents.iter().map(|e| e.2.len() as u64 / 512).sum();
        let mut cut = 0usize;
        while total > WARM_SECTORS_MAX && cut < ents.len() {
            total -= ents[cut].2.len() as u64 / 512;
            cut += 1;
        }
        ents.drain(..cut).for_each(drop);
        let stale = crate::arch::without_interrupts(|| {
            let mut w = WARM.lock();
            if w.drops == d0 {
                core::mem::swap(&mut w.ents, &mut ents);
            } else {
                w.ents.clear(); // a write raced the merge: keep nothing rather than a stale copy
            }
            core::mem::take(&mut ents) // the displaced table, freed outside the lock
        });
        drop(stale);
    }

    /// :345 fold, under MOUNT: `buf` (whole sectors at `lba` on `handle`) from a kept copy. No allocation.
    pub(super) fn warm_serve(handle: block::BlockHandle, lba: u64, buf: &mut [u8]) -> bool {
        if buf.is_empty() || buf.len() % 512 != 0 {
            return false;
        }
        let n = buf.len() as u64 / 512;
        let hit = crate::arch::without_interrupts(|| {
            let w = WARM.lock();
            for (h, at, c) in w.ents.iter() {
                if *h == handle && lba >= *at && lba.saturating_add(n) <= at.saturating_add(c.len() as u64 / 512) {
                    let off = ((lba - *at) * 512) as usize;
                    buf.copy_from_slice(&c[off..off + buf.len()]);
                    return true;
                }
            }
            false
        });
        if hit {
            super::lockcensus::warm_hit();
        }
        hit
    }

    /// :307/:353 folds: a medium write to `[lba, lba + n)` drops every kept copy it overlaps (any handle). A drop frees under
    /// the leaf lock (no allocation); with nothing kept it is one masked take.
    pub(super) fn warm_drop(lba: u64, n: u64) {
        let end = lba.saturating_add(n);
        crate::arch::without_interrupts(|| {
            let mut w = WARM.lock();
            w.drops = w.drops.wrapping_add(1);
            w.ents.retain(|e| !(e.1 < end && lba < e.1.saturating_add(e.2.len() as u64 / 512)));
        });
    }

    /// :3057 fold — a bind (a new bound mount): no copy survives it.
    pub(super) fn warm_clear() {
        let old = crate::arch::without_interrupts(|| {
            let mut w = WARM.lock();
            w.drops = w.drops.wrapping_add(1);
            core::mem::take(&mut w.ents)
        });
        drop(old);
    }
}

// ── F39UNAFSCENSUS (rmbp-ledger B1106, BP-storage-8) — the MOUNT lock census. F39UNAFSLOCK (B1098) narrowed `ra_sync` to the
// written spans and time-bounded the chunked hold; this names what still holds the lock. Every MOUNT attempt passes
// `with_unafs_arm`'s :899, which opens HIDSTALL's span (`t_mask`) and closes it with `note_attempt`: `open` notes the window
// fills so far (`tx_io`, VFSTXCOST's counter) and `close` (after the attempt returned, MOUNT released) keeps an attempt over
// `OVER_US` in a fixed table of the worst `WORST_MAX` — site (the `#[track_caller]` chain through `with_unafs`), task id, fills in
// the span, span_us (the wait for MOUNT plus the hold: HIDSTALL's span). F39UNAFSTRUESPAN (rmbp-ledger B1111): :794 stamps the
// take into a per-attempt stack local of `with_unafs_arm` (:792/:900 folds, no static: the next holder would overwrite it before
// this attempt's `close`), so `close` splits span_us into wait_us (to the take) and hold_us (the take to `close`). `rawrote::narrow`
// counts its syncs, the RESIDENT windows they saw (`ReadAheadCache::is_resident`), the windows it drops and the full
// invalidates. `say` prints and resets both: from `hidstall::census_minute` (the desktop's minute roll, hidstall.rs:439 fold)
// and on demand from `tests unafslock` (:3340 fold). `WORST` is a LEAF lock taken masked, never under MOUNT; no allocation under
// it; the counters are relaxed atomics taken by swap. At the tail: no line moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod lockcensus {
    use super::*;
    use core::fmt::Write as _;
    use core::panic::Location;
    use core::sync::atomic::AtomicU64;

    /// An attempt span over this is a hold the census keeps.
    const OVER_US: u64 = 1_000;
    /// Holds kept between two censuses (the worst ones).
    const WORST_MAX: usize = 8;

    /// One kept hold.
    #[derive(Clone, Copy)]
    struct Hold {
        site: Option<&'static Location<'static>>,
        tid: u64,
        fills: u32,
        span_us: u32,
        /// F39UNAFSTRUESPAN: span_us split at the MOUNT take — the wait for MOUNT, then the hold (wait_us + hold_us = span_us).
        wait_us: u32,
        hold_us: u32,
    }

    const EMPTY: Hold = Hold { site: None, tid: 0, fills: 0, span_us: 0, wait_us: 0, hold_us: 0 };

    /// The worst holds since the last census (`site: None` = a free slot).
    static WORST: Mutex<[Hold; WORST_MAX]> = Mutex::new([EMPTY; WORST_MAX]);
    /// Attempts over `OVER_US` since the last census (kept or not).
    static OVER_N: AtomicU64 = AtomicU64::new(0);
    /// `rawrote::narrow` calls (a moved `RA_GEN`), the resident windows their narrowed syncs saw, the windows they dropped, the full invalidates.
    static RA_SYNCS: AtomicU64 = AtomicU64::new(0);
    static RA_SLOTS: AtomicU64 = AtomicU64::new(0);
    static RA_DROPPED: AtomicU64 = AtomicU64::new(0);
    static RA_FULL: AtomicU64 = AtomicU64::new(0);
    /// F39UNAFSHOLDRELEASE (B1120): block reads `rawrote::warm_serve` answered from a commit's own written bytes (no fill).
    static WARM_HITS: AtomicU64 = AtomicU64::new(0);
    /// F39UNAFSWARMSINCEBOOT (rmbp-ledger B1143): the same hits since boot (never reset; `warm_hits()`), so a delta across a census is exact.
    static WARM_TOTAL: AtomicU64 = AtomicU64::new(0);

    /// F39UNAFSLOCKONE (rmbp-ledger B1125): every MOUNT take closed through a `Take` since boot (any span; `takes()`).
    static TAKES: AtomicU64 = AtomicU64::new(0);
    /// F39UNAFSLOCKDEATHPATH (rmbp-ledger B1131): the overflow path's MOUNT takes reached since boot (`lockowner_release`
    /// :2881, after its bounded wait; `deaths()`). A counter, not a `Take`: the path runs with the holder dead.
    static DEATHS: AtomicU64 = AtomicU64::new(0);

    /// F39UNAFSLOCKONE (B1125): ONE guard type for every MOUNT take (UNAFS-LOCK-ONE). A stack local of the taking fn, opened
    /// on the line BEFORE the take (or at `with_unafs_arm`'s :900 for the attempt) and stamped by `took` AFTER it, so no take
    /// call's line or column moves (its `#[track_caller]` Location is in every x86 image). It holds no lock: it is declared
    /// before the take's guard (or dropped after it), so its `Drop` (the census keep, `WORST` taken masked) always runs with
    /// MOUNT released. The site is where it opened (`#[track_caller]`: the attempt's is `with_unafs`'s caller, as before).
    /// Never on the overflow path (`lockowner_release` :2881: COUNTED by `death`, F39UNAFSLOCKDEATHPATH B1131) nor `poison_leg`'s :4607 test peek.
    pub struct Take {
        site: &'static Location<'static>,
        f0: u64,
        t0: u64,
        /// The take (0 = not stamped: a lock take's span is all wait, a try that never took keeps nothing).
        took: core::cell::Cell<u64>,
        /// The release, stamped by `Release` (0 = the hold runs to the drop).
        rel: core::cell::Cell<u64>,
        try_: bool,
    }

    impl Take {
        /// A lock take opened now.
        #[track_caller]
        #[inline(always)]
        pub fn open() -> Self {
            Self::open_at(crate::hidstall::now_us())
        }

        /// :900 fold — the attempt, opened at HIDSTALL's `t_mask`.
        #[track_caller]
        #[inline(always)]
        pub fn open_at(t0: u64) -> Self {
            Take { site: Location::caller(), f0: tx_io().0, t0, took: core::cell::Cell::new(0), rel: core::cell::Cell::new(0), try_: false }
        }

        /// An expression-only take (:639, :1017: no statement after the take on its line): the take is stamped at open when
        /// `m` is free (it cannot wait), else unstamped, so a peek's span is all wait when MOUNT was busy.
        #[track_caller]
        #[inline(always)]
        pub fn peek<T: ?Sized>(m: &Mutex<T>) -> Self {
            let t = Self::open();
            if !m.is_locked() {
                t.took.set(t.t0);
            }
            t
        }

        /// A `try_lock` take: kept only when `took` stamped it (a failed try never held).
        #[track_caller]
        #[inline(always)]
        pub fn try_open() -> Self {
            let mut t = Self::open();
            t.try_ = true;
            t
        }

        /// Right after the take.
        #[inline(always)]
        pub fn took(&self) {
            self.took.set(crate::hidstall::now_us());
        }

        /// :793 fold — the release stamp by drop order (B1120): declared BEFORE :794's guard, it drops right after the unlock.
        #[inline(always)]
        pub fn release(&self) -> Release<'_> {
            Release(&self.rel)
        }
    }

    impl Drop for Take {
        #[inline(always)]
        fn drop(&mut self) {
            let took = self.took.get();
            if self.try_ && took == 0 {
                return;
            }
            TAKES.fetch_add(1, Ordering::Relaxed);
            close_at(self.site, self.f0, self.t0, took, self.rel.get());
        }
    }

    /// F39UNAFSHOLDRELEASE (B1120): the MOUNT release stamp, a `Take`'s (F39UNAFSLOCKONE re-typed it onto the Take's cell).
    /// `with_unafs_attempt` (:793) declares it BEFORE :794's guard, so it drops right AFTER the guard unlocks MOUNT (reverse
    /// declaration order, early returns included) and before `attempt_span`'s exit: the hold ends at the release.
    pub struct Release<'a>(&'a core::cell::Cell<u64>);

    impl Drop for Release<'_> {
        #[inline(always)]
        fn drop(&mut self) {
            self.0.set(crate::hidstall::now_us());
        }
    }

    /// Every MOUNT take closed through a `Take` since boot.
    pub fn takes() -> u64 {
        TAKES.load(Ordering::Relaxed)
    }

    /// :2880 fold (F39UNAFSLOCKDEATHPATH, B1131) — the overflow path reached its MOUNT take (relaxed, no lock, no frame).
    #[inline(always)]
    pub fn death() {
        DEATHS.fetch_add(1, Ordering::Relaxed);
    }

    /// The overflow path's MOUNT takes since boot.
    pub fn deaths() -> u64 {
        DEATHS.load(Ordering::Relaxed)
    }

    /// A `Take` closed (opened at `t0_us` with `f0` fills, MOUNT taken at `took_us`, 0 = never taken), MOUNT released. Over
    /// `OVER_US` it is counted and, when among the worst, kept with its site, task, fills and its wait / hold split
    /// (F39UNAFSTRUESPAN: no take, i.e. the RENDERWEDGE Busy return, is all wait). F39UNAFSHOLDRELEASE (B1120): the hold runs
    /// from the take to the release (`rel_us`, the `Release` stamp); wait + hold <= span, the rest the release epilogue. No
    /// release stamp: the hold runs to the drop.
    #[inline(always)]
    fn close_at(site: &'static Location<'static>, f0: u64, t0_us: u64, took_us: u64, rel_us: u64) {
        let us = crate::hidstall::now_us().saturating_sub(t0_us);
        if us <= OVER_US {
            return;
        }
        let wait = if took_us == 0 { us } else { took_us.saturating_sub(t0_us).min(us) };
        let hold = if took_us != 0 && rel_us >= took_us { rel_us.saturating_sub(took_us).min(us - wait) } else { us - wait };
        keep(site, tx_io().0.wrapping_sub(f0), us, wait, hold);
    }

    #[inline(never)]
    fn keep(site: &'static Location<'static>, fills: u64, us: u64, wait: u64, hold: u64) {
        OVER_N.fetch_add(1, Ordering::Relaxed);
        let h = Hold {
            site: Some(site),
            tid: crate::arch::sched::current_id().unwrap_or(0),
            fills: fills.min(u32::MAX as u64) as u32,
            span_us: us.min(u32::MAX as u64) as u32,
            wait_us: wait.min(u32::MAX as u64) as u32,
            hold_us: hold.min(u32::MAX as u64) as u32,
        };
        crate::arch::without_interrupts(|| {
            let mut w = WORST.lock();
            let mut ix = 0usize;
            for (i, s) in w.iter().enumerate() {
                if s.site.is_none() {
                    ix = i;
                    break;
                }
                if s.span_us < w[ix].span_us {
                    ix = i;
                }
            }
            if w[ix].site.is_none() || w[ix].span_us < h.span_us {
                w[ix] = h;
            }
        });
    }

    /// `rawrote::narrow` fold — one window dropped by a narrowed sync.
    #[inline(always)]
    pub fn ra_drop() {
        RA_DROPPED.fetch_add(1, Ordering::Relaxed);
    }

    /// `rawrote::narrow` fold — a sync ended: narrowed over `slots` RESIDENT windows (`ok`), else the caller drops every window.
    #[inline(always)]
    pub fn ra_synced(ok: bool, slots: usize) {
        RA_SYNCS.fetch_add(1, Ordering::Relaxed);
        if ok {
            RA_SLOTS.fetch_add(slots as u64, Ordering::Relaxed);
        } else {
            RA_FULL.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// `rawrote::warm_serve` fold — one block read answered from a commit's own written bytes.
    #[inline(always)]
    pub fn warm_hit() {
        WARM_HITS.fetch_add(1, Ordering::Relaxed);
        WARM_TOTAL.fetch_add(1, Ordering::Relaxed);
    }

    /// F39UNAFSEXECMEASURE (rmbp-ledger B1138): the `WARM` hits for `execread::PlanHold` (a relaxed load, never a swap).
    /// F39UNAFSWARMSINCEBOOT (B1143): since boot (`WARM_TOTAL`, the shape of `tx_io().0`); the ra line keeps the per-census count.
    pub fn warm_hits() -> u64 {
        WARM_TOTAL.load(Ordering::Relaxed)
    }

    /// hidstall.rs:439 fold — the desktop's minute roll.
    pub fn minute() {
        say("minute");
    }

    /// Print and reset the census: `[unafslock] holds …` (the kept holds, worst first) then `[unafslock] ra …`. The table is
    /// copied and cleared under its lock; the lines are built and printed outside it.
    pub fn say(why: &str) {
        let mut t = crate::arch::without_interrupts(|| core::mem::replace(&mut *WORST.lock(), [EMPTY; WORST_MAX]));
        t.sort_unstable_by(|a, b| b.span_us.cmp(&a.span_us));
        let kept = t.iter().filter(|h| h.site.is_some()).count();
        let n = OVER_N.swap(0, Ordering::Relaxed);
        let mut line = String::new();
        let _ = write!(line, "[unafslock] holds why={} over_us={} n={} kept={} worst_us={} takes={} deaths={}", why, OVER_US, n, kept, t[0].span_us, takes(), deaths());
        for h in t.iter() {
            let Some(site) = h.site else { continue };
            let file = site.file().rsplit('/').next().unwrap_or(site.file());
            let _ = write!(line, " · {}:{} tid=", file, site.line());
            let _ = if h.tid == 0 { write!(line, "-") } else { write!(line, "{}", h.tid) };
            let _ = write!(line, " fills={} span_us={} wait_us={} hold_us={}", h.fills, h.span_us, h.wait_us, h.hold_us);
        }
        serial_println!("{}", line);
        let syncs = RA_SYNCS.swap(0, Ordering::Relaxed);
        let slots = RA_SLOTS.swap(0, Ordering::Relaxed);
        let dropped = RA_DROPPED.swap(0, Ordering::Relaxed);
        let full = RA_FULL.swap(0, Ordering::Relaxed);
        let warm = WARM_HITS.swap(0, Ordering::Relaxed);
        serial_println!(
            "[unafslock] ra why={} syncs={} kept={} dropped={} full={} warm={}",
            why, syncs, slots.saturating_sub(dropped), dropped, full, warm
        );
    }

    // ── F39UNAFSWARMSINCEBOOT (rmbp-ledger B1143): `tests unafslock`'s death leg — UNAFS-LOCK-DEATHPATH's witness. A 16 KiB
    // `unafslock-death` task recurses into its guard page (`stackguard::scratch_deep`) INSIDE a `with_unafs` closure, so it
    // dies holding MOUNT with its `lockowner::own(UNAFS)` recorded: `overflow_exit` -> `sync::release_task` ->
    // `lockowner::release_dead` -> `lockowner_release` (:2880 `death()`). A REAL death, no stand-in call. The mount it took
    // is leaked and poisoned and re-bound by the next `with_unafs` (STACKGUARD3 / POISON2, as `poison_leg` pays). Its
    // attempt's `Take` never drops (the dead attempt is not in `takes=`). Runs after the `:: UNAFSLOCK:` verdict. ──

    /// The death task's stack (sync.rs `GUARD_STACK`'s figure).
    const DEATH_STACK: usize = 16 * 1024;
    static DEATH_TOOK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static DEATH_RET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    /// `unafslock-death`: take MOUNT through `with_unafs`, then the guard leg's recursion inside the hold.
    fn death_task(_: usize) {
        let r = with_unafs(|_| {
            DEATH_TOOK.store(true, Ordering::Release);
            crate::arch::stackguard::scratch_deep(0)
        });
        DEATH_RET.store(true, Ordering::Release);
        serial_println!("[unafslock] death task returned ok={} (the guard did not fire)", r.is_ok());
    }

    /// `splitread::selftest` :3357 fold — the death leg: `[unafslock] death probe=<word> deaths=<d0>-><d1> rebind=<0|1>`,
    /// then the census (`say("death")`: its holds line carries `deaths=`).
    pub fn death_leg() {
        if crate::arch::sched::current_id().is_none() || crate::arch::irqs_masked() {
            serial_println!("[unafslock] death probe=skip(no-task) deaths={}", deaths());
            return;
        }
        DEATH_TOOK.store(false, Ordering::Release);
        DEATH_RET.store(false, Ordering::Release);
        let d0 = deaths();
        crate::arch::sched::spawn_stack("unafslock-death", death_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, DEATH_STACK);
        let t0 = crate::arch::ms();
        while deaths() <= d0 && !DEATH_RET.load(Ordering::Acquire) && crate::arch::ms().saturating_sub(t0) <= 1000 {
            crate::arch::sched::sleep_ms(1);
        }
        let d1 = deaths();
        let word = if d1 > d0 {
            "ok"
        } else if DEATH_RET.load(Ordering::Acquire) {
            "returned"
        } else if DEATH_TOOK.load(Ordering::Acquire) {
            "not-counted"
        } else {
            "no-task"
        };
        let rebind = with_unafs(|_| ()).is_ok();
        serial_println!("[unafslock] death probe={} deaths={}->{} rebind={}", word, d0, d1, rebind as u8);
        say("death");
    }
}

// ── F39UNAFSLOCKDEATHPATH (rmbp-ledger B1131, BP-storage-8) — the exec read's card timing. UNAFS-READ-AHEAD measured: the
// exec loader needs the WHOLE image before its first map (`validate_elf` checks every PT_LOAD file range against the image
// length before a slot exists; `map_image_into_slot` allocates the slot last, "no fallible step may follow", then copies
// each segment from one contiguous slice), so a streamed read would put a fallible step after the slot. Built instead: the
// line that sizes what streaming could overlap. `splitread::read_extents` (three LINE-NEUTRAL folds) stamps each run as it
// lands, MOUNT released; an exec image's whole-file read (offset 0, ELF magic, two runs or more) prints
// `[unafs] exec read runs=<n> bytes=<n> first_us=<n> last_us=<n>` (from the read's start). Owed: UNAFS-EXEC-STREAM.
// F39UNAFSEXECMEASURE (rmbp-ledger B1138): the line gains `runs_us=<a,b,...>` (the FIRST eight runs' landing offsets, us from
// the read's start: the head of the read, where the gap between runs shows card or split) and the plan hold's
// `fills=<n> warm=<n>` (`PlanHold`: `tx_io().0` and `lockcensus::warm_hits()`, the two counters the census lines print,
// snapshotted inside `try_split`'s plan hold at :3107 and closed to deltas at :3115; it rides `Plan` into :3149). No new
// counter, no static, no lock: a census `say` inside the hold swaps `WARM_HITS` to 0, so `warm=` can only undercount.
// F39UNAFSWARMSINCEBOOT (rmbp-ledger B1143): `warm_hits()` now reads `WARM_TOTAL` (since boot, beside the per-census
// `WARM_HITS`), so `warm=` is exact across a census, as `fills=` already was (`TX_FILLS` is never reset).
// Owed: UNAFS-EXEC-STREAM, UNAFS-WARM-SIZE (the bench sizes WARM from `warm=` beside `fills=`).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
/// CHARTER: fs-core — the split data road's per-run landing stamps for an exec image read (a stack local, no lock, no static).
pub mod execread {
    use core::fmt::Write as _;

    /// Landing offsets kept per read (the first ones).
    const AT_MAX: usize = 8;

    /// F39UNAFSEXECMEASURE (B1138): the plan hold's window fills and `WARM` hits. `open` snapshots the two existing
    /// counters inside the hold; `close` returns the deltas (relaxed loads, no lock).
    #[derive(Clone, Copy)]
    pub struct PlanHold {
        fills: u64,
        warm: u64,
    }

    impl PlanHold {
        /// :3107 fold — inside the plan hold, right after its `h0`.
        #[inline(always)]
        pub fn open() -> Self {
            PlanHold { fills: super::tx_io().0, warm: super::lockcensus::warm_hits() }
        }

        /// :3115 fold — the hold's plan is built: the deltas since `open` (both since-boot totals: F39UNAFSWARMSINCEBOOT B1143).
        #[inline(always)]
        pub fn close(&self) -> Self {
            PlanHold {
                fills: super::tx_io().0.wrapping_sub(self.fills),
                warm: super::lockcensus::warm_hits().wrapping_sub(self.warm),
            }
        }
    }

    /// One `read_extents` call's runs: the start, the runs landed, the first and the last landing (us from the start),
    /// the first `AT_MAX` landings, and the plan hold that planned it.
    pub struct Runs {
        t0: u64,
        n: u32,
        first_us: u64,
        last_us: u64,
        at: [u32; AT_MAX],
        hold: PlanHold,
    }

    impl Runs {
        /// :3149 fold — the read starts (`hold` = the plan hold's deltas, F39UNAFSEXECMEASURE).
        #[inline(always)]
        pub fn start(hold: PlanHold) -> Self {
            Runs { t0: crate::hidstall::now_us(), n: 0, first_us: 0, last_us: 0, at: [0; AT_MAX], hold }
        }

        /// :3197 fold — one run landed (its `read_run` returned true).
        #[inline(always)]
        pub fn landed(&mut self) {
            let t = crate::hidstall::now_us().saturating_sub(self.t0);
            if self.n == 0 {
                self.first_us = t;
            }
            if (self.n as usize) < AT_MAX {
                self.at[self.n as usize] = t.min(u32::MAX as u64) as u32;
            }
            self.last_us = t;
            self.n = self.n.saturating_add(1);
        }

        /// :3205 fold — every run landed: an exec image's whole-file read prints its line. The split try's check runs
        /// after this, so a try that turns out stale prints too (the timing is the card's either way; `stale` is not known here).
        #[inline(always)]
        pub fn done(&self, offset: u64, out: &[u8]) {
            if offset == 0 && self.n >= 2 && matches!(type_core::sniff_magic(out), Some(type_core::UNAOS_ELF | type_core::LINUX_ELF)) { // GATE-ARCH (SR9821): the ELF test is type_core's sniff, not a second magic
                say(self, out.len());
            }
        }
    }

    /// The line, built outside every lock (MOUNT is released in `read_extents`).
    #[inline(never)]
    fn say(r: &Runs, bytes: usize) {
        let mut at = alloc::string::String::new();
        for (i, us) in r.at.iter().take((r.n as usize).min(AT_MAX)).enumerate() {
            let _ = if i == 0 { write!(at, "{}", us) } else { write!(at, ",{}", us) };
        }
        serial_println!(
            "[unafs] exec read runs={} bytes={} first_us={} last_us={} runs_us={} fills={} warm={}",
            r.n, bytes, r.first_us, r.last_us, at, r.hold.fills, r.hold.warm
        );
    }
}

// =====================================================================================================================
// PATHAUTH3 R1b (LEDGER SR10269) — the effective row: the object's own `owner` row, else its nearest ancestor's. Every
// evaluator (read_authz, native_write_authz, rootacl's system test) asks this ONE walk; the pure decision is
// `pathauth_core::nearest_row`. The ROW is the unit: owner and grants come from the one inode that holds the row.
// =====================================================================================================================

/// What governs an object: the inode that holds the nearest `owner` row, no row anywhere (public), or doubt.
pub enum EffRow {
    Row(::unafs::inode::Inode),
    None,
    Doubt,
}

impl EffRow {
    /// The governing `owner` row's text (`""` for a row that is not a string: nobody's).
    pub fn owner(&self) -> Option<String> {
        match self {
            EffRow::Row(i) => Some(match i.attributes.get("owner") {
                Some(AttributeValue::String(s)) => s.clone(),
                _ => String::new(),
            }),
            _ => None,
        }
    }
    /// `principal`'s `grants:` rights on the holder (0 without one).
    pub fn rights(&self, principal: &str) -> u32 {
        match self {
            EffRow::Row(i) if is_sealed(i) => 0, // HELDHOME (SR10305): nobody holds a right on a set-aside home
            EffRow::Row(i) => match i.attributes.get(&format!("grants:{}", principal)) {
                Some(AttributeValue::String(r)) => rights_from_native(r.as_bytes()),
                _ => 0,
            },
            _ => 0,
        }
    }
}

/// The holder cache (R1b decision 5): 64 entries, direct-mapped by object id, `(mount tag, id, holder id or 0 for
/// no row, root generation)`. Used and filled only when `pathauth_core::cache_use` says so (no staged change, the
/// same generation); a Doubt is never cached.
static ROWCACHE: Mutex<[(usize, u64, u64, u64); 64]> = Mutex::new([(0, 0, 0, 0); 64]);
/// Bumped at every mount of a kernel UnaFS volume: a cached holder never outlives the mount it was read on.
static MOUNT_EPOCH: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(1);

/// Note a new kernel UnaFS mount (the cache's epoch).
pub fn rowcache_new_mount() {
    MOUNT_EPOCH.fetch_add(1, Ordering::AcqRel);
}

fn rowcache_tag(fs: &KernelUnaFS) -> usize {
    (fs as *const KernelUnaFS as usize) ^ MOUNT_EPOCH.load(Ordering::Acquire).rotate_left(40)
}

/// The kernel's own "a split write is in flight" flag joins the crate's staged test.
fn rowcache_staged(fs: &KernelUnaFS) -> bool {
    fs.has_staged()
}

fn rowcache_get(fs: &KernelUnaFS, id: u64) -> Option<u64> {
    let (tag, rgen, staged) = (rowcache_tag(fs), fs.root_generation(), rowcache_staged(fs));
    let g = ROWCACHE.try_lock()?;
    let e = g[(id as usize) & 63];
    (e.0 == tag && e.1 == id && pathauth_core::cache_use(e.3, rgen, staged)).then_some(e.2)
}

fn rowcache_put(fs: &KernelUnaFS, id: u64, holder: u64) {
    let (tag, rgen, staged) = (rowcache_tag(fs), fs.root_generation(), rowcache_staged(fs));
    if !pathauth_core::cache_use(rgen, rgen, staged) {
        return; // never filled while staged
    }
    if let Some(mut g) = ROWCACHE.try_lock() {
        g[(id as usize) & 63] = (tag, id, holder, rgen);
    }
}

/// The effective row of `ino` (already read). `path` = the object's absolute path on the volume when the caller has
/// it: a pre-v6 object (no parent id) is walked by path prefixes; without a path it is a Doubt.
/// HELDHOME (LEDGER SR10305): a set-aside home above the object decides first, whatever rows the object has or lacks.
pub fn effective_row(fs: &mut KernelUnaFS, ino: &::unafs::inode::Inode, path: Option<&str>) -> EffRow {
    match sealed_above(fs, ino, path) {
        Seal::Sealed(top) => EffRow::Row(top),
        Seal::Open => unsealed_row(fs, ino, path),
        Seal::Doubt => EffRow::Doubt,
    }
}

/// [`effective_row`] without the seal question: the object's own row, else its nearest ancestor's.
pub fn unsealed_row(fs: &mut KernelUnaFS, ino: &::unafs::inode::Inode, path: Option<&str>) -> EffRow {
    use ::unafs::superblock::ROOT_INODE_ID;
    if ino.attributes.contains_key("owner") {
        return EffRow::Row(ino.clone());
    }
    if let Some(h) = rowcache_get(fs, ino.id) {
        if h == 0 {
            return EffRow::None;
        }
        if let Ok(i) = fs.read_inode(h) {
            if i.attributes.contains_key("owner") {
                return EffRow::Row(i);
            }
        }
    }
    // The levels above the object: by parent id (v6), else by the path's prefixes (pre-v6).
    enum Next {
        Parent(u64),
        Prefix(usize),
        End,
        NoWay,
    }
    let after = |i: &::unafs::inode::Inode, by_path: bool| -> Next {
        if i.id == ROOT_INODE_ID {
            Next::End
        } else if i.parent != 0 && !by_path {
            Next::Parent(i.parent)
        } else if path.is_some() {
            Next::Prefix(0)
        } else {
            Next::NoWay
        }
    };
    let prefixes: Vec<String> = match path {
        Some(p) => {
            let mut v = Vec::new();
            let mut t = p.trim_end_matches('/');
            while let Some(i) = t.rfind('/') {
                t = &t[..i];
                v.push(String::from(if t.is_empty() { "/" } else { t }));
                if t.is_empty() {
                    break;
                }
            }
            v
        }
        None => Vec::new(),
    };
    let mut next = after(ino, false);
    let mut by_path = matches!(next, Next::Prefix(_));
    let mut seen: Vec<u64> = alloc::vec![ino.id];
    let mut held: Option<::unafs::inode::Inode> = None;
    let mut first = true;
    let verdict = {
        let levels = core::iter::from_fn(|| {
            if first {
                first = false;
                return Some(Ok(false)); // level 0: the object, row-less (tested above)
            }
            let read = match next {
                Next::End => return None,
                Next::NoWay => return Some(Err(())),
                Next::Parent(id) => {
                    if seen.contains(&id) {
                        return Some(Err(())); // a cycle
                    }
                    fs.read_inode(id).map_err(|_| ())
                }
                Next::Prefix(k) => {
                    let Some(pp) = prefixes.get(k) else { return None };
                    let r = fs.resolve_path(pp).map_err(|_| ()).and_then(|id| fs.read_inode(id).map_err(|_| ()));
                    next = if pp == "/" { Next::End } else { Next::Prefix(k + 1) };
                    r
                }
            };
            let Ok(i) = read else { return Some(Err(())) };
            seen.push(i.id);
            if !by_path {
                next = after(&i, false);
                by_path = matches!(next, Next::Prefix(_));
                if by_path {
                    // a pre-v6 ancestor: continue by path from the prefix of that same depth
                    let depth = seen.len() - 1;
                    next = Next::Prefix(depth);
                }
            }
            let has = i.attributes.contains_key("owner");
            if has {
                held = Some(i);
            }
            Some(Ok(has))
        });
        pathauth_core::nearest_row(levels, pathauth_core::WALK_MAX)
    };
    match (verdict, held) {
        (pathauth_core::Eff::Row(_), Some(h)) => {
            rowcache_put(fs, ino.id, h.id);
            EffRow::Row(h)
        }
        (pathauth_core::Eff::None, _) => {
            rowcache_put(fs, ino.id, 0);
            EffRow::None
        }
        _ => EffRow::Doubt,
    }
}

/// PATHAUTH3 R1b (SR10269): [`read_authz`] with the object's path (a pre-v6 object is walked by path).
pub fn read_authz_at(fs: &mut KernelUnaFS, live_id: u64, principal: &str, path: Option<&str>) -> ReadAuthz {
    let ino = match fs.read_inode(live_id) {
        Ok(i) => i,
        Err(_) => return ReadAuthz::DenyNoLiveObject,
    };
    if principal == KERNEL_PRINCIPAL {
        return ReadAuthz::Permit;
    }
    read_verdict(fs, &ino, principal, path)
}

/// The read rule over the effective row: no row anywhere → public; a public row (`system`, `machine`, `scratch`) →
/// everyone; the row's owner; a `grants:` row ON THE HOLDER carrying READ; else denied. A Doubt is denied.
fn read_verdict(fs: &mut KernelUnaFS, ino: &::unafs::inode::Inode, principal: &str, path: Option<&str>) -> ReadAuthz {
    let eff = effective_row(fs, ino, path);
    if let EffRow::Doubt = eff {
        serial_println!("[pathauth] read refused id={} principal={} reason=doubt", ino.id, principal);  // review dfa26850e C4c: silent here (a stat, a listing and a search ask this rule too); the opening doors say it (`vfs::native_say_doubt`)
        return ReadAuthz::DenyAcl;
    }
    let owner = eff.owner();
    if pathauth_core::owner_reads_public(owner.as_deref()) || owner.as_deref() == Some(principal) {
        return ReadAuthz::Permit;
    }
    if eff.rights(principal) & RIGHT_READ != 0 {
        return ReadAuthz::Permit;
    }
    ReadAuthz::DenyAcl
}

// ── FIXTURESAFE (LEDGER SR10275) — TAIL-APPENDED ─────────────────────────────────────────────────────────────────────
// The boot battery's UnaFS fixtures (K4-write, K8a-cow, K8b-snap, K8c-snapread, F2-mutations; `witness` builds, which
// the Pi image line arms) work in the ROOT of the mounted volume — the person's card. They used to unlink their scratch
// names first, and K8b/K8c dropped EVERY snapshot on the volume to start clean. Now a fixture runs only when none of
// its names is in the root (and, for the snapshot legs, the volume holds no snapshot); otherwise it SKIPs and the
// volume is not touched. Every unlink and snapshot drop that remains is of something this run made.

/// The first of `names` already in the volume's root, or `snapshots` when `need_no_snapshots` and the volume holds any;
/// `None` = the fixture may run. An unreadable answer counts as taken (the fixture SKIPs).
fn fixture_root_taken(names: &[&str], need_no_snapshots: bool) -> Option<String> {
    let r = with_unafs(|fs| {
        for n in names {
            if !matches!(fs.resolve_path(&alloc::format!("/{}", n)), Err(::unafs::fs::FileSystemError::RootMissing)) { // a failed check is not "absent"
                return Some(String::from(*n));
            }
        }
        if need_no_snapshots && !fs.snapshot_index().map(|v| v.is_empty()).unwrap_or(false) {
            return Some(String::from("snapshots"));
        }
        None
    });
    match r {
        Ok(v) => v,
        Err(_) => Some(String::from("unreadable")),
    }
}

// ── PATHREADCOST (LEDGER SR10302) — "does this disk carry a UnaFS volume", with a failed read told from a "no". ──

/// `locate_unafs`'s view of a device: the same reads, counted, and whether one FAILED. `locate_unafs` skips a partition
/// whose superblock it cannot read, so without this a busy card and a card without UnaFS give the same answer.
struct Watched {
    dev: SdSectorDevice,
    failed: bool,
}

impl Watched {
    fn note(&mut self, sectors: usize, r: Result<(), SectorError>) -> Result<(), SectorError> {
        crate::fs::mountcache::probed(sectors as u64);
        self.failed |= matches!(r, Err(SectorError::Io(_)));
        r
    }
}

impl SectorDevice for Watched {
    fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        let r = self.dev.read_sector(lba, buf);
        self.note(1, r)
    }
    fn read_sectors(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        let r = self.dev.read_sectors(lba, buf);
        self.note(buf.len() / 512, r)
    }
    fn write_sector(&mut self, _lba: u64, _buf: &[u8]) -> Result<(), SectorError> {
        Err(SectorError::Io(String::from("read-only view")))
    }
    fn sector_count(&self) -> u64 {
        self.dev.sector_count()
    }
}

/// [`locate_on`]'s yes or no for the mount table; `None` = the disk did not answer (busy, or a failed read), which says
/// nothing about a volume on it (SR10299). A "no" that a failed read may have caused, and a `None`, are also declared to
/// `fs::mountcache`, so the table built from it is not held and the next ask reads the disk again.
pub fn carries_volume(handle: block::BlockHandle) -> Option<bool> {
    #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
    if handle == block::BlockHandle::Nvme && block::nvme_sector_shift().unwrap_or(0) > 0 {
        let r = locate_on(handle);
        if r.is_err() {
            crate::fs::mountcache::changed();
        }
        return match r {
            Ok(_) => Some(true),
            Err(MountError::Busy | MountError::Part(::unafs::adapter::PartError::Device(_))) => None,
            Err(_) => Some(false),
        };
    }
    let dev = match SdSectorDevice::open_on(handle) {
        Ok(d) => d,
        Err(e) => {
            crate::fs::mountcache::changed();
            return if matches!(e, MountError::Busy) { None } else { Some(false) };
        }
    };
    let mut w = Watched { dev, failed: false };
    let yes = matches!(locate_unafs(&mut w), Ok(Some(_)));
    if !yes && w.failed {
        crate::fs::mountcache::changed();
        return None; // SR10299: the disk did not answer, which says nothing about a volume on it
    }
    Some(yes)
}

/// SAVEBOUND (SR10860): the root's disk is being reset, and this call waits for that before it takes anything, once for each save.
/// `true`: it waited: ask again. Not while the commit ticket is this task's: others would wait for it.
#[inline(never)]
fn reset_waited() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use crate::drivers::diskcmd;
        #[cfg(feature = "wc")]
        if crate::arch::sched::current_id().is_some_and(|t| splitwrite::TICKET.load(Ordering::Acquire) == t) {
            return false;
        }
        return match crate::arch::without_interrupts(|| *LAST_BOUND.lock()) {
            #[cfg(feature = "ahci")]
            Some(block::BlockHandle::Ahci { port }) => diskcmd::reset_waited(diskcmd::health(port as usize), || crate::drivers::ahci::dongle::reset_turn(port)),
            #[cfg(feature = "nvme")]
            Some(block::BlockHandle::Nvme) => diskcmd::reset_waited(diskcmd::health(diskcmd::NVME), crate::drivers::nvme::reset_turn),
            _ => false,
        };
    }
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// A look at the mount, or at its absence. `None`: this is the task that draws, and the mount stayed held for its bound. Nobody
/// spins on it here with interrupts masked that came in without.
fn mount_look<R>(f: impl Fn(Option<&BoundMount>) -> R) -> Option<R> {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        let turn = crate::video::renderwedge::Turn::new();
        loop {
            if !turn.wait(&MOUNT, crate::video::renderwedge::W_UNAFS) && crate::drivers::diskcmd::on_render() {
                return None;
            }
            if let Some(r) = crate::arch::without_interrupts(|| MOUNT.try_lock().map(|g| f(g.as_ref()))) {
                return Some(r);
            }
        }
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    Some(crate::arch::without_interrupts(|| f(MOUNT.lock().as_ref())))
}

/// The live mount's handle and the commit generation it holds in RAM (`fs::mountcache::root_here`), `Some(None)` when
/// there is none; `None` when the mount is contended and could not be looked at.
pub fn live_generation() -> Option<Option<(block::BlockHandle, u64)>> {
    mount_look(|b| b.map(|b| (b.handle, b.fs.root_generation())))
}

/// The commit generation on the disk behind `handle`, read beside any mount; `None` when it carries no UnaFS volume.
pub fn disk_generation(handle: block::BlockHandle) -> Result<Option<u64>, MountError> {
    let span = match locate_on(handle) {
        Ok(span) => span,
        Err(MountError::NoVolume) => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut dev = BlockAdapter::for_partition(SdSectorDevice::open_on(handle)?, &span);
    ::unafs::root::read_active(&mut dev).map(|r| r.map(|(root, _)| root.generation)).map_err(|_| MountError::Busy)
}

/// The live mount's handle and the USB disk it was opened on (`fs::mountcache`), `Some(None)` when there is none; `None`
/// when the mount is contended and could not be looked at.
pub fn live_disk() -> Option<Option<(block::BlockHandle, Option<crate::fs::mountcache::DiskId>)>> {
    mount_look(|b| b.map(|b| (b.handle, b.fs.device().sector_device().disk)))
}

// =====================================================================================================================
// HELDHOME (LEDGER SR10305) — the seal of a set-aside home. Its top folder's owner row is `pathauth_core::SEALED_OWNER`
// and it governs everything below it: the climb goes on past an object's own row, up to the volume's root.
// =====================================================================================================================

enum Seal {
    Sealed(::unafs::inode::Inode),
    Open,
    Doubt,
}

fn is_sealed(i: &::unafs::inode::Inode) -> bool {
    matches!(i.attributes.get("owner"), Some(AttributeValue::String(s)) if s == pathauth_core::SEALED_OWNER)
}

/// For a DIRECTORY id: the sealed folder at or above it (0 = none). The same tag, generation and staged rules as
/// [`ROWCACHE`], so every committed change empties it.
static SEALCACHE: Mutex<[(usize, u64, u64, u64); 64]> = Mutex::new([(0, 0, 0, 0); 64]);

fn sealcache_get(fs: &KernelUnaFS, id: u64) -> Option<u64> {
    let (tag, rgen, staged) = (rowcache_tag(fs), fs.root_generation(), rowcache_staged(fs));
    let g = SEALCACHE.try_lock()?;
    let e = g[(id as usize) & 63];
    (e.0 == tag && e.1 == id && pathauth_core::cache_use(e.3, rgen, staged)).then_some(e.2)
}

fn sealcache_put(fs: &KernelUnaFS, id: u64, top: u64) {
    let (tag, rgen, staged) = (rowcache_tag(fs), fs.root_generation(), rowcache_staged(fs));
    if pathauth_core::cache_use(rgen, rgen, staged) {
        if let Some(mut g) = SEALCACHE.try_lock() {
            g[(id as usize) & 63] = (tag, id, top, rgen);
        }
    }
}

/// Is `ino` a set-aside home, or inside one? By parent ids; an object (or an ancestor) from before volume version 6 has
/// none and is asked by the path's prefixes. No path, an unreadable level, a cycle: a doubt.
fn sealed_above(fs: &mut KernelUnaFS, ino: &::unafs::inode::Inode, path: Option<&str>) -> Seal {
    use ::unafs::superblock::ROOT_INODE_ID;
    if is_sealed(ino) {
        return Seal::Sealed(ino.clone());
    }
    if ino.id == ROOT_INODE_ID {
        return Seal::Open;
    }
    let first = ino.parent;
    if first != 0 {
        match sealcache_get(fs, first) {
            Some(0) => return Seal::Open,
            Some(top) => {
                return match fs.read_inode(top) {
                    Ok(i) if is_sealed(&i) => Seal::Sealed(i),
                    _ => Seal::Doubt,
                }
            }
            None => {}
        }
        let mut id = first;
        for _ in 0..pathauth_core::SEAL_WALK_MAX {
            let Ok(i) = fs.read_inode(id) else { return Seal::Doubt };
            if is_sealed(&i) {
                sealcache_put(fs, first, i.id);
                return Seal::Sealed(i);
            }
            if i.id == ROOT_INODE_ID {
                sealcache_put(fs, first, 0);
                return Seal::Open;
            }
            if i.parent == 0 {
                return sealed_by_path(fs, path); // a pre-v6 ancestor
            }
            id = i.parent;
        }
        return Seal::Doubt;
    }
    sealed_by_path(fs, path)
}

fn sealed_by_path(fs: &mut KernelUnaFS, path: Option<&str>) -> Seal {
    let Some(p) = path else { return Seal::Doubt };
    let mut t = p.trim_end_matches('/');
    while let Some(i) = t.rfind('/') {
        t = &t[..i];
        let Ok(ino) = fs.resolve_path(if t.is_empty() { "/" } else { t }).map_err(|_| ()).and_then(|id| fs.read_inode(id).map_err(|_| ())) else { return Seal::Doubt };
        if is_sealed(&ino) {
            return Seal::Sealed(ino);
        }
    }
    Seal::Open
}

/// HELDHOME (SR10305, measure condition 4): change the attributes of the folder at `from` (`None` = remove the key) and
/// move it to `to` (when given) in ONE commit: a power cut leaves both undone or both done. Every `grants:` row of the
/// folder goes in the same commit. Any failure discards the staged change (`request_mount_discard`), so none of it can
/// land with a later commit. `from` and `to` are absolute on the native volume; `to` must be free.
pub fn relabel_move(from: &str, to: Option<&str>, kv: &[(String, Option<AttributeValue>)]) -> Result<(), &'static str> {
    fn split(p: &str) -> Option<(&str, &str)> {
        let (d, l) = p.rsplit_once('/')?;
        (!l.is_empty()).then_some((if d.is_empty() { "/" } else { d }, l))
    }
    batch_write(|fs| {
        let id = fs.resolve_path(from).map_err(|_| "no-such-folder")?;
        let mv = match to {
            None => None,
            Some(t) => {
                if fs.resolve_path(t).is_ok() {
                    return Err("exists");
                }
                let ((sd, sl), (dd, dl)) = split(from).zip(split(t)).ok_or("bad-path")?;
                let sp = fs.resolve_path(sd).map_err(|_| "no-such-folder")?;
                let dp = fs.resolve_path(dd).map_err(|_| "no-such-folder")?;
                Some((sp, String::from(sl), dp, String::from(dl)))
            }
        };
        let grants: Vec<String> = fs.read_inode(id).map_err(|_| "read")?.attributes.keys().filter(|k| k.starts_with("grants:")).cloned().collect();
        for k in &grants {
            fs.remove_attribute(id, k).map_err(|_| "write")?;
        }
        for (k, v) in kv {
            match v {
                Some(v) => fs.set_attribute(id, k.clone(), v.clone()).map_err(|_| "write")?,
                None if matches!(fs.get_attribute(id, k), Ok(None)) => {}
                None => fs.remove_attribute(id, k).map_err(|_| "write")?,
            }
        }
        if let Some((sp, sl, dp, dl)) = &mv {
            fs.rename(*sp, sl, *dp, dl).map_err(|_| "write")?;
        }
        Ok(())
    })
    .unwrap_or(Err("busy"))
}

/// HELDHOME (SR10305): run `f`'s writes as ONE commit. `None`: the volume did not take it (busy, or the commit failed) and
/// nothing of it landed. An `Err` from `f` discards what it staged. `f` may run more than once.
pub fn batch_write<R, E>(mut f: impl FnMut(&mut KernelUnaFS) -> Result<R, E>) -> Option<Result<R, E>> {
    with_unafs_write(|fs| {
        fs.set_autocommit(false);
        let r = f(fs);
        #[allow(unused_mut)]
        let mut landed = true;
        #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] // under `wc` the commit is `with_unafs_write`'s
        if r.is_ok() {
            landed = fs.commit().is_ok();
        }
        if r.is_err() || !landed {
            request_mount_discard();
        }
        fs.set_autocommit(true);
        landed.then_some(r)
    })
    .ok()
    .flatten()
}

// ── MASKEDBIND's fixture (LEDGER SR10299), both arches. A ring-3 probe calls SYS_STAT on `/` until the answer is not -EAGAIN,
// yielding between tries; a syscall runs masked, so its use of the mount is the case itself. Leg 1: a transaction is abandoned
// (a K9 discard) and the probe's first call must reload the mount in place: reloads up, no bind at all. Leg 2: `BIND_LIVE` is
// held, so no task can bind, and the mount is dropped: the probe must be REFUSED (judged by the counter: a Busy from
// contention is -11 too), and once `BIND_LIVE` is given back its retry must succeed with no bind of its own. ──

/// What the probe wrote so far: `done` = its last answer was not -EAGAIN, or it was told to stop.
#[cfg(any(target_arch = "x86_64", feature = "witness"))]
#[derive(Clone, Copy, Default)]
pub struct ProbeRead {
    pub done: bool,
    pub first: i64,
    pub tries: u64,
    pub last: i64,
}

/// The arch's half: start one probe, read its words, let it exit.
#[cfg(any(target_arch = "x86_64", feature = "witness"))]
pub trait MaskProbe {
    fn start() -> Option<Self>
    where
        Self: Sized;
    fn read(&self) -> ProbeRead;
    fn finish(self);
}

#[cfg(any(target_arch = "x86_64", feature = "witness"))]
fn probe_wait(secs: u64, mut done: impl FnMut() -> bool) -> bool {
    let t0 = now_ms();
    while !done() {
        if now_ms().saturating_sub(t0) > secs * 1000 {
            return false;
        }
        crate::arch::sched::yield_now();
    }
    true
}

/// Run both legs and print `:: MASKEDBIND: .. ::`. Called by a kernel task with interrupts on.
#[cfg(any(target_arch = "x86_64", feature = "witness"))]
#[inline(never)]
pub fn maskedbind_fixture<P: MaskProbe>() {
    if !matches!(with_unafs(|_| ()), Ok(())) {
        serial_println!(":: MASKEDBIND: no UnaFS volume bound -> SKIP ::");
        return;
    }
    // Leg 1: the abandoned transaction.
    let (reloads0, binds0) = (RELOADS.load(Ordering::Acquire), BINDS.load(Ordering::Acquire));
    let _ = with_unafs(|_| request_mount_discard());
    let Some(p) = P::start() else {
        serial_println!(":: MASKEDBIND: no address-space slot for the probe -> SKIP ::");
        return;
    };
    let answered = probe_wait(10, || p.read().done);
    let one = p.read();
    p.finish();
    let reloads = RELOADS.load(Ordering::Acquire).wrapping_sub(reloads0);
    let rebinds = BINDS.load(Ordering::Acquire).wrapping_sub(binds0);
    let discard = answered && one.first == 0 && one.last == 0 && reloads >= 1 && rebinds == 0;
    // Leg 2: the unbound mount.
    let held = probe_wait(5, || !BIND_LIVE.swap(true, Ordering::AcqRel));
    let refusals0 = REFUSALS.load(Ordering::Acquire);
    if held {
        force_remount();
    }
    let (mut two, mut refused) = (ProbeRead::default(), false);
    let p = if held { P::start() } else { None };
    if let Some(p) = p {
        refused = probe_wait(3, || REFUSALS.load(Ordering::Acquire) != refusals0);
        BIND_LIVE.store(false, Ordering::Release);
        probe_wait(10, || p.read().done);
        two = p.read();
        p.finish();
    } else if held {
        BIND_LIVE.store(false, Ordering::Release);
    }
    let masked = MASKED_BINDS.load(Ordering::Acquire);
    let pass = discard && refused && two.done && two.first == una_abi::EAGAIN && two.last == 0 && masked == 0;
    serial_println!(
        ":: MASKEDBIND: discard={} reloads={} rebinds={} unbound={} first={} tries={} final={} masked_binds={} -> {} ::",
        if discard { "ok" } else { "FAIL" }, reloads, rebinds,
        if refused { "refused" } else { "FAIL" }, two.first, two.tries, two.last, masked,
        if pass { "PASS" } else { "FAIL" }
    );
}

// ── BINDLIVEEARLYDEATH (SR10299): a bind task that never got to run. FILE-TAIL append. ──

/// The bind task that was asked for and has not begun: when (ms) in the high bits, its generation in the low 16; 0 = none
/// waits. The task takes it to 0 as its first act, under one mask with the publication of its id, so from then on its
/// death is `bind_release_dead`'s; a fixture that holds [`BIND_LIVE`] by hand sets nothing here and never expires.
static BIND_ASKED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn bind_asked(bgen: u64) -> u64 {
    now_ms() << 16 | (bgen & 0xffff)
}

/// Is a bind task out? One that has not begun within twice [`BIND_BOUND_MS`] is given up here: whoever takes
/// [`BIND_ASKED`] first, this caller or the late task, decides, so there are never two binds.
fn bind_live() -> bool {
    if !BIND_LIVE.load(Ordering::Acquire) {
        return false;
    }
    let asked = BIND_ASKED.load(Ordering::Acquire);
    if asked == 0 || now_ms().saturating_sub(asked >> 16) < 2 * BIND_BOUND_MS || BIND_ASKED.compare_exchange(asked, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return true;
    }
    BIND_LIVE.store(false, Ordering::Release);
    serial_println!("[unafs] bind task never began within {} ms -> given up, the next caller binds (SR10299)", 2 * BIND_BOUND_MS);
    false
}

/// The bind task's first act. `false`: it began too late and was given up; it must bind nothing.
fn bind_claim(bgen: u64) -> bool {
    crate::arch::without_interrupts(|| {
        let asked = BIND_ASKED.load(Ordering::Acquire);
        let mine = asked != 0 && asked & 0xffff == bgen & 0xffff && BIND_ASKED.compare_exchange(asked, 0, Ordering::AcqRel, Ordering::Acquire).is_ok();
        if mine {
            bind_live_own();
        }
        mine
    })
}

/// READSIDEFIX (SR10249): the last NVMe grant attempt that did not end in a grant (0 none yet, 1 busy, 2 keyed, 3 foreign —
/// incl. a layout this build cannot address, 4 damaged, 5 a read error).
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
static NVME_ANSWER: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn nvme_answer_note(a: wholefile_core::presence::Answer) {
    use wholefile_core::presence::Answer;
    NVME_ANSWER.store(match a { Answer::Busy => 1, Answer::Keyed => 2, Answer::Foreign => 3, Answer::Damaged => 4, _ => 5 }, Ordering::Release);
}

// =================================================================================================
// READSIDEFIX (LEDGER SR10249, F2) — TAIL-APPENDED: what the last bind saw, per handle.
//
// `bind_mount` answers ONE error (Global's, when the walk ran) — never the boot disk's when the boot disk is another
// handle. So each handle it tries leaves its own answer here (`bind_try`), reset at the start of each bind; the walk
// stopping at Global (busy, a device error, a refused volume) is `BIND_STOPPED`. `bootdisk::unafs_state` reads it when the
// boot disk carries a volume and the bind bound nothing: no extra mount, no second live instance, nothing per pass.
// =================================================================================================
static BIND_SEEN: crate::sync::Mutex<[Option<(block::BlockHandle, wholefile_core::presence::Answer)>; 8]> = crate::sync::Mutex::new([None; 8]);
static BIND_STOPPED: AtomicBool = AtomicBool::new(false);

fn bind_seen_reset() {
    crate::arch::without_interrupts(|| *BIND_SEEN.lock() = [None; 8]);
    BIND_STOPPED.store(false, Ordering::Relaxed);
}

fn bind_seen(h: block::BlockHandle, a: wholefile_core::presence::Answer) {
    crate::arch::without_interrupts(|| {
        let mut t = BIND_SEEN.lock();
        if let Some(slot) = t.iter_mut().find(|e| e.is_none() || matches!(e, Some((x, _)) if *x == h)) {
            *slot = Some((h, a));
        }
    });
}

/// READSIDEFIX (SR10249, D2): the answer the last bind recorded for `h` (`None`: `h` was not tried, or it bound).
pub fn bind_answer_of(h: block::BlockHandle) -> Option<wholefile_core::presence::Answer> {
    let seen = crate::arch::without_interrupts(|| *BIND_SEEN.lock());
    seen.iter().flatten().find(|(y, _)| *y == h).map(|(_, a)| *a)
}

/// READSIDEFIX (SR10249, D2): a root GRANT reader's answer once its grant is live — the BIND's own answer: bound on `h`
/// -> Read; else what the bind recorded for `h` (Foreign, Damaged, Failed, Keyed, Busy); nothing recorded yet -> Busy.
pub fn granted_answer(h: block::BlockHandle) -> wholefile_core::presence::Answer {
    if mount_bound_handle() == Some(h) {
        return wholefile_core::presence::Answer::Read;
    }
    match bind_answer_of(h) {
        Some(a) if wholefile_core::presence::is_absent(a) => wholefile_core::presence::Answer::Failed, // a granted volume answered "none": contradicts its grant
        Some(a) => a,
        None => wholefile_core::presence::Answer::Busy,
    }
}

/// `mount_on(h)`, its failure recorded for `h`.
fn bind_try(h: block::BlockHandle) -> Result<KernelUnaFS, MountError> {
    mount_on(h).map_err(|e| {
        bind_seen(h, answer_of(&e));
        e
    })
}

/// NOBODYUNAFSSTICK (SR10485, SR10490, SR10494): [`bind_try`], but until a person signs in only the disk of the root and the disk
/// of the accounts are opened: a mount may write (a queued reclaim). Another disk, the internal card reader's included,
/// answers "no volume", which [`disks_mark`] lets stand only until a disk is chosen or a person signs in. A SATA or NVMe disk that holds the root grant is this boot's
/// system and is asked before the walk.
fn bind_unheld(h: block::BlockHandle) -> Result<KernelUnaFS, MountError> {
    if crate::fs::sysdisk::may_bind(h) {
        return bind_try(h);
    }
    bind_shut(h)
}

/// `h` may not be opened now.
fn bind_shut(h: block::BlockHandle) -> Result<KernelUnaFS, MountError> {
    static SAID: crate::sync::Mutex<Option<block::BlockHandle>> = crate::sync::Mutex::new(None);
    if handle_info(h).is_some() && SAID.lock().replace(h) != Some(h) {
        serial_println!("[unafsbind] handle={} not opened: not the system's disk, nobody signed in (SR10490, SR10494) ::", handle_kind_name(h));
    }
    bind_seen(h, answer_of(&MountError::NoVolume));
    Err(MountError::NoVolume)
}

/// READSIDEFIX (SR10249): the boot disk `h` carries a UnaFS volume (`locate_on(h)` read it) and the bind bound nothing
/// (`bind` = `bind_now()`'s answer). Its own answer, and what stood in its way:
/// * the bind ran out busy -> Busy;
/// * `h` was tried -> its answer (an Absent here contradicts the volume just located: Failed);
/// * `h` is never bound lazily (a SATA / NVMe handle without a root grant) -> `Other::Policy`;
/// * the walk stopped at Global -> Busy if Global was busy, else `Other::Refused` (Global holds a volume this build refused);
/// * otherwise (an admitted handle untried, the walk at its end) cannot happen -> Failed.
pub fn boot_disk_unbound(h: block::BlockHandle, bind: &Result<(), MountError>) -> (wholefile_core::presence::Answer, wholefile_core::presence::Other) {
    use wholefile_core::presence::{Answer, Other};
    if matches!(bind, Err(MountError::Busy)) {
        return (Answer::Busy, Other::No);
    }
    let seen = crate::arch::without_interrupts(|| *BIND_SEEN.lock());
    let of = |x: block::BlockHandle| seen.iter().flatten().find(|(y, _)| *y == x).map(|(_, a)| *a);
    if let Some(a) = of(h) {
        return (if wholefile_core::presence::is_absent(a) { Answer::Failed } else { a }, Other::No);
    }
    if h != block::BlockHandle::Global && !bind_probe_admitted(h) {
        return (Answer::Read, Other::Policy);
    }
    if BIND_STOPPED.load(Ordering::Relaxed) {
        return match of(block::BlockHandle::Global) { Some(Answer::Busy) => (Answer::Busy, Other::No), g => (Answer::Read, Other::Refused(g.unwrap_or(Answer::Failed))) };
    }
    debug_assert!(false, "READSIDEFIX: an admitted boot handle was not tried and the bind walk ran to its end");
    (Answer::Failed, Other::No)
}

// =================================================================================================
// READSIDE3 (LEDGER SR10256) — TAIL-APPENDED: the device half of the key probe and of the NVMe root reader. The DECISION
// is `wholefile_core::seat` (`key_of`, `Seat::step`); these only ask the disks and report each answer.
// =================================================================================================

/// The key probe, per candidate in the bind's order (no fold here: `wholefile_core::seat::key_of` folds). Mounts nothing.
pub fn keyboot_cands() -> ([wholefile_core::seat::KeyCand; wholefile_core::seat::KEY_CANDS], [Option<block::BlockHandle>; wholefile_core::seat::KEY_CANDS]) {
    use wholefile_core::presence::Answer;
    use wholefile_core::seat::KeyCand;
    let mut c = [KeyCand::Absent; wholefile_core::seat::KEY_CANDS];
    let mut hs = [None; wholefile_core::seat::KEY_CANDS];
    for (i, h) in keyboot_candidates().into_iter().take(wholefile_core::seat::KEY_CANDS).enumerate() {
        hs[i] = Some(h);
        let span = match locate_on(h) {
            Ok(span) => span,
            Err(ref e) if store_absent(e) => continue,
            Err(ref e) => {
                c[i] = KeyCand::Undecided(answer_of(e));
                continue;
            }
        };
        let mut b = [0u8; 1024];
        let r = handle_read(h, span.base_lba, &mut b[..512]).and_then(|_| handle_read(h, span.base_lba + 1, &mut b[512..]));
        c[i] = match r {
            Err(block::BlockError::Busy) => KeyCand::Undecided(Answer::Busy),
            Err(_) => KeyCand::Undecided(Answer::Failed),
            Ok(_) => {
                if matches!(::unafs::KeySlot::parse(&b), Ok(None)) {
                    KeyCand::Unkeyed
                } else {
                    KeyCand::Keyed
                }
            }
        };
    }
    (c, hs)
}

/// READSIDE3: the unlock form opens candidate `h` (the machine chose it): the handle the unlock binds.
pub fn keyboot_take(h: block::BlockHandle) {
    kb_masked(|| *KB_HANDLE.lock() = Some(h));
    KB_KEYED.set(1);
}

/// READSIDE3 (review3 finding 2/3c): the NVMe root reader, asked AFRESH: the grant re-asked; with the grant live and the
/// shared mount not on the namespace, the bind attempted THIS pass; then the bind's own answer. `None` = could not be
/// asked this pass (never a guessed busy).
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
pub fn nvme_reader_answer() -> Option<wholefile_core::presence::Answer> {
    use wholefile_core::presence::Answer;
    if ensure_nvme_root_grant() {
        if mount_bound_handle() != Some(block::BlockHandle::Nvme) {
            let _ = bind_root_on(block::BlockHandle::Nvme);
        }
        return granted_answer_opt(block::BlockHandle::Nvme);
    }
    if NVME_ROOT_NONE.is() || cfg!(feature = "root-prefer-sdhc") {
        return Some(Answer::NoVolume);
    }
    if block::nvme_info().is_none() {
        return Some(if crate::drivers::nvme::DECLINED.load(Ordering::Acquire) { Answer::NotStarted } else { Answer::NoDevice });
    }
    match NVME_ANSWER.load(Ordering::Acquire) {
        1 => Some(Answer::Busy),
        2 => Some(Answer::Keyed),
        3 => Some(Answer::Foreign),
        4 => Some(Answer::Damaged),
        5 => Some(Answer::Failed),
        _ => None, // nothing recorded by the grant just asked: not asked, never "busy" (review3 3c)
    }
}

/// READSIDE3: `granted_answer`, with "nothing recorded" as not-asked.
#[cfg(all(target_arch = "x86_64", any(feature = "ahciroot", feature = "nvme")))]
pub fn granted_answer_opt(h: block::BlockHandle) -> Option<wholefile_core::presence::Answer> {
    if mount_bound_handle() == Some(h) {
        return Some(wholefile_core::presence::Answer::Read);
    }
    match bind_answer_of(h) {
        Some(a) if wholefile_core::presence::is_absent(a) => Some(wholefile_core::presence::Answer::Failed),
        Some(a) => Some(a),
        None => None,
    }
}

/// The SATA root reader's answer, asked here so that the accounts store names no installer module.
#[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
pub fn ahci_reader_answer() -> Option<wholefile_core::presence::Answer> {
    crate::install::ahciroot::reader_answer()
}

/// READSIDE3 (review3 finding 4): the bound native root mounts read-only in this build (a newer ROCOMPAT volume).
pub fn root_read_only() -> bool {
    with_unafs_read(|fs| fs.read_only()).unwrap_or(false)
}

// =================================================================================================
// QUARRYPRINCIPAL C2 (LEDGER SR10298) — a file's kept versions, asked AS a principal. The volume is resolved once; the
// object is found, asked and used in ONE hold, so what was authorized is what is read or restored. TAIL-APPENDED.
// =================================================================================================

/// Why a restore did not happen.
pub enum RestoreErr {
    /// The volume, the name or the ACL.
    Vfs(crate::fs::vfs::VfsError),
    /// No kept version carries that stamp (any more).
    Gone,
    /// The file system's own refusal.
    Fs(FileSystemError),
}

impl From<crate::fs::vfs::VfsError> for RestoreErr {
    fn from(e: crate::fs::vfs::VfsError) -> Self {
        RestoreErr::Vfs(e)
    }
}

/// The native volume's own path of the mount-table path `path`; `Unsupported` on a volume that keeps no versions.
fn versions_abs(mt: &crate::fs::vfs::MountTable, path: &str) -> Result<String, crate::fs::vfs::VfsError> {
    let (b, rel) = mt.resolve(path)?;
    if b.volume_name() != "native" {
        return Err(crate::fs::vfs::VfsError::Unsupported);
    }
    let v = b.on_volume(rel);
    Ok(if v.starts_with('/') { v } else { format!("/{}", v) })
}

/// `(seq, replaced-at, size)` of the versions of `path`, newest first, if `who` may read the file.
#[track_caller] pub fn versions_as(mt: &crate::fs::vfs::MountTable, path: &str, who: &str) -> Result<Vec<(u64, u64, u64)>, crate::fs::vfs::VfsError> {
    use crate::fs::vfs::VfsError;
    let abs = versions_abs(mt, path)?;
    with_unafs_read(|fs| {
        let id = fs.resolve_path(&abs).map_err(crate::fs::vfs::native_miss)?;
        crate::fs::vfs::native_read_gate(fs, id, who, Some(&abs))?;
        let v = fs.versions(id).map_err(|_| VfsError::Backend("unafs-versions"))?;
        let blocks = v.iter().fold(0u64, |a, i| a.saturating_add(i.kept_blocks));
        serial_println!("[fs] version inode={} kept={} bytes={}", id, v.len(), blocks.saturating_mul(::unafs::BLOCK_SIZE));
        Ok(v.iter().map(|i| (i.seq, i.mtime, i.size)).collect())
    })
    .map_err(crate::fs::vfs::unafs_err)?
}

/// The whole contents of the version stamped `seq` of `path`, if `who` may read the file.
#[track_caller] pub fn read_version_as(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, seq: u64) -> Result<Vec<u8>, crate::fs::vfs::VfsError> {
    use crate::fs::vfs::VfsError;
    let abs = versions_abs(mt, path)?;
    with_unafs_read(|fs| {
        let id = fs.resolve_path(&abs).map_err(crate::fs::vfs::native_miss)?;
        crate::fs::vfs::native_read_gate(fs, id, who, Some(&abs))?;
        let v = fs.versions(id).map_err(|_| VfsError::Backend("unafs-versions"))?;
        let (n, size) = v.iter().position(|i| i.seq == seq).map(|n| (n, v[n].size)).ok_or(VfsError::NoSuchPath)?;
        fs.read_version(id, n, 0, size).map_err(|_| VfsError::Backend("unafs-read"))
    })
    .map_err(crate::fs::vfs::unafs_err)?
}

/// Make the version stamped `seq` the contents of `path` again, if `who` may write the file: its replaced-at time.
#[track_caller] pub fn restore_version_as(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, seq: u64) -> Result<u64, RestoreErr> {
    use crate::fs::vfs::VfsError;
    mt.authorize_write(path, who, pathauth_core::Want::Modify)?; // the machine store's wall; the ACL is asked again in the hold
    let abs = versions_abs(mt, path)?;
    let r = with_unafs(|fs| {
        let id = match fs.resolve_path(&abs) {
            Ok(id) => id,
            Err(e) => return Ok(Err(RestoreErr::Vfs(crate::fs::vfs::native_miss(e)))),
        };
        if let Err(e) = crate::fs::vfs::native_write_or_say(fs, id, who, pathauth_core::Want::Modify, Some(&abs)) {
            return Ok(Err(RestoreErr::Vfs(e)));
        }
        let v = fs.versions(id)?;
        let Some(n) = v.iter().position(|i| i.seq == seq) else { return Ok(Err(RestoreErr::Gone)) };
        let r = fs.restore_version(id, n);
        serial_println!("[fs] version restore inode={} n={} ok={}", id, n, r.is_ok() as u8);
        r.map(|_| Ok(v[n].mtime)).map_err(|e| {
            request_mount_discard(); // crawl B 10: a failed restore's in-RAM references are discarded inside the hold
            e
        })
    });
    match r {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => Err(RestoreErr::Fs(e)),
        Err(MountError::Fs(e)) => Err(RestoreErr::Fs(e)),
        Err(MountError::Busy) => Err(RestoreErr::Vfs(crate::fs::vfs::unafs_err(MountError::Busy))),
        Err(m) => Err(RestoreErr::Fs(FileSystemError::Storage(::unafs::storage::Error::Io(format!("mount: {:?}", m))))),
    }
}

// ── UNWINDPOISON (LEDGER SR10338) — TAIL-APPENDED ────────────────────────────────────────────────────────────────────
// A failed write is undone by reading the last saved state back from the disk. When that read failed too (the disk was
// busy under the render task, or really failed) the mount refused every later write until the machine was restarted.
// Now such a mount is CLOSED to writes and reads go on from the last saved state. What happens next is decided here,
// inside the MOUNT hold, before and after each call:
//   PAUSED     the disk is asked again after 1 s, 2 s, 4 s … 60 s while it is busy; an error (a disk that is being set up
//              again answers one too) ends the asking at the ERR_ASKS-th. A write meanwhile is answered as busy.
//   READ-ONLY  those errors, or FAIL_MAX refused writes in a row: not asked again; only a remount (a restart) opens it.
// The person is told which, and told when saving works again.

pub mod writeheal {
    use super::{nap, BlockError, KernelUnaFS, TXN_BUSY};
    use crate::drivers::block::BlockHandle;
    use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

    const OPEN: u8 = 0;
    const PAUSED: u8 = 1;
    const READ_ONLY: u8 = 2;
    static STATE: AtomicU8 = AtomicU8::new(OPEN);
    /// PAUSED: when the disk is asked next (`arch::ms`), the step after that, and since when.
    static NEXT_AT: AtomicU64 = AtomicU64::new(0);
    static STEP_MS: AtomicU64 = AtomicU64::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    const STEP_MIN_MS: u64 = 1_000;
    const STEP_MAX_MS: u64 = 60_000;
    /// How many of those asks may answer an error (not busy) before the volume is read-only.
    const ERR_ASKS: u8 = 3;
    static ERRS: AtomicU8 = AtomicU8::new(0);
    /// A shorter pause is not worth a notice.
    const SAY_AFTER_MS: u64 = 5_000;
    /// Calls in a row whose write the disk refused (not busy), at most one counted a [`FAIL_GAP_MS`] (one system call can make
    /// many saves, and a short error must not use them all up), and the most of them before the volume is read-only.
    static FAILS: AtomicU64 = AtomicU64::new(0);
    const FAIL_MAX: u64 = 6;
    static FAIL_AT: AtomicU64 = AtomicU64::new(0);
    const FAIL_GAP_MS: u64 = 1_000;

    /// Count a refused write; `true` = it is one too many.
    fn too_many() -> bool {
        let now = crate::arch::ms();
        if now.saturating_sub(FAIL_AT.load(Ordering::Relaxed)) < FAIL_GAP_MS {
            return false;
        }
        FAIL_AT.store(now, Ordering::Relaxed);
        FAILS.fetch_add(1, Ordering::Relaxed) + 1 >= FAIL_MAX
    }

    static WRITE_ERR: AtomicBool = AtomicBool::new(false);

    /// What the person has yet to be told / was last told: a state above, `NONE`, or `WORKS`.
    static OWED: AtomicU8 = AtomicU8::new(NONE);
    static TOLD: AtomicU8 = AtomicU8::new(NONE);
    const NONE: u8 = 0;
    const WORKS: u8 = 3;
    /// The volume this mount is, as the person sees it in Volumes.
    const NAME: &str = crate::fs::volumes::SHOWN_R89[0];
    const RO_TITLE: &[u8] = b"Storage read-only";
    const PAUSE_TITLE: &[u8] = b"Saving is paused";

    /// The disk the mount is on: an installer's writes to another disk say nothing about this one.
    static MEDIUM: crate::drivers::masklock::MaskedMutex<Option<BlockHandle>> = crate::drivers::masklock::MaskedMutex::new(None);
    /// A root record's write was refused after its command began: it may be on the disk.
    static UNSURE: AtomicBool = AtomicBool::new(false);

    /// A write or a flush on `handle` was refused with `e`. A disk that was busy, before or after a sector landed, has not
    /// refused anything.
    pub(super) fn refused(handle: BlockHandle, e: &BlockError) {
        #[cfg(target_arch = "x86_64")]
        if crate::drivers::diskcmd::save_over() {
            return; // SAVEBOUND (SR10860): refused by its own bound, not by the disk
        }
        if !matches!(e, BlockError::Busy | BlockError::BusyLanded | BlockError::BadLba) && *MEDIUM.lock() == Some(handle) {
            WRITE_ERR.store(true, Ordering::Relaxed);
        }
    }

    /// A single sector's write (only the root record is one) on `handle` answered `e`.
    pub(super) fn unsure(handle: BlockHandle, e: &BlockError) {
        if !matches!(e, BlockError::Busy | BlockError::BadLba | BlockError::Denied) && *MEDIUM.lock() == Some(handle) {
            UNSURE.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn unsure_take() -> bool {
        UNSURE.swap(false, Ordering::Relaxed)
    }

    /// No write is taken before the volume is mounted anew.
    pub fn latched() -> bool {
        STATE.load(Ordering::Relaxed) == READ_ONLY
    }

    /// Is the mount closed to writes (either way)?
    pub fn shut() -> bool {
        STATE.load(Ordering::Relaxed) != OPEN
    }

    fn read_only(why: &str) {
        if STATE.swap(READ_ONLY, Ordering::Relaxed) != READ_ONLY {
            OWED.store(READ_ONLY, Ordering::Relaxed);
            serial_println!("[unafs] writes closed until a remount: {}; reads go on from the last saved state", why);
        }
    }

    fn paused(now: u64, busy: bool) {
        if STATE.swap(PAUSED, Ordering::Relaxed) == PAUSED {
            return;
        }
        SINCE.store(now, Ordering::Relaxed);
        STEP_MS.store(STEP_MIN_MS, Ordering::Relaxed);
        NEXT_AT.store(now + STEP_MIN_MS, Ordering::Relaxed);
        ERRS.store(0, Ordering::Relaxed);
        serial_println!("[unafs] writes paused: the disk {} when a failed write was undone; reads go on from the last saved state{}", if busy { "was busy" } else { "answered an error" }, by());
    }

    /// A fixture's own refusal is not the disk's (SAVEPAUSED, SR10338).
    fn by() -> &'static str {
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        if probe::on() {
            return " (a fixture refuses the disk)";
        }
        ""
    }

    fn opened() {
        if STATE.swap(OPEN, Ordering::Relaxed) == OPEN {
            return;
        }
        FAILS.store(0, Ordering::Relaxed);
        serial_println!("[unafs] writes open again");
        // The person who was told of it hears "works again" when a write has LANDED, not when the disk reads again.
        let told = TOLD.load(Ordering::Relaxed);
        PROVE.store(told == PAUSED || told == READ_ONLY, Ordering::Relaxed);
        PROVE_AT.store(0, Ordering::Relaxed);
        OWED.store(NONE, Ordering::Relaxed);
    }

    /// Since when an owed flush holds every save although the mount is open (0 = it does not).
    static HELD_AT: AtomicU64 = AtomicU64::new(0);
    const HELD_SAY_MS: u64 = 2_000;

    /// A held flush pauses saving as a closed mount does, and is said as that. [`prove`] asks for it meanwhile.
    fn held(fs: &KernelUnaFS) {
        if fs.writes_closed() || !fs.flush_held() {
            HELD_AT.store(0, Ordering::Relaxed);
            return;
        }
        let now = crate::arch::ms();
        let since = HELD_AT.load(Ordering::Relaxed);
        if since == 0 {
            HELD_AT.store(now, Ordering::Relaxed);
            PROVE_AT.store(now + STEP_MIN_MS, Ordering::Relaxed);
            PROVE.store(true, Ordering::Relaxed);
        } else if now.saturating_sub(since) >= HELD_SAY_MS && TOLD.load(Ordering::Relaxed) != PAUSED {
            OWED.store(PAUSED, Ordering::Relaxed);
        }
    }

    /// "Saving works again" is owed once a write landed and the disk said so.
    static PROVE: AtomicBool = AtomicBool::new(false);
    static PROVE_AT: AtomicU64 = AtomicU64::new(0);

    fn landed(fs: &KernelUnaFS) {
        if fs.flush_settled() && PROVE.swap(false, Ordering::Relaxed) {
            let told = TOLD.load(Ordering::Relaxed);
            OWED.store(if told == PAUSED || told == READ_ONLY { WORKS } else { NONE }, Ordering::Relaxed); // only to a person who was told
        }
    }

    /// The volume is open and the notice still says it is not, or a flush is held: save (an empty commit is a whole save), at most every
    /// [`STEP_MIN_MS`], so the notice goes without waiting for a person's own save. Never with work of another's staged.
    fn prove(fs: &mut KernelUnaFS) {
        let now = crate::arch::ms();
        if !PROVE.load(Ordering::Relaxed) || !fs.ram_clean() || now < PROVE_AT.load(Ordering::Relaxed) {
            return;
        }
        if fs.commit().is_ok() {
            landed(fs);
        }
        let end = crate::arch::ms();
        PROVE_AT.store(end + STEP_MIN_MS.max((end - now) * 8), Ordering::Relaxed); // a slow refusal is not asked for by every read
        TXN_BUSY.store(false, Ordering::Relaxed); // this save's own, not the caller's
        unsure_take();
    }

    /// Is the volume closed, or a save still owed that shows it open? Then somebody has to ask it.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn owes() -> bool {
        STATE.load(Ordering::Relaxed) == PAUSED || PROVE.load(Ordering::Relaxed)
    }

    /// The volume is asked again only by a call that uses it, and nobody may use it for long: while it is closed, this task does,
    /// so that saving comes back, and the notice goes, without anybody's doing.
    #[cfg(target_arch = "x86_64")]
    fn ask() {
        static ASKS: AtomicBool = AtomicBool::new(false);
        fn asker(_: usize) {
            while owes() || matches!(OWED.load(Ordering::Relaxed), PAUSED | WORKS) {
                crate::arch::sched::sleep_ms(STEP_MIN_MS);
                let _ = super::with_unafs(|_| ());
            }
            ASKS.store(false, Ordering::Release);
        }
        if owes() && crate::arch::sched::current_id().is_some() && !ASKS.swap(true, Ordering::AcqRel) {
            crate::arch::sched::spawn("save-ask", asker, 0, crate::arch::smp::worker_cpu(0).unwrap_or(0), crate::arch::sched::PRIO_NORMAL);
        }
    }

    /// Wait until the volume takes saves again, at most `ms`: asked at once, not at its next step.
    pub fn wait_open(ms: u64) -> bool {
        let t0 = crate::arch::ms();
        while shut() {
            if latched() || crate::arch::ms().saturating_sub(t0) >= ms {
                return false;
            }
            NEXT_AT.store(0, Ordering::Relaxed);
            let _ = super::with_unafs(|_| ());
            if shut() {
                nap(250);
            }
        }
        true
    }

    /// Inside the hold, before the call runs: a paused mount asks the disk again when its time has come.
    pub(super) fn head(fs: &mut KernelUnaFS, on: BlockHandle) {
        *MEDIUM.lock() = Some(on);
        fs.set_saved_reads(true); // while it is closed, reads go on from the last saved state; it is asked again here, at this pace
        if !fs.writes_closed() {
            opened(); // a remount
            return prove(fs);
        }
        let now = crate::arch::ms();
        if STATE.load(Ordering::Relaxed) != PAUSED || now < NEXT_AT.load(Ordering::Relaxed) {
            return;
        }
        #[cfg(target_arch = "x86_64")]
        if crate::drivers::diskcmd::save_over() {
            return; // SAVEBOUND (SR10860): this call may not ask the disk any more; the next one does
        }
        match fs.reopen_writes() {
            Ok(()) => {
                opened();
                prove(fs);
            }
            Err(e) => {
                let busy = TXN_BUSY.swap(false, Ordering::Relaxed);
                if !busy && ERRS.fetch_add(1, Ordering::Relaxed) + 1 >= ERR_ASKS {
                    return read_only(&alloc::format!("the last saved state could not be read ({:?})", e));
                }
                let step = (STEP_MS.load(Ordering::Relaxed) * 2).min(STEP_MAX_MS);
                STEP_MS.store(step, Ordering::Relaxed);
                NEXT_AT.store(now + step, Ordering::Relaxed);
                if now.saturating_sub(SINCE.load(Ordering::Relaxed)) >= SAY_AFTER_MS && TOLD.load(Ordering::Relaxed) != PAUSED {
                    OWED.store(PAUSED, Ordering::Relaxed);
                }
            }
        }
    }

    /// Inside the hold, after the call. `(shut, wait)`: the mount is closed to writes and is kept; `wait` = the call was
    /// refused only because a busy disk keeps the volume paused.
    pub(super) fn after(fs: &mut KernelUnaFS, busy: bool, durable: bool, refused: bool) -> (bool, bool) {
        let bad = WRITE_ERR.swap(false, Ordering::Relaxed);
        if durable {
            FAILS.store(0, Ordering::Relaxed);
            landed(fs);
        } else if bad && !busy && !fs.writes_closed() && too_many() {
            fs.close_writes();
            read_only("the disk refused several writes in a row");
        }
        held(fs);
        if !fs.writes_closed() {
            return (false, false);
        }
        if STATE.load(Ordering::Relaxed) == OPEN {
            paused(crate::arch::ms(), busy);
        }
        (true, refused && STATE.load(Ordering::Relaxed) == PAUSED)
    }

    /// After the hold: the owed notice (kept owed while no screen takes it).
    pub(super) fn tell() {
        #[cfg(target_arch = "x86_64")]
        crate::fs::bootdisk::twin_tell();
        #[cfg(target_arch = "x86_64")]
        ask();
        let owed = OWED.load(Ordering::Relaxed);
        if owed == NONE || OWED.compare_exchange(owed, NONE, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return;
        }
        let was = TOLD.swap(owed, Ordering::Relaxed);
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        if probe::on() {
            probe::told(owed);
            return; // the fixture reads it; no dialog over the battery
        }
        if owed != PAUSED {
            crate::fs::pathauth::notice_over(PAUSE_TITLE);
        }
        if owed == WORKS {
            crate::fs::pathauth::notice_over(RO_TITLE);
        }
        let (title, text) = words(owed);
        if !crate::fs::pathauth::notice(title, text.as_bytes()) {
            TOLD.store(was, Ordering::Relaxed);
            let _ = OWED.compare_exchange(NONE, owed, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    fn words(owed: u8) -> (&'static [u8], super::String) {
        match owed {
            PAUSED => (PAUSE_TITLE, alloc::format!("Nothing can be saved to the disk of {} right now.\nFiles already saved on it can still be opened.\nThis message goes away when saving works again.", NAME)),
            READ_ONLY => (RO_TITLE, alloc::format!("The disk of {} reported an error. Nothing more can be\nsaved to it until this computer is restarted.\nFiles that can still be read can be copied to another disk.", NAME)),
            _ => (b"Storage", alloc::format!("Saving works again on {}.", NAME)),
        }
    }

    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub(super) use probe::{as_busy, refuse, refuse_flush};
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub use probe::selftest;
    #[cfg(all(feature = "witness", feature = "tests-at-boot", target_arch = "x86_64", feature = "linuxabi"))]
    pub use probe::many::pauses;

    /// `tests writeheal`: a disk that refuses this task's writes, and every read of the root record.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    mod probe {
        use super::super::{locate_on, mount_bound_handle, with_unafs, PartitionSpan, SectorError, String};
        use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

        /// The refused task (0 = none) and the first of the eight sectors of the root record's block.
        static WHO: AtomicU64 = AtomicU64::new(0);
        static ROOT_LBA: AtomicU64 = AtomicU64::new(0);
        /// Refused as busy, or with the disk's own error.
        static AS_BUSY: AtomicBool = AtomicBool::new(false);
        pub fn as_busy() -> bool {
            AS_BUSY.load(Ordering::Relaxed)
        }
        /// Only the writes are refused: the clean-up reads the root record.
        static READS_OK: AtomicBool = AtomicBool::new(false);
        /// Every flush asked for before a write answers busy, whoever asks.
        static FLUSH_BUSY: AtomicBool = AtomicBool::new(false);

        pub fn refuse_flush() -> Result<(), SectorError> {
            if !FLUSH_BUSY.load(Ordering::Acquire) {
                return Ok(());
            }
            super::super::note_sector_busy(&crate::drivers::block::BlockError::Busy);
            Err(SectorError::Io(String::from("flush refused by tests writeheal")))
        }
        /// One bit per notice the person would have been shown (`super::words`).
        static TOLD: AtomicU32 = AtomicU32::new(0);

        fn armed() -> bool {
            let w = WHO.load(Ordering::Acquire);
            w != 0 && crate::arch::sched::current_id() == Some(w)
        }

        /// The fixture is running (its closure is everyone's, and nobody is shown a dialog for it).
        pub fn on() -> bool {
            ON.load(Ordering::Acquire)
        }
        static ON: AtomicBool = AtomicBool::new(false);

        /// One fixture closes the volume at a time; the other waits for its turn.
        fn turn() -> bool {
            let t0 = crate::arch::ms();
            while ON.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
                if crate::arch::ms().saturating_sub(t0) >= 60_000 {
                    return false;
                }
                crate::arch::sched::sleep_ticks(20);
            }
            true
        }

        #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
        pub mod many {
            use super::{locate_bound, turn, with_unafs, AtomicU32, Ordering, String, AS_BUSY, ON, ROOT_LBA, WHO};

            /// The [`pauses`] task: 1 = running, 2 = asked to end, 0 = ended.
            static PAUSER: AtomicU32 = AtomicU32::new(0);
            static PAUSED_N: AtomicU32 = AtomicU32::new(0);

            /// The volume pauses saving again and again, for others to write meanwhile (`tests writepaused`), until [`Pauses::end`].
            pub struct Pauses(bool);

            pub fn pauses(start: bool) -> Pauses {
                if !start || !turn() {
                    return Pauses(false);
                }
                PAUSED_N.store(0, Ordering::Relaxed);
                PAUSER.store(1, Ordering::Release);
                crate::arch::sched::spawn("writepause", pauser, 0, crate::arch::smp::worker_cpu(0).unwrap_or(0), crate::arch::sched::PRIO_NORMAL);
                Pauses(true)
            }

            impl Pauses {
                pub fn on(&self) -> bool {
                    self.0
                }
                /// The volume is open again; how many times it was closed.
                pub fn end(&mut self) -> u32 {
                    if self.0 {
                        self.0 = false;
                        PAUSER.store(2, Ordering::Release);
                        while PAUSER.load(Ordering::Acquire) != 0 {
                            crate::arch::sched::sleep_ticks(5);
                        }
                        ON.store(false, Ordering::Release);
                    }
                    PAUSED_N.load(Ordering::Relaxed)
                }
            }

            impl Drop for Pauses {
                fn drop(&mut self) {
                    self.end();
                }
            }

            fn pauser(_: usize) {
                const LEAF: &str = "writepause.tmp";
                let made = with_unafs(|fs| {
                    let var = fs.resolve_path("/var").ok()?;
                    if fs.resolve_path("/var/writepause.tmp").is_ok() {
                        return None; // FIXTURESAFE: left as it is
                    }
                    fs.create_file(var, String::from(LEAF)).ok().map(|id| (var, id))
                });
                if let (Ok(Some((var, id))), Some(me), Some(span)) = (made, crate::arch::sched::current_id(), locate_bound()) {
                    ROOT_LBA.store(span.base_lba + 8, Ordering::Relaxed);
                    let save = || matches!(with_unafs(|fs| fs.write_data(id, 0, b"pause")), Ok(Ok(())));
                    let open = || {
                        let t0 = crate::arch::ms();
                        while !save() && crate::arch::ms().saturating_sub(t0) < 10_000 {
                            if super::super::latched() {
                                super::super::super::force_remount();
                            }
                            crate::arch::sched::sleep_ticks(20);
                        }
                    };
                    let mut n = 0u32;
                    while PAUSER.load(Ordering::Acquire) == 1 {
                        AS_BUSY.store(n % 2 == 0, Ordering::Relaxed); // a busy disk, then one that answers an error
                        WHO.store(me, Ordering::Release);
                        let refused = !save();
                        if refused && super::super::shut() {
                            PAUSED_N.fetch_add(1, Ordering::Relaxed);
                        }
                        // The busy pause is shorter than a program's wait. The error goes on until the volume is read-only, so a write
                        // that waited, and those after it, are refused, until the new mount.
                        let t0 = crate::arch::ms();
                        while n % 2 == 1 && !super::super::latched() && crate::arch::ms().saturating_sub(t0) < 15_000 {
                            crate::arch::sched::sleep_ticks(50);
                            save();
                        }
                        crate::arch::sched::sleep_ticks(if n % 2 == 1 { 400 } else { 150 });
                        WHO.store(0, Ordering::Release);
                        open();
                        crate::arch::sched::sleep_ticks(150);
                        n += 1;
                    }
                    open();
                    let _ = with_unafs(|fs| fs.unlink(var, LEAF));
                }
                PAUSER.store(0, Ordering::Release);
            }
        }

        pub fn told(what: u8) {
            TOLD.fetch_or(1 << what, Ordering::Relaxed);
        }

        pub fn refuse(lba: u64, n: u64, write: bool) -> Result<(), SectorError> {
            if WHO.load(Ordering::Acquire) == 0 {
                return Ok(());
            }
            let root = ROOT_LBA.load(Ordering::Relaxed);
            // The write fails at its very last step, the root record: everything before it has already moved in RAM.
            if !(lba < root + 8 && root < lba + n && if write { armed() } else { !READS_OK.load(Ordering::Relaxed) }) {
                return Ok(());
            }
            if AS_BUSY.load(Ordering::Relaxed) {
                super::super::note_sector_busy(&crate::drivers::block::BlockError::Busy);
            } else {
                super::WRITE_ERR.fetch_or(write, Ordering::Relaxed);
            }
            Err(SectorError::Io(String::from("refused by tests writeheal")))
        }

        /// A write and its clean-up fail, three times. Busy: the volume is paused, the file reads as last saved, and it takes
        /// writes again by itself once the disk answers. A disk error that passes: the same. A disk error that stays: the
        /// same reads, but no write until a remount, and the person is told both ends.
        /// `:: WRITEHEAL: busy write=busy closed=1 read=saved later_write=ok | error write=refused closed=1 read=saved later_write=ok | burst=8 open=1 | errors latched=1 remount_write=ok told=ro+works | held write=busy paused=1 later_write=ok works=1 -> PASS ::`
        pub fn selftest() {
            let skip = |why: &str| serial_println!(":: WRITEHEAL: SKIP ({}) ::", why);
            if !turn() {
                return skip("another fixture holds the volume closed");
            }
            legs(&skip);
            ON.store(false, Ordering::Release);
        }

        fn legs(skip: &dyn Fn(&str)) {
            const LEAF: &str = "writeheal.tmp";
            let Some(me) = crate::arch::sched::current_id() else { return skip("no task") };
            let Some(span) = locate_bound() else { return skip("no native unafs volume") };
            let made = with_unafs(|fs| {
                let var = fs.resolve_path("/var").map_err(|_| "no /var")?;
                if fs.resolve_path("/var/writeheal.tmp").is_ok() {
                    return Err("name-exists /var/writeheal.tmp (FIXTURESAFE: left as it is)");
                }
                let id = fs.create_file(var, String::from(LEAF)).map_err(|_| "create")?;
                fs.write_data(id, 0, b"first").map_err(|_| "first write")?;
                Ok((var, id))
            });
            let (var, id) = match made {
                Ok(Ok(v)) => v,
                Ok(Err(why)) => return skip(why),
                Err(_) => return skip("no native unafs volume"),
            };
            let write = |d: &[u8]| match with_unafs(|fs| fs.write_data(id, 0, d)) {
                Ok(Ok(())) => "ok",
                Err(super::super::MountError::Busy) => "busy",
                _ => "refused",
            };
            let closed = || with_unafs(|fs| fs.writes_closed()).unwrap_or(true);
            let reads = |want: &[u8]| matches!(with_unafs(|fs| fs.read_data(id, 0, 5)), Ok(Ok(d)) if d == want);
            let word = |b: bool| if b { "saved" } else { "FAIL" };
            TOLD.store(0, Ordering::Relaxed);
            ROOT_LBA.store(span.base_lba + 8, Ordering::Relaxed); // the root record's block is block 1

            AS_BUSY.store(true, Ordering::Relaxed);
            WHO.store(me, Ordering::Release);
            let w1 = write(b"lost!");
            let c1 = closed();
            let r1 = reads(b"first");
            WHO.store(0, Ordering::Release);
            // Ask again until the volume says something else than "busy".
            let until = |d: &[u8]| {
                let t0 = crate::arch::ms();
                loop {
                    let r = write(d);
                    if r != "busy" || crate::arch::ms().saturating_sub(t0) >= 15_000 {
                        return r;
                    }
                    crate::arch::sched::sleep_ticks(50);
                }
            };
            let l1 = until(b"later");

            AS_BUSY.store(false, Ordering::Relaxed);
            WHO.store(me, Ordering::Release);
            let w2 = write(b"lost!");
            let c2 = closed();
            let r2 = reads(b"later");
            WHO.store(0, Ordering::Release);
            let l3 = until(b"again");

            // One system call's worth of saves inside a short error: refused, and the volume stays open.
            READS_OK.store(true, Ordering::Relaxed);
            WHO.store(me, Ordering::Release);
            let burst = (0..8).filter(|_| write(b"lost!") == "refused").count();
            WHO.store(0, Ordering::Release);
            READS_OK.store(false, Ordering::Relaxed);
            let open = burst == 8 && !super::shut() && write(b"again") == "ok";

            WHO.store(me, Ordering::Release);
            let _ = write(b"lost!");
            let gone = until(b"lost!") == "refused"; // the last ask was answered with an error too
            WHO.store(0, Ordering::Release);
            let latched = gone && write(b"lost!") == "refused" && reads(b"again");
            super::super::force_remount();
            let l2 = write(b"final");
            let r3 = reads(b"final");
            let told = TOLD.load(Ordering::Relaxed);

            // A fresh mount owes a flush. It stays busy: every save waits, and after 2 s the person is told.
            TOLD.store(0, Ordering::Relaxed);
            super::super::force_remount();
            FLUSH_BUSY.store(true, Ordering::Release);
            let t0 = crate::arch::ms();
            let mut w4 = "busy";
            while w4 == "busy" && crate::arch::ms().saturating_sub(t0) < 3_500 {
                w4 = write(b"held!");
                crate::arch::sched::sleep_ticks(50);
            }
            let paused = TOLD.load(Ordering::Relaxed) == 1 << super::PAUSED && !closed();
            FLUSH_BUSY.store(false, Ordering::Release);
            let l4 = until(b"after");
            let works = TOLD.load(Ordering::Relaxed) & 1 << super::WORKS != 0 && reads(b"after");
            let _ = with_unafs(|fs| fs.unlink(var, LEAF));
            let said = told & (1 << super::READ_ONLY | 1 << super::WORKS) == (1 << super::READ_ONLY | 1 << super::WORKS);
            let ok = w1 == "busy" && c1 && r1 && l1 == "ok" && w2 == "refused" && c2 && r2 && l3 == "ok" && open && latched && l2 == "ok" && r3 && said && w4 == "busy" && paused && l4 == "ok" && works;
            serial_println!(
                ":: WRITEHEAL: busy write={} closed={} read={} later_write={} | error write={} closed={} read={} later_write={} | burst={} open={} | errors latched={} remount_write={} told={} | held write={} paused={} later_write={} works={} -> {} ::",
                w1, c1 as u8, word(r1), l1, w2, c2 as u8, word(r2), l3, burst, open as u8, latched as u8, l2, if said { "ro+works" } else { "FAIL" }, w4, paused as u8, l4, works as u8, if ok { "PASS" } else { "FAIL" }
            );
        }

        fn locate_bound() -> Option<PartitionSpan> {
            with_unafs(|_| ()).ok()?;
            locate_on(mount_bound_handle()?).ok()
        }
    }
}

/// The UnaFS volume of `handle`, opened to be read only: neither the volume code nor the block layer under it writes.
pub fn view_on(handle: block::BlockHandle) -> Result<KernelUnaFS, MountError> {
    let span = locate_on(handle)?;
    let mut dev = SdSectorDevice::open_on(handle)?;
    dev.ro = true;
    UnaFS::mount_view(BlockAdapter::for_partition(dev, &span)).map_err(MountError::Fs) // ROVIEW (SR10472)
}

/// SEATDISKS (LEDGER SR10460): the whole of the kernel's own file `path` on the UnaFS volume of `handle`, through a view that
/// writes nothing, for a volume that is NOT the bound one (the caller asked [`mount_bound_handle`]). `Ok(None)`: a volume
/// without that file, or whose file is not the kernel's. `Err`: what the disk answered ([`answer_of`]).
pub fn read_beside(handle: block::BlockHandle, path: &str, max: usize) -> Result<Option<Vec<u8>>, wholefile_core::presence::Answer> {
    use wholefile_core::presence::Answer;
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
    if let block::BlockHandle::Ahci { port } = handle {
        // HALFSTORE (SR11115): half a copy of the system holds nobody's accounts.
        match crate::install::unfinished_on_port(port) {
            Ok(false) => {}
            Ok(true) => return Ok(None),
            Err(_) => return Err(Answer::Failed),
        }
    }
    #[cfg(target_arch = "x86_64")]
    if crate::fs::bootdisk::has_twin() {
        return Ok(None); // TWINROOT (SR11118)
    }
    let mut fs = view_on(handle).map_err(|e| answer_of(&e))?;
    let id = match fs.resolve_path(path) {
        Ok(id) => id,
        Err(FileSystemError::NotFound | FileSystemError::RootMissing | FileSystemError::NotADirectory) => return Ok(None),
        Err(e) => return Err(answer_of(&MountError::Fs(e))),
    };
    let ino = fs.read_inode(id).map_err(|e| answer_of(&MountError::Fs(e)))?;
    if !matches!(ino.attributes.get("owner"), Some(::unafs::inode::AttributeValue::String(s)) if s == KERNEL_PRINCIPAL) {
        return Ok(None);
    }
    if ino.size > max as u64 {
        return Err(Answer::Damaged);
    }
    let b = fs.read_data(id, 0, ino.size).map_err(|e| answer_of(&MountError::Fs(e)))?;
    if b.len() as u64 == ino.size { Ok(Some(b)) } else { Err(Answer::Failed) }
}

// ── BINDPACE (LEDGER SR10665) — TAIL-APPENDED: a bind that fails is not run again at once, by anybody. ──────────────────
// While the keyed root was locked and its first walk had met a busy disk, every caller of [`with_unafs`] (the boot log, the
// settings watchers, the dock, the render task) ran a whole bind, and those binds kept the disk busy for one another: 1,914
// in one boot, and the unlock's own bind was refused the port. Two rules, both asked before a bind ([`prebind`]):
// 1. A keyed root nobody has unlocked: the answer is `KeyRequired`, and it is known without the disk.
// 2. [`BIND_FREE`] binds in a row failed: the next waits, 50 ms and then twice as long each time up to [`BIND_GAP_MAX_MS`].
//    Whoever asks sooner hears what the last bind said. An install, a remount somebody asked for ([`force_remount`]) and
//    another set of disks ([`disks_mark`]) end the wait.

/// Failed binds since the last install.
static BIND_FAILS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// No bind before this time, in ms, while [`BIND_FAILS`] is past [`BIND_FREE`].
static BIND_NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The disks when the last bind failed.
static BIND_DISKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// What the last failed bind said (`Busy` included). Leaf lock, taken masked.
static BIND_SAID: Mutex<Option<MountError>> = Mutex::new(None);
/// One [`with_unafs`] call's worth of tries.
const BIND_FREE: u32 = TXN_BUSY_ATTEMPTS;
const BIND_GAP_MAX_MS: u64 = 1_600;

/// `e` again, for a caller that hears the last bind's answer: the same variant where it can be copied, else one that
/// [`answer_of`] reads alike.
fn error_again(e: &MountError) -> MountError {
    use wholefile_core::presence::Answer;
    use FileSystemError as F;
    match e {
        MountError::NoStorage => MountError::NoStorage,
        MountError::BadSectorSize(n) => MountError::BadSectorSize(*n),
        MountError::NoVolume => MountError::NoVolume,
        MountError::Busy => MountError::Busy,
        MountError::OtherVolume => MountError::OtherVolume,
        MountError::Part(p) => MountError::Part(p.clone()),
        MountError::Fs(F::KeyRequired) => MountError::Fs(F::KeyRequired),
        MountError::Fs(F::KeySlot(k)) => MountError::Fs(F::KeySlot(*k)),
        MountError::Fs(F::Incompatible(b)) => MountError::Fs(F::Incompatible(*b)),
        MountError::Fs(F::ReadOnly(b)) => MountError::Fs(F::ReadOnly(*b)),
        MountError::Fs(F::CorruptVolume(w)) => MountError::Fs(F::CorruptVolume(*w)),
        MountError::Fs(F::Superblock(::unafs::superblock::SuperblockError::InvalidMagic)) => MountError::Fs(F::Superblock(::unafs::superblock::SuperblockError::InvalidMagic)),
        MountError::Fs(F::Superblock(::unafs::superblock::SuperblockError::InvalidVersion(v))) => MountError::Fs(F::Superblock(::unafs::superblock::SuperblockError::InvalidVersion(*v))),
        MountError::Fs(f) if matches!(answer_of(e), Answer::Damaged) => {
            let _ = f;
            MountError::Fs(F::CorruptVolume("the last mount found it damaged"))
        }
        MountError::Fs(f) => MountError::Fs(F::Storage(::unafs::storage::Error::Io(format!("{f}")))),
    }
}

/// A bind ran and bound nothing.
#[cold]
#[inline(never)]
fn bind_failed(e: &MountError, busy: bool) {
    let said = if busy { MountError::Busy } else { error_again(e) };
    let old = crate::arch::without_interrupts(|| BIND_SAID.lock().replace(said));
    drop(old);
    BIND_DISKS.store(disks_mark(), Ordering::Relaxed);
    let n = BIND_FAILS.fetch_add(1, Ordering::AcqRel) + 1;
    if n < BIND_FREE {
        return;
    }
    let gap = (50u64 << (n - BIND_FREE).min(5)).min(BIND_GAP_MAX_MS);
    BIND_NEXT.store(now_ms() + gap, Ordering::Release);
    if n == BIND_FREE || n % 64 == 0 {
        serial_println!("[unafs] bind paced fails={} gap_ms={} busy={} task={} (BINDPACE SR10665)", n, gap, busy as u8, crate::arch::sched::current_name().unwrap_or("-"));
    }
}

/// The answer that stands instead of a bind, or `None`: bind.
fn bind_held() -> Option<MountError> {
    if root_locked() {
        if let Some(h) = crate::arch::without_interrupts(|| *KB_HANDLE.lock()) {
            bind_seen(h, wholefile_core::presence::Answer::Keyed);
        }
        return Some(MountError::Fs(FileSystemError::KeyRequired));
    }
    if BIND_FAILS.load(Ordering::Acquire) < BIND_FREE || now_ms() >= BIND_NEXT.load(Ordering::Acquire) {
        return None;
    }
    if BIND_DISKS.load(Ordering::Relaxed) != disks_mark() {
        BIND_FAILS.store(0, Ordering::Release);
        return None;
    }
    let e = crate::arch::without_interrupts(|| BIND_SAID.lock().as_ref().map(error_again));
    Some(e.unwrap_or(MountError::Busy))
}

/// UNLOCKBUSY (SR10666): was this failure, however deep, the block layer's busy refusal ([`SECTOR_BUSY`])?
fn met_busy(e: &MountError) -> bool {
    matches!(e, MountError::Busy) || format!("{e:?}").contains(SECTOR_BUSY)
}

/// `tests diskslow` (SR10840): a file saved on the root while one command of the save is lost by the disk. FLUSHDOUBT (SR10861):
/// a save that says Ok reads back after a fresh mount; one that lost a command after its first write says it failed (some
/// round must) and leaves one whole version, and the next save works. `""` = right.
#[cfg(all(target_arch = "x86_64", feature = "witness", any(feature = "ahci", feature = "nvme")))]
pub fn diskslow_file_leg() -> &'static str {
    const LEAF: &str = "diskslow.tmp";
    let make = || with_unafs(|fs| {
        let var = fs.resolve_path("/var").ok()?;
        if fs.resolve_path("/var/diskslow.tmp").is_ok() {
            return None; // FIXTURESAFE: left as it is
        }
        fs.create_file(var, String::from(LEAF)).ok().map(|id| (var, id))
    });
    // The legs before this one reset the disk with writes in it: the first save hears of that.
    let made = match make() {
        Ok(None) => make(),
        m => m,
    };
    let Ok(Some((var, id))) = made else { return "NOT-RUN(no-file)" };
    let mut why = "";
    let (mut met, mut told) = (0, 0);
    let mut last = [0u8; 6000];
    // The lost command is the save's first, then one further on, until a save ends before it is reached: data, maps, the
    // root record and the two flushes are all lost once in some round.
    for n in 1..=60u8 {
        let body = [n; 6000];
        let (saved, reached) = crate::drivers::diskcmd::inject::miss_after(n as u32 - 1, || matches!(with_unafs(|fs| fs.write_data(id, 0, &body)), Ok(Ok(()))));
        met += reached as u32;
        force_remount();
        let now = with_unafs(|fs| fs.read_data(id, 0, body.len() as u64)).ok().and_then(|r| r.ok()).unwrap_or_default();
        why = match (saved, now == body, now == last || (n == 1 && now.is_empty())) {
            (true, false, _) => "saved-and-lost",
            (false, _, _) if !reached => "not-saved",
            (false, false, false) => "torn",
            _ => why,
        };
        if !saved && why.is_empty() {
            told += 1;
            if !matches!(with_unafs(|fs| fs.write_data(id, 0, &body)), Ok(Ok(()))) {
                why = "no-save-after";
            }
        }
        last = body;
        if !why.is_empty() || !reached {
            break;
        }
    }
    if why.is_empty() && told == 0 {
        why = "never-told";
    }
    serial_println!("[diskslow] file leg: {} saves, each with one command lost; {} said that they failed", met, told);
    let _ = with_unafs(|fs| fs.unlink(var, LEAF));
    why
}

/// `tests diskrun` (SR10848): one 4 KiB block at sector 0 through a fresh mount-shaped device.
#[cfg(all(target_arch = "x86_64", feature = "witness", any(feature = "ahci", feature = "nvme")))]
pub fn diskrun_block_leg(handle: block::BlockHandle) -> bool {
    let mut b = [0u8; 4096];
    SdSectorDevice::open_on(handle).is_ok_and(|mut d| d.read_sectors(0, &mut b).is_ok())
}

/// `tests disksick`: the first sector of the root's partition, and its bytes.
#[cfg(all(target_arch = "x86_64", feature = "witness", feature = "wc", any(feature = "ahci", feature = "nvme")))]
pub fn disksick_sector(b: &mut [u8; 512]) -> Option<u64> {
    let (handle, span) = splitread::bound_now()?;
    (handle_read(handle, span.base_lba, b) == Ok(512)).then_some(span.base_lba)
}
#[cfg(all(target_arch = "x86_64", feature = "witness", not(feature = "wc"), any(feature = "ahci", feature = "nvme")))]
pub fn disksick_sector(_: &mut [u8; 512]) -> Option<u64> {
    None
}

/// `tests disksick` (FLUSHDOUBT SR10861), on a device of its own over the root's disk, with the mount held: the partition's first
/// block is written with the bytes it has. `(what a flush says after a write that needed a reset, where the next read comes from)`.
#[cfg(all(target_arch = "x86_64", feature = "witness", any(feature = "ahci", feature = "nvme")))]
pub fn disksick_leg() -> (&'static str, &'static str) {
    use crate::drivers::diskcmd::inject;
    let mut b = [0u8; 512];
    let Some(lba) = disksick_sector(&mut b) else { return ("NOT-RUN(no-sector)", "NOT-RUN(no-sector)") };
    with_unafs(|fs| {
        let mut d = SdSectorDevice::open_on(fs.device().sector_device().handle).ok()?;
        let mut block = alloc::vec![0u8; 4096];
        d.read_sectors(lba, &mut block).ok()?;
        d.flush().ok()?;
        let fills = |d: &mut SdSectorDevice| {
            let n = TX_FILLS.load(Ordering::Relaxed);
            let mut back = alloc::vec![0u8; 4096];
            let same = d.read_sectors(lba, &mut back).is_ok() && back == block;
            (same, TX_FILLS.load(Ordering::Relaxed) - n)
        };
        let resident = fills(&mut d) == (true, 0);
        let wrote = inject::miss(1, false, || d.write_sectors(lba, &block)).is_ok();
        let after_write = fills(&mut d) == (true, 1);
        let first = d.flush().is_err();
        let second = d.flush().is_ok();
        let warm = fills(&mut d).0 && fills(&mut d) == (true, 0);
        let missed = inject::miss(1, false, || d.flush()).is_err();
        let after_flush = fills(&mut d) == (true, 1);
        let end = d.flush().is_ok();
        // A flush the disk answers with an error, heard by the split commit's device: the mount's own next flush is an error
        // too, once, though the disk now says Ok.
        let refused = {
            d.phase = true;
            let heard = d.write_sectors(lba, &block).is_ok() && inject::refuse(|| d.flush()).is_err();
            d.phase = false;
            heard && d.flush().is_err() && d.flush().is_ok()
        };
        // The drive restarted between the last write and the flush (AHCI says so; an NVMe one stops answering).
        #[cfg(feature = "ahci")]
        let refused = refused && (!matches!(d.handle, block::BlockHandle::Ahci { .. })
            || d.write_sectors(lba, &block).is_ok() && inject::restart(|| d.flush()).is_err() && d.flush().is_ok());
        Some((
            if !refused { "FAIL(refused-or-restarted)" } else if wrote && first && second && missed && end { "told" } else { "FAIL" },
            if resident && after_write && warm && after_flush { "disk" } else { "FAIL" },
        ))
    })
    .ok()
    .flatten()
    .unwrap_or(("FAIL(no-device)", "NOT-RUN(no-device)"))
}

/// USBTURN (LEDGER SR11149): the controller, before an attempt on a system volume on a USB disk begins. A first look (`read`) goes
/// without: it is mostly answered from memory. `None` = not had in time and nothing begun: the call is Busy.
#[cfg(target_arch = "x86_64")]
fn disk_turn(read: bool) -> Option<Option<block::usbturn::Turn>> {
    if read && !writeheal::owes() {
        return Some(None);
    }
    #[cfg(feature = "witness")]
    if usbturn_wit::OFF.load(Ordering::Relaxed) {
        return Some(None);
    }
    let Some(h) = crate::arch::without_interrupts(|| *LAST_BOUND.lock()) else { return Some(None) };
    block::usbturn::take(h).ok()
}

/// A system call that may park waits for the controller here, before anything is held.
#[cfg(target_arch = "x86_64")]
fn usb_parked() {
    if !crate::arch::irqs_masked() || !crate::arch::without_interrupts(|| *LAST_BOUND.lock()).is_some_and(block::usbturn::on_usb) {
        return;
    }
    while matches!(block::usbturn::take(block::BlockHandle::Global), Err(_)) && block::busy_park(block::PARK_SITE_CLAIM) == block::ParkStep::Slept {}
}

/// USBTURN (LEDGER SR11149), `tests usbturn`: saves on a system volume on a USB disk while another task keeps the controller, as a poll or
/// a slow transfer does. None may fail, and none may close the volume. Then one that keeps it past the bound: the save is refused, in
/// time and with nothing begun, and the next one is made.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub mod usbturn_wit {
    use super::{locate_on, mount_bound_handle, splitwrite, with_unafs_write, writeheal, MountError, Ordering, LAST_BOUND};
    use crate::drivers::block::{blkbusy_hold_loan, usbturn, wait, BlockHandle};
    use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8};

    /// The control of [`ticketdraw`]: the task that draws waits for the ticket as the others do.
    pub(super) static OLD_CLOCK: AtomicBool = AtomicBool::new(false);

    /// `tests ticketdraw`: the task that draws saves, and asks ten times in one frame, while another has the ticket for 3 s.
    #[cfg(feature = "wc")]
    pub fn ticketdraw() {
        fn keeps(_: usize) {
            let me = crate::arch::sched::current_id().unwrap_or(0);
            let ok = splitwrite::ticket_take(me);
            HELD.store(if ok { 1 } else { 9 }, Ordering::Release);
            crate::arch::sched::sleep_ms(3_000);
            if ok {
                splitwrite::TICKET.store(0, Ordering::Release);
            }
            HELD.store(2, Ordering::Release);
        }
        let ask = || {
            let t = crate::arch::ms();
            let r = crate::drivers::diskcmd::as_render(|| with_unafs_write(|_| ()));
            (matches!(r, Err(MountError::Busy)), crate::arch::ms() - t)
        };
        let run = || {
            HELD.store(0, Ordering::Release);
            let me = crate::arch::percpu::this_cpu().cpu_index as usize;
            crate::arch::sched::spawn("ticket-hold", keeps, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL);
            let t0 = crate::arch::ms();
            while HELD.load(Ordering::Acquire) == 0 && crate::arch::ms() - t0 < 10_000 {
                crate::arch::sched::sleep_ms(1);
            }
            let held = HELD.load(Ordering::Acquire) == 1;
            let (busy, one) = ask();
            let t = crate::arch::ms();
            for _ in 0..10 {
                if OLD_CLOCK.load(Ordering::Relaxed) {
                    break;
                }
                let _ = ask();
            }
            let ten = crate::arch::ms() - t;
            while HELD.load(Ordering::Acquire) == 1 && crate::arch::ms() - t0 < 20_000 {
                crate::arch::sched::sleep_ms(5);
            }
            (held && busy, one, ten)
        };
        OLD_CLOCK.store(true, Ordering::Release);
        let (was_busy, was, _) = run();
        OLD_CLOCK.store(false, Ordering::Release);
        let (busy, one, ten) = run();
        crate::arch::sched::sleep_ms(200);
        let after = !ask().0;
        let pass = was_busy && was > 1_000 && busy && one < 200 && ten < 300 && after;
        serial_println!(":: TICKETDRAW: control_ms={} busy={} ms={} ten_more_ms={} after={} -> {} ::", was, busy as u8, one, ten, if after { "ok" } else { "BUSY" }, if pass { "PASS" } else { "FAIL" });
    }

    /// The control: saves do not wait for the controller.
    pub(super) static OFF: AtomicBool = AtomicBool::new(false);
    static STOP: AtomicBool = AtomicBool::new(false);
    static HELD: AtomicU8 = AtomicU8::new(0);
    static OVER: AtomicBool = AtomicBool::new(true);
    static HOLD_MS: AtomicU64 = AtomicU64::new(0);

    fn holder(_: usize) {
        while !STOP.load(Ordering::Acquire) {
            blkbusy_hold_loan(HOLD_MS.load(Ordering::Relaxed), &HELD);
            crate::arch::sched::sleep_ms(3);
        }
        OVER.store(true, Ordering::Release);
    }

    /// Another task keeps the controller for `ms` from now on: in one piece, or `short` = 60 ms at a time with 3 ms between.
    pub fn hold_for(ms: u64, short: bool) {
        fn once(ms: usize) {
            blkbusy_hold_loan(ms as u64, &HELD);
        }
        fn often(ms: usize) {
            let t0 = crate::arch::ms();
            while crate::arch::ms() - t0 < ms as u64 {
                blkbusy_hold_loan(60, &HELD);
                crate::arch::sched::sleep_ms(3);
            }
        }
        HELD.store(0, Ordering::Release);
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::spawn("busylog", if short { often } else { once }, ms as usize, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL);
        let t0 = crate::arch::ms();
        while HELD.load(Ordering::Acquire) == 0 && crate::arch::ms() - t0 < 10_000 {
            crate::arch::sched::sleep_ms(1);
        }
        serial_println!("[usbturn] the controller is kept for {} ms short={}", ms, short);
    }

    /// The task whose writes of block 0, where the lock of a volume is, answer busy (0 = none), and the block's first sector.
    static SLOT_TID: AtomicU64 = AtomicU64::new(0);
    static SLOT_LBA: AtomicU64 = AtomicU64::new(0);

    pub fn slot_busy(on: bool) {
        SLOT_LBA.store(mount_bound_handle().and_then(|h| locate_on(h).ok()).map_or(u64::MAX, |s| s.base_lba), Ordering::Relaxed);
        SLOT_TID.store(if on { crate::arch::sched::current_id().unwrap_or(0) } else { 0 }, Ordering::Release);
    }

    pub(super) fn refuses(lba: u64) -> bool {
        let t = SLOT_TID.load(Ordering::Acquire);
        t != 0 && lba == SLOT_LBA.load(Ordering::Relaxed) && crate::arch::sched::current_id() == Some(t)
    }

    fn save(i: u32) -> bool {
        crate::fs::bootdisk::live_table().write("/var/log/usbturn", 0, &[i as u8; 9000], crate::fs::vfs::KERNEL_PRINCIPAL).is_ok()
    }

    /// `n` saves against a holder of `ms`: how many were made, was the volume closed, the longest (ms).
    fn run(n: u32, ms: u64) -> (u32, bool, u64) {
        STOP.store(false, Ordering::Release);
        OVER.store(false, Ordering::Release);
        HELD.store(0, Ordering::Release);
        HOLD_MS.store(ms, Ordering::Relaxed);
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::spawn("usbturn-hold", holder, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL);
        let t0 = crate::arch::ms();
        while HELD.load(Ordering::Acquire) != 1 && crate::arch::ms() - t0 < 10_000 {
            crate::arch::sched::sleep_ms(1);
        }
        let (mut ok, mut shut, mut max) = (0, false, 0);
        for i in 0..n {
            let t = crate::arch::ms();
            ok += save(i) as u32;
            shut |= writeheal::shut();
            max = max.max(crate::arch::ms() - t);
        }
        STOP.store(true, Ordering::Release);
        while !OVER.load(Ordering::Acquire) && crate::arch::ms() - t0 < 60_000 {
            crate::arch::sched::sleep_ms(5);
        }
        (ok, shut, max)
    }

    /// Saves without a pause, 100 of 5 ms each, and one that asks for the controller all the while, as a photo transfer or a read
    /// does. `(how often it had it, its longest wait in ms)`
    fn stream() -> (u64, u64) {
        static GOT: AtomicU64 = AtomicU64::new(0);
        static MAX: AtomicU64 = AtomicU64::new(0);
        fn asker(_: usize) {
            while !STOP.load(Ordering::Acquire) {
                HELD.store(1, Ordering::Release);
                let t = crate::arch::ms();
                let ok = usbturn::ask();
                if !STOP.load(Ordering::Acquire) {
                    GOT.fetch_add(ok as u64, Ordering::AcqRel);
                    MAX.fetch_max(crate::arch::ms() - t, Ordering::AcqRel);
                }
            }
            OVER.store(true, Ordering::Release);
        }
        STOP.store(false, Ordering::Release);
        OVER.store(false, Ordering::Release);
        HELD.store(0, Ordering::Release);
        GOT.store(0, Ordering::Release);
        MAX.store(0, Ordering::Release);
        let mut spawned = false;
        let t0 = crate::arch::ms();
        for _ in 0..100 {
            let turn = usbturn::take(BlockHandle::Global);
            if !spawned {
                // It asks for the first time while a save has the controller.
                spawned = true;
                let me = crate::arch::percpu::this_cpu().cpu_index as usize;
                crate::arch::sched::spawn("usbturn-ask", asker, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL);
                while HELD.load(Ordering::Acquire) == 0 && crate::arch::ms() - t0 < 1_000 {
                    core::hint::spin_loop();
                }
            }
            let _ = wait::bounded(5, || false);
            drop(turn);
        }
        let got = GOT.load(Ordering::Acquire);
        MAX.fetch_max(if got == 0 { crate::arch::ms() - t0 } else { 0 }, Ordering::AcqRel);
        STOP.store(true, Ordering::Release);
        while !OVER.load(Ordering::Acquire) && crate::arch::ms() - t0 < 20_000 {
            crate::arch::sched::sleep_ms(5);
        }
        (got, MAX.load(Ordering::Acquire))
    }

    /// One task keeps the controller for a call of 200 ms, with a command every 5 ms, as a save does. Another core asks for it with
    /// interrupts off meanwhile. `(asked, refused, longest wait us, commands of the call, of them not right)`
    fn lend() -> (u32, u32, u64, u64, u64) {
        static STATE: AtomicU8 = AtomicU8::new(0);
        static DONE: AtomicU64 = AtomicU64::new(0);
        static BAD: AtomicU64 = AtomicU64::new(0);
        fn read() -> Option<alloc::vec::Vec<u8>> {
            let mut b = alloc::vec![0u8; 64 * 512];
            super::handle_read_multi(BlockHandle::Global, 0, &mut b).is_ok().then_some(b)
        }
        fn keeper(_: usize) {
            let first = read();
            let Ok(Some(turn)) = usbturn::take(BlockHandle::Global) else { return STATE.store(3, Ordering::Release) };
            STATE.store(1, Ordering::Release);
            let t0 = crate::arch::ms();
            while crate::arch::ms() - t0 < 200 {
                let b = read();
                DONE.fetch_add(1, Ordering::Relaxed);
                BAD.fetch_add((b.is_none() || b != first) as u64, Ordering::Relaxed);
                let _ = wait::bounded(5, || false);
            }
            STATE.store(2, Ordering::Release);
            drop(turn);
        }
        STATE.store(0, Ordering::Relaxed);
        DONE.store(0, Ordering::Relaxed);
        BAD.store(0, Ordering::Relaxed);
        let mut b = alloc::vec![0u8; 64 * 512];
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::spawn_stack("usblend", keeper, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
        let t0 = crate::arch::ms();
        while STATE.load(Ordering::Acquire) == 0 && crate::arch::ms() - t0 < 10_000 {
            crate::arch::sched::sleep_ms(1);
        }
        let (mut n, mut no, mut max) = (0, 0, 0);
        while STATE.load(Ordering::Acquire) == 1 {
            let (ok, us) = crate::arch::without_interrupts(|| {
                let t = crate::hidstall::now_us();
                (super::handle_read_multi(BlockHandle::Global, 0, &mut b).is_ok(), crate::hidstall::now_us() - t)
            });
            if STATE.load(Ordering::Acquire) != 1 {
                break; // it may have been asked after the call's end
            }
            n += 1;
            no += !ok as u32;
            max = max.max(us);
            crate::arch::sched::sleep_ms(3);
        }
        (n, no, max, DONE.load(Ordering::Relaxed), BAD.load(Ordering::Relaxed))
    }

    /// Two tasks on two cores take the controller and give it back, for `ms` each: `(times, holds left on a core that nobody has)`.
    fn holdword(ms: u64) -> (u64, u64) {
        static LEFT: AtomicU64 = AtomicU64::new(0);
        static TIMES: AtomicU64 = AtomicU64::new(0);
        static ENDED: AtomicU8 = AtomicU8::new(0);
        /// The one with interrupts off (`arg` odd) asks without a pause, and so gets it in the moment it is given back.
        fn work(arg: usize) {
            let t0 = crate::arch::ms();
            while crate::arch::ms() - t0 < (arg / 2) as u64 {
                let got = if arg % 2 == 1 { crate::arch::without_interrupts(usbturn::ask) } else { usbturn::ask() };
                let left = crate::arch::without_interrupts(|| {
                    let held = crate::arch::sched::preemptoff::witness().0;
                    if held {
                        crate::arch::sched::preemptoff::enable(); // given back here, or this core would not be preempted again
                    }
                    held
                });
                TIMES.fetch_add(got as u64, Ordering::Relaxed);
                LEFT.fetch_add(left as u64, Ordering::Relaxed);
            }
            ENDED.fetch_add(1, Ordering::Release);
        }
        LEFT.store(0, Ordering::Relaxed);
        TIMES.store(0, Ordering::Relaxed);
        ENDED.store(0, Ordering::Relaxed);
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        let one = crate::arch::sched::sibling_online_cpu(me);
        crate::arch::sched::spawn("holdword", work, ms as usize * 2, one, crate::arch::sched::PRIO_NORMAL);
        crate::arch::sched::spawn("holdword", work, ms as usize * 2 + 1, me, crate::arch::sched::PRIO_NORMAL);
        while ENDED.load(Ordering::Acquire) != 2 {
            crate::arch::sched::sleep_ms(20);
        }
        (TIMES.load(Ordering::Relaxed), LEFT.load(Ordering::Relaxed))
    }

    /// `tests savestream`: 40 s of saves without a pause, by a task of its own, for a test typed after it.
    pub fn savestream() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        /// Its end (1) or not (0).
        static FAT: AtomicU8 = AtomicU8::new(0);
        /// The same on a second USB stick: whoever saves there meets the first one's hold of the controller.
        fn fat(_: usize) {
            let (mt, k) = (crate::fs::bootdisk::live_table(), crate::fs::vfs::KERNEL_PRINCIPAL);
            let Some(name) = crate::fs::removable::mounted_names().into_iter().next() else {
                serial_println!("[savestream] fat: not run (no second stick)");
                FAT.store(1, Ordering::Release);
                return;
            };
            let f = &alloc::format!("/volumes/{}/SAVESTRM.TMP", name);
            match mt.create(f, crate::fs::vfs::NodeKind::File, k) {
                Err(e) => serial_println!("[savestream] fat: not run ({:?})", e),
                Ok(_) => {
                    let (t0, mut n, mut bad) = (crate::arch::ms(), 0u32, 0u32);
                    while crate::arch::ms() - t0 < 40_000 {
                        let t = crate::arch::ms();
                        n += 1;
                        if let Err(e) = mt.write(f, 0, &[n as u8; 9000], k) {
                            if bad < 8 {
                                serial_println!("[savestream] fat refused at_ms={} after_ms={} had={:?} {:?}", t - t0, crate::arch::ms() - t, usbturn::had(), e);
                            }
                            bad += 1;
                        }
                    }
                    let gone = mt.unlink(f, k).is_ok();
                    serial_println!("[savestream] fat: saves={} refused={} removed={}", n, bad, gone as u8);
                }
            }
            FAT.store(1, Ordering::Release);
        }
        fn work(_: usize) {
            let me = crate::arch::percpu::this_cpu().cpu_index as usize;
            FAT.store(0, Ordering::Release);
            crate::arch::sched::spawn_stack("savestream-fat", fat, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
            let (t0, mut n, mut bad) = (crate::arch::ms(), 0u32, 0u32);
            while crate::arch::ms() - t0 < 40_000 {
                n += 1;
                let t = crate::arch::ms();
                let r = crate::fs::bootdisk::live_table().write("/var/log/usbturn", 0, &[n as u8; 9000], crate::fs::vfs::KERNEL_PRINCIPAL);
                if let Err(e) = r {
                    if bad < 8 {
                        serial_println!("[savestream] refused at_ms={} after_ms={} shut={} core_held={} had={:?} {:?}", t - t0, crate::arch::ms() - t, writeheal::shut() as u8, crate::arch::sched::preemptoff::witness().0 as u8, usbturn::had(), e);
                    }
                    bad += 1;
                }
            }
            while FAT.load(Ordering::Acquire) == 0 {
                crate::arch::sched::sleep_ms(20);
            }
            serial_println!(":: SAVESTREAM: saves={} refused={} ms={} ::", n, bad, crate::arch::ms() - t0);
            BUSY.store(false, Ordering::Release);
        }
        let mt = crate::fs::bootdisk::live_table();
        if mt.stat("/var/log/usbturn").is_err() {
            let _ = mt.create("/var/log/usbturn", crate::fs::vfs::NodeKind::File, crate::fs::vfs::KERNEL_PRINCIPAL);
        }
        if BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::spawn_stack("savestream", work, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
        serial_println!("[savestream] begun");
    }

    /// On a task of its own: the one that types it is the one that draws, which has 100 ms for a whole save.
    pub fn selftest() {
        static DONE: AtomicBool = AtomicBool::new(true);
        fn work(_: usize) {
            saves();
            DONE.store(true, Ordering::Release);
        }
        if !DONE.swap(false, Ordering::AcqRel) {
            return serial_println!(":: USBTURN: -> SKIP (it runs already) ::");
        }
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::spawn_stack("usbturn-save", work, 0, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
        while !DONE.load(Ordering::Acquire) {
            crate::arch::sched::sleep_ms(20);
        }
    }

    fn saves() {
        if !crate::arch::without_interrupts(|| *LAST_BOUND.lock()).is_some_and(usbturn::on_usb) {
            return serial_println!(":: USBTURN: -> SKIP (the system volume is not on a USB disk) ::");
        }
        let mt = crate::fs::bootdisk::live_table();
        let k = crate::fs::vfs::KERNEL_PRINCIPAL;
        if mt.stat("/var/log/usbturn").is_err() && mt.create("/var/log/usbturn", crate::fs::vfs::NodeKind::File, k).is_err() {
            return serial_println!(":: USBTURN: -> SKIP (no place for its file) ::");
        }
        OFF.store(true, Ordering::Release);
        let (without, without_shut, _) = run(12, 60);
        OFF.store(false, Ordering::Release);
        writeheal::wait_open(20_000);
        let (ok, shut, max) = run(12, 60);
        let (dead, dead_shut, dead_ms) = run(1, 12_000);
        let again = save(99);
        let _ = crate::fs::bootdisk::live_table().unlink("/var/log/usbturn", crate::fs::vfs::KERNEL_PRINCIPAL);
        usbturn::NO_GAP.store(true, Ordering::Release);
        let (was, was_ms) = stream();
        usbturn::NO_GAP.store(false, Ordering::Release);
        let (got, got_ms) = stream();
        serial_println!(
            ":: USBTURNFAIR: saves=100 control={} control_wait_ms={} others={} wait_ms={} -> {} ::",
            was, was_ms, got, got_ms, if was < 50 && got >= 80 && got_ms < 40 { "PASS" } else { "FAIL" }
        );
        usbturn::HOLD_LATE.store(true, Ordering::Release);
        let (old_n, old) = holdword(2_000);
        usbturn::HOLD_LATE.store(false, Ordering::Release);
        let (n, left) = holdword(2_000);
        serial_println!(
            ":: HOLDWORD: control_times={} control_left={} times={} left={} -> {} ::",
            old_n, old, n, left, if left != 0 { "FAIL" } else if old == 0 || n < 1000 { "NOT RUN reason=the-two-never-met" } else { "PASS" }
        );
        usbturn::NO_LENDING.store(true, Ordering::Release);
        let (was_n, was_no, was_us, ..) = lend();
        usbturn::NO_LENDING.store(false, Ordering::Release);
        let (n, no, us, own, own_bad) = lend();
        serial_println!(
            ":: USBLEND: control_asked={} control_refused={} control_max_us={} asked={} refused={} max_us={} call_commands={} call_bad={} -> {} ::",
            was_n, was_no, was_us, n, no, us, own, own_bad,
            if no != 0 || own_bad != 0 { "FAIL" } else if was_no == 0 || n < 10 || own < 10 { "NOT RUN reason=nobody-asked-meanwhile" } else { "PASS" }
        );
        let pass = ok == 12 && !shut && dead == 0 && !dead_shut && dead_ms < 9_000 && again;
        serial_println!(
            ":: USBTURN: control={}/12 closed={} saves={}/12 closed={} max_ms={} kept_from_it={} closed={} ms={} after={} -> {} ::",
            without, without_shut as u8, ok, shut as u8, max, if dead == 0 { "refused" } else { "made" }, dead_shut as u8, dead_ms, if again { "made" } else { "FAIL" },
            if !pass { "FAIL" } else if without > 6 { "NOT RUN reason=controller-not-held" } else { "PASS" }
        );
    }
}

/// The lock of the volume on `handle` as the disk has it now, not as the mount remembers it: `None` = it has none.
pub fn lock_on_disk(handle: block::BlockHandle) -> Result<Option<::unafs::KeySlot>, ()> {
    let span = locate_on(handle).map_err(|_| ())?;
    let mut b0 = alloc::vec![0u8; ::unafs::BLOCK_SIZE as usize];
    for i in 0..8 {
        if handle_read_multi(handle, span.base_lba, &mut b0).is_ok() {
            return ::unafs::KeySlot::parse(&b0).map_err(|_| ());
        }
        nap(50 * i);
    }
    Err(())
}

/// A sleep on either architecture.
pub fn nap(ms: u64) {
    #[cfg(target_arch = "x86_64")]
    crate::arch::sched::sleep_ms(ms);
    #[cfg(not(target_arch = "x86_64"))]
    crate::arch::sched::sleep_ticks(ms.div_ceil(4));
}
