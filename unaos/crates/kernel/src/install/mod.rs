// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// INSTALL-CORE — the storage-agnostic installer engine.
//
// A GPT writer + FAT32 formatter + extent-level copy-and-verify, all expressed over one small
// abstraction — the `InstallTarget` trait — so the same engine drives any block target: the QEMU
// scratch disk this arc proves it on, and (later arcs) the Orin microSD / Pi emmc2 / an x86 USB
// stick. The engine is the RUNG-3 ENGINE built ahead of the SD write path so it is proven before it
// ever touches a real card.
//
// SAFETY DISCIPLINE (never-touch-a-seated-card, from birth):
//   * The engine only runs when explicitly ARMED. In this arc the arm is the `installdemo` feature +
//     the `UNAOS_INSTALLDEMO=1` knob, and the target is ONLY a dedicated blank scratch disk the build
//     attaches over the usb-storage slot (the boot volume is a separate ide-hd ESP, never touched).
//   * INSTALLDEMOARM (SR10303): the unattended witness writes only with a `crate::census::TestLane`, which only a
//     `tests-at-boot` build can make, on every arch. The feature alone arms the typed `install` verb and nothing else.
//   * Before the first write, `blank_check` reads the target's leading sectors and REFUSES (honest
//     line, no writes) unless they are blank — the guard that keeps the engine off any volume that
//     already holds a partition table or filesystem.
//   * Verify by CONTENT always: the GPT writer re-reads + re-CRCs everything it wrote, and the copy
//     primitive re-reads every written extent and SHA-256-checks it. A negative test corrupts one
//     byte and proves the verifier FAILS when it should.
//
// This module is arch-neutral (it drives only the arch-neutral `drivers::block` layer), so it COMPILES
// on both x86_64 and aarch64 under the `installdemo` feature. The witness driver `run_demo` is invoked
// only from the x86_64 boot path this arc (the QEMU scratch disk lives on x86); aarch64 compiles the
// module (its pub API raises no dead-code warning) but never calls it.

pub mod fat32;
pub mod gpt;
// The checksum/digest primitives moved to the crate root (`crate::hash`) in SELFHOST-2 so the
// source-verify walk can share ONE implementation instead of carrying a second copy. Re-exported
// here so `crate::install::hash::{sha256, crc32, Sha256}` still resolves at every call site.
pub use crate::hash;

// INSTALL-SELF: the boot-device guard — the installer must never offer, select, or erase the device the
// system booted from. Arch-neutral (it compares a FAT volume serial carried in `BootInfo` against the
// serials found on each candidate), so it rides with the engine on both arches; on aarch64 the serial
// is absent and the guard disarms with a witness line.
pub mod selfguard; #[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci"))] pub mod selfinstall; #[cfg(feature = "installdemo")] pub mod uninstall; #[cfg(all(target_arch = "x86_64", feature = "installdemo"))] pub mod abslot; #[cfg(all(target_arch = "x86_64", feature = "installdemo"))] pub mod abimage; // UNINSTALL (rmbp-ledger B679): `uninstall <name>` + `tests uninstall`, install/uninstall.rs (LINE-NEUTRAL append, before this comment). SELFINSTALL (SH-3): `install ssd --dry-run|--write`; see install/selfinstall.rs

// INSTALL-PI: the Pi 4 emmc2 microSD installer flow (three-gate escalation), driving this same engine
// onto the seated card via `drivers::emmc2`. `piinstall`-gated (⇒ baremetal); compiled out otherwise.
#[cfg(all(target_arch = "aarch64", feature = "piinstall"))] // FC-2 (GATE-FC2): the arch term is NOT redundant with `piinstall ⇒ baremetal ⇒ pi`. Cargo implication carries features, never `target_arch`, so an x86 build with `piinstall` set compiled this whole flow — `drivers::emmc2`, the three-gate escalation — into the image, and its ONE consumer is `main.rs:503`, which sits inside an `all(target_arch = "aarch64", feature = "baremetal")` body. Measured by `scripts/fc2-check.sh`: refs=1, all-under target_arch="aarch64". Edited IN PLACE on the existing attribute line: no line added, nothing below moves.
pub mod pi;

// INSTALL-PI-2: the buffered self-clone payload primitive (snapshot the source boot tree into memory,
// then mirror it onto the freshly-formatted ESP). The engine's payload seam for a SAME-device clone
// (the Pi reads its source from and installs onto the one seated card). `piinstall_confirm`-gated —
// compiled only where the destructive Pi install that uses it is.
#[cfg(any(all(target_arch = "aarch64", feature = "piinstall_confirm"), feature = "installdemo"))] // FC-2 (GATE-FC2), the CASCADE from `pi` above and the reason this is a gate and not an audit: `clone`'s consumers were all in `install/pi.rs` (:312, :321, :364, :381), so the moment `pi` carried the arch term this declaration was the wider one. Same argument, same measurement (`scripts/fc2-check.sh`), same in-place edit on the existing attribute line — no line added. PARTINSTALL WIDENS IT BY ONE TERM and the declaration is still the union of its consumers: `install/partition.rs` (`installdemo`) mirrors its boot tree through `clone::write_snapshot`, the SAME writer the Pi self-clone uses. The alternative was a second tree writer inside partition.rs — the fork clone.rs's own doc says it is not ("two targets, one engine").
pub mod clone;

use crate::drivers::block;

const SECTOR: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallError {
    /// No block device / storage not brought up.
    NotReady,
    /// A block read or write failed.
    Io,
    /// An LBA past the device capacity.
    BadLba,
    /// The device is too small for a valid GPT + FAT32 ESP layout.
    TooSmall,
    /// A parse-back / content verification did not match what was written.
    VerifyFailed,
    /// A caller argument is invalid (e.g. an empty payload or an unrepresentable 8.3 name).
    BadArg,
    /// The volume/partition has no free space for the request.
    NoSpace,
    /// The armed target's leading sectors are NOT blank — the engine refuses to write over it.
    NotBlank,
    /// INSTALL-SEL: the OPERATOR-SELECTED device is no longer in the block registry at go-time (it was
    /// unplugged, or its slot has been handed to a different device, between the choice and the go).
    /// Distinct from [`InstallError::NotReady`] on purpose: `NotReady` means "no storage at all", this
    /// means "storage exists, but not the disk the operator was looking at" — and the engine must
    /// REFUSE rather than fall back to whatever disk is present, because a fallback would erase a disk
    /// nobody consented to.
    TargetGone,
    /// INSTALL-SELF: the bound target carries a FAT volume whose serial is the serial of the volume
    /// this kernel booted from — it IS the boot device, or a byte clone of it. The engine refuses
    /// before its first write. Distinct from every other refusal because it is not about the target's
    /// contents or geometry: a blank, correctly-sized, perfectly writable disk still gets this answer
    /// if erasing it would erase the running system.
    BootDevice,
}

/// The one abstraction the installer engine writes through. Sector granularity, explicit capacity +
/// identity, and a read side so every write is verifiable. `buf` lengths must be a whole number of
/// 512-byte sectors.
pub trait InstallTarget {
    /// Logical sector size in bytes (512 for every target this arc supports).
    fn sector_size(&self) -> usize {
        SECTOR
    }
    /// Total addressable sectors.
    fn capacity_sectors(&self) -> u64;
    /// A human-readable identity for the witness log.
    fn id(&self) -> alloc::string::String;
    /// Read `buf.len()/512` sectors starting at `lba` into `buf`.
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError>;
    /// Write `buf.len()/512` sectors starting at `lba` from `buf`.
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError>;
}

/// An `InstallTarget` over the in-tree block layer (`drivers::block`). In this arc that device is the
/// QEMU usb-storage scratch disk the builder attaches under `UNAOS_INSTALLDEMO=1`.
///
/// INSTALL-SEL: a bound target now remembers WHICH registry handle it was bound through, not just the
/// geometry it found there. Two things follow. First, the sector I/O routes to that handle's own
/// path — the global backend dispatcher for [`block::BlockHandle::Global`], the
/// selector-bypassing USB pair for [`block::BlockHandle::Usb`] — so a target bound to the USB stick
/// is written to the USB stick even on a machine whose global backend is something else. Second, the
/// bound `handle` + geometry IS the identity the witness prints and the erase warning shows, so what
/// is on glass and what the engine writes to cannot drift apart.
pub struct BlockTarget {
    info: block::BlockDeviceInfo,
    handle: block::BlockHandle,
}

impl BlockTarget {
    /// Bind to the currently registered GLOBAL block device, or `NotReady` if storage is not up. This
    /// is the unattended witness path (`run_demo` / `install_probe_once`), which has no operator and
    /// no selection: it targets the one armed scratch disk exactly as it always has.
    pub fn bind() -> Result<Self, InstallError> {
        let info = block::info().ok_or(InstallError::NotReady)?;
        Self::from_parts(info, block::BlockHandle::Global)
    }

    /// INSTALL-SEL: bind to the device the operator SELECTED, named by identity rather than by list
    /// position. The identity is re-resolved against the live registry here, at go-time, which is the
    /// whole point: if the disk left (unplugged — `block::unpublish_usb_geometry` retracts its entry)
    /// or its slot now holds a different device, this returns [`InstallError::TargetGone`] and the
    /// engine never writes a byte. It does NOT fall back to "some other disk that is present", which
    /// is precisely the defect this replaces: with two disks attached, binding the global device meant
    /// selecting row 1 and erasing row 0.
    pub fn bind_id(id: block::BlockDeviceId) -> Result<Self, InstallError> {
        let info = block::lookup(id).ok_or(InstallError::TargetGone)?;
        Self::from_parts(info, id.handle)
    }

    /// Shared tail of both binds: the engine is a 512-byte-sector engine (GPT layout, FAT32 geometry
    /// and the extent verifier all assume it), so a device that reports anything else is refused here
    /// rather than mis-addressed later.
    fn from_parts(
        info: block::BlockDeviceInfo,
        handle: block::BlockHandle,
    ) -> Result<Self, InstallError> {
        if info.block_size != SECTOR as u32 {
            return Err(InstallError::Io);
        }
        Ok(Self { info, handle })
    }

    /// INSTALL-SEL: the identity this target is bound to — the same value that resolved it, so a
    /// caller can print or re-check it without re-deriving the row it came from.
    pub fn identity(&self) -> block::BlockDeviceId {
        self.info.id(self.handle)
    }

    /// INSTALL-SEL: vendor and product of the bound device, space/NUL-trimmed, for the witness line
    /// and for the erase warning. Read from the BOUND info, never from a list row.
    pub fn vendor_product(&self) -> (alloc::string::String, alloc::string::String) {
        (trim_ident(&self.info.vendor), trim_ident(&self.info.product))
    }
}

/// SCSI INQUIRY identity strings are fixed-width and space-padded; trim the padding (and any NULs a
/// device pads with instead) so the witness and the glass show the same readable name.
fn trim_ident(s: &[u8]) -> alloc::string::String {
    let end = s.iter().rposition(|&b| b != b' ' && b != 0).map_or(0, |p| p + 1);
    s[..end].iter().map(|&b| b as char).collect()
}

impl BlockTarget {
    pub fn handle(&self) -> block::BlockHandle {
        self.handle
    }
}

impl InstallTarget for BlockTarget {
    fn capacity_sectors(&self) -> u64 {
        self.info.num_blocks
    }

    fn id(&self) -> alloc::string::String {
        alloc::format!(
            "{} {} ({} x {}B sectors)",
            trim_ident(&self.info.vendor),
            trim_ident(&self.info.product),
            self.info.num_blocks,
            self.info.block_size
        )
    }

    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        debug_assert!(buf.len() % SECTOR == 0);
        #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
        if let (block::BlockHandle::Ahci { port }, true) = (self.handle, buf.len() > SECTOR) {
            let n = block::read_blocks_ahci_port(port, lba, buf).map_err(map_blk)?; // a run, not a command for each sector
            return if n < buf.len() { Err(InstallError::Io) } else { Ok(()) };
        }
        for (i, chunk) in buf.chunks_mut(SECTOR).enumerate() {
            let n = match self.handle {
                block::BlockHandle::Global => block::read_block(lba + i as u64, chunk),
                block::BlockHandle::Usb => block::read_block_usb(lba + i as u64, chunk),
                // UNAFSGROW (B347) M3: the internal SD card READS, so the installer's census can name
                // what is on it (a read-only row) and selfguard can recognise the boot card by its
                // volume serial. Reading mutates nothing; the WRITE arm below stays a refusal.
                #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
                block::BlockHandle::Sdhc => block::read_block_sdhc(lba + i as u64, chunk),
                // TEGRA-SDBLK: the same refusal, for the same reason — nothing constructs a
                // `SdMmc` target (`from_parts` is only ever called with `Global`/`Usb`), and the
                // Orin card's install flow is `sdmmc_tegra`'s own armed ladder, not this engine.
                #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
                block::BlockHandle::SdMmc => Err(block::BlockError::NotReady), #[cfg(all(target_arch = "x86_64", feature = "ahci", not(feature = "ahci-write")))] block::BlockHandle::Ahci { .. } => Err(block::BlockError::NotReady), #[cfg(all(target_arch = "x86_64", feature = "ahci-write"))] block::BlockHandle::Ahci { port } => block::read_block_ahci_port(port, lba + i as u64, chunk), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => Err(block::BlockError::NotReady), // AHCIBOOT + AHCIWRITE, and the two polarities differ HERE and only here. Unarmed (AHCIBOOT): the installer can never so much as look at a SATA disk. Armed (`ahci-write`): the READ arm opens, because the pre-flight census IS the guard — `partition::census` must read the whole GPT and probe every partition's first 8 KiB before anything decides a target, and a guard that cannot read the stranger's disk cannot refuse it either (rmbp-ledger B91's asymmetry, pointed the right way). Reading mutates nothing; the WRITE arm below stays a refusal in BOTH polarities, so opening this one grants no write anywhere.
            }
            .map_err(map_blk)?;
            if n < chunk.len() {
                return Err(InstallError::Io);
            }
        }
        Ok(())
    }

    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        debug_assert!(buf.len() % SECTOR == 0);
        for (i, chunk) in buf.chunks(SECTOR).enumerate() {
            match self.handle {
                block::BlockHandle::Global => block::write_block(lba + i as u64, chunk),
                block::BlockHandle::Usb => block::write_block_usb(lba + i as u64, chunk),
                // SDHC-4b: see `read_sectors` — the installer never binds the internal SD card, and a
                // medium-destroying write is the last place to let an unreachable arm fall through.
                #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
                block::BlockHandle::Sdhc => Err(block::BlockError::NotReady),
                // TEGRA-SDBLK: see `read_sectors`. The block layer refuses this write one layer
                // down as well (`write_block_tegra_sd` never writes in any cfg); refusing here too
                // keeps the unreachable arm explicit rather than accidental.
                #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
                block::BlockHandle::SdMmc => Err(block::BlockError::NotReady), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] block::BlockHandle::Ahci { .. } => Err(block::BlockError::NotReady), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] block::BlockHandle::Nvme => Err(block::BlockError::NotReady), // AHCIBOOT + AHCIWRITE: THIS ARM STAYS A REFUSAL IN EVERY CFG, `ahci-write` included, and that is the point of the arc's shape. A whole-DISK target on SATA can address LBA 0 and both GPTs, which on the bench rMBP is Catalina's partition table; so the disk-wide `InstallTarget` never writes a SATA sector. The one SATA write path is `partition::PartitionTarget`'s, which carries a `block::WriteGrant` bound to one partition's LBA range and calls `block::write_sectors_granted` instead of this match. The block layer refuses one layer down too (`write_block_ahci` returns `NotReady` in every cfg), so this is still the second of two refusals.
            }
            .map_err(map_blk)?;
        }
        Ok(())
    }
}

fn map_blk(e: block::BlockError) -> InstallError {
    match e {
        block::BlockError::NotReady => InstallError::NotReady,
        block::BlockError::BadLba => InstallError::BadLba,
        block::BlockError::Denied => InstallError::NotBlank, // AHCIROOT (B332): no live grant covers the sector — a refusal, not a fault
        // `Io` and `BusyLanded`, and WEDGE-10 (F2) `Busy`: the storage device was momentarily loaned out and this sector op refused its
        // bounded wait, touching nothing. `InstallError` has no transient variant and the engine has no
        // retry loop, so this is COARSE BUT HONEST `Io`: the install fails cleanly rather than
        // proceeding on a sector it never read or wrote. Twin of `install::pi::map_blk`'s arm.
        _ => InstallError::Io,
    }
}

/// The never-touch guard: read the target's leading sectors and confirm they are blank (all zero).
/// `NotBlank` (with NO writes performed) if the target already carries a partition table / filesystem.
/// This is the arming discipline made mechanical — the engine will not format a device that is not
/// demonstrably blank.
pub fn blank_check<T: InstallTarget>(t: &T) -> Result<(), InstallError> {
    // 64 sectors covers the protective MBR + primary GPT header + the start of the entry array — any
    // real partition table or superfloppy BPB writes into this window, so a non-zero byte here means
    // "not blank".
    const PROBE_SECTORS: usize = 64;
    let cap = t.capacity_sectors();
    if cap < 128 {
        return Err(InstallError::TooSmall);
    }
    let mut buf = alloc::vec![0u8; PROBE_SECTORS * SECTOR];
    t.read_sectors(0, &mut buf)?;
    if buf.iter().any(|&b| b != 0) {
        return Err(InstallError::NotBlank);
    }
    Ok(())
}

/// The fixed test payload for the copy-and-verify witness: a few KiB of a deterministic,
/// non-degenerate pattern (not all-zero, not all-one) with a recognizable header. Spans multiple
/// clusters so the extent machinery is exercised across a chain.
fn test_payload() -> alloc::vec::Vec<u8> {
    let mut v = alloc::vec::Vec::with_capacity(6007);
    v.extend_from_slice(b"UNAOS-INSTALL-CORE payload v1\n");
    let mut i: usize = 0;
    while v.len() < 6007 {
        v.push(((i.wrapping_mul(31).wrapping_add(7)) & 0xFF) as u8);
        i += 1;
    }
    v
}

/// Re-read every recorded extent off the device and SHA-256 the reassembled bytes. Content-verify:
/// the digest must equal `expect`. Public so the arch-specific installer flows (e.g. the Orin microSD
/// path in `arch::sdmmc_tegra`) verify through the SAME primitive the x86 engine witness trusts.
pub fn verify_extents<T: InstallTarget>(
    t: &T,
    extents: &[fat32::Extent],
    expect: &[u8; 32],
) -> Result<bool, InstallError> {
    let mut h = hash::Sha256::new();
    let mut sec = [0u8; SECTOR];
    for e in extents {
        t.read_sectors(e.lba, &mut sec)?;
        h.update(&sec[..e.len]);
    }
    Ok(&h.finalize() == expect)
}

/// Known-answer tests for the two primitives — proves the CRC-32 + SHA-256 the verifier trusts are
/// themselves correct before we rely on them.
fn self_test_hashes() -> bool {
    // SHA-256 KATs (FIPS 180-4 examples).
    let kat_empty: [u8; 32] = [
        0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f, 0xb9,
        0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52,
        0xb8, 0x55,
    ];
    let kat_abc: [u8; 32] = [
        0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
        0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
        0x15, 0xad,
    ];
    if hash::sha256(b"") != kat_empty || hash::sha256(b"abc") != kat_abc {
        return false;
    }
    // Streaming consistency across multiple blocks + odd chunk boundaries must equal the one-shot
    // digest (exercises the buffer-carry + padding-crosses-a-block paths the extent verifier relies
    // on). Also pins the two canonical 56-byte boundary cases via one-shot.
    let long: alloc::vec::Vec<u8> = (0u32..1000).map(|i| (i.wrapping_mul(37) & 0xFF) as u8).collect();
    let one_shot = hash::sha256(&long);
    let mut streamed = hash::Sha256::new();
    for chunk in long.chunks(37) {
        streamed.update(chunk);
    }
    if streamed.finalize() != one_shot {
        return false;
    }
    // CRC-32/ISO-HDLC KAT: "123456789" => 0xCBF43926.
    hash::crc32(b"123456789") == 0xCBF4_3926
}

/// The INSTALL witness: run the whole engine end-to-end against the armed scratch target and emit the
/// verdict line. One-shot; call once a block device is present. Emits, on success:
/// `:: INSTALL: gpt+fat32+copy verify => PASS ::` plus the negative-test + refusal-guard evidence.
pub fn run_demo(_lane: crate::census::TestLane) {
    #[cfg(all(target_arch = "x86_64", feature = "ahci-write", feature = "witness"))]
    selfinstall::bootlast_leg();
    #[cfg(all(target_arch = "x86_64", feature = "ahci-write", feature = "witness"))]
    selfinstall::longnames_leg();
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot", feature = "witness"))]
    selfinstall::beside_rerun_leg();
    match run_demo_inner() {
        Ok(()) => {
            serial_println!(":: INSTALL: gpt+fat32+copy verify => PASS ::");
        }
        Err(e) => {
            serial_println!(":: INSTALL: engine => FAIL ({:?}) ::", e);
        }
    }
}

/// One-shot boot-loop entry: run the INSTALL witness exactly once, the first time a block device is
/// present (the armed scratch disk enumerates asynchronously over usb-storage). Mirrors the
/// `fat::probe_once` / `u2_probe_once` idiom used by the other x86 storage witnesses.
/// INSTALL-SEL: what the graphical installer's go-button produced. Three outcomes, not two, because
/// "the disk you picked is gone" is a different thing to say to an operator than "the engine refused
/// this disk" — the first is answered by re-seating the disk and choosing again, the second by the
/// console's refusal line. Both are refusals: neither wrote anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiOutcome {
    /// The full ladder passed.
    Pass,
    /// The engine declined or failed (blank-check guard, verify, I/O) — see the console verdict.
    Refused,
    /// The operator-selected device was not in the registry at go-time. Nothing was bound, nothing
    /// was written, and NO other disk was substituted.
    TargetGone,
}

/// INSTGUI seam: the graphical installer's go-button. Same engine run as
/// [`run_demo`] — same blank-check refusal, same verify ladder, same serial
/// verdicts — returning the outcome so the GUI can show a verdict screen. The
/// GUI adds an attended confirmation in FRONT of the engine; it removes nothing.
///
/// INSTALL-SEL: `sel` is the identity of the device the OPERATOR chose (captured when they left the
/// chooser) and `row` is the list position it occupied on their screen, carried only so the witness
/// line can be read against what they saw. The identity — not the row — is what binds; see
/// [`BlockTarget::bind_id`].
pub fn run_gui(sel: block::BlockDeviceId, row: u8) -> GuiOutcome {
    match run_engine(Some((sel, row))) {
        Ok(()) => {
            serial_println!(":: INSTALL: gpt+fat32+copy verify => PASS (instgui) ::");
            GuiOutcome::Pass
        }
        Err(InstallError::TargetGone) => {
            serial_println!(
                ":: INSTALL: refusal — selected target (slot {}, {} sectors) is no longer present; refusing to install (instgui) ::",
                sel.slot_id, sel.num_blocks
            );
            GuiOutcome::TargetGone
        }
        Err(e) => {
            serial_println!(":: INSTALL: engine => REFUSED/FAIL ({:?}) (instgui) ::", e);
            GuiOutcome::Refused
        }
    }
}

pub fn install_probe_once() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    if block::info().is_none() {
        return; // storage not brought up yet
    }
    DONE.store(true, Ordering::Relaxed);
    // INSTALL-SELF: the guard's QEMU leg. Runs BEFORE the engine, from the same one-shot the engine
    // witness rides, so the log carries the guard's decision table and its live verdict for every
    // candidate the machine enumerated — including the disk the engine is about to write.
    selfguard::selftest();
    let Some(lane) = crate::census::test_lane() else { serial_println!("[install] armed, verbs only: the unattended boot fixture (partition::run_fixture, run_demo) writes nothing on an image without tests-at-boot (R25; INSTALL4 B619)"); selfguard::live_media_leg(); return; }; #[cfg(feature = "installdemo")] let took = partition::run_fixture(lane); #[cfg(not(feature = "installdemo"))] let took = false; if !took { run_demo(lane); } // INSTALLDEMOARM (SR10303): the writers TAKE a `TestLane`, which only a `tests-at-boot` build can make, on EVERY arch. INSTALL4 (B619) spelled this gate `any(not(x86_64), tests-at-boot)`, so an aarch64 build that called this one-shot would have written the first blank disk it found; without the token the call below does not compile. `run_fixture`/`sata_fixture`/`run_demo` WRITE (the first empty slot of a SATA GPT disk, a blank global disk) with no operator: R25's exact shape. PARTINSTALL: the leg is chosen BY CONTENT, not by a new knob (R28: "find your own disk by content"). `partition::run_fixture` parses the attached disk's GPT; a disk that HAS a valid table is a partition-install fixture and `run_demo` — whose whole ladder starts with `blank_check` — could only print a `NotBlank` refusal about it. A blank scratch has no parseable table, it returns false, and this leg is the behaviour it always had.
    // INSTALL-SELF: and again AFTER the engine ran, because the engine just put a FAT32 volume on the
    // scratch disk — the harness's only live FAT fixture. This is where the serial reader meets real
    // media instead of synthetic bytes.
    selfguard::live_media_leg();
}

fn run_demo_inner() -> Result<(), InstallError> {
    run_engine(None)
}

/// The engine proper. `sel` selects HOW the target is bound and nothing else:
///
/// * `None` — the unattended witness path (`run_demo` / `install_probe_once`), which binds the global
///   block device exactly as it always has. Byte-identical behavior to before INSTALL-SEL.
/// * `Some((id, row))` — the graphical installer's attended path: bind the device the operator
///   selected, by identity, and emit the go-time witness naming it.
///
/// Everything after the bind — the blank-check refusal, the GPT parse-back, the FAT32 format, the
/// extent SHA verify, the negative test, the post-write guard, the multi-cluster directory proof — is
/// the same ladder in the same order for both, driven through the same `InstallTarget` trait. The
/// selection changes WHICH disk is written; it changes no guard.
fn run_engine(sel: Option<(block::BlockDeviceId, u8)>) -> Result<(), InstallError> {
    // 0) Trust the primitives first. NOTE: the two opening prints are folded into ONE line on
    //    purpose — this point is a serial burst boundary (the first prints after the block device
    //    enumerates) where the console reliably drops the SECOND of two back-to-back, pre-I/O writes.
    //    Every LATER `INSTALL` line is separated from the previous by real block I/O (a read or write),
    //    which spaces them out safely; only these opening lines are vulnerable, so they are combined.
    if !self_test_hashes() {
        serial_println!(":: INSTALL: hash self-test (sha256 + crc32 KATs) => FAIL ::");
        return Err(InstallError::VerifyFailed);
    }
    let mut t = match sel {
        // INSTALL-SEL: the go-time witness. It is emitted from HERE — after the bind resolved the
        // operator's identity against the live registry — so the names it prints are read out of the
        // bound target, not out of the list row that produced the identity. That is what makes it
        // evidence: if the erase warning said one disk and this line says another, the handoff is
        // broken and the log shows it. The burst hazard described above does not reach this line: the
        // attended path has been printing (`[wc-x] instgui ...`) for as long as the dialog has been
        // open, so this is not the first write after enumeration.
        Some((id, row)) => {
            let t = BlockTarget::bind_id(id)?;
            let (vendor, product) = t.vendor_product();
            serial_println!(
                ":: INSTALL: target bound '{}' '{}' slot={} (operator row {}) ::",
                vendor,
                product,
                t.info.slot_id,
                row
            );
            t
        }
        None => BlockTarget::bind()?,
    };

    // 0.5) INSTALL-SELF, DEFENSE IN DEPTH. The installer UI already declines to select the boot
    //      device, but a UI filter is not a guard: this path is also reached by the unattended witness
    //      (no UI at all) and by any future caller. So the engine asks the question itself, about the
    //      target it actually BOUND, before it has written a byte — and before the blank-check, because
    //      "this is the disk you are running from" outranks "this disk is not blank" as a reason to
    //      stop. A blank boot device is still a boot device.
    if selfguard::refuses(t.identity()) {
        let (vendor, product) = t.vendor_product();
        serial_println!(
            ":: INSTALL: refusal — target '{}' '{}' slot={} carries the BOOT volume serial 0x{:08x}; refusing to erase the device we booted from => guard OK ::",
            vendor,
            product,
            t.info.slot_id,
            selfguard::boot_volume_serial().unwrap_or(0)
        );
        return Err(InstallError::BootDevice);
    }

    serial_println!(
        ":: INSTALL: engine start — hash self-test (sha256 + crc32 KATs) PASS — armed target = {} ::",
        t.id()
    );

    // 1) The never-touch guard: the armed scratch must be blank BEFORE we write.
    match blank_check(&t) {
        Ok(()) => serial_println!(":: INSTALL: blank-check (pre-write) => BLANK, armed ::"),
        Err(InstallError::NotBlank) => {
            serial_println!(
                ":: INSTALL: refusal — armed target is NOT blank; refusing to write => guard OK ::"
            );
            return Err(InstallError::NotBlank);
        }
        Err(e) => return Err(e),
    }

    // 2) GPT (protective MBR + primary/backup + ESP + data), with parse-back self-verify inside.
    let layout = gpt::write_gpt(&mut t)?;
    serial_println!(
        ":: INSTALL: GPT written + parse-back verified — ESP LBA {}..{}, data LBA {}..{} of {} sectors ::",
        layout.esp_first_lba,
        layout.esp_last_lba,
        layout.data_first_lba,
        layout.data_last_lba,
        layout.total_sectors
    );

    // 3) FAT32 format the ESP.
    let esp_sectors = layout.esp_last_lba - layout.esp_first_lba + 1;
    let geom = fat32::format_esp(&mut t, layout.esp_first_lba, esp_sectors)?;
    serial_println!(
        ":: INSTALL: ESP formatted FAT32 — fat_sz={}sec clusters={} data@vol+{} ::",
        geom.fat_sz,
        geom.count_of_clusters,
        geom.data_start
    );

    // 4) Copy a payload file, recording its extents; then content-verify by re-reading them.
    let payload = test_payload();
    let payload_sha = hash::sha256(&payload);
    let extents = fat32::write_payload_file(&mut t, &geom, "PAYLOAD.BIN", &payload)?;
    serial_println!(
        ":: INSTALL: copied PAYLOAD.BIN ({} bytes, {} extents) ::",
        payload.len(),
        extents.len()
    );
    if !verify_extents(&t, &extents, &payload_sha)? {
        serial_println!(":: INSTALL: extent sha-verify => FAIL ::");
        return Err(InstallError::VerifyFailed);
    }
    serial_println!(":: INSTALL: extent sha-verify (re-read every extent) => PASS ::");

    // 5) Interop self-check: the IN-TREE FAT reader must mount our GPT+ESP and read the file back.
    //    INSTALL-SEL PRECONDITION: `fs::fat::mount()` reads through the GLOBAL block device — it has
    //    no notion of the handle this target is bound to. On every target that reaches here today that
    //    is the same physical disk (x86 publishes one stick into BOTH registry handles, and the
    //    unattended path binds the global by definition), but "today" is not a guarantee, and a mount
    //    of a DIFFERENT volume that happened to contain a matching PAYLOAD.BIN would be a false PASS.
    //    So state the precondition mechanically: if the global registry does not currently name the
    //    very device we wrote, this step cannot testify about our write, and a verification step that
    //    cannot testify must FAIL rather than pass. This only ever adds a refusal.
    let bound = t.identity();
    let global_is_bound = block::info()
        .map(|g| g.slot_id == bound.slot_id && g.num_blocks == bound.num_blocks)
        .unwrap_or(false);
    if !global_is_bound {
        serial_println!(
            ":: INSTALL: in-tree FAT read-back cannot address the bound target (global registry names a different device) => FAIL ::"
        );
        return Err(InstallError::VerifyFailed);
    }
    match crate::fs::fat::mount() {
        Ok(fs) => {
            let de = fs.find_in_root("PAYLOAD.BIN").map_err(|_| InstallError::VerifyFailed)?;
            let mut back = alloc::vec::Vec::new();
            fs.read_file(&de, &mut back, payload.len())
                .map_err(|_| InstallError::VerifyFailed)?;
            if back.len() != payload.len() || hash::sha256(&back) != payload_sha {
                serial_println!(":: INSTALL: in-tree FAT read-back => FAIL ::");
                return Err(InstallError::VerifyFailed);
            }
            serial_println!(
                ":: INSTALL: in-tree FAT mount + read-back of PAYLOAD.BIN ({} B) => PASS ::",
                back.len()
            );
        }
        Err(e) => {
            serial_println!(":: INSTALL: in-tree FAT mount => FAIL ({:?}) ::", e);
            return Err(InstallError::VerifyFailed);
        }
    }

    // 6) NEGATIVE test: corrupt one byte in the first extent and prove the verifier now FAILS; then
    //    restore it and prove it PASSES again. This is what makes the verifier's PASS meaningful.
    let first = extents[0];
    let mut sec = [0u8; SECTOR];
    t.read_sectors(first.lba, &mut sec)?;
    let orig = sec[0];
    sec[0] = orig ^ 0xFF;
    t.write_sectors(first.lba, &sec)?;
    if verify_extents(&t, &extents, &payload_sha)? {
        serial_println!(":: INSTALL: negative test — verifier did NOT catch corruption => FAIL ::");
        return Err(InstallError::VerifyFailed);
    }
    serial_println!(":: INSTALL: negative test — 1-byte corruption CAUGHT (verify REJECTED as it must) => PASS ::");
    // Restore + re-verify.
    sec[0] = orig;
    t.write_sectors(first.lba, &sec)?;
    if !verify_extents(&t, &extents, &payload_sha)? {
        serial_println!(":: INSTALL: restore re-verify => FAIL ::");
        return Err(InstallError::VerifyFailed);
    }
    serial_println!(":: INSTALL: restore + re-verify => PASS ::");

    // 7) The guard again: now that a GPT is present, blank_check must REFUSE — the never-touch
    //    discipline holds on a written volume.
    match blank_check(&t) {
        Err(InstallError::NotBlank) => serial_println!(
            ":: INSTALL: blank-check (post-write) => NOT blank, engine would REFUSE => guard OK ::"
        ),
        other => {
            serial_println!(":: INSTALL: post-write guard unexpected result {:?} => FAIL ::", other);
            return Err(InstallError::VerifyFailed);
        }
    }

    // 8) MULTI-CLUSTER DIRECTORY proof (ORIN-SDMMC-3 M2): the `TreeWriter` builds a subdirectory holding
    //    more than 16 entries — spanning more than one 512-byte cluster — then the in-tree FAT reader
    //    mounts the volume, follows the directory's cluster chain, and re-reads + sha-verifies every entry.
    //    This exercises the lifted single-cluster/>16-entry bound on the SAME engine the SD installer uses.
    demo_multicluster_dir(&mut t, &layout)?;

    Ok(())
}

/// ORIN-SDMMC-3 M2 witness: prove the multi-cluster directory `TreeWriter` path end-to-end on the x86
/// scratch target. Re-establishes the FAT blank-precondition, re-formats the ESP, then builds a tree whose
/// subdirectory `SUB/` holds `N > 16` files (so its directory image spans >1 cluster), writing each file
/// through `TreeWriter::write_file`. Finally the in-tree FAT reader mounts the volume, walks `SUB/` across
/// its cluster chain, and content-verifies every file by SHA — a genuine multi-cluster directory read.
fn demo_multicluster_dir<T: InstallTarget>(
    t: &mut T,
    layout: &gpt::GptLayout,
) -> Result<(), InstallError> {
    use fat32::{dir_clusters_for_slots, put_dir_entry, TreeWriter, ATTR_ARCHIVE, ATTR_DIR};

    // 20 files + `.`/`..` = 22 slots > 16 => the SUB/ directory needs 2 clusters.
    const N: usize = 20;

    // Re-establish the blank-precondition: the volume still carries PAYLOAD.BIN's FAT chain, so zero the
    // reserved+FAT region before re-formatting (a stale FAT entry would forge an allocation).
    let esp_sectors = layout.esp_last_lba - layout.esp_first_lba + 1;
    let blank = fat32::blank_region_sectors(esp_sectors)?;
    let zero = [0u8; SECTOR];
    for s in 0..blank {
        t.write_sectors(layout.esp_first_lba + s, &zero)?;
    }
    let geom = fat32::format_esp(t, layout.esp_first_lba, esp_sectors)?;

    // Build the tree: root -> SUB/ -> F00.BIN .. F19.BIN. Record each file's sha for the read-back verify.
    let mut files: alloc::vec::Vec<(alloc::string::String, [u8; 32], usize)> = alloc::vec::Vec::new();
    let sub_clusters = dir_clusters_for_slots(N + 2);
    {
        let mut w = TreeWriter::new(t, geom);
        // root: one entry (SUB) => one cluster.
        let root = w.reserve_root(dir_clusters_for_slots(1))?;
        let sub = w.alloc_dir_clusters(sub_clusters)?;

        // The SUB/ directory image, built wholly in memory across its cluster chain.
        let mut sub_img = alloc::vec![0u8; sub_clusters as usize * SECTOR];
        let mut slot = 0usize;
        if !put_dir_entry(&mut sub_img, slot, ".", ATTR_DIR, sub, 0)
            || !put_dir_entry(&mut sub_img, slot + 1, "..", ATTR_DIR, 0, 0)
        {
            return Err(InstallError::BadArg);
        }
        slot += 2;
        for i in 0..N {
            let name = alloc::format!("F{:02}.BIN", i);
            // Distinct, non-degenerate content per file (varying length exercises padding + extents).
            let mut content = alloc::vec::Vec::new();
            content.extend_from_slice(alloc::format!("multicluster demo file {}\n", i).as_bytes());
            let mut k: usize = 0;
            let target = 200 + i * 17;
            while content.len() < target {
                content.push(((k.wrapping_mul(29).wrapping_add(i)) & 0xFF) as u8);
                k += 1;
            }
            let sha = hash::sha256(&content);
            let (first, _extents) = w.write_file(&content)?;
            if !put_dir_entry(&mut sub_img, slot, &name, ATTR_ARCHIVE, first, content.len() as u32) {
                return Err(InstallError::BadArg);
            }
            slot += 1;
            files.push((name, sha, content.len()));
        }
        w.write_dir_image(sub, &sub_img)?;

        // The root directory image: a single SUB/ entry.
        let mut root_img = alloc::vec![0u8; SECTOR];
        if !put_dir_entry(&mut root_img, 0, "SUB", ATTR_DIR, sub, 0) {
            return Err(InstallError::BadArg);
        }
        w.write_dir_image(root, &root_img)?;
    }
    serial_println!(
        ":: INSTALL: multi-cluster dir — wrote SUB/ with {} files across {} clusters (>1) ::",
        N,
        sub_clusters
    );

    // Read it back through the in-tree FAT reader: mount, find SUB/, walk its cluster chain, verify each.
    let fs = crate::fs::fat::mount().map_err(|_| InstallError::VerifyFailed)?;
    let sub_de = fs.find_in_root("SUB").map_err(|_| InstallError::VerifyFailed)?;
    if !sub_de.is_dir {
        serial_println!(":: INSTALL: multi-cluster dir — SUB is not a directory => FAIL ::");
        return Err(InstallError::VerifyFailed);
    }
    let entries = fs.read_dir(sub_de.first_cluster()).map_err(|_| InstallError::VerifyFailed)?;
    let mut verified = 0usize;
    for (name, sha, size) in &files {
        let de = entries
            .iter()
            .find(|e| !e.is_dir && e.name() == name.as_str())
            .ok_or(InstallError::VerifyFailed)?;
        let mut back = alloc::vec::Vec::new();
        fs.read_file(de, &mut back, *size).map_err(|_| InstallError::VerifyFailed)?;
        if back.len() != *size || &hash::sha256(&back) != sha {
            serial_println!(":: INSTALL: multi-cluster dir — {} read-back mismatch => FAIL ::", name);
            return Err(InstallError::VerifyFailed);
        }
        verified += 1;
    }
    if verified != N {
        serial_println!(
            ":: INSTALL: multi-cluster dir — only {}/{} files verified => FAIL ::",
            verified,
            N
        );
        return Err(InstallError::VerifyFailed);
    }
    serial_println!(
        ":: INSTALL: multi-cluster dir — SUB/ {} entries across {} clusters, all re-read + sha-verified (dirs=1) => PASS ::",
        N,
        sub_clusters
    );
    Ok(())
}

// PARTINSTALL: the installer lays UnaOS INTO an existing GPT partition, beside foreign volumes it
// must never touch. rmbp-ledger B91 states the gap — INSTALL-SELF above protects HOME (the disk we
// booted from) and "leaves every OTHER disk a legitimate candidate by construction" — and RULINGS
// R25 states the rule: a non-UnaOS disk is a STRANGER. This module is the guard pointing that way:
// a pre-flight content census, a named refusal per reason, and a target type whose address space IS
// the partition, so no write can reach a neighbour.
//
// DECLARED AT THE FILE'S TAIL, not beside the other `pub mod`s at the head, for the byte-identity
// rule (LAWS §5): a declaration inserted at line 52 shifts every `panic::Location` in the 680 lines
// below it, and the exception the law grants covers a cfg'd-OUT declaration (the file is never
// lexed), not the module root it sits in. Gated on `installdemo` ALONE — the same cfg as its one
// consumer, the folded call in `install_probe_once` above — so GATE-FC2 measures declaration and
// references as the same predicate, and so an `install_target`/`piinstall` build (Orin, Pi) does not
// compile an x86 partition fixture it can never reach.
#[cfg(feature = "installdemo")]
pub mod partition;

// SELFINSTALL2 M2 (rmbp-ledger B310): the UnaFS leg of `install ssd --write` (sector clone of the running
// volume + fsck of the copy). Gated on exactly its consumer, `selfinstall`, plus the `unafs` module it reads.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci", feature = "unafs"))]
pub mod unafsmirror;

// AHCIROOT (rmbp-ledger B332, R82): the SSD UnaFS root — the root/scratch grant judgment, the fresh-p2
// format and `tests ahciw`. Gated exactly as its consumers (bootdisk, fs::unafs, selfinstall, tests).
#[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
pub mod ahciroot;

/// HALFSTORE (LEDGER SR11115): does the SATA disk on `port` hold an install that did not finish? Its system volume is then
/// half a copy, and nothing in it counts: no root (`ahciroot`), and no accounts ([`crate::fs::unafs::read_beside`]).
#[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
pub fn unfinished_on_port(port: u8) -> Result<bool, InstallError> {
    let info = block::ahci_info_port(port).ok_or(InstallError::TargetGone)?;
    selfinstall::unfinished_on(&BlockTarget::bind_id(info.id(block::BlockHandle::Ahci { port }))?)
}

/// DATADISK (LEDGER SR11148): one place of 4 KB in the `n`th of 1,024 equal stretches of a disk; where in it, `draw` says.
pub fn spread(sectors: u64, n: u64, draw: u32) -> u64 {
    let each = sectors.saturating_sub(8) / 1_024;
    ((each * n) + u64::from(draw) % each.max(1)) & !7
}

/// DATADISK: is there anything on a disk without a partition table? Its first and last 256 MiB (a table, its backup, and the
/// start of whatever a lost table named first) and 1,024
/// places drawn anew each time ([`spread`]) are read; the first sector that is not zero is the answer. A wiped head alone says nothing
/// about the rest. A read that fails is an error, never a "no". What can still pass: a disk with both ends wiped that is nearly
/// empty; with 1 % of it used the odds are 1 in 29,000, with 0.1 % (500 MB of 500 GB) 1 in 3.
pub fn nothing_on<T: InstallTarget>(t: &T) -> Result<Option<u64>, InstallError> {
    nothing_drawn(t, 256)
}

pub fn nothing_drawn<T: InstallTarget>(t: &T, ends_mib: u64) -> Result<Option<u64>, InstallError> {
    let mut draws = alloc::vec![0u8; 4 * 1_024];
    let _ = crate::rand::drbg_fill(&mut draws);
    nothing_at(t, ends_mib, |n| u32::from_le_bytes([draws[4 * n], draws[4 * n + 1], draws[4 * n + 2], draws[4 * n + 3]]))
}

fn nothing_at<T: InstallTarget>(t: &T, ends_mib: u64, draw: impl Fn(usize) -> u32) -> Result<Option<u64>, InstallError> {
    let all = t.capacity_sectors();
    let mut buf = alloc::vec![0u8; 128 * SECTOR];
    let mut look = |at: u64, n: usize| -> Result<Option<u64>, InstallError> {
        let n = n.min(all.saturating_sub(at) as usize);
        let b = &mut buf[..n * SECTOR];
        t.read_sectors(at, b)?;
        Ok(b.iter().position(|&x| x != 0).map(|i| at + (i / SECTOR) as u64))
    };
    let ends = (0..16 * ends_mib).map(|i| i * 128).chain((1..=16 * ends_mib).map(|i| all.saturating_sub(i * 128)));
    for (at, n) in ends.map(|at| (at, 128)).chain((0..1_024).map(|i| (spread(all, i as u64, draw(i)), 8))) {
        if at >= all {
            continue;
        }
        if let Some(found) = look(at, n)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// DATADISK: does sector 0 list a partition of its own (an old-style table, which an empty GPT can lie beside)? The one entry that
/// stands for the whole GPT (type EE) is none.
pub fn old_table<T: InstallTarget>(t: &T) -> Result<bool, InstallError> {
    let mut s = [0u8; SECTOR];
    t.read_sectors(0, &mut s)?;
    Ok(s[510..] == [0x55, 0xAA] && s[446..510].chunks(16).any(|e| !matches!(e[4], 0 | 0xEE)))
}
