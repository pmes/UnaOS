// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! AHCI — the Serial ATA host controller (`UNAOS_AHCI=1`, default OFF; writes need `ahci-write`).
//!
//! # SCOPE — what this arc does, and the three things it deliberately does NOT do
//!
//! **Does:** find the AHCI controller by PCI class (0x01 mass-storage / 0x06 SATA / progif 0x01),
//! take it from firmware through the BIOS/OS handoff when the controller advertises one, map its
//! ABAR uncacheable, read `CAP`/`CAP2`/`PI`/`VS`, and for every implemented port that reports a
//! plain SATA disk (`PxSSTS.DET == 3` and `PxSIG == 0x0000_0101`) bring the port up, run
//! IDENTIFY DEVICE (ATA `0xEC`), read LBA 0 with READ DMA EXT (ATA `0x25`), and publish the disk
//! into `drivers::block`'s registry as a READ source.
//!
//! **Does NOT — 1: the opcode census is EXACTLY TWO without `ahci-write`, EXACTLY THREE with it.**
//! Off: `IDENTIFY DEVICE` (0xEC) and `READ DMA EXT` (0x25), and no writing opcode exists anywhere in
//! the image. On (AHCIWRITE): `WRITE DMA EXT` (0x35) joins them in [`write_run_at`] at this file's
//! tail — and its ONLY caller is `block::write_sectors_granted`, which demands a `block::WriteGrant`
//! the installer's `PartitionTarget` mints after its census. The plain block-layer write twin in
//! `drivers/block.rs` keeps refusing in BOTH polarities. Prove the polarity on the artifact, never
//! here: `LC_ALL=C grep -a -o -F 'WRITE-DMA-EXT-0x35' <elf>` is 1 hit armed and 0 hits unarmed.
//! SMARTLINE (rmbp-ledger B708) adds ATA `SMART` (0xB0) with exactly two features, both READ-ONLY:
//! READ DATA (0xD0) and RETURN STATUS (0xDA) — [`smart_at`] at this file's tail; no feature that
//! changes the device's state (ENABLE/DISABLE/SAVE/EXECUTE) is compiled. The parse is `smart.rs`.
//!
//! **Does NOT — 2: no installer reaches this device except through a grant.** Unarmed, `install/`'s
//! two `Ahci` arms both refuse (rmbp-ledger B91: the bench rMBP's internal SSD carries a live
//! Catalina). Armed, the READ arm opens so the pre-flight census can look before anything writes,
//! the WRITE arm stays a refusal, and the only write path is `PartitionTarget`'s granted one, bound
//! to one partition's LBA range by a capability minted after every refusal in the ladder passed.
//!
//! **Does NOT — 3: no interrupts.** `GHC.IE` and every `PxIE` stay 0; command completion is polled
//! on `PxCI`/`PxIS` against a TSC deadline, the same bounded-budget discipline the xHCI BOT pump
//! uses. Everything this module does happens inside `pci::init`, so it adds no work to any service
//! pass and takes no lock in an input band.
//!
//! # Why this exists
//!
//! rmbp-ledger B89, first rung: the rMBP announces both of its disks at every boot — the PCI
//! census has printed `class=01 sub=06 progif=01 (sata)` on every capture this project has taken —
//! and the OS binds to neither, because there is no SATA driver. The loader can already boot from
//! an internal FAT partition; the kernel then cannot find its root, because `fs/bootdisk.rs` walks
//! block sources and there was never a source on that controller. This arc gives it one.
//!
//! # Arch neutrality
//!
//! The module is declared `#[cfg(all(target_arch = "x86_64", feature = "ahci"))]` in `drivers/mod.rs`
//! because its enumeration hook is PCI config space, which on this tree is an x86 seam
//! (`arch::pci::read_config_*`). The FILE is deliberately arch-neutral in name and shape — AHCI
//! exists on aarch64 boards too, and a future aarch64 arm needs only a different way to reach the
//! ABAR: everything from [`hba_take`] downwards is MMIO and ATA, not x86. Nothing here is named for
//! a board (LAWS §3, ONE OS).
//!
//! # Byte identity
//!
//! Knob off, this file is not lexed at all (the `pub mod` declaration is `#[cfg]`-erased, the one
//! case LAWS §5 names as safe for a module), the block-layer arms do not exist, and the call site in
//! `arch/x86_64/pci.rs` is a LINE-NEUTRAL append that vanishes. `arroyo`'s `arm_features` strips
//! `ahci` from aarch64 media so the feature cannot shift an aarch64 `-Cmetadata` fingerprint.
//!
//! # Registers touched
//!
//! Generic host control: `CAP` (0x00), `GHC` (0x04, AE/HR bits), `IS` (0x08), `PI` (0x0C),
//! `VS` (0x10), `CAP2` (0x24), `BOHC` (0x28). Per port at `0x100 + port*0x80`: `PxCLB`/`PxCLBU`
//! (0x00/0x04), `PxFB`/`PxFBU` (0x08/0x0C), `PxIS` (0x10), `PxIE` (0x14, written 0 only),
//! `PxCMD` (0x18), `PxTFD` (0x20), `PxSIG` (0x24), `PxSSTS` (0x28), `PxSCTL` (0x2C, the link reset of [`recover`]), `PxSERR` (0x30),
//! `PxSACT` (0x34), `PxCI` (0x38). Source: the AHCI 1.3.1 specification and the Serial ATA
//! specification — cleanroom, no driver code from any other operating system was consulted.
//!
//! # The witness lines
//!
//! ```text
//! :: AHCI: port=<p> model="<m>" sectors=<n> lba48=<0|1> ::
//! :: AHCI: port=<p> sector0 sig=<hex> kind=MBR|GPT|none ::
//! :: AHCI: selfcheck port=<p> identify=<ok|bad> sector0=<GPT|MBR|none> -> PASS|FAIL ::
//! ```
//!
//! The selfcheck line is printed ONLY for a port that reached IDENTIFY — it can execute in every
//! state it reports on, so its silence means "no SATA disk answered", never "the check passed". A
//! `-> FAIL` on it reds any spec replay by `mbench`'s `DEFAULT_FORBIDS`, which is what makes the
//! go-red mutation (corrupt the `PxSIG` gate or the IDENTIFY decode) a measured leg rather than a
//! read of the source.
//!
//! # Next arc
//!
//! Landed: PARTINSTALL (the partition-mode installer) and AHCIWRITE (`WRITE DMA EXT` behind
//! `ahci-write`). Next is the attended operator flow on real metal.

use crate::drivers::diskcmd::{self, Kind, Loan};

// ── AHCI 1.3.1 §3.1: Generic Host Control ───────────────────────────────────────────────────────
const REG_CAP: u64 = 0x00;
const REG_GHC: u64 = 0x04;
const REG_PI: u64 = 0x0C;
const REG_VS: u64 = 0x10;
const REG_CAP2: u64 = 0x24;
const REG_BOHC: u64 = 0x28;

const GHC_HR: u32 = 1 << 0;
const GHC_AE: u32 = 1 << 31;

const CAP_SSS: u32 = 1 << 27; // Supports Staggered Spin-up
const CAP2_BOH: u32 = 1 << 0; // Supports BIOS/OS Handoff

const BOHC_BOS: u32 = 1 << 0; // BIOS Owned Semaphore
const BOHC_OOS: u32 = 1 << 1; // OS Owned Semaphore
const BOHC_BB: u32 = 1 << 4; // BIOS Busy

// ── AHCI 1.3.1 §3.3: Port registers, at 0x100 + port * 0x80 ─────────────────────────────────────
const PORT_BASE: u64 = 0x100;
const PORT_STRIDE: u64 = 0x80;

const P_CLB: u64 = 0x00;
const P_CLBU: u64 = 0x04;
const P_FB: u64 = 0x08;
const P_FBU: u64 = 0x0C;
const P_IS: u64 = 0x10;
const P_IE: u64 = 0x14;
const P_CMD: u64 = 0x18;
const P_TFD: u64 = 0x20;
const P_SIG: u64 = 0x24;
const P_SSTS: u64 = 0x28;
const P_SCTL: u64 = 0x2C;
const P_SERR: u64 = 0x30;
const P_SACT: u64 = 0x34;
const P_CI: u64 = 0x38;

const PCMD_ST: u32 = 1 << 0;
const PCMD_SUD: u32 = 1 << 1;
const PCMD_FRE: u32 = 1 << 4;
const PCMD_FR: u32 = 1 << 14;
const PCMD_CR: u32 = 1 << 15;

const TFD_ERR: u32 = 1 << 0;
const TFD_DRQ: u32 = 1 << 3;
const TFD_BSY: u32 = 1 << 7;

const PIS_TFES: u32 = 1 << 30; // Task File Error Status

/// `PxSERR.DIAG.X`, "exchanged": a COMINIT came, which a drive sends when it starts (AHCI 1.3.1 §3.3.12). `PxSERR.DIAG.N` (PhyRdy
/// changed) is not asked: a link that only slept sets it too, and one that was lost comes back by a COMINIT.
const SERR_X: u32 = 1 << 26;

/// Serial ATA: `PxSIG` for a plain SATA disk. An ATAPI device signs `0xEB14_0101`, an enclosure
/// service `0xC33C_0101`, a port multiplier `0x9669_0101` — this arc claims only the first.
const SIG_SATA_DISK: u32 = 0x0000_0101;
/// `PxSIG` before the device's first Register FIS has been received (AHCI 1.3.1 §3.3.9, its reset value).
const SIG_NONE: u32 = 0xFFFF_FFFF;

/// `PxSSTS.DET` value 3 — device present AND phy communication established. 1 is "presence detected
/// but no communication", which is a link that never trained and is NOT a disk we can talk to.
const DET_PRESENT: u32 = 3;

// ── ATA opcodes. THE COMPLETE SET THIS FILE CAN ISSUE — see the SCOPE block. ─────────────────────
const ATA_IDENTIFY_DEVICE: u8 = 0xEC;
const ATA_READ_DMA_EXT: u8 = 0x25;
/// SMARTLINE (B708): ATA8-ACS `SMART`, issued only by [`smart_at`] with a read-only feature.
const ATA_SMART: u8 = 0xB0;

/// AHCI 1.3.1 §3.3.1: `PxCLB` must be 1 KiB aligned and the list is 32 headers of 32 bytes.
const CMDLIST_BYTES: usize = 32 * 32;
const CMDLIST_ALIGN: usize = 1024;
/// AHCI 1.3.1 §3.3.3: the received-FIS structure is 256 bytes, 256-byte aligned.
const FIS_BYTES: usize = 256;
const FIS_ALIGN: usize = 256;
/// One command table: 64-byte CFIS + 16-byte ACMD + 48 reserved = 0x80, then the PRDT. One PRDT
/// entry (16 bytes) is all a run needs ([`RUN_BYTES`]); 256 bytes is the aligned round-up.
const CMDTBL_BYTES: usize = 256;
const CMDTBL_ALIGN: usize = 128;

const SECTOR_BYTES: usize = 512;
/// The most one read or write command moves: the size of a port's DMA buffer. One PRDT entry holds up to 4 MiB (AHCI 1.3.1
/// §4.2.3.3) and the buffer is contiguous, so a run is one entry; READ DMA EXT itself takes 65,536 sectors (32 MiB).
pub const RUN_BYTES: usize = 512 * 1024;
const _: () = assert!(RUN_BYTES <= 1 << 22 && RUN_BYTES % SECTOR_BYTES == 0 && RUN_BYTES / SECTOR_BYTES <= u16::MAX as usize);

/// The AHCI port index space is 32 wide (`PI` is a 32-bit mask).
const MAX_PORTS: usize = 32;

/// How many SATA disks this arc will bring up and publish. Four mirrors `block::MAX_USB_DISKS`; the
/// bench rMBP has two (the internal SSD and the optical-bay disk B89 names), and QEMU q35 exposes
/// six AHCI ports of which the fixture uses two.
pub const MAX_AHCI_DISKS: usize = 4;

// ── Bounded waits, in TSC units: the ONE shared wait (BOUNDEDWAIT, rmbp-ledger B981, at the tail of
// `drivers/block.rs`). `arch::ms()` is NOT usable here — the APIC tick does not advance with interrupts masked,
// and this runs inside `pci::init`.
use crate::drivers::block::wait::{bounded as wait_ms, cycles_ms};

/// Port state-machine transitions (`CR`/`FR` following `ST`/`FRE`) are specified to complete in
/// 500 ms (AHCI 1.3.1 §10.1.2).
const T_PORT_MS: u64 = 500;
/// How long to wait for a link to train after a staggered spin-up.
const T_LINK_MS: u64 = 1000;
/// The IDENTIFY of the bring-up: one silent port must not hold the boot up (the command has two thirds of it).
const T_CMD_PROBE_MS: u64 = 1_500;
/// DISKBOUND (SR10860): after a link reset, how long the drive may take to come ready. AHCI names no figure and leaves it to the
/// ATA standard, which allows a drive 31 s from a hardware reset to BSY=0 (ATA/ATAPI-7's reset protocol; read in descriptions of
/// it, the standard itself was not at hand). A spinning disk uses many of them.
const T_READY_MS: u64 = 31_000;
/// Then its answer to IDENTIFY, which comes from its own memory.
const T_NAME_MS: u64 = 4_000;

// ── MMIO. `abar` is the identity-mapped physical ABAR; the window is mapped Uncacheable, so no
// fence is needed between accesses on x86 (UC is strongly ordered).
#[inline]
fn r32(abar: u64, off: u64) -> u32 {
    unsafe { core::ptr::read_volatile((abar + off) as *const u32) }
}
#[inline]
fn w32(abar: u64, off: u64, val: u32) {
    unsafe { core::ptr::write_volatile((abar + off) as *mut u32, val) }
}
#[inline]
fn pr32(abar: u64, port: u8, off: u64) -> u32 {
    r32(abar, PORT_BASE + (port as u64) * PORT_STRIDE + off)
}
#[inline]
fn pw32(abar: u64, port: u8, off: u64, val: u32) {
    w32(abar, PORT_BASE + (port as u64) * PORT_STRIDE + off, val)
}

/// One brought-up SATA port's DMA structures and geometry.
///
/// Every address here is a HEAP address used directly as a bus address. That is this kernel's
/// standing x86 property, not an assumption this driver introduces: the identity map means VA == PA
/// and every DMA structure in `drivers/xhci/mod.rs` (DCBAA, the scratchpad array, every ring and
/// every BOT staging buffer) is programmed into a controller the same way. [`bus_addr`] is the one
/// place that conversion happens, so a future aarch64 arm has one function to change.
#[derive(Clone, Copy)]
struct AhciPort {
    abar: u64,
    port: u8,
    /// Command list base — 32 headers of 32 bytes, 1 KiB aligned.
    clb: u64,
    /// Command table for slot 0 — CFIS at +0x00, PRDT at +0x80.
    ctba: u64,
    /// This port's DMA buffer, [`RUN_BYTES`] long.
    dma: u64,
    /// [`recover`]'s own IDENTIFY lands here: `dma` still holds the write that is to be tried again.
    idb: u64,
    serial: [u8; 20],
    num_sectors: u64,
    lba48: bool,
    /// The end of the call this copy was lent for ([`dongle::with_port`]).
    until: diskcmd::Until,
}

/// UNWINDPOISON (LEDGER SR10338): why a command on a port gave nothing. `Busy` = the port lock was not free inside the
/// caller's bound (at once for the render task): NO command was issued, the disk is well, try again. `Io` = the disk
/// failed, is marked, or is absent. One word for both read a busy disk as a dead one, and a file system believed it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PortErr {
    Busy,
    Io,
}

impl From<()> for PortErr {
    fn from(_: ()) -> Self {
        PortErr::Io
    }
}

/// One loan per disk (DISKSLOW SR10840): a command on one disk holds no lock and does not make another disk wait.
static PORTS: [Loan<AhciPort>; MAX_AHCI_DISKS] = [Loan::new(), Loan::new(), Loan::new(), Loan::new()];

/// The one place a heap pointer becomes a bus address. See [`AhciPort`].
#[inline]
fn bus_addr(p: u64) -> u64 {
    p
}

/// Allocate zeroed, aligned DMA-visible memory. Returns 0 on allocation failure, which every caller
/// treats as "this port does not come up" rather than panicking — a boot that cannot spare 1.5 KiB
/// has a bigger problem than a missing disk, and refusing loudly is better than aborting the boot.
///
/// Deliberately never freed: the structures stay live for the whole boot because the controller
/// keeps DMAing into the FIS receive area as long as `PxCMD.FRE` is set. Handing this memory back
/// to the allocator while the HBA still owns it is the one class of bug a port teardown must get
/// right, and this arc has no teardown at all.
fn dma_alloc(size: usize, align: usize) -> u64 {
    crate::arch::memory::dma::ident(size, align) // DMAALLOCONE (B986): the kernel's one DMA allocator
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// Step 1 — find the controller and claim it
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// Walk PCI for the first function reporting class 0x01 / subclass 0x06 / progif 0x01 (AHCI 1.0).
///
/// Class-based, never bdf-based: LAWS §3 forbids a bus or slot literal in kernel source, and the
/// same walk therefore finds the controller on the bench rMBP, on QEMU's q35 and on any other
/// machine. Bounded by the same 256x32 sweep the other targeted walks in this kernel run, and
/// multi-function-gated on function 0's header type so a single-function device is never probed at
/// functions 1..7 (which is architecturally undefined and, on some silicon, aliases function 0).
fn find_controller() -> Option<(u8, u8, u8, u16, u16)> {
    for bus in 0u16..256 {
        for slot in 0u8..32 {
            let v0 = unsafe { crate::arch::pci::read_config_16(bus as u8, slot, 0, 0x00) };
            if v0 == 0xFFFF {
                continue;
            }
            let hdr0 = unsafe { crate::arch::pci::read_config_32(bus as u8, slot, 0, 0x0C) };
            let max_func: u8 = if ((hdr0 >> 16) & 0x80) != 0 { 7 } else { 0 };
            for func in 0..=max_func {
                let vend = unsafe { crate::arch::pci::read_config_16(bus as u8, slot, func, 0x00) };
                if vend == 0xFFFF {
                    continue;
                }
                let class_reg = unsafe { crate::arch::pci::read_config_32(bus as u8, slot, func, 0x08) };
                let class = ((class_reg >> 24) & 0xFF) as u8;
                let sub = ((class_reg >> 16) & 0xFF) as u8;
                let progif = ((class_reg >> 8) & 0xFF) as u8;
                if class == 0x01 && sub == 0x06 && progif == 0x01 {
                    let devid = unsafe { crate::arch::pci::read_config_16(bus as u8, slot, func, 0x02) };
                    return Some((bus as u8, slot, func, vend, devid));
                }
            }
        }
    }
    None
}

/// Claim the function: report its config state raw, enable memory decode AND bus master, then map
/// ABAR uncacheable. Returns the mapped base, or `None` with a named reason on serial.
///
/// **Bus Master IS enabled here**, unlike `sdhc::probe`'s PIO-only claim — AHCI has no PIO data
/// path at all; the controller masters the bus to fetch the command list, the command table and the
/// PRDT and to land the data. A driver that mapped ABAR without bus master would program everything
/// correctly and then watch `PxCI` never clear.
///
/// **ABAR is BAR5** (config offset 0x24), not BAR0. On the bench rMBP BAR0 is an I/O BAR at
/// `0x3080` — the legacy IDE task-file window the same function also decodes — and a driver that
/// read BAR0 would map sixteen bytes of I/O space as if it were a 4 KiB register block. AHCI 1.3.1
/// §2.1.11 places the AHCI register block at BAR5 and nowhere else.
fn hba_take(bus: u8, slot: u8, func: u8, vend: u16, devid: u16) -> Option<u64> {
    let bar5_raw = unsafe { crate::arch::pci::read_config_32(bus, slot, func, 0x24) };
    let command = unsafe { crate::arch::pci::read_config_16(bus, slot, func, 0x04) };

    crate::bootlog_println!(
        "[ahci] bdf {}:{}.{} {:04x}:{:04x} bar5={:#010x} cmd={:#06x} mem-decode={} bus-master={}",
        bus, slot, func, vend, devid, bar5_raw, command,
        (command & 0x0002 != 0) as u8, (command >> 2) & 1
    );

    if (bar5_raw & 0x1) != 0 {
        crate::bootlog_println!(
            "[ahci] bdf {}:{}.{} ABAR (BAR5) is an I/O BAR (io={:#x}) — not an AHCI register block, skipped",
            bus, slot, func, bar5_raw & 0xFFFF_FFFC
        );
        return None;
    }
    // BAR type bits 2:1 — 0b10 (value 0x4) is a 64-bit BAR, whose upper half lives in the NEXT
    // dword. BAR5 is the LAST base address register of a type-0 header, so there is no next dword:
    // config offset 0x28 is the Cardbus CIS Pointer, and a driver that "decoded" a 64-bit BAR5 would
    // be splicing an unrelated register into an address. AHCI 1.3.1 §2.1.11 specifies ABAR as a
    // 32-bit memory BAR, so this cannot legally happen — and the honest response to a controller
    // that reports it anyway is a named refusal, not a silently wrong base.
    if (bar5_raw & 0x06) == 0x04 {
        serial_println!(
            "[ahci] bdf {}:{}.{} ABAR (BAR5) reports 64-bit type (raw={:#010x}) — impossible for the last \
             BAR of a type-0 header (0x28 is the Cardbus CIS pointer, not a BAR high half); refused",
            bus, slot, func, bar5_raw
        );
        return None;
    }
    let abar = (bar5_raw & 0xFFFF_FFF0) as u64;
    if abar == 0 {
        crate::bootlog_println!(
            "[ahci] bdf {}:{}.{} ABAR unassigned by firmware — no MMIO probe", bus, slot, func
        );
        return None;
    }

    // Memory decode + bus master. Only bits 1 and 2 are set; everything else is carried through.
    if command & 0x0006 != 0x0006 {
        unsafe { crate::arch::pci::write_config_16(bus, slot, func, 0x04, command | 0x0006) };
        let after = unsafe { crate::arch::pci::read_config_16(bus, slot, func, 0x04) };
        crate::bootlog_println!(
            "[ahci] claim bdf {}:{}.{} cmd {:#06x} -> {:#06x} (mem-decode + bus-master; DMA is the only data path AHCI has)",
            bus, slot, func, command, after
        );
        if after & 0x0006 != 0x0006 {
            crate::bootlog_println!(
                "[ahci] claim bdf {}:{}.{} decode/bus-master did not stick (cmd={:#06x}) — controller not claimable",
                bus, slot, func, after
            );
            return None;
        }
    }

    // Identity-map the register block Uncacheable — the same seam `sdhc::probe` and the GPU drivers
    // use. Creating a mapping is a page-table edit, not a device access; the controller sees nothing.
    // 0x1100 covers generic host control (0x00..0x100) plus all 32 ports (0x100 + 32*0x80); the
    // identity map's leaves are 2 MiB, so this types the containing leaf UC either way.
    crate::arch::memory::map_mmio_window(abar, 0x1100);
    crate::bootlog_println!("[ahci] map bdf {}:{}.{} abar={:#x} len={:#x} uncacheable", bus, slot, func, abar, 0x1100);
    Some(abar)
}

/// AHCI 1.3.1 §10.6.3 — BIOS/OS Handoff. Only meaningful when `CAP2.BOH` says the controller
/// implements it; on a controller that does not, `BOHC` is reserved and writing it is wrong.
///
/// Set `OOS`, then wait for the BIOS to drop `BOS`. The spec gives the BIOS 25 ms to respond and up
/// to two seconds when it sets `BB` (it is still moving data); this waits the two seconds only in
/// the `BB` case, which is the one where waiting is the point.
fn bios_handoff(abar: u64) {
    let cap2 = r32(abar, REG_CAP2);
    if cap2 & CAP2_BOH == 0 {
        crate::bootlog_println!("[ahci] handoff: CAP2.BOH=0 — controller implements no BIOS/OS handoff, nothing to take");
        return;
    }
    let before = r32(abar, REG_BOHC);
    w32(abar, REG_BOHC, before | BOHC_OOS);
    let dropped = wait_ms(25, || r32(abar, REG_BOHC) & BOHC_BOS == 0);
    let mid = r32(abar, REG_BOHC);
    if !dropped && (mid & BOHC_BB) != 0 {
        // BIOS Busy: it acknowledged and is finishing a transfer. Two seconds is the spec's ceiling.
        wait_ms(2000, || r32(abar, REG_BOHC) & BOHC_BOS == 0);
    }
    let after = r32(abar, REG_BOHC);
    crate::bootlog_println!(
        "[ahci] handoff: BOHC {:#010x} -> {:#010x} (BOS={} OOS={} BB={})",
        before, after, after & BOHC_BOS, (after & BOHC_OOS) >> 1, (after & BOHC_BB) >> 4
    );
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// Step 2 — port bring-up
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// AHCI 1.3.1 §10.1.2: stop the port's command engine and its FIS receive engine, in that order,
/// and wait for each to acknowledge. Returns false if either engine refused to stop inside its
/// specified 500 ms, which means the port must not be reprogrammed — its DMA pointers are live.
fn port_stop(abar: u64, port: u8) -> bool {
    let cmd = pr32(abar, port, P_CMD);
    if cmd & PCMD_ST != 0 {
        pw32(abar, port, P_CMD, cmd & !PCMD_ST);
    }
    if !wait_ms(T_PORT_MS, || pr32(abar, port, P_CMD) & PCMD_CR == 0) {
        crate::bootlog_println!("[ahci] port {} CR never cleared after ST=0 (PxCMD={:#010x}) — port left alone",
            port, pr32(abar, port, P_CMD));
        return false;
    }
    let cmd = pr32(abar, port, P_CMD);
    if cmd & PCMD_FRE != 0 {
        pw32(abar, port, P_CMD, cmd & !PCMD_FRE);
    }
    if !wait_ms(T_PORT_MS, || pr32(abar, port, P_CMD) & PCMD_FR == 0) {
        crate::bootlog_println!("[ahci] port {} FR never cleared after FRE=0 (PxCMD={:#010x}) — port left alone",
            port, pr32(abar, port, P_CMD));
        return false;
    }
    true
}

/// AHCI 1.3.1 §10.1.2: start the FIS receive engine, then the command engine — the ClearBusy
/// discipline. `ST` is set ONLY when the task file is idle (`BSY` and `DRQ` both clear) and the
/// link is up; setting it over a busy task file is how a port ends up permanently wedged.
fn port_start(abar: u64, port: u8) -> bool {
    let cmd = pr32(abar, port, P_CMD);
    pw32(abar, port, P_CMD, cmd | PCMD_FRE);
    if !wait_ms(T_PORT_MS, || pr32(abar, port, P_CMD) & PCMD_FR != 0) {
        crate::bootlog_println!("[ahci] port {} FR never set after FRE=1 — receive engine did not start", port);
        return false;
    }
    if !wait_ms(T_PORT_MS, || {
        let tfd = pr32(abar, port, P_TFD);
        tfd & (TFD_BSY | TFD_DRQ) == 0
    }) {
        crate::bootlog_println!("[ahci] port {} task file still BSY/DRQ (PxTFD={:#010x}) — ST not set", port,
            pr32(abar, port, P_TFD));
        return false;
    }
    let cmd = pr32(abar, port, P_CMD);
    pw32(abar, port, P_CMD, cmd | PCMD_ST);
    true
}

/// Build the Register Host-to-Device FIS for one command directly into the command table's CFIS
/// area, program the single PRDT entry, fill command header slot 0, issue it on `PxCI` bit 0 and
/// poll to completion.
///
/// Returns `Ok(())` when the controller cleared `PxCI` bit 0 with no task-file error. Every failure
/// path names what it saw; none of them leaves the port running a command (a timeout goes through [`recover`]).
///
/// `count` is in SECTORS; `bytes` is at most [`RUN_BYTES`]. `lba` is a 48-bit LBA;
/// `IDENTIFY DEVICE` ignores both and passes zero.
fn issue(p: &AhciPort, cmd: u8, lba: u64, count: u16, bytes: usize, write: bool) -> Result<(), PortErr> {
    issue_f(p, cmd, 0, lba, count, bytes, write)
}

fn kind_of(cmd: u8, write: bool) -> Kind {
    match cmd {
        ATA_FLUSH_CACHE_EXT => Kind::Flush,
        ATA_READ_DMA_EXT => Kind::Read,
        _ if write => Kind::Write,
        _ => Kind::Admin,
    }
}

/// [`issue`] with the FIS's features byte: 0 for every command above, the SMART feature for
/// [`smart_at`] (SMARTLINE B708) — the one register discipline, one copy.
fn issue_f(p: &AhciPort, cmd: u8, feat: u8, lba: u64, count: u16, bytes: usize, write: bool) -> Result<(), PortErr> {
    // DISKSLOW (SR10840): a miss is recovered from and the same command issued once more, all inside the caller's loan
    // and, DISKBOUND (SR10860), inside the call's one bound.
    let (h, kind) = (dongle::health(p.port), kind_of(cmd, write));
    // FLUSHDOUBT (SR10861): the drive restarted since the last command (its power failed, or another one is there): what its
    // cache held is lost, and it is asked who it is.
    if !dongle::marked(p.port) && (pr32(p.abar, p.port, P_SERR) & SERR_X != 0 || diskcmd::inject::restarts()) {
        serial_println!("[ahci] port {} restarted by itself (PxSERR={:#010x})", p.port, pr32(p.abar, p.port, P_SERR));
        h.restarted();
        settle(p)?;
    }
    if write {
        h.wrote();
    }
    for attempt in 1..=diskcmd::attempts(kind) {
        if dongle::marked(p.port) {
            dongle::refused_marked(p.port, cmd);
            return Err(PortErr::Io);
        }
        let mut r = issue_once(p, cmd, feat, lba, count, bytes, write, diskcmd::inject::hide());
        if kind == Kind::Flush && diskcmd::inject::refuses() {
            r = Err(Fail::Answered);
        }
        match r {
            Ok(()) => {
                h.answered();
                if kind == Kind::Flush {
                    h.flushed();
                }
                return Ok(());
            }
            Err(Fail::Answered) => {
                h.answered();
                if kind == Kind::Flush {
                    h.lose(); // FLUSHDOUBT (SR10861)
                }
                return Err(PortErr::Io);
            }
            Err(Fail::Missed) if diskcmd::on_render() => {
                // The task that draws does not reset a disk: the command stays, and the next caller sees to it. A read may
                // be asked again; of a write nobody can say yet whether it landed.
                h.leave();
                return Err(if kind == Kind::Read { PortErr::Busy } else { PortErr::Io });
            }
            Err(Fail::Missed) => {
                h.missed();
                if !dongle::recovered(p, cmd, recover(p)) {
                    return Err(if kind == Kind::Read { unsent(h) } else { PortErr::Io }); // a read may be asked again
                }
                if p.until.left() < 100 {
                    break;
                }
                let _ = attempt;
            }
        }
    }
    dongle::gave_up(p.port, cmd);
    Err(PortErr::Io)
}

/// DISKBOUND (SR10860): the port was left with a command or a half-finished reset on it, or its last holder's task died.
/// `Ok`: it is quiet, and its DMA buffer is the caller's. A command that came back by itself cost nothing.
fn settle(p: &AhciPort) -> Result<(), PortErr> {
    let (abar, port, h) = (p.abar, p.port, dongle::health(p.port));
    if h.must_reset() {
        if diskcmd::on_render() {
            return Err(PortErr::Busy);
        }
        return if dongle::recovered(p, 0, recover(p)) { Ok(()) } else { Err(unsent(h)) };
    }
    let runs = || pr32(abar, port, P_CMD) & (PCMD_ST | PCMD_CR) == PCMD_ST | PCMD_CR;
    let done = || pr32(abar, port, P_CI) & 1 == 0 && pr32(abar, port, P_TFD) & (TFD_BSY | TFD_DRQ) == 0;
    let wait = if diskcmd::on_render() { 0 } else { diskcmd::attempt_ms(Kind::Read, 0, p.until.left()) };
    if runs() && wait_ms(wait, done) && pr32(abar, port, P_IS) & PIS_TFES == 0 && pr32(abar, port, P_TFD) & TFD_ERR == 0 {
        h.quiet();
        return Ok(());
    }
    if diskcmd::on_render() {
        return Err(PortErr::Busy);
    }
    h.missed();
    if dongle::recovered(p, 0, recover(p)) { Ok(()) } else { Err(unsent(h)) }
}

/// The caller's command was not sent. While the reset is inside its own time that is Busy, and says nothing against the disk.
fn unsent(h: &diskcmd::Health) -> PortErr {
    if h.resetting() { PortErr::Busy } else { PortErr::Io }
}

/// How an attempt failed: the device said so, or it said nothing inside the bound.
enum Fail {
    Answered,
    Missed,
}

/// Why a disk is not back.
enum Back {
    /// Its own time is not over: the next caller goes on with the same reset.
    Later(&'static str),
    /// It is over: the next caller begins another.
    Failed(&'static str),
    /// This disk is not to be used again.
    Never(&'static str),
}

/// ATA has no abort for a command that is not queued: clearing `PxCMD.ST` takes it off the port, and the link reset
/// (COMRESET, `PxSCTL.DET` 1 then 0) makes the device drop it. AHCI 1.3.1 §10.4.2: the reset is sent even when the
/// engine did not stop, which is one of the things it cures; but unless the engine HAS stopped by the end, and the same
/// disk answers IDENTIFY, the port is not used again. The HBA reset is not tried: it would take the other ports with it.
///
/// A call waits for it at most [`diskcmd::RESET_SHARE_MS`]; the drive has [`T_READY_MS`], across as many calls as that takes. The
/// next caller goes on where this one left it and sends no second COMRESET (DISKBOUND, SR10860).
fn recover(p: &AhciPort) -> Result<(), Back> {
    let (abar, port) = (p.abar, p.port);
    let until = p.until.first(diskcmd::reset_share());
    let h = dongle::health(port);
    h.leave(); // until it is back
    if !h.resetting() {
        pw32(abar, port, P_CMD, pr32(abar, port, P_CMD) & !PCMD_ST);
        wait_ms(until.of(T_PORT_MS), || pr32(abar, port, P_CMD) & PCMD_CR == 0);
        pw32(abar, port, P_CMD, pr32(abar, port, P_CMD) | PCMD_FRE); // the device's first FIS after the reset must land
        let sctl = pr32(abar, port, P_SCTL) & !0xF;
        h.reset(T_READY_MS);
        pw32(abar, port, P_SCTL, sctl | 1);
        wait_ms(2, || false); // at least 1 ms
        pw32(abar, port, P_SCTL, sctl);
    }
    let failed = |why| {
        h.reset_over();
        Err(Back::Failed(why))
    };
    let late = |why| if h.reset_left() == 0 { failed(why) } else { Err(Back::Later(why)) };
    let wait = |ready: &dyn Fn() -> bool| wait_ms(until.of(h.reset_left()), ready);
    if !h.asked() {
        if !wait(&|| pr32(abar, port, P_SSTS) & 0xF == DET_PRESENT) {
            return late("no link after the reset");
        }
        // HERE, before the wait for ready: a controller may keep the drive's first status out of PxTFD until PxSERR.DIAG.X is
        // clear, and then a clear that comes after that wait never comes. QEMU does not do so: no run in it can tell.
        pw32(abar, port, P_SERR, pr32(abar, port, P_SERR));
        pw32(abar, port, P_IS, pr32(abar, port, P_IS));
        if !wait(&|| pr32(abar, port, P_CMD) & PCMD_CR == 0) {
            return late("the command engine does not stop");
        }
        if !wait(&|| pr32(abar, port, P_TFD) & (TFD_BSY | TFD_DRQ) == 0 && diskcmd::inject::reset_ready(h.reset_age())) {
            return late("the disk is still busy after the reset");
        }
        if pr32(abar, port, P_SIG) != SIG_SATA_DISK || !port_start(abar, port) {
            return failed("the port does not start");
        }
        h.ask(T_NAME_MS);
        let q = AhciPort { dma: p.idb, until, ..*p };
        match issue_once(&q, ATA_IDENTIFY_DEVICE, 0, 0, 0, SECTOR_BYTES, false, 0) {
            Ok(()) => {}
            Err(Fail::Answered) => return failed("the disk refuses IDENTIFY"),
            Err(Fail::Missed) => return late("no answer to IDENTIFY"),
        }
    } else {
        // An earlier call sent the IDENTIFY and had no time left for the answer.
        if !wait(&|| pr32(abar, port, P_CI) & 1 == 0 || pr32(abar, port, P_IS) & PIS_TFES != 0) {
            return late("no answer to IDENTIFY");
        }
        if pr32(abar, port, P_IS) & PIS_TFES != 0 || pr32(abar, port, P_TFD) & TFD_ERR != 0 {
            return failed("the disk refuses IDENTIFY");
        }
    }
    h.reset_over();
    let mut b = [0u8; SECTOR_BYTES];
    // SAFETY: `idb` is this port's own 512-byte DMA buffer, allocated at bring-up and never freed; the command that
    // wrote it has completed, and the caller has the port on loan.
    unsafe { core::ptr::copy_nonoverlapping(p.idb as *const u8, b.as_mut_ptr(), SECTOR_BYTES) };
    let id = decode_identity(&b);
    if (id.sectors, id.serial) != (p.num_sectors, p.serial) {
        return Err(Back::Never("another disk answers"));
    }
    if diskcmd::inject::recovery_fails() {
        port_stop(abar, port);
        return Err(Back::Never("a fixture refuses it"));
    }
    h.quiet();
    Ok(())
}

/// One attempt. `hide_ms`: `diskcmd::inject`'s, 0 outside its fixtures.
fn issue_once(p: &AhciPort, cmd: u8, feat: u8, lba: u64, count: u16, bytes: usize, write: bool, hide_ms: u64) -> Result<(), Fail> {
    let abar = p.abar;
    let port = p.port;

    // Only one command slot is ever used, so a busy PxCI bit 0 means the previous command never
    // finished — refuse rather than overwrite a table the controller may still be reading.
    if pr32(abar, port, P_CI) & 1 != 0 {
        serial_println!("[ahci] port {} slot 0 still busy (PxCI={:#010x}) — command {:#04x} refused",
            port, pr32(abar, port, P_CI), cmd);
        return Err(Fail::Missed);
    }

    unsafe {
        // ── Command table: CFIS at +0x00 (AHCI 1.3.1 §4.2.3) ────────────────────────────────────
        let ct = p.ctba as *mut u8;
        core::ptr::write_bytes(ct, 0, CMDTBL_BYTES);
        // Register H2D FIS, Serial ATA §10.3.4: type 0x27, C bit (bit 7 of byte 1) set = this FIS
        // carries a command rather than a control update.
        ct.add(0).write_volatile(0x27);
        ct.add(1).write_volatile(0x80);
        ct.add(2).write_volatile(cmd);
        ct.add(3).write_volatile(feat); // features (low): 0, or the SMART feature (SMARTLINE B708)
        ct.add(4).write_volatile((lba & 0xFF) as u8);
        ct.add(5).write_volatile(((lba >> 8) & 0xFF) as u8);
        ct.add(6).write_volatile(((lba >> 16) & 0xFF) as u8);
        // Device register. Bit 6 = LBA mode. IDENTIFY DEVICE takes a zero device register; every
        // data command in this arc is LBA-addressed.
        ct.add(7).write_volatile(if cmd == ATA_IDENTIFY_DEVICE { 0 } else { 1 << 6 });
        ct.add(8).write_volatile(((lba >> 24) & 0xFF) as u8);
        ct.add(9).write_volatile(((lba >> 32) & 0xFF) as u8);
        ct.add(10).write_volatile(((lba >> 40) & 0xFF) as u8);
        ct.add(11).write_volatile(0); // features (high)
        ct.add(12).write_volatile((count & 0xFF) as u8);
        ct.add(13).write_volatile(((count >> 8) & 0xFF) as u8);
        ct.add(14).write_volatile(0); // ICC
        ct.add(15).write_volatile(0); // control

        // ── PRDT entry 0 at +0x80 (AHCI 1.3.1 §4.2.3.3). DBC is byte count MINUS ONE and must be
        // odd (i.e. an even byte count); interrupt-on-completion is left clear — nothing in this
        // arc uses interrupts.
        let prdt = (p.ctba + 0x80) as *mut u32;
        let dba = bus_addr(p.dma);
        prdt.add(0).write_volatile((dba & 0xFFFF_FFFF) as u32);
        prdt.add(1).write_volatile((dba >> 32) as u32);
        prdt.add(2).write_volatile(0);
        prdt.add(3).write_volatile((bytes as u32).saturating_sub(1) & 0x003F_FFFF);

        // ── Command header slot 0 (AHCI 1.3.1 §4.2.2) ───────────────────────────────────────────
        // DW0: CFL in DWORDs (bits 4:0) — a Register H2D FIS is 20 bytes = 5 DWORDs; W (bit 6) is
        // the direction, 0 for a device-to-host transfer; PRDTL in bits 31:16.
        let hdr = p.clb as *mut u32;
        let dw0: u32 = 5 | (if write { 1 << 6 } else { 0 }) | (((bytes != 0) as u32) << 16); // AHCIROOT (B332): PRDTL 0 for a non-data command (FLUSH CACHE EXT)
        hdr.add(0).write_volatile(dw0);
        hdr.add(1).write_volatile(0); // PRDBC — the controller writes the byte count back here
        let ctba = bus_addr(p.ctba);
        hdr.add(2).write_volatile((ctba & 0xFFFF_FFFF) as u32);
        hdr.add(3).write_volatile((ctba >> 32) as u32);
        hdr.add(4).write_volatile(0);
        hdr.add(5).write_volatile(0);
        hdr.add(6).write_volatile(0);
        hdr.add(7).write_volatile(0);
    }

    // Clear stale status before issuing so a poll cannot read a previous command's error.
    pw32(abar, port, P_SERR, pr32(abar, port, P_SERR));
    pw32(abar, port, P_IS, pr32(abar, port, P_IS));

    if cmd == ATA_READ_DMA_EXT || write {
        DATA_CMDS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    pw32(abar, port, P_CI, 1);

    let bound_ms = diskcmd::attempt_ms(kind_of(cmd, write), bytes, p.until.left());
    let t_wait = crate::arch::now_cycles();
    let hidden = cycles_ms(hide_ms.min(u32::MAX as u64));
    let done = wait_ms(bound_ms, || {
        (hide_ms == 0 || crate::arch::now_cycles().wrapping_sub(t_wait) >= hidden)
            && (pr32(abar, port, P_CI) & 1 == 0 || pr32(abar, port, P_IS) & PIS_TFES != 0)
    });

    let is = pr32(abar, port, P_IS);
    let tfd = pr32(abar, port, P_TFD);
    if !done {
        let waited_ms = dongle::cycles_to_us(crate::arch::now_cycles().wrapping_sub(t_wait)) / 1000;
        dongle::missed();
        serial_println!(
            "[ahci] cmd timeout port={} cmd={:#04x} lba={} ms={} bound_ms={} fixture={} PxCI={:#010x} PxIS={:#010x} PxTFD={:#010x} PxSERR={:#010x}",
            port, cmd, lba, waited_ms, bound_ms, (hide_ms != 0) as u8, pr32(abar, port, P_CI), is, tfd, pr32(abar, port, P_SERR)
        );
        return Err(Fail::Missed);
    }
    if is & PIS_TFES != 0 || tfd & TFD_ERR != 0 {
        serial_println!(
            "[ahci] port {} command {:#04x} task-file error (PxIS={:#010x} PxTFD={:#010x} err={:#04x} [{}] PxSERR={:#010x})",
            port, cmd, is, tfd, (tfd >> 8) & 0xFF, ata_error_names(((tfd >> 8) & 0xFF) as u8), pr32(abar, port, P_SERR)
        );
        if pr32(abar, port, P_SERR) & SERR_X != 0 { dongle::health(port).restarted(); } if port_stop(abar, port) { pw32(abar, port, P_SERR, pr32(abar, port, P_SERR)); pw32(abar, port, P_IS, pr32(abar, port, P_IS)); if !port_start(abar, port) { dongle::health(port).leave(); } } else { dongle::health(port).leave(); } return Err(Fail::Answered); // CRAWLC: AHCI 1.3.1 §6.2.2.1 — on TFES the HBA halts with PxCI bit 0 still set; ST=0 (clears PxCI), clear SERR and IS, ST=1, so one ABORTed command (a SMART the drive refuses) does not refuse every later one as "slot 0 still busy"
    }
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// Step 3 — IDENTIFY DEVICE decode
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// One IDENTIFY DEVICE response, decoded.
struct Identity {
    model: [u8; 40],
    serial: [u8; 20],
    sectors: u64,
    lba48: bool,
}

/// Read a 16-bit word out of the 512-byte IDENTIFY buffer. The data is little-endian words; the
/// TEXT fields inside it are big-endian byte pairs, which is why [`ata_string`] swaps and the
/// numeric readers do not.
#[inline]
fn id_word(buf: &[u8; SECTOR_BYTES], w: usize) -> u16 {
    u16::from_le_bytes([buf[w * 2], buf[w * 2 + 1]])
}

/// ATA/ATAPI: a string field is a run of words whose two bytes are stored HIGH byte first. Copy
/// them out swapped, replace anything outside printable ASCII with `?` (a device that returns
/// garbage here must not be able to inject control characters into the serial log), and trim
/// trailing spaces — the spec pads with 0x20.
fn ata_string(buf: &[u8; SECTOR_BYTES], first_word: usize, out: &mut [u8]) {
    let words = out.len() / 2;
    for i in 0..words {
        let w = id_word(buf, first_word + i);
        let hi = (w >> 8) as u8;
        let lo = (w & 0xFF) as u8;
        out[i * 2] = if (0x20..0x7F).contains(&hi) { hi } else { b'?' };
        out[i * 2 + 1] = if (0x20..0x7F).contains(&lo) { lo } else { b'?' };
    }
}

/// The printable prefix of an ATA string field, trailing spaces removed.
fn trimmed(s: &[u8]) -> &str {
    let mut end = s.len();
    while end > 0 && s[end - 1] == b' ' {
        end -= 1;
    }
    // Every byte was forced into printable ASCII by `ata_string`, so this cannot fail; the fallback
    // is there so a future caller cannot turn a decode bug into a panic in `pci::init`.
    core::str::from_utf8(&s[..end]).unwrap_or("?")
}

/// Decode the fields this arc needs out of a 512-byte IDENTIFY DEVICE response.
///
/// * words 10..19 — serial number (20 bytes)
/// * words 27..46 — model number (40 bytes)
/// * word 83 bit 10 — the 48-bit Address feature set is SUPPORTED
/// * words 100..103 — the 48-bit "Maximum LBA + 1", i.e. the sector count
/// * words 60..61 — the 28-bit sector count, used when 48-bit addressing is absent
///
/// A device claiming LBA48 but reporting a zero 48-bit count falls back to the 28-bit field rather
/// than publishing a zero-sector disk: `register_ahci` refuses zero, so the honest fallback is what
/// keeps a slightly-wrong device usable instead of invisible.
fn decode_identity(buf: &[u8; SECTOR_BYTES]) -> Identity {
    let mut model = [b' '; 40];
    let mut serial = [b' '; 20];
    ata_string(buf, 27, &mut model);
    ata_string(buf, 10, &mut serial);

    let lba48 = id_word(buf, 83) & (1 << 10) != 0;
    let s48 = (id_word(buf, 100) as u64)
        | ((id_word(buf, 101) as u64) << 16)
        | ((id_word(buf, 102) as u64) << 32)
        | ((id_word(buf, 103) as u64) << 48);
    let s28 = (id_word(buf, 60) as u64) | ((id_word(buf, 61) as u64) << 16);

    let sectors = if lba48 && s48 != 0 { s48 } else { s28 };
    Identity { model, serial, sectors, lba48: lba48 && s48 != 0 }
}

/// Classify LBA 0 by its signature bytes.
///
/// `MBR` — the 0x55AA boot signature at offset 510. `GPT` — the same, plus a protective MBR whose
/// first partition entry has type 0xEE, OR (the superfloppy-GPT case) the `EFI PART` magic that
/// really lives at LBA 1. This function only ever sees LBA 0, so it decides GPT from the protective
/// MBR's type byte, which is what a GPT disk is required to carry.
fn sector0_kind(buf: &[u8; SECTOR_BYTES]) -> &'static str {
    // AHCIROOT (rmbp-ledger B332): the rule below is amber_core's `classify_sector0` now — the ONE copy.
    // BOTH fields of an entry are read (type AND size), which is what stops a FAT SUPERFLOPPY — a BPB
    // with 0x55AA at offset 510 and boot code where a table would be — from being called an MBR; a
    // superfloppy reads `none`: "LBA 0 carries a boot signature and no partition table".
    match amber_core::gpt::classify_sector0(buf) {
        amber_core::gpt::Sector0::Protective => "GPT",
        amber_core::gpt::Sector0::Mbr => "MBR",
        amber_core::gpt::Sector0::None => "none",
    }
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// Step 4 — the probe, and the public read entry point
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// Read one 512-byte sector: [`read_run_at`] of one.
pub fn read_block_at(port_ix: usize, lba: u64, buf: &mut [u8]) -> Result<(), PortErr> {
    read_run_at(port_ix, lba, buf.get_mut(..SECTOR_BYTES).ok_or(PortErr::Io)?)
}

/// READ and WRITE DMA EXT commands issued this boot, tries again included (DISKRUN's count).
static DATA_CMDS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "witness")]
pub fn data_cmds() -> u32 {
    DATA_CMDS.load(core::sync::atomic::Ordering::Relaxed)
}

/// `len` bytes from `lba` lie on the disk, in whole sectors, and the disk takes 48-bit commands (no 28-bit one is issued).
fn run_fits(p: &AhciPort, lba: u64, len: usize) -> bool {
    let sectors = (len / SECTOR_BYTES) as u64;
    p.lba48 && len != 0 && len % SECTOR_BYTES == 0 && lba.checked_add(sectors).is_some_and(|end| end <= p.num_sectors)
}

/// Read whole sectors from `lba` into `buf`: the ONLY way out of this module to the medium.
///
/// DISKRUN (LEDGER SR10848): ONE READ DMA EXT for each [`RUN_BYTES`] (the command itself takes 65,536 sectors; the limit is
/// this port's DMA buffer), polled against `diskcmd::attempt_ms` for that many bytes. Until now it was one command a sector.
/// The port is on loan for one command at a time ([`dongle::with_port`]), so a long read lets others in between its runs.
pub fn read_run_at(port_ix: usize, lba: u64, buf: &mut [u8]) -> Result<(), PortErr> {
    if port_ix >= MAX_AHCI_DISKS || buf.is_empty() {
        return Err(PortErr::Io);
    }
    dongle::note_read();
    let whole = buf.len();
    for (i, c) in buf.chunks_mut(RUN_BYTES).enumerate() {
        let at = lba.checked_add((i * (RUN_BYTES / SECTOR_BYTES)) as u64).ok_or(PortErr::Io)?;
        dongle::with_port(port_ix, at, c.len(), |p| {
            if !run_fits(p, lba, whole) {
                return Err(PortErr::Io);
            }
            issue(p, ATA_READ_DMA_EXT, at, (c.len() / SECTOR_BYTES) as u16, c.len(), false)?;
            // SAFETY: `dma` is this port's own buffer of RUN_BYTES, on loan to this caller; the command that filled the
            // first `c.len()` (<= RUN_BYTES) of it has completed.
            unsafe { core::ptr::copy_nonoverlapping(p.dma as *const u8, c.as_mut_ptr(), c.len()) };
            Ok(())
        })?;
    }
    Ok(())
}

/// How many ports this driver brought up and published.
pub fn disk_count() -> usize {
    PORTS.iter().filter(|l| l.peek().is_some()).count()
}

/// Point a stopped port at a new command list and receive buffer; `None` when there is no memory for them.
fn port_buffers(abar: u64, port: u8) -> Option<(u64, u64)> {
    let (clb, fb) = (dma_alloc(CMDLIST_BYTES, CMDLIST_ALIGN), dma_alloc(FIS_BYTES, FIS_ALIGN));
    if clb == 0 || fb == 0 {
        return None;
    }
    let (clb_b, fb_b) = (bus_addr(clb), bus_addr(fb));
    pw32(abar, port, P_CLB, (clb_b & 0xFFFF_FFFF) as u32);
    pw32(abar, port, P_CLBU, (clb_b >> 32) as u32);
    pw32(abar, port, P_FB, (fb_b & 0xFFFF_FFFF) as u32);
    pw32(abar, port, P_FBU, (fb_b >> 32) as u32);
    Some((clb, fb))
}

/// SATASIG: a device's signature comes in its first FIS, and a port takes no FIS in before it has a buffer and `PxCMD.FRE`. A
/// firmware that started from a stick may have done neither for the disk. So receive it; if nothing comes, ask for it again
/// with one link reset. The port is stopped, with its buffers set; it is left receiving.
fn receive_signature(abar: u64, port: u8) -> u32 {
    let come = || pr32(abar, port, P_SIG) != SIG_NONE;
    pw32(abar, port, P_IE, 0);
    pw32(abar, port, P_SERR, pr32(abar, port, P_SERR));
    pw32(abar, port, P_CMD, pr32(abar, port, P_CMD) | PCMD_FRE);
    if !wait_ms(T_LINK_MS, come) {
        let sctl = pr32(abar, port, P_SCTL) & !0xF;
        pw32(abar, port, P_SCTL, sctl | 1);
        wait_ms(2, || false); // at least 1 ms
        pw32(abar, port, P_SCTL, sctl);
        wait_ms(T_LINK_MS, || pr32(abar, port, P_SSTS) & 0xF == DET_PRESENT);
        pw32(abar, port, P_SERR, pr32(abar, port, P_SERR));
        wait_ms(T_LINK_MS, come);
    }
    pr32(abar, port, P_SIG)
}

/// After bring-up: is a device linked whose signature was never taken in? Then a disk may be there that nobody is told of.
/// `:: SATASIG: linked=1 unsigned=0 -> PASS ::`; a FAIL is said by every build.
fn signatures(abar: u64, pi: u32) {
    let linked = |p: &u8| pi & (1 << p) != 0 && pr32(abar, *p, P_SSTS) & 0xF == DET_PRESENT;
    let n = (0..MAX_PORTS as u8).filter(linked).count();
    let unsigned = (0..MAX_PORTS as u8).filter(linked).filter(|&p| pr32(abar, p, P_SIG) == SIG_NONE).count();
    if unsigned != 0 || cfg!(feature = "witness") {
        serial_println!(":: SATASIG: linked={} unsigned={} -> {} ::", n, unsigned, if unsigned == 0 { "PASS" } else { "FAIL" });
    }
}

/// Bring up one implemented port, if it holds a plain SATA disk. Returns the registry index it took,
/// or `None`.
fn bring_up_port(abar: u64, port: u8, cap: u32, next_ix: usize) -> Option<usize> {
    let ssts = pr32(abar, port, P_SSTS);
    let det = ssts & 0xF;
    let ipm = (ssts >> 8) & 0xF;

    // Staggered spin-up: when the controller supports it the port may be parked with the device
    // unspun, and DET reads 0 until SUD is set. Three conditions, and the third is what keeps this
    // off the boot's critical path: the controller must advertise SSS, the link must not already be
    // up, and `PxCMD.SUD` must still be CLEAR. If firmware already spun this port up and DET is
    // still 0, the port is genuinely empty and waiting a second time buys nothing — without that
    // term an empty six-port HBA would pay [`T_LINK_MS`] six times over on every armed boot.
    let det = if det != DET_PRESENT && cap & CAP_SSS != 0 && pr32(abar, port, P_CMD) & PCMD_SUD == 0 {
        let cmd = pr32(abar, port, P_CMD);
        pw32(abar, port, P_CMD, cmd | PCMD_SUD);
        wait_ms(T_LINK_MS, || pr32(abar, port, P_SSTS) & 0xF == DET_PRESENT);
        pr32(abar, port, P_SSTS) & 0xF
    } else {
        det
    };

    if det != DET_PRESENT {
        crate::bootlog_println!("[ahci] port {} no device (PxSSTS={:#010x} DET={} IPM={})",
            port, pr32(abar, port, P_SSTS), det, ipm);
        return None;
    }

    let mut buffers = None;
    let mut sig = pr32(abar, port, P_SIG);
    if sig == SIG_NONE {
        let declined = |reason: &str| {
            serial_println!(":: AHCI: selfcheck port={} identify=none sector0=none -> declined reason={} ::", port, reason);
            DECLINED.fetch_add(1, core::sync::atomic::Ordering::Release);
            None
        };
        if !port_stop(abar, port) {
            return declined("port-does-not-stop");
        }
        buffers = port_buffers(abar, port);
        if buffers.is_none() {
            return declined("no-memory");
        }
        sig = receive_signature(abar, port);
        serial_println!("[ahci] port {} signature not taken in by the firmware; received {:#010x}", port, sig);
        if sig == SIG_NONE {
            port_stop(abar, port);
            return declined("no-signature");
        }
    }
    if sig != SIG_SATA_DISK {
        if buffers.is_some() {
            port_stop(abar, port);
        }
        crate::bootlog_println!(
            "[ahci] port {} device present but PxSIG={:#010x} is not a plain SATA disk ({:#010x}) — skipped",
            port, sig, SIG_SATA_DISK
        );
        return None;
    }

    if next_ix >= MAX_AHCI_DISKS {
        crate::bootlog_println!("[ahci] port {} SATA disk present but the registry is full ({} entries) — not published",
            port, MAX_AHCI_DISKS);
        return None;
    }

    if !port_stop(abar, port) {
        return None;
    }

    let (clb, fb) = buffers.or_else(|| port_buffers(abar, port)).unwrap_or((0, 0));
    let ctba = dma_alloc(CMDTBL_BYTES, CMDTBL_ALIGN);
    let dma = dma_alloc(RUN_BYTES, 4096);
    let idb = dma_alloc(SECTOR_BYTES, 4096);
    if clb == 0 || fb == 0 || ctba == 0 || dma == 0 || idb == 0 {
        serial_println!("[ahci] port {} DMA allocation failed (clb={:#x} fb={:#x} ctba={:#x} dma={:#x}) — port not brought up",
            port, clb, fb, ctba, dma);
        DECLINED.fetch_add(1, core::sync::atomic::Ordering::Release); return None; // BUSYACCOUNTS (SR10241): a device seen and not brought up is not "no disk" (LINE-NEUTRAL fold)
    }

    // Interrupts stay masked for the life of this driver — see the SCOPE block.
    pw32(abar, port, P_IE, 0);
    pw32(abar, port, P_SERR, pr32(abar, port, P_SERR));
    pw32(abar, port, P_IS, pr32(abar, port, P_IS));
    pw32(abar, port, P_SACT, 0);

    if !port_start(abar, port) {
        return None;
    }

    let p = AhciPort { abar, port, clb, ctba, dma, idb, serial: [0; 20], num_sectors: 0, lba48: false, until: diskcmd::Until::after(T_CMD_PROBE_MS) };

    // ── IDENTIFY DEVICE ─────────────────────────────────────────────────────────────────────────
    // One attempt: there is no disk yet to recover, and a port that does not answer must not hold up the boot.
    if issue_once(&p, ATA_IDENTIFY_DEVICE, 0, 0, 0, SECTOR_BYTES, false, 0).is_err() {
        port_stop(abar, port);
        serial_println!(":: AHCI: selfcheck port={} identify=bad sector0=none -> declined reason=identify ::", port);
        DECLINED.fetch_add(1, core::sync::atomic::Ordering::Release); return None; // BUSYACCOUNTS (SR10241): LINE-NEUTRAL fold
    }
    let mut idbuf = [0u8; SECTOR_BYTES];
    unsafe { core::ptr::copy_nonoverlapping(p.dma as *const u8, idbuf.as_mut_ptr(), SECTOR_BYTES) };
    let id = decode_identity(&idbuf);

    let p = AhciPort { num_sectors: id.sectors, lba48: id.lba48, serial: id.serial, ..p };
    PORTS[next_ix].publish(Some(p));

    crate::bootlog_println!(
        ":: AHCI: port={} model=\"{}\" sectors={} lba48={} ::",
        port, trimmed(&id.model), id.sectors, id.lba48 as u8
    );
    crate::bootlog_println!(
        "[ahci] port {} serial=\"{}\" capacity={} MiB registry-index={}",
        port, trimmed(&id.serial), id.sectors.saturating_mul(SECTOR_BYTES as u64) / (1024 * 1024), next_ix
    );

    let identify_ok = id.sectors != 0;

    // ── Sector 0 ────────────────────────────────────────────────────────────────────────────────
    let mut s0 = [0u8; SECTOR_BYTES];
    let kind = if identify_ok && read_block_at(next_ix, 0, &mut s0).is_ok() {
        let k = sector0_kind(&s0);
        let sig16 = u16::from_le_bytes([s0[510], s0[511]]);
        crate::bootlog_println!(":: AHCI: port={} sector0 sig={:#06x} kind={} ::", port, sig16, k);
        k
    } else {
        crate::bootlog_println!(":: AHCI: port={} sector0 sig=0x0000 kind=none ::", port);
        "none"
    };

    // ── Publish ─────────────────────────────────────────────────────────────────────────────────
    if identify_ok {
        crate::drivers::block::register_ahci(next_ix, port, id.sectors, &id.model);
        smart::boot(next_ix, port, &idbuf, id.sectors); // SMARTLINE (B708): SMART READ DATA + RETURN STATUS once per published disk, the `[disk] smart` line
    } else { DECLINED.fetch_add(1, core::sync::atomic::Ordering::Release); // BUSYACCOUNTS (SR10241): LINE-NEUTRAL fold
        // Roll the entry back: a disk whose IDENTIFY decoded to zero sectors has no addressable
        // range, so an entry for it would be a device every bound check rejects one call later.
        PORTS[next_ix].publish(None);
    }

    serial_println!(
        ":: AHCI: selfcheck port={} identify={} sector0={} -> {} ::",
        port,
        if identify_ok { "ok" } else { "bad" },
        kind,
        if !identify_ok { "declined reason=identify" } else if kind == "none" { "armed sector0=unread" } else { "armed" }
    );

    if identify_ok { Some(next_ix) } else { None }
}

/// The one entry point. Called from `arch::x86_64::pci::init`, once, behind the `ahci` feature.
///
/// Every step names itself on serial, and every refusal says which register convicted it — a probe
/// that silently did not run is indistinguishable on the wire from a machine with no SATA
/// controller, which is the exact failure shape LAWS §5 calls out.
pub fn probe() {
    let (bus, slot, func, vend, devid) = match find_controller() {
        Some(t) => t,
        None => {
            crate::bootlog_println!("[ahci] no AHCI controller (class 0x01/0x06 progif 0x01) on this machine");
            return;
        }
    };

    let abar = match hba_take(bus, slot, func, vend, devid) {
        Some(a) => a,
        None => return,
    };

    bios_handoff(abar);

    // AHCI 1.3.1 §10.1.2: the HBA must be in AHCI mode before any AHCI register other than GHC is
    // meaningful. Set AE and leave it set; this arc never issues HBA Reset (GHC.HR), which would
    // throw away whatever state firmware left on ports we are not claiming.
    let ghc = r32(abar, REG_GHC);
    if ghc & GHC_AE == 0 {
        w32(abar, REG_GHC, ghc | GHC_AE);
    }
    let ghc_after = r32(abar, REG_GHC);

    let cap = r32(abar, REG_CAP);
    let pi = r32(abar, REG_PI);
    let vs = r32(abar, REG_VS);
    let n_ports = (cap & 0x1F) + 1;
    let n_slots = ((cap >> 8) & 0x1F) + 1;

    crate::bootlog_println!(
        "[ahci] hba VS={}.{}.{} CAP={:#010x} (np={} ncs={} s64a={} sss={} sncq={}) PI={:#010x} GHC={:#010x} (AE={} HR={})",
        (vs >> 16) & 0xFFFF, (vs >> 8) & 0xFF, vs & 0xFF,
        cap, n_ports, n_slots, (cap >> 31) & 1, (cap >> 27) & 1, (cap >> 30) & 1,
        pi, ghc_after, (ghc_after >> 31) & 1, ghc_after & GHC_HR
    );

    if pi == 0 {
        crate::bootlog_println!("[ahci] PI=0 — the controller implements no ports; nothing to enumerate");
        return;
    }

    let mut next_ix = 0usize;
    let mut seen = 0u32;
    for port in 0..MAX_PORTS as u8 {
        if pi & (1u32 << port) == 0 {
            continue;
        }
        seen += 1;
        if let Some(ix) = bring_up_port(abar, port, cap, next_ix) {
            next_ix = ix + 1;
        }
    }
    signatures(abar, pi);

    crate::bootlog_println!(
        "[ahci] done: implemented-ports={} published={} (READ-ONLY arc — no WRITE opcode is compiled into this image)",
        seen, next_ix
    ); #[cfg(feature = "witness")] crate::fs::bootdisk::ahciboot_selftest(); // AHCIBOOT (B89 second rung): the wire fixture, folded onto this line so knob-off byte identity is untouched. It runs HERE because this is the last statement of the one enumeration pass — registry populated, every HBA and port lock released, heap up — and because on x86 nothing else on a headless boot runs after it: `shell::vfs_mount_table`'s `bootdisk::bind` arm is `target_arch = "aarch64"`. Default-quiet (`witness`), like `homesoil_selftest`.
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// AHCIWRITE (rmbp-ledger B89, SATA write half) — `WRITE DMA EXT`, behind `ahci-write`.
//
// APPENDED AT THE FILE TAIL, and that is a byte-identity requirement rather than a style: a
// `#[cfg]`'d-off block still shifts every `core::panic::Location` line below it (LAWS §5), and this
// file has plenty — every slice index in `sector0_kind` and `id_word` carries one. At the tail,
// nothing is below it to move, so `ahci-write` OFF is byte-for-byte the image AHCI shipped.
//
// ### THE ONE THING THIS SECTION IS FOR, stated before the code
//
// Peter's internal SSD has Catalina on it. The arc's whole design premise is that the wrong write
// must be impossible BY CONSTRUCTION, not by care, so this function is deliberately NOT a peer of
// `read_block_at`: it is private to the crate's write capability and has exactly ONE caller in the
// tree, `drivers::block::write_sectors_granted`, which will not call it without a `WriteGrant`
// minted by `install::partition::mint_grant` after the census and the whole refusal ladder passed.
// `grep -rn 'write_run_at' unaos/crates/kernel/src` is the audit, and it prints two lines: this
// declaration and that one call.
//
// ### The spec, cited
//
// ATA8-ACS `WRITE DMA EXT` (0x35) is the 48-bit DMA write: the same Register H2D FIS shape as
// `READ DMA EXT` (0x25) with the opposite data direction, LBA in the six LBA bytes, sector count in
// the two count bytes, device register bit 6 (LBA mode) set. AHCI 1.3.1 §5.5 issues it exactly as
// the read is issued — command header slot 0, one PRDT entry, `PxCI` bit 0 — with §4.2.2's `W` bit
// (DW0 bit 6) set, which is what tells the HBA the PRDT is a SOURCE of data rather than a sink.
// [`issue`] already carries that `write` parameter and already sets that bit; this arc adds no new
// register discipline, no new wait, and no second command slot.

/// ATA8-ACS `WRITE DMA EXT`. THE THIRD AND LAST OPCODE THIS FILE CAN ISSUE, and only with
/// `ahci-write` compiled in — see the SCOPE block at the head of the module.
#[cfg(feature = "ahci-write")]
const ATA_WRITE_DMA_EXT: u8 = 0x35;

/// AHCIWRITE: one-shot arming witness. It carries the opcode census token the DONE gate counts on
/// the ELF (`WRITE-DMA-EXT-0x35`), and that token appears in EXACTLY ONE string literal in the whole
/// tree, so a census of the artifact is a census of this code path's presence — an instrument proven
/// in the artifact and not in the diff (LAWS §5).
#[cfg(feature = "ahci-write")]
static WRITE_ARMED_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Write whole sectors from `buf` at `lba` on `port_ix` (a REGISTRY INDEX, the key [`read_run_at`] takes): ONE `WRITE DMA
/// EXT` (DISKRUN SR10848), so at most [`RUN_BYTES`]; a longer run is refused and the caller splits it, because only it can
/// say what a `Busy` after the first part means. Bounded and synchronous as the read; an error is decoded by [`issue`].
///
/// ⚠ **DO NOT GIVE THIS A SECOND CALLER.** It is `pub(crate)`, not `pub`, and the crate's single call site is
/// `drivers::block::write_sectors_granted`, which holds a `WriteGrant` naming the only LBA range an install was cleared to
/// touch. A direct caller would be a write to Peter's live SSD with no census, no refusal ladder and no bound (rmbp-ledger
/// B91, RULINGS R25). If a second caller is ever needed, it goes through the grant too. The check against `num_sectors` is
/// the LAST of three independent bounds; the grant's range and the `PartitionTarget`'s `map()` are the others.
#[cfg(feature = "ahci-write")]
pub(crate) fn write_run_at(port_ix: usize, lba: u64, buf: &[u8]) -> Result<(), PortErr> {
    if port_ix >= MAX_AHCI_DISKS || buf.len() > RUN_BYTES {
        return Err(PortErr::Io);
    }
    dongle::with_port(port_ix, lba, buf.len(), |p| {
        if !run_fits(p, lba, buf.len()) {
            serial_println!(
                "[ahci] port {} WRITE refused lba={} bytes={} (disk {} sectors, lba48={})",
                p.port, lba, buf.len(), p.num_sectors, p.lba48 as u8
            );
            return Err(PortErr::Io);
        }
        if !WRITE_ARMED_SAID.swap(true, core::sync::atomic::Ordering::Relaxed) {
            serial_println!(
                ":: AHCI: write path ARMED — opcode WRITE-DMA-EXT-0x35 (ATA8-ACS, LBA48) compiled and reachable only through a WriteGrant (first, once) ::"
            );
        }
        // SAFETY: `dma` is this port's own buffer of RUN_BYTES >= `buf.len()`, on loan to this caller, with no command on
        // the port: the HBA reads it only from the issue below on.
        unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), p.dma as *mut u8, buf.len()) };
        issue(p, ATA_WRITE_DMA_EXT, lba, (buf.len() / SECTOR_BYTES) as u16, buf.len(), true)
    })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// AHCIROOT (rmbp-ledger B332) — FLUSH CACHE EXT and the error-register decode.
//
// ATA8-ACS `FLUSH CACHE EXT` (0xEA) is a NON-DATA command: no PRDT entry (PRDTL 0, set in [`issue`]
// from `bytes == 0`), no LBA, completion when the device has written its volatile cache to the
// medium. It is the barrier UnaFS's commit needs before its root flip (`fs::unafs::SdSectorDevice::
// flush`) and what a dropped grant issues. It writes no user data, so it is compiled ungated in the
// opcode set the `issue` timeout names; it is only ISSUED under `ahciroot`.
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// ATA8-ACS `FLUSH CACHE EXT`.
const ATA_FLUSH_CACHE_EXT: u8 = 0xEA;

/// ATA8-ACS §6.2 error register bits, named — so a failed write says WHY rather than a hex byte.
fn ata_error_names(err: u8) -> &'static str {
    match err {
        0 => "none",
        e if e & 0x80 != 0 => "ICRC interface-CRC",
        e if e & 0x40 != 0 => "UNC uncorrectable-data",
        e if e & 0x10 != 0 => "IDNF id-not-found (LBA out of range)",
        e if e & 0x04 != 0 => "ABRT command-aborted",
        e if e & 0x02 != 0 => "EOM/NM",
        _ => "other",
    }
}

/// AHCIROOT: `FLUSH CACHE EXT` on the disk at registry index `port_ix`. Bounded by `diskcmd::CALL_MS`, never sent twice;
/// a failure is printed by [`issue`] with the error register decoded.
#[cfg(feature = "ahciroot")]
pub(crate) fn flush_at(port_ix: usize) -> Result<(), PortErr> {
    if port_ix >= MAX_AHCI_DISKS {
        return Err(PortErr::Io);
    }
    dongle::with_port(port_ix, 0, 0, |p| issue(p, ATA_FLUSH_CACHE_EXT, 0, 0, 0, false))
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// DONGLEBOOT (rmbp-ledger B658) — the port lock's hold, bounded for real.
//
// Flight 35 boot 2 (`f35-boot2.log` 21:58:42Z, the USB NIC plugged at power-on): `[lock] held-too-long
// name=ahci.rs:249 at=ahci.rs:680 by=36@cpu2 ms=37519 waiters=2` and the render task (12@cpu1) spinning on it
// 37410 ms. One `read_block_at` is ONE command polled against T_CMD_MS on the TSC, and no `TIMED OUT` line
// printed — the command completed. The 37.5 s was the HOLDER OFF ITS CORE: task 36 (`prefs-watch`, a
// preemptible kernel task) held `PORTS` across the command with interrupts ON, the timer rotated it out, and the
// same second `:: [smpbal] steal 'bg-user' c1->c2 ::` put the login's ring-3 HOLOCRON (cooperative: IF clear,
// runs to completion) on cpu2; the holder came back only when that finished. (Boot 3's steal went to c0 and its
// desktop built in 340 ms.) The steal is GATESTEAL's; the hold is this file's:
//
// * [`with_port`] takes the disk's record on LOAN with preemption off (DISKSLOW, SR10840): no lock is held across the
//   command, the holder is not switched out, and a holder that dies gives the record back marked, to be recovered.
// * It waits `diskcmd::T_HOLD_MS` for the loan, never unbounded: a holder's slow command costs a waiter a Busy, not a wedge.
// * The render task never waits on a disk: busy is an immediate refusal for it (`[ahci] render refused`), and the
//   caller answers what it answers for an unreadable sector.
// * A command that misses its bound is recovered from and issued once more ([`issue_f`]). Only a port that does not
//   recover is marked; every later command on it is refused at once.
// ═══════════════════════════════════════════════════════════════════════════════════════════════
pub mod dongle {
    use super::{cycles_ms, AhciPort, Back, PortErr, PORTS, SECTOR_BYTES};
    use crate::drivers::diskcmd::{self, as_render, inject, on_render, Health, T_HOLD_MS};
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed}};

    /// HBA ports (bit = port number, 0..32) closed this boot: the disk did not come back from a recovery.
    static DEAD: AtomicU32 = AtomicU32::new(0);
    /// Ports whose refusal line was said (once each).
    static DEAD_SAID: AtomicU32 = AtomicU32::new(0);
    /// `read_block_at` calls this boot — the prefs leg's "did the stat reach this disk" counter.
    static READS: AtomicU64 = AtomicU64::new(0);
    /// Commands that missed their bound, and recoveries that worked.
    static TIMEOUTS: AtomicU32 = AtomicU32::new(0);
    static RECOVERED: AtomicU32 = AtomicU32::new(0);
    /// The last and the longest `PORTS` hold through [`with_port`] (µs).
    static LAST_HOLD_US: AtomicU64 = AtomicU64::new(0);
    static MAX_HOLD_US: AtomicU64 = AtomicU64::new(0);
    /// Render-task acquires refused because the lock was held, and the last refusal's spin (µs, before the refusal).
    static RENDER_REFUSED: AtomicU32 = AtomicU32::new(0);
    static RENDER_SPIN_US: AtomicU64 = AtomicU64::new(0);
    /// Non-render acquires that gave up at the bound.
    static BUSY_REFUSED: AtomicU32 = AtomicU32::new(0);
    /// How many refusal lines a class prints before it only counts.
    const SAY_CAP: u32 = 4;

    pub fn note_read() {
        READS.fetch_add(1, Relaxed);
    }

    /// `read_block_at` calls so far this boot.
    pub fn reads() -> u64 {
        READS.load(Relaxed)
    }

    pub(super) fn marked(port: u8) -> bool {
        DEAD.load(Acquire) & (1u32 << (port & 31)) != 0
    }

    pub(super) fn missed() {
        TIMEOUTS.fetch_add(1, Relaxed);
    }

    pub(super) fn health(port: u8) -> &'static Health {
        diskcmd::health((port & 31) as usize)
    }

    /// FLUSHDOUBT (SR10861): how often the disk on `port` was reset with writes that no flush had covered.
    pub fn lost(port: u8) -> u32 {
        health(port).lost()
    }

    /// What [`super::recover`] came to, on one line. `true`: the port is back.
    pub(super) fn recovered(p: &AhciPort, cmd: u8, r: Result<(), Back>) -> bool {
        let port = p.port;
        match r {
            Ok(()) => {
                RECOVERED.fetch_add(1, Relaxed);
                health(port).answered();
                serial_println!("[ahci] port {} recovered: link reset, same disk (cmd={:#04x})", port, cmd);
                return true;
            }
            Err(Back::Never(why)) => close(port, why),
            Err(Back::Later(_)) if diskcmd::turning() => {}
            Err(Back::Later(why)) => serial_println!("[ahci] port {} is not back yet: {} (cmd={:#04x} own_left_ms={})", port, why, cmd, health(port).reset_left()),
            Err(Back::Failed(why)) => {
                serial_println!("[ahci] port {} did not come back: {} (cmd={:#04x})", port, why, cmd);
                if health(port).strike() {
                    close(port, why);
                }
            }
        }
        false
    }

    /// Every attempt of one command missed although the port came back each time: that command is an error, the disk stays open.
    pub(super) fn gave_up(port: u8, cmd: u8) {
        serial_println!("[ahci] port {} cmd={:#04x} given up: no answer; the disk stays open", port, cmd);
    }

    fn close(port: u8, why: &str) {
        DEAD.fetch_or(1u32 << (port & 31), AcqRel);
        serial_println!("[ahci] the disk on port {} is closed until restart: {}", port, why);
    }

    /// `diskcmd::task_dead`: a disk that task `tid` had out comes back.
    pub fn task_dead(tid: u64) {
        for l in PORTS.iter() {
            if l.dead(tid) && let Some(p) = l.peek() {
                health(p.port).back();
            }
        }
    }

    pub(super) fn refused_marked(port: u8, cmd: u8) {
        if DEAD_SAID.fetch_or(1u32 << (port & 31), AcqRel) & (1u32 << (port & 31)) == 0 {
            serial_println!("[ahci] port {} marked — command {:#04x} refused at once (the disk was closed earlier this boot)", port, cmd);
        }
    }

    /// TSC cycles to µs (the uncalibrated fallback is `cycles_ms`'s).
    pub(super) fn cycles_to_us(c: u64) -> u64 {
        let per_ms = cycles_ms(1).max(1);
        c.saturating_mul(1000) / per_ms
    }

    /// The ONE way a disk is had for a command: on loan, preemption off, asked for with a bounded try, never waited
    /// for by the render task. `f` runs with the port's copy and no lock held, on a port that is open and quiet: nothing
    /// touches the DMA buffer before (BUFFEROWNED, SR10862).
    pub(super) fn with_port<R>(port_ix: usize, lba: u64, bytes: usize, f: impl FnOnce(&AhciPort) -> Result<R, PortErr>) -> Result<R, PortErr> {
        let render = on_render();
        if diskcmd::save_over() {
            diskcmd::inject::note("refused", lba, crate::arch::now_cycles());
            return Err(PortErr::Busy); // SAVEBOUND (SR10860): nothing is sent, and what was never sent is not an error of the disk (SR11149)
        }
        let t0 = crate::arch::now_cycles();
        crate::drivers::block::hold::with(
            T_HOLD_MS,
            render || diskcmd::turning(),
            || PORTS[port_ix].try_take(),
            |spun| {
                if diskcmd::turning() {
                    return Err(PortErr::Busy);
                }
                diskcmd::queued(t0);
                diskcmd::inject::note("busy", lba, t0);
                if render {
                    RENDER_SPIN_US.store(cycles_to_us(spun), Relaxed);
                    let n = RENDER_REFUSED.fetch_add(1, Relaxed) + 1;
                    if n <= SAY_CAP {
                        serial_println!("[ahci] render refused ix={} lba={} n={} (DONGLEBOOT: the render task never waits on a disk; the port lock is held — the caller is told the disk is busy)", port_ix, lba, n);
                    }
                } else {
                    let n = BUSY_REFUSED.fetch_add(1, Relaxed) + 1;
                    if n <= SAY_CAP {
                        serial_println!("[ahci] busy refused ix={} lba={} waited_ms={} bound_ms={} n={} (DONGLEBOOT: the port lock was not free inside the bound)", port_ix, lba, cycles_to_us(spun) / 1000, T_HOLD_MS, n);
                    }
                }
                Err(PortErr::Busy) // UNWINDPOISON (SR10338): no command was issued; the disk is well
            },
            |mut lent| {
                let mut p = lent.val.ok_or(PortErr::Io)?;
                if marked(p.port) {
                    refused_marked(p.port, 0);
                    return Err(PortErr::Io);
                }
                let h = health(p.port);
                diskcmd::queued(t0);
                p.until = h.out(bytes);
                let th = crate::arch::now_cycles();
                if core::mem::take(&mut lent.stale) {
                    h.holder_died(); // its command may still be on the port
                }
                let r = if h.is_left() { super::settle(&p) } else { Ok(()) }.and_then(|()| f(&p));
                h.done(bytes);
                diskcmd::inject::note(if bytes == 0 { "flush" } else { "command" }, lba, th);
                let held = cycles_to_us(crate::arch::now_cycles().wrapping_sub(th));
                drop(lent);
                LAST_HOLD_US.store(held, Relaxed);
                MAX_HOLD_US.fetch_max(held, Relaxed);
                r
            },
        )
    }

    /// One look at the reset under way on `port` (`diskcmd::reset_waited`).
    pub fn reset_turn(port: u8) {
        if let Some(ix) = PORTS.iter().position(|l| l.peek().is_some_and(|p| p.port == port)) {
            let _ = with_port(ix, 0, 0, |_| Ok(()));
        }
    }

    /// The first published disk: its registry index and HBA port.
    pub fn first() -> Option<(usize, u8)> {
        PORTS.iter().enumerate().find_map(|(i, l)| Some((i, l.peek()?.port)))
    }

    /// `(commands that missed, recoveries that worked)` this boot.
    pub fn misses() -> (u32, u32) {
        (TIMEOUTS.load(Relaxed), RECOVERED.load(Relaxed))
    }

    pub fn closed(port: u8) -> bool {
        marked(port)
    }

    /// The fixtures only: a port they closed is recovered and opened.
    pub fn reopen(ix: usize, port: u8) -> bool {
        DEAD.fetch_and(!(1u32 << (port & 31)), AcqRel);
        DEAD_SAID.fetch_and(!(1u32 << (port & 31)), AcqRel);
        health(port).forget();
        with_port(ix, 0, 0, |p| super::recover(p).map_err(|_| PortErr::Io)).is_ok()
    }

    /// `tests bufowned`: the first bytes of the DMA buffer, as one number.
    #[cfg(feature = "witness")]
    pub fn buffer_word() -> u64 {
        PORTS.iter().find_map(|l| l.peek()).map_or(0, |p| {
            // SAFETY: the buffer is this port's own, longer than this, and never freed; a racing command changes what is
            // read, which the fixture would report.
            (0..64).fold(0u64, |a, i| a.rotate_left(7) ^ unsafe { ((p.dma + i * 8) as *const u64).read_volatile() })
        })
    }

    /// `tests dongleboot` leg 2: a disk that does not come back from its recovery is closed, and refuses at once.
    /// `(ms of the hold, "" or what was wrong)`. `None` = no AHCI disk on this machine.
    pub fn bound_probe() -> Option<(u64, &'static str)> {
        let (ix, port) = first()?;
        let mut buf = [0u8; SECTOR_BYTES];
        let r = inject::miss(1, true, || super::read_block_at(ix, 0, &mut buf));
        let hold_ms = LAST_HOLD_US.load(Relaxed) / 1000;
        let shut = marked(port);
        let mut us = u64::MAX;
        let mut refused = true;
        for _ in 0..4 {
            // the first refusal also says its line on the wire: the shortest is the refusal's own
            let t = crate::arch::now_cycles();
            refused &= super::read_block_at(ix, 0, &mut buf) == Err(PortErr::Io);
            us = us.min(cycles_to_us(crate::arch::now_cycles().wrapping_sub(t)));
        }
        let open = reopen(ix, port) && super::read_block_at(ix, 0, &mut buf).is_ok();
        let why = match () {
            _ if r != Err(PortErr::Io) => "the-miss-was-not-an-error",
            _ if !shut => "not-closed",
            _ if !refused || us >= 1000 => "not-refused-at-once",
            _ if !open => "not-reopened",
            _ => "",
        };
        Some((hold_ms, why))
    }

    /// `tests dongleboot` leg 3 — the render task and a held port lock: the fixture has disk 0 out (the stand-in for
    /// flight 35's off-core holder) and reads AS the render task. `(refused, spin_us)`: refused at once, and the
    /// spin before the refusal in µs (0 = it never waited).
    pub fn render_probe() -> (bool, u64) {
        let mut buf = [0u8; SECTOR_BYTES];
        let before = RENDER_REFUSED.load(Relaxed);
        let r = crate::arch::sched::preemptoff::scoped(|| {
            let g = PORTS[0].try_take();
            let r = as_render(|| super::read_block_at(0, 0, &mut buf));
            drop(g);
            r
        });
        let refused = r == Err(PortErr::Busy) && RENDER_REFUSED.load(Relaxed) > before;
        (refused, if refused { RENDER_SPIN_US.load(Relaxed) } else { u64::MAX })
    }

    /// The unlock's witness (`login::kb_port_held`): run `f` with the port lock held, and keep it for `ms` altogether.
    #[cfg(feature = "witness")]
    pub fn held_for<R>(ms: u64, f: impl FnOnce() -> R) -> R {
        crate::arch::sched::preemptoff::scoped(|| {
            let g = PORTS.each_ref().map(|l| l.try_take());
            let t0 = crate::arch::now_cycles();
            let r = f();
            while cycles_to_us(crate::arch::now_cycles().wrapping_sub(t0)) < ms * 1000 {
                core::hint::spin_loop();
            }
            drop(g);
            r
        })
    }

    /// The census the fixture line carries: `(timeouts, render_refused, busy_refused, max_hold_ms)`.
    pub fn census() -> (u32, u32, u32, u64) {
        (TIMEOUTS.load(Relaxed), RENDER_REFUSED.load(Relaxed), BUSY_REFUSED.load(Relaxed), MAX_HOLD_US.load(Relaxed) / 1000)
    }
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// SMARTLINE (rmbp-ledger B708, BP-bar-1) — ATA SMART, read-only: the disk's own health, the user's to see.
//
// ATA8-ACS `SMART` (0xB0) carries its key in LBA mid/high = 0x4F/0xC2 — as the 48-bit `lba` [`issue_f`]
// splits, 0x00C2_4F00 (FIS bytes 5 and 6). READ DATA (feature 0xD0) is one 512-byte PIO data-in sector
// through the same single PRDT entry IDENTIFY uses; RETURN STATUS (0xDA) is non-data (PRDTL 0, as FLUSH
// CACHE EXT) and answers in the D2H Register FIS the HBA posts at RFIS+0x40 (AHCI 1.3.1 §4.2.1): byte 5 LBA
// mid, byte 6 LBA high — 0x4F/0xC2 thresholds not exceeded, 0xF4/0x2C exceeded (`smart::status_of`).
// ═══════════════════════════════════════════════════════════════════════════════════════════════

#[path = "smart.rs"]
pub mod smart;

const SMART_READ_DATA: u8 = 0xD0;
const SMART_RETURN_STATUS: u8 = 0xDA;
/// The SMART key in the LBA bytes: LBA mid 0x4F, LBA high 0xC2.
const SMART_KEY_LBA: u64 = 0x00C2_4F00;
/// The D2H Register FIS's offset inside the received-FIS area (AHCI 1.3.1 §4.2.1).
const RFIS_D2H: u64 = 0x40;

/// SMARTLINE: SMART READ DATA into `page`, then SMART RETURN STATUS, on the disk at registry index `port_ix`.
/// `Err` = READ DATA refused (the device ABORTed it, the port is marked or absent); `Ok(Some((mid, high)))` the
/// status FIS's LBA mid/high, `Ok(None)` when RETURN STATUS itself failed (the page still stands). The hold is
/// [`dongle::with_port`]'s — masked, bounded, never a render wait — so this is safe from any non-render task.
pub(crate) fn smart_at(port_ix: usize, page: &mut [u8; SECTOR_BYTES]) -> Result<Option<(u8, u8)>, PortErr> {
    if port_ix >= MAX_AHCI_DISKS {
        return Err(PortErr::Io);
    }
    dongle::with_port(port_ix, 0, 0, |p| {
        issue_f(p, ATA_SMART, SMART_READ_DATA, SMART_KEY_LBA, 1, SECTOR_BYTES, false)?;
        unsafe { core::ptr::copy_nonoverlapping(p.dma as *const u8, page.as_mut_ptr(), SECTOR_BYTES) };
        // The received-FIS base, read back from the port (the struct keeps no copy). Zero the two answer bytes
        // first so a stale FIS can never read as this command's answer.
        let fb = (pr32(p.abar, p.port, P_FB) as u64) | ((pr32(p.abar, p.port, P_FBU) as u64) << 32);
        let d2h = (fb + RFIS_D2H) as *mut u8;
        unsafe {
            d2h.add(5).write_volatile(0);
            d2h.add(6).write_volatile(0);
        }
        if issue_f(p, ATA_SMART, SMART_RETURN_STATUS, SMART_KEY_LBA, 0, 0, false).is_err() {
            return Ok(None);
        }
        Ok(Some(unsafe { (d2h.add(5).read_volatile(), d2h.add(6).read_volatile()) }))
    })
}

/// BUSYACCOUNTS (LEDGER SR10241): ports where a device was SEEN but not brought up this boot (DMA allocation, IDENTIFY,
/// zero sectors). `install::ahciroot::absence_answer` (READSIDEFIX SR10249) refuses "no AHCI disk registered" as absence while this is
/// non-zero: a disk that did not answer is not a disk that is not there.
pub static DECLINED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
