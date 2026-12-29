// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! HDA — the Intel High Definition Audio controller (`UNAOS_HDA=1`, default OFF; the tone needs
//! `UNAOS_HDATONE=1`).
//!
//! # SCOPE
//!
//! **Arc 1 (`hda`) does:** find every PCI function reporting class 0x04 / subclass 0x03 through the
//! `[hda] census` walk in `drivers/pci.rs`, claim one (memory decode + bus master), map BAR0
//! uncacheable, read `GCAP`/`VMIN`/`VMAJ`, reset the controller through `GCTL.CRST` with the
//! specified timing, read `STATESTS` as the codec presence bitmap, build CORB and RIRB rings in
//! DMA-visible memory, run one `GET_PARAMETER VENDOR_ID` round trip per present codec, and then
//! walk every widget of every audio function group — node type, connection list, pin capabilities
//! and the pin default-configuration decode — deriving the output path (converter to pin) the
//! internal speaker sits on.
//!
//! **Arc 2 (`hda-tone`) does:** program output stream 0 with a 16-bit stereo 48 kHz sine (440 Hz,
//! one second, low amplitude) through a two-entry BDL, bind the stream tag to EVERY converter of
//! the derived pin's ASSOCIATION (an internal speaker pair is two pins with two converters), power
//! and enable each pin, unmute the amplifier on every node of every member's path, drive the codec
//! function group's whole declared GPIO set (the CS4206 has no EAPD and its speaker amplifier is
//! not reachable any other way the specification defines), RUN the stream, and then PROVE it ran
//! without ears — `LPIB` advancing plus the BDL walked to its end, by a cyclic-buffer WRAP or a
//! polled `BCIS` — before stopping and restoring every register it changed.
//!
//! **Does NOT — 1: no interrupts.** `INTCTL` is never written, so `GIE`/`CIE`/`SIE` stay 0 and the
//! controller raises no message. `SDnCTL.IOCE` IS set, which is what makes `SDnSTS.BCIS` latch on a
//! buffer boundary, but with `INTCTL` at 0 that latch reaches no CPU: it is a polled flag. Every
//! wait in this file is a bounded TSC spin, the same discipline `drivers/ahci.rs` and
//! `drivers/sdhc.rs` use, because everything here happens inside `pci::init` where `arch::ms()`
//! does not advance.
//!
//! **Does NOT — 2: nothing runs on a codec whose walk found no output path.** Arc 2 prints
//! `[hda] tone REFUSED reason=no-speaker-path` and issues not one stream register write.
//!
//! **Does NOT — 3: no mixer, no volume seam, no userspace.** Arc 3 is owed; see
//! `docs/dev/OS/11_AUDIO/hda.md`.
//!
//! # Why this exists
//!
//! Nothing in this kernel has ever touched audio. `PciScanner::enumerate_buses` matches exactly one
//! class triple (xHCI) and the `[PCI-STOR]` census matches class 0x01 and class 0x08/0x05 — so a
//! class-0x04 function is a function this kernel has structurally never been able to see, and no
//! capture this project has taken carries an `[hda]` line. ROADMAP §6, row "Audio (kernel): x86 HDA".
//!
//! # Clean room
//!
//! Every register offset, bit and verb in this file is transcribed from the public **Intel High
//! Definition Audio Specification revision 1.0a** and the codec verb/parameter tables it defines.
//! No driver source from any other operating system was read. Citation tags follow the tree's
//! convention: `[HDA-SPEC §x.y]` for the specification, `[TREE]` for a property of this codebase,
//! `[QEMU]` for a fixture fact, `[METAL]` for a bench-measured fact.
//!
//! # Arch neutrality
//!
//! The module is declared `#[cfg(all(target_arch = "x86_64", feature = "hda"))]` in `drivers/mod.rs`
//! because its enumeration seam is `arch::pci` config space, which on this tree is an x86 seam. The
//! FILE is arch-neutral in name and shape — HDA exists on other machines, and the Pi's HDMI/PWM
//! audio twin is its sibling, not its replacement (LAWS §3, ONE OS). Nothing here is named for a
//! board.
//!
//! # Byte identity
//!
//! Knob off, this file is not lexed at all (the `#[cfg]`-erased `pub mod` is the one case LAWS §5
//! names as byte-safe for a module), the census in `drivers/pci.rs` is an IMPL-TAIL append and the
//! call site there is a LINE-NEUTRAL append that vanishes — so no `core::panic::Location` line
//! number anywhere moves. `arroyo`'s `arm_features` strips `hda` and `hda-tone` from aarch64 media
//! so neither knob can shift an aarch64 `-Cmetadata` fingerprint.
//!
//! # The witness lines
//!
//! ```text
//! [hda] census bdf=0:27.0 id=8086:1e20 class=04 sub=03 bar0=0x... irq=...
//! [hda] absent
//! [hda] gcap=0x.... oss=. iss=. bss=. 64ok=. version=1.0
//! [hda] reset crst=1 statests=0x.... codecs=[0]
//! [hda] codec=0 vid=1af4:0022 rev=0x........
//! [hda] node=0x02 type=audio-out conns=[] pincfg=-
//! [hda] walk codecs=1 nodes=5 dacs=1 pins=2 speaker_pin=0x.. hp_pin=0x..
//! [hda] pair member=1/2 pin=0x.. dac=0x.. dev=speaker assoc=. seq=. chan=. stereo=. primary=.
//! [hda] bdl entry=0/1 addr=0x... len=... ioc=1 flags=0x00000001 (readback)
//! [hda] gpio afg=0x.. caps=0x........ gpios=N ... mask=0x.. enable=..->.. dir=..->.. data=..->.. -> set|none
//! [hda] bind member=. dac=0x.. want_tag=1 want_chan=. bound=0x.. tag=. chan=. ok=.
//! [hda] power member=. dac=0x.. set=D. actual=D. ... pin=0x.. set=D. actual=D. ...
//! [hda] amp member=. dac=0x.. gain=0x.... mute=. ... pinctl=0x.. out_en=. fmt_conv=0x.... fmt_match=.
//! [hda] tone stream=0 lpib=... -> ... bcis=... fifo_ready=... run_ms=... tag_ok=... wraps=... consumed=... rate_bps=...
//! :: HDA: codecs=<n> nodes=<n> path=<found|none> -> PASS|FAIL ::
//! :: HDA-TONE: lpib_advanced=<0|1> walked=<0|1> wraps=<n> bcis=<n> -> PASS|FAIL ::
//! ```
//!
//! Both verdict lines are printed ONLY on a machine that has an HDA controller and reached the
//! stage they report on, so their silence means "no controller answered", never "the check passed"
//! (LAWS §5: an absence is evidence only if the producing path ran). A `-> FAIL` reds any leg
//! through `arroyo`'s FAULT-SCAN list and `mbench`'s `DEFAULT_FORBIDS`, which is what makes the
//! go-red mutation a measured leg rather than a reading of this source.

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Controller register map — [HDA-SPEC §3.3], offsets from BAR0. Widths are part of the contract:
// the specification assigns each register a size and a controller is entitled to ignore an access
// of the wrong width, so every accessor below names its width and every constant names its owner.
// ════════════════════════════════════════════════════════════════════════════════════════════════

const REG_GCAP: u64 = 0x00; // 16-bit — Global Capabilities        [HDA-SPEC §3.3.2]
const REG_VMIN: u64 = 0x02; //  8-bit — Minor Version              [HDA-SPEC §3.3.3]
const REG_VMAJ: u64 = 0x03; //  8-bit — Major Version              [HDA-SPEC §3.3.4]
const REG_GCTL: u64 = 0x08; // 32-bit — Global Control             [HDA-SPEC §3.3.7]
const REG_STATESTS: u64 = 0x0E; // 16-bit — State Change Status    [HDA-SPEC §3.3.9]
const REG_INTCTL: u64 = 0x20; // 32-bit — Interrupt Control        [HDA-SPEC §3.3.14]

const REG_CORBLBASE: u64 = 0x40; // 32-bit                         [HDA-SPEC §3.3.18]
const REG_CORBUBASE: u64 = 0x44; // 32-bit                         [HDA-SPEC §3.3.19]
const REG_CORBWP: u64 = 0x48; // 16-bit                            [HDA-SPEC §3.3.20]
const REG_CORBRP: u64 = 0x4A; // 16-bit                            [HDA-SPEC §3.3.21]
const REG_CORBCTL: u64 = 0x4C; //  8-bit                           [HDA-SPEC §3.3.22]
const REG_CORBSIZE: u64 = 0x4E; //  8-bit                          [HDA-SPEC §3.3.24]

const REG_RIRBLBASE: u64 = 0x50; // 32-bit                         [HDA-SPEC §3.3.25]
const REG_RIRBUBASE: u64 = 0x54; // 32-bit                         [HDA-SPEC §3.3.26]
const REG_RIRBWP: u64 = 0x58; // 16-bit                            [HDA-SPEC §3.3.27]
const REG_RINTCNT: u64 = 0x5A; // 16-bit                           [HDA-SPEC §3.3.28]
const REG_RIRBCTL: u64 = 0x5C; //  8-bit                           [HDA-SPEC §3.3.29]
const REG_RIRBSTS: u64 = 0x5D; //  8-bit                           [HDA-SPEC §3.3.30]
const REG_RIRBSIZE: u64 = 0x5E; //  8-bit                          [HDA-SPEC §3.3.31]

/// `GCTL.CRST` — Controller Reset. 0 asserts reset, 1 releases it. [HDA-SPEC §3.3.7]
const GCTL_CRST: u32 = 1 << 0;

/// `CORBCTL.CORBRUN` — CORB DMA Engine Enable. [HDA-SPEC §3.3.22]
const CORBCTL_RUN: u8 = 1 << 1;
/// `CORBRP.CORBRPRST` — Read Pointer Reset. [HDA-SPEC §3.3.21]
const CORBRP_RST: u16 = 1 << 15;
/// `RIRBCTL.RINTCTL` — Response Interrupt Control. [HDA-SPEC §3.3.29] It gates the `RIRBSTS.RINTFL`
/// LATCH as well as the interrupt, which is why this polled driver sets it — see the measured note
/// in [`Rings::program`]. No message reaches the CPU regardless: `INTCTL.GIE` is never written.
const RIRBCTL_RINTCTL: u8 = 1 << 0;
/// `RIRBCTL.RIRBDMAEN` — RIRB DMA Engine Enable. [HDA-SPEC §3.3.29]
const RIRBCTL_DMAEN: u8 = 1 << 1;
/// `RIRBWP.RIRBWPRST` — Write Pointer Reset (write-only, self-clearing). [HDA-SPEC §3.3.27]
const RIRBWP_RST: u16 = 1 << 15;
/// `RIRBSTS.RINTFL` — Response Interrupt, RW1C. Set when `RINTCNT` responses have landed; it is
/// the ACKNOWLEDGEMENT the command engine's flow control waits on, not merely an interrupt flag.
/// [HDA-SPEC §3.3.30]
const RIRBSTS_RINTFL: u8 = 1 << 0;
/// `RIRBSTS.RIRBOIS` — Response Overrun Interrupt Status, RW1C. [HDA-SPEC §3.3.30]
const RIRBSTS_OIS: u8 = 1 << 2;




// ════════════════════════════════════════════════════════════════════════════════════════════════
// Codec verbs and parameters — [HDA-SPEC §7.3]. A verb is 20 bits inside the 32-bit CORB entry:
// either a 12-bit identifier with an 8-bit payload, or a 4-bit identifier with a 16-bit payload.
// ════════════════════════════════════════════════════════════════════════════════════════════════

const VERB_GET_PARAMETER: u32 = 0xF00; // payload = parameter id       [HDA-SPEC §7.3.3]
const VERB_GET_CONNECTION_ENTRY: u32 = 0xF02; //                        [HDA-SPEC §7.3.3.3]
const VERB_SET_POWER_STATE: u32 = 0x705; //                             [HDA-SPEC §7.3.3.10]
const VERB_GET_CONFIG_DEFAULT: u32 = 0xF1C; // four bytes at F1C..F1F   [HDA-SPEC §7.3.3.31]

const PARAM_VENDOR_ID: u32 = 0x00; //                                   [HDA-SPEC §7.3.4.1]
const PARAM_REVISION_ID: u32 = 0x02; //                                 [HDA-SPEC §7.3.4.2]
const PARAM_SUBNODE_COUNT: u32 = 0x04; //                               [HDA-SPEC §7.3.4.3]
const PARAM_FUNCTION_TYPE: u32 = 0x05; //                               [HDA-SPEC §7.3.4.4]
const PARAM_WIDGET_CAPS: u32 = 0x09; //                                 [HDA-SPEC §7.3.4.6]
const PARAM_PIN_CAPS: u32 = 0x0C; //                                    [HDA-SPEC §7.3.4.9]
const PARAM_CONNECTION_LEN: u32 = 0x0E; //                              [HDA-SPEC §7.3.4.11]

/// `PARAM_FUNCTION_TYPE` bits 7:0 — 0x01 is an Audio Function Group. [HDA-SPEC §7.3.4.4]
const FG_TYPE_AUDIO: u32 = 0x01;

// Widget types — `PARAM_WIDGET_CAPS` bits 23:20. [HDA-SPEC §7.3.4.6]
const WT_AUDIO_OUT: u8 = 0x0;
const WT_AUDIO_IN: u8 = 0x1;
const WT_MIXER: u8 = 0x2;
const WT_SELECTOR: u8 = 0x3;
const WT_PIN: u8 = 0x4;
const WT_POWER: u8 = 0x5;
const WT_VOLUME_KNOB: u8 = 0x6;
const WT_BEEP: u8 = 0x7;

const WCAP_IN_AMP: u32 = 1 << 1; // Input Amp Present
const WCAP_OUT_AMP: u32 = 1 << 2; // Output Amp Present
const WCAP_AMP_OVERRIDE: u32 = 1 << 3; // Amp Param Override
const WCAP_CONN_LIST: u32 = 1 << 8; // Connection List Present
const WCAP_DIGITAL: u32 = 1 << 9; // Digital
const WCAP_POWER_CTL: u32 = 1 << 10; // Power Control

const PINCAP_OUTPUT: u32 = 1 << 4; // Output Capable       [HDA-SPEC §7.3.4.9]
const PINCAP_HP_DRIVE: u32 = 1 << 3; // Headphone Drive Capable
const PINCAP_EAPD: u32 = 1 << 16; // EAPD Capable



/// Pin default-configuration Default Device field, bits 23:20. [HDA-SPEC §7.3.3.31 table 109]
const DEV_LINE_OUT: u8 = 0x0;
const DEV_SPEAKER: u8 = 0x1;
const DEV_HP_OUT: u8 = 0x2;

// ── Ring and buffer geometry ────────────────────────────────────────────────────────────────────
/// CORB is 256 entries of 4 bytes, the largest size the specification defines, 128-byte aligned.
/// [HDA-SPEC §3.3.18, §3.3.24]
const CORB_ENTRIES: usize = 256;
const CORB_BYTES: usize = CORB_ENTRIES * 4;
/// RIRB is 256 entries of 8 bytes (response + response extended), 128-byte aligned.
/// [HDA-SPEC §3.3.25, §3.3.31]
const RIRB_ENTRIES: usize = 256;
const RIRB_BYTES: usize = RIRB_ENTRIES * 8;
/// `CORBSIZE`/`RIRBSIZE` bits 1:0 value 2 selects 256 entries. [HDA-SPEC §3.3.24]
const RING_SIZE_256: u8 = 0x2;
/// Both ring bases are 128-byte aligned. [HDA-SPEC §3.3.18]
const RING_ALIGN: usize = 128;

/// The codec address space is 15 wide — `STATESTS` is a 15-bit `SDIWAKE` mask. [HDA-SPEC §3.3.9]
const MAX_CODECS: usize = 15;
/// A codec's node address space is 8 bits, so 256 widgets is the architectural ceiling.
/// [HDA-SPEC §7.1.2]
const MAX_NODES: usize = 256;
/// Connection lists are walked to this depth when deriving a path. A converter that is more than
/// eight widgets from its pin does not exist in any codec this driver has been shown; the bound is
/// what makes a malformed or cyclic connection list a printed refusal rather than a hang.
const MAX_PATH_DEPTH: usize = 8;
/// HDARING (B811) M2: one verb's answer deadline — the driver's own bound (`[hda] verb TIMEOUT … bound_ms=100`), also
/// the bound on taking the device's rings (`ring::own`). A timeout latches the device's stall (`ring::stall`).
const VERB_BOUND_US: u64 = 100_000;

// ── Bounded waits, in TSC units. Same construction as `drivers/ahci.rs` and `drivers/sdhc.rs`:
// `arch::apic::tsc_hz()` is calibrated against the ACPI PM timer long before `pci::init` runs, and
// `arch::ms()` is NOT usable here (the APIC tick does not advance with interrupts masked). [TREE]
#[inline]
fn cycles_us(us: u64) -> u64 {
    let hz = crate::arch::apic::tsc_hz();
    if hz != 0 {
        hz.saturating_mul(us) / 1_000_000
    } else {
        crate::arch::HW_WAIT_BUDGET.saturating_mul(us) / 2_000_000
    }
}

/// Spin until `pred()` holds or `us` microseconds elapse. `wrapping_sub` so a 64-bit TSC wrap
/// mid-wait cannot trip the deadline early.
fn wait_us<F: FnMut() -> bool>(us: u64, mut pred: F) -> bool {
    let start = crate::arch::now_cycles();
    let budget = cycles_us(us);
    loop {
        if pred() {
            return true;
        }
        if crate::arch::now_cycles().wrapping_sub(start) >= budget {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Busy-wait `us` microseconds. Used where the specification names a settling time rather than a
/// condition to poll.
fn delay_us(us: u64) {
    let start = crate::arch::now_cycles();
    let budget = cycles_us(us);
    while crate::arch::now_cycles().wrapping_sub(start) < budget {
        core::hint::spin_loop();
    }
}


// ── MMIO. `base` is the identity-mapped physical BAR0; the window is mapped Uncacheable, so no
// fence is needed between accesses on x86 (UC is strongly ordered). [TREE]
#[inline]
fn r8(base: u64, off: u64) -> u8 {
    unsafe { core::ptr::read_volatile((base + off) as *const u8) }
}
#[inline]
fn w8(base: u64, off: u64, v: u8) {
    unsafe { core::ptr::write_volatile((base + off) as *mut u8, v) }
}
#[inline]
fn r16(base: u64, off: u64) -> u16 {
    unsafe { core::ptr::read_volatile((base + off) as *const u16) }
}
#[inline]
fn w16(base: u64, off: u64, v: u16) {
    unsafe { core::ptr::write_volatile((base + off) as *mut u16, v) }
}
#[inline]
fn r32(base: u64, off: u64) -> u32 {
    unsafe { core::ptr::read_volatile((base + off) as *const u32) }
}
#[inline]
fn w32(base: u64, off: u64, v: u32) {
    unsafe { core::ptr::write_volatile((base + off) as *mut u32, v) }
}

/// The one place a heap pointer becomes a bus address. The identity map means VA == PA on this
/// arch, and every DMA structure in `drivers/xhci/mod.rs` and `drivers/ahci.rs` is programmed into
/// its controller the same way — a future non-identity-mapped arm has one function to change. [TREE]
#[inline]
fn bus_addr(p: u64) -> u64 {
    p
}

/// Allocate zeroed, aligned DMA-visible memory. Returns 0 on failure, which every caller treats as
/// "this controller does not come up" rather than panicking. Deliberately never freed: the
/// controller keeps DMAing out of the CORB and into the RIRB for as long as the engines run, and
/// handing this memory back while the controller still owns it is the one class of bug a teardown
/// must get right. This arc's teardown stops both engines but does not free.
fn dma_alloc(size: usize, align: usize) -> u64 {
    crate::arch::memory::dma::ident(size, align) // DMAALLOCONE (B986): the kernel's one DMA allocator
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// THE WRITE AUDIT. Every write this driver issues is counted here and printed on the `[hda] audit`
// line, in the shape `drivers/bcma.rs` established: a number a reader can check against the code,
// and an `(audited)` zero for a class of write this driver deliberately never issues.
// ════════════════════════════════════════════════════════════════════════════════════════════════
#[derive(Default, Clone, Copy)]
struct Audit {
    cfg: u32,       // PCI config-space writes (COMMAND only)
    ctrl: u32,      // controller MMIO register writes (GCTL, CORB*, RIRB*)
    stream: u32,    // stream-descriptor MMIO writes (SDnCTL/FMT/BDPL/BDPU/CBL/LVI/STS)
    verbs_get: u32, // codec verbs that only read
    verbs_set: u32, #[cfg(feature = "hda-sie")] intctl: u32, // codec verbs that change codec state; HDASIE (B207): the INTCTL write count, a field only when the knob is on so the knob-off struct is the struct it always was
}

impl Audit {
    #[cfg(not(feature = "hda-sie"))] fn line(&self, stage: &str) { // HDASIE (B207): with the knob ON this body is replaced by the file-tail `impl Audit` whose `wrote-intctl=` is a COUNT, because an audited zero must never be printed over a register this driver has written
        serial_println!(
            "[hda] audit stage={} wrote-cfg={} wrote-ctrl={} wrote-stream={} verbs-get={} verbs-set={} wrote-intctl=0(audited) wrote-wallclk=0(audited) wrote-dplbase=0(audited)",
            stage, self.cfg, self.ctrl, self.stream, self.verbs_get, self.verbs_set
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// The command/response ring pair. One instance per controller; lives for the whole boot.
// ════════════════════════════════════════════════════════════════════════════════════════════════
struct Rings {
    base: u64,
    corb: u64,
    rirb: u64,
    corb_wp: u16,
    rirb_rp: u16,
    /// Latch for the one-shot `[hda] ring-state` line in [`Rings::issue`].
    traced: bool,
}

impl Rings {
    /// HDARING (B811): the device's pair before its first allocation (`ring::own` allocates once per boot).
    const EMPTY: Rings = Rings { base: 0, corb: 0, rirb: 0, corb_wp: 0, rirb_rp: 0, traced: false };

    /// [HDA-SPEC §4.4.1.3] CORB initialisation, and §4.4.2.2 RIRB initialisation, on the device's two buffers
    /// (HDARING B811: allocated once by `ring::own`; this is the register body `Rings::init` held). Both engines
    /// are stopped first: a controller the firmware left running would otherwise fetch from a base this function
    /// is in the middle of rewriting. Called only when the hardware is NOT running on these buffers (`ring::attach`).
    fn program(&mut self, a: &mut Audit) -> bool {
        let (base, corb, rirb) = (self.base, self.corb, self.rirb);

        // Stop both DMA engines before touching either base. [HDA-SPEC §3.3.22, §3.3.29]
        w8(base, REG_CORBCTL, 0);
        w8(base, REG_RIRBCTL, 0);
        a.ctrl += 2;
        if !wait_us(1000, || r8(base, REG_CORBCTL) & CORBCTL_RUN == 0) {
            serial_println!("[hda] rings REFUSED reason=corb-run-stuck corbctl={:#04x}", r8(base, REG_CORBCTL));
            return false;
        }

        // CORBSIZE bits 1:0 select the entry count; bits 7:4 (CORBSZCAP) say which are legal. Bit 6
        // of the capability nibble is the 256-entry bit. [HDA-SPEC §3.3.24]
        let corbsize = r8(base, REG_CORBSIZE);
        if corbsize & 0x40 == 0 {
            serial_println!(
                "[hda] rings REFUSED reason=no-256-entry-corb corbsize={:#04x} (CORBSZCAP nibble={:#x}) — this driver programs only the 256-entry ring the specification's table 25 makes mandatory for a 1.0 controller",
                corbsize, corbsize >> 4
            );
            return false;
        }
        w8(base, REG_CORBSIZE, (corbsize & !0x03) | RING_SIZE_256);
        w32(base, REG_CORBLBASE, (bus_addr(corb) & 0xFFFF_FFFF) as u32);
        w32(base, REG_CORBUBASE, (bus_addr(corb) >> 32) as u32);
        a.ctrl += 3;

        // Read-pointer reset: set CORBRPRST, wait for it to read back set, clear it, wait for zero.
        // [HDA-SPEC §3.3.21]
        w16(base, REG_CORBRP, CORBRP_RST);
        a.ctrl += 1;
        let rp_set = wait_us(5000, || r16(base, REG_CORBRP) & CORBRP_RST != 0);
        w16(base, REG_CORBRP, 0);
        a.ctrl += 1;
        let rp_clr = wait_us(5000, || r16(base, REG_CORBRP) & CORBRP_RST == 0);
        if !rp_clr {
            serial_println!(
                "[hda] rings REFUSED reason=corbrp-reset-stuck corbrp={:#06x} set-ack={}",
                r16(base, REG_CORBRP), rp_set as u8
            );
            return false;
        }
        w16(base, REG_CORBWP, 0);
        a.ctrl += 1;

        // RIRB. `RINTCNT` is written 1 so the controller's response accounting matches this ring's
        // one-command-outstanding design exactly: one response, one acknowledgement.
        //
        // ⚠ `RIRBCTL.RINTCTL` IS SET, IN A DRIVER THAT TAKES NO INTERRUPTS, AND THAT IS NOT A
        // CONTRADICTION — it is the whole flow-control loop, and it cost two QEMU runs to find.
        // `RINTCTL` gates the `RIRBSTS.RINTFL` LATCH, not only the interrupt. With it clear, the
        // controller counts responses against `RINTCNT`, reaches the count, stops fetching
        // commands — and never sets the status bit whose RW1C would release it. MEASURED, on the
        // `intel-hda` fixture: `[hda] ring-state after-first-verb corbwp=0x0001 corbrp=0x0001
        // rirbwp=0x0001 rirbsts=0x00->0x00`, i.e. one response had landed and the latch was still
        // zero, and the next command then sat at `corbwp=0x0002 corbrp=0x0001` forever. Setting
        // `RINTCTL` makes the latch work; `issue` clears it after every response, which is what
        // keeps the command engine fetching.
        //
        // NO MESSAGE REACHES THE CPU, and that claim is separate from this bit: interrupt
        // GENERATION is gated by `INTCTL.GIE`/`CIE` [HDA-SPEC §3.3.14], which this driver never
        // writes — the `[hda] rings` line prints `intctl=…(untouched)` and the audit line carries
        // `wrote-intctl=0(audited)` so a reader can check it from the wire rather than from here.
        // [HDA-SPEC §3.3.28, §3.3.29, §3.3.30]
        let rirbsize = r8(base, REG_RIRBSIZE);
        if rirbsize & 0x40 == 0 {
            serial_println!(
                "[hda] rings REFUSED reason=no-256-entry-rirb rirbsize={:#04x} (RIRBSZCAP nibble={:#x})",
                rirbsize, rirbsize >> 4
            );
            return false;
        }
        w8(base, REG_RIRBSIZE, (rirbsize & !0x03) | RING_SIZE_256);
        w32(base, REG_RIRBLBASE, (bus_addr(rirb) & 0xFFFF_FFFF) as u32);
        w32(base, REG_RIRBUBASE, (bus_addr(rirb) >> 32) as u32);
        w16(base, REG_RIRBWP, RIRBWP_RST);
        w16(base, REG_RINTCNT, 1);
        a.ctrl += 5;

        // Both writes that START DMA come last, after every base and pointer is in place.
        w8(base, REG_CORBCTL, CORBCTL_RUN);
        w8(base, REG_RIRBCTL, RIRBCTL_DMAEN | RIRBCTL_RINTCTL);
        a.ctrl += 2;
        if !wait_us(1000, || r8(base, REG_CORBCTL) & CORBCTL_RUN != 0) {
            serial_println!("[hda] rings REFUSED reason=corb-would-not-run corbctl={:#04x}", r8(base, REG_CORBCTL));
            return false;
        }

        serial_println!(
            "[hda] rings corb={:#x} rirb={:#x} entries=256/256 corbctl={:#04x} rirbctl={:#04x} rintcnt=1 intctl={:#010x}(untouched)",
            corb, rirb, r8(base, REG_CORBCTL), r8(base, REG_RIRBCTL), r32(base, REG_INTCTL)
        );
        self.corb_wp = 0;
        self.rirb_rp = 0;
        true
    }

    /// Issue one verb and return its 32-bit response, or `None` on timeout.
    ///
    /// [HDA-SPEC §4.4.1.3] The command is written into the CORB at WP+1 and WP is then advanced;
    /// [§4.4.2.2] the response lands in the RIRB at the controller's write pointer. Strictly
    /// serialised — one command outstanding at a time — because every caller here needs the answer
    /// before it can form the next question, and a walk that pipelined would have to carry a
    /// per-response codec/nid demultiplexer for no gain at enumeration time.
    fn cmd(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, a: &mut Audit) -> Option<u32> {
        let word = ((cad as u32 & 0xF) << 28) | ((nid as u32) << 20) | ((verb << 8) | payload) & 0x000F_FFFF;
        self.issue(word, a)
    }
    fn issue(&mut self, word: u32, a: &mut Audit) -> Option<u32> {
        if ring::failfast() {
            return None; // HDARING (B811) M2: the device's ring is STALLED — no second 100 ms bound until a probe verb answers
        }
        self.post(word, a);

        let want = (self.rirb_rp + 1) % (RIRB_ENTRIES as u16);
        // 100 ms (VERB_BOUND_US) is a deadline, not an expectation: a codec answers in microseconds. It is short
        // enough that a whole widget walk against a dead codec still ends inside a boot.
        if !wait_us(VERB_BOUND_US, || r16(self.base, REG_RIRBWP) & 0xFF == want & 0xFF) {
            serial_println!(
                "[hda] verb TIMEOUT word={:#010x} corbwp={:#06x} corbrp={:#06x} rirbwp={:#06x} rirbsts={:#04x} corbctl={:#04x} rirbctl={:#04x} rintcnt={:#06x} bound_ms={}",
                word, r16(self.base, REG_CORBWP), r16(self.base, REG_CORBRP),
                r16(self.base, REG_RIRBWP), r8(self.base, REG_RIRBSTS),
                r8(self.base, REG_CORBCTL), r8(self.base, REG_RIRBCTL), r16(self.base, REG_RINTCNT), VERB_BOUND_US / 1000
            );
            ring::stall(word); // HDARING (B811) M2: the bound latches the device's stall; later verbs fail fast
            return None;
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        let resp = unsafe { core::ptr::read_volatile((self.rirb + (want as u64) * 8) as *const u32) };
        self.rirb_rp = want;

        // ⚠ THE RIRB STATUS LATCH IS PART OF THE FLOW-CONTROL LOOP, not decoration, and leaving it
        // set stops the CORB dead. `RIRBSTS.RINTFL` (bit 0) latches once `RINTCNT` responses have
        // landed and `RIRBSTS.RIRBOIS` (bit 2) latches on an overrun; both are RW1C
        // [HDA-SPEC §3.3.28, §3.3.30]. A controller counts UNACKNOWLEDGED responses against
        // `RINTCNT` and stops fetching commands when it reaches that count — MEASURED, not
        // reasoned: with this clear absent, the QEMU `intel-hda` fixture answered
        // `GET_PARAMETER VENDOR_ID` and then parked at `corbwp=0x0002 corbrp=0x0001
        // rirbwp=0x0001`, i.e. the second command was written into the ring and never fetched,
        // and the driver read that as a codec that had stopped answering. Clearing HERE —
        // immediately after the response is consumed, before the next command is formed — is the
        // acknowledgement that shape needs, and it pairs exactly with this ring's strictly
        // serialised one-command-outstanding design.
        let sts_before = r8(self.base, REG_RIRBSTS);
        w8(self.base, REG_RIRBSTS, RIRBSTS_RINTFL | RIRBSTS_OIS);
        a.ctrl += 1;
        // ONE-SHOT ring-state line, on the first response of the boot. It is the only place a
        // reader can see the flow-control registers in the state they are actually in mid-walk,
        // and it is what turned "the codec stopped answering" into a measured CORB stall.
        if !self.traced {
            self.traced = true;
            serial_println!(
                "[hda] ring-state after-first-verb corbwp={:#06x} corbrp={:#06x} rirbwp={:#06x} rirbsts={:#04x}->{:#04x} corbctl={:#04x} rirbctl={:#04x} rintcnt={:#06x}",
                r16(self.base, REG_CORBWP), r16(self.base, REG_CORBRP), r16(self.base, REG_RIRBWP),
                sts_before, r8(self.base, REG_RIRBSTS), r8(self.base, REG_CORBCTL),
                r8(self.base, REG_RIRBCTL), r16(self.base, REG_RINTCNT)
            );
        }
        Some(resp)
    }

    /// HDARING (B811): the first half of [`Rings::issue`] — the command into the CORB at WP+1, then WP advanced.
    /// Its answer is collected by `issue`'s wait (or, for the gatesteal2 leg's orphan, drained by `ring::attach`).
    fn post(&mut self, word: u32, a: &mut Audit) {
        let next = (self.corb_wp + 1) % (CORB_ENTRIES as u16);
        unsafe { core::ptr::write_volatile((self.corb + (next as u64) * 4) as *mut u32, word) };
        // The CORB entry must be visible to the controller's DMA engine before WP advances. On this
        // arch the heap is write-back and DMA is snooped, so this is a compiler/store ordering
        // fence, not a cache flush. [TREE]
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        w16(self.base, REG_CORBWP, next);
        a.ctrl += 1;
        self.corb_wp = next;
    }

    /// Stop both DMA engines. Called on every exit path so a controller this driver touched is
    /// never left fetching from heap memory the rest of the boot believes is idle.
    fn stop(&self, a: &mut Audit) {
        w8(self.base, REG_CORBCTL, 0);
        w8(self.base, REG_RIRBCTL, 0);
        a.ctrl += 2;
    }
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// The widget walk
// ════════════════════════════════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, Default)]
struct Widget {
    nid: u8,
    present: bool,
    kind: u8,
    caps: u32,
    pincap: u32,
    pincfg: u32,
    conns: [u8; 8],
    nconns: u8,
}

impl Widget {
    fn out_amp(&self) -> bool {
        self.caps & WCAP_OUT_AMP != 0
    }
    fn in_amp(&self) -> bool {
        self.caps & WCAP_IN_AMP != 0
    }
}

fn widget_kind_name(k: u8) -> &'static str {
    match k {
        WT_AUDIO_OUT => "audio-out",
        WT_AUDIO_IN => "audio-in",
        WT_MIXER => "mixer",
        WT_SELECTOR => "selector",
        WT_PIN => "pin",
        WT_POWER => "power",
        WT_VOLUME_KNOB => "volume-knob",
        WT_BEEP => "beep",
        0xF => "vendor-defined",
        _ => "reserved",
    }
}

/// [HDA-SPEC §7.3.3.31 table 109] Default Device.
fn pin_device_name(d: u8) -> &'static str {
    match d {
        0x0 => "line-out",
        0x1 => "speaker",
        0x2 => "hp-out",
        0x3 => "cd",
        0x4 => "spdif-out",
        0x5 => "digital-other-out",
        0x6 => "modem-line",
        0x7 => "modem-handset",
        0x8 => "line-in",
        0x9 => "aux",
        0xA => "mic-in",
        0xB => "telephony",
        0xC => "spdif-in",
        0xD => "digital-other-in",
        0xF => "other",
        _ => "reserved",
    }
}

/// [HDA-SPEC §7.3.3.31 table 110] Connection Type.
fn pin_conn_name(c: u8) -> &'static str {
    match c {
        0x0 => "unknown",
        0x1 => "stereo-mono-1/8",
        0x2 => "stereo-mono-1/4",
        0x3 => "atapi-internal",
        0x4 => "rca",
        0x5 => "optical",
        0x6 => "other-digital",
        0x7 => "other-analog",
        0x8 => "multichannel-din",
        0x9 => "xlr",
        0xA => "rj-11",
        0xB => "combination",
        0xF => "other",
        _ => "reserved",
    }
}

/// [HDA-SPEC §7.3.3.31] Location: bits 31:30 are port connectivity, 29:28 gross location,
/// 27:24 geometric location.
fn pin_location_name(gross: u8) -> &'static str {
    match gross {
        0x0 => "external",
        0x1 => "internal",
        0x2 => "separate-chassis",
        _ => "other",
    }
}

/// [HDA-SPEC §7.3.3.31] Colour, bits 15:12.
fn pin_colour_name(c: u8) -> &'static str {
    match c {
        0x0 => "unknown",
        0x1 => "black",
        0x2 => "grey",
        0x3 => "blue",
        0x4 => "green",
        0x5 => "red",
        0x6 => "orange",
        0x7 => "yellow",
        0x8 => "purple",
        0x9 => "pink",
        0xE => "white",
        0xF => "other",
        _ => "reserved",
    }
}

/// `PARAM_CONNECTION_LEN` + `GET_CONNECTION_ENTRY`. The list is packed four 8-bit entries per
/// response, or two 16-bit entries when the long-form bit (bit 7 of the length parameter) is set;
/// an entry whose top bit is set is the END of an inclusive RANGE starting at the previous entry.
/// [HDA-SPEC §7.3.3.3, §7.3.4.11]
fn read_connections<V: Verbs>(rings: &mut V, cad: u8, nid: u8, w: &mut Widget, a: &mut Audit) {
    if w.caps & WCAP_CONN_LIST == 0 {
        return;
    }
    let lenparam = match rings.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_CONNECTION_LEN, a) {
        Some(v) => v,
        None => return,
    };
    a.verbs_get += 1;
    let long = lenparam & 0x80 != 0;
    let count = (lenparam & 0x7F) as usize;
    let per = if long { 2 } else { 4 };
    let mut prev: u16 = 0;
    let mut idx = 0usize;
    while idx < count && (w.nconns as usize) < w.conns.len() {
        let resp = match rings.cmd(cad, nid, VERB_GET_CONNECTION_ENTRY, (idx & 0xFF) as u32, a) {
            Some(v) => v,
            None => return,
        };
        a.verbs_get += 1;
        for slot in 0..per {
            if idx >= count || (w.nconns as usize) >= w.conns.len() {
                break;
            }
            let raw: u16 = if long {
                ((resp >> (slot * 16)) & 0xFFFF) as u16
            } else {
                ((resp >> (slot * 8)) & 0xFF) as u16
            };
            let range_bit: u16 = if long { 0x8000 } else { 0x80 };
            let mask: u16 = if long { 0x7FFF } else { 0x7F };
            let nid_val = raw & mask;
            if raw & range_bit != 0 && idx > 0 {
                // Range end: fill prev+1 ..= nid_val.
                let mut n = prev.saturating_add(1);
                while n <= nid_val && (w.nconns as usize) < w.conns.len() {
                    w.conns[w.nconns as usize] = n as u8;
                    w.nconns += 1;
                    n += 1;
                }
            } else {
                w.conns[w.nconns as usize] = nid_val as u8;
                w.nconns += 1;
            }
            prev = nid_val;
            idx += 1;
        }
    }
}

/// One derived output path: the converter, the widgets between it and the pin, and the pin.
#[derive(Clone, Copy, Default)]
struct Path {
    nodes: [u8; MAX_PATH_DEPTH], // pin first, converter last
    len: u8,
    /// For each hop, the index into THAT node's connection list that the path took. `sel[i]` is the
    /// index on `nodes[i]` that reaches `nodes[i + 1]`.
    sel: [u8; MAX_PATH_DEPTH],
    dac: u8,
    pin: u8,
}

/// Depth-first search from a pin back through connection lists to an Audio Output widget. Bounded
/// by `MAX_PATH_DEPTH` and by a visited set, so a cyclic or self-referential connection list ends
/// the search instead of the boot.
fn find_path(ws: &[Widget; MAX_NODES], pin: u8) -> Option<Path> {
    let mut stack: [(u8, u8); MAX_PATH_DEPTH] = [(0, 0); MAX_PATH_DEPTH];
    let mut visited = [false; MAX_NODES];
    let mut depth = 0usize;
    stack[0] = (pin, 0);
    visited[pin as usize] = true;
    loop {
        let (nid, next) = stack[depth];
        let w = &ws[nid as usize];
        if !w.present {
            if depth == 0 {
                return None;
            }
            depth -= 1;
            stack[depth].1 += 1;
            continue;
        }
        if w.kind == WT_AUDIO_OUT && depth > 0 {
            let mut p = Path::default();
            p.len = (depth + 1) as u8;
            for i in 0..=depth {
                p.nodes[i] = stack[i].0;
                p.sel[i] = stack[i].1;
            }
            p.pin = pin;
            p.dac = nid;
            return Some(p);
        }
        if (next as usize) < (w.nconns as usize) && depth + 1 < MAX_PATH_DEPTH {
            let child = w.conns[next as usize];
            if !visited[child as usize] {
                visited[child as usize] = true;
                depth += 1;
                stack[depth] = (child, 0);
                continue;
            }
            stack[depth].1 += 1;
            continue;
        }
        if depth == 0 {
            return None;
        }
        depth -= 1;
        stack[depth].1 += 1;
    }
}

/// Everything arc 2 needs about one codec, handed over by the walk.
#[derive(Clone, Copy)] struct CodecWalk { // NETSPLIT (B852) M3: Copy, so the kept walk is copied out of `WALKED` before the pair is taken
    cad: u8,
    nodes: u32,
    dacs: u32,
    pins: u32,
    speaker_pin: Option<u8>,
    hp_pin: Option<u8>,
    path: Option<Path>,
    path_dev: u8,
}

/// Walk one codec: function groups, every widget under each audio function group, and the derived
/// output path.
fn walk_codec<V: Verbs>(rings: &mut V, cad: u8, ws: &mut [Widget; MAX_NODES], a: &mut Audit) -> Option<CodecWalk> {
    let vid = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a)?;
    a.verbs_get += 1;
    let rev = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_REVISION_ID, a)?;
    a.verbs_get += 1;
    serial_println!(
        "[hda] codec={} vid={:04x}:{:04x} rev={:#010x}",
        cad, (vid >> 16) & 0xFFFF, vid & 0xFFFF, rev
    );

    let sub = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a)?;
    a.verbs_get += 1;
    let fg_start = ((sub >> 16) & 0xFF) as u16;
    let fg_count = (sub & 0xFF) as u16;

    let mut out = CodecWalk {
        cad,
        nodes: 0,
        dacs: 0,
        pins: 0,
        speaker_pin: None,
        hp_pin: None,
        path: None,
        path_dev: 0xFF,
    };
    // Ranked candidates: internal speaker beats headphone beats line out, and an analog pin beats a
    // digital one at every rank. `None` until a pin of that rank is found WITH a path behind it.
    // ⚠ HDAAMP — THE TIE-BREAK IS SEQUENCE, AND IT USED TO BE NID ORDER BY ACCIDENT. The tuple is
    // (rank, SEQUENCE, path, default-device). Rank alone left two pins of the SAME association at
    // the same score — the rMBP's two internal speaker pins, 0x0a (`assoc=1 seq=2`) and 0x0b
    // (`assoc=1 seq=0`), measured on flight 11 — and a strictly-smaller-rank replacement then hands
    // the tie to whichever pin the ascending-NID scan reached first. That is NID order dressed as a
    // preference. [HDA-SPEC §7.3.3.31] makes sequence the ordering within an association and
    // sequence 0 its PRIMARY member, so the specification supplies the tie-break the rank was
    // missing. (Arc 2 then drives every member of the association, not only this one.)
    let mut best: Option<(u8, u8, Path, u8)> = None; // (rank, sequence, path, default-device)

    for fgi in 0..fg_count {
        let fg = (fg_start + fgi) as u8;
        let ftype = match rings.cmd(cad, fg, VERB_GET_PARAMETER, PARAM_FUNCTION_TYPE, a) {
            Some(v) => v,
            None => continue,
        };
        a.verbs_get += 1;
        serial_println!(
            "[hda] codec={} fg=0x{:02x} type={:#04x} ({})",
            cad, fg, ftype & 0xFF,
            if ftype & 0x7F == FG_TYPE_AUDIO { "audio" } else if ftype & 0x7F == 0x02 { "modem" } else { "other" }
        );
        if ftype & 0x7F != FG_TYPE_AUDIO {
            continue;
        }

        // The function group is powered up before its widgets are read: a codec in D3 is entitled
        // to answer a parameter read with stale or zeroed state. [HDA-SPEC §7.3.3.10]
        if rings.cmd(cad, fg, VERB_SET_POWER_STATE, 0, a).is_some() {
            a.verbs_set += 1;
        }

        let wsub = match rings.cmd(cad, fg, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a) {
            Some(v) => v,
            None => continue,
        };
        a.verbs_get += 1;
        let w_start = ((wsub >> 16) & 0xFF) as u16;
        let w_count = (wsub & 0xFF) as u16;

        for wi in 0..w_count {
            let nid_u16 = w_start + wi;
            if nid_u16 as usize >= MAX_NODES {
                break;
            }
            let nid = nid_u16 as u8;
            let caps = match rings.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_WIDGET_CAPS, a) {
                Some(v) => v,
                None => continue,
            };
            a.verbs_get += 1;
            let kind = ((caps >> 20) & 0x0F) as u8;
            let mut w = Widget { nid, present: true, kind, caps, ..Default::default() };
            read_connections(rings, cad, nid, &mut w, a);

            if kind == WT_PIN {
                if let Some(pc) = rings.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_PIN_CAPS, a) {
                    a.verbs_get += 1;
                    w.pincap = pc;
                }
                if let Some(cfg) = rings.cmd(cad, nid, VERB_GET_CONFIG_DEFAULT, 0, a) {
                    a.verbs_get += 1;
                    w.pincfg = cfg;
                }
                out.pins += 1;
            }
            if kind == WT_AUDIO_OUT {
                out.dacs += 1;
            }
            ws[nid as usize] = w;
            out.nodes += 1;

            // One line per node. The connection list is printed as the codec reports it, and the
            // pin decode is printed only for a pin — a `pincfg=-` on anything else is the honest
            // answer, not a zero.
            let mut conns = [0u8; 8];
            conns[..w.nconns as usize].copy_from_slice(&w.conns[..w.nconns as usize]);
            if kind == WT_PIN {
                let dev = ((w.pincfg >> 20) & 0x0F) as u8;
                let conn = ((w.pincfg >> 16) & 0x0F) as u8;
                let gross = ((w.pincfg >> 28) & 0x03) as u8;
                let colour = ((w.pincfg >> 12) & 0x0F) as u8;
                let portc = ((w.pincfg >> 30) & 0x03) as u8;
                serial_println!(
                    "[hda] node=0x{:02x} type={} conns={:?} pincap={:#010x} out={} hp={} eapd={} pincfg={:#010x} (dev={} loc={} conn={} colour={} portconn={} assoc={} seq={})",
                    nid, widget_kind_name(kind), &conns[..w.nconns as usize], w.pincap,
                    (w.pincap & PINCAP_OUTPUT != 0) as u8,
                    (w.pincap & PINCAP_HP_DRIVE != 0) as u8,
                    (w.pincap & PINCAP_EAPD != 0) as u8,
                    w.pincfg, pin_device_name(dev), pin_location_name(gross), pin_conn_name(conn),
                    pin_colour_name(colour), portc, (w.pincfg >> 4) & 0x0F, w.pincfg & 0x0F
                );
            } else {
                // `amp-override=0` matters and is why it is printed: with the override bit clear a
                // widget's amplifier capabilities are the FUNCTION GROUP's defaults rather than its
                // own, so a reader comparing two nodes' gain ranges needs to know which of the two
                // they are looking at. [HDA-SPEC §7.3.4.6]
                serial_println!(
                    "[hda] node=0x{:02x} type={} conns={:?} caps={:#010x} out-amp={} in-amp={} amp-override={} power-ctl={} digital={} pincfg=-",
                    nid, widget_kind_name(kind), &conns[..w.nconns as usize], caps,
                    w.out_amp() as u8, w.in_amp() as u8, (caps & WCAP_AMP_OVERRIDE != 0) as u8,
                    (caps & WCAP_POWER_CTL != 0) as u8, (caps & WCAP_DIGITAL != 0) as u8
                );
            }
        }
    }

    // Path derivation, after the whole graph is known — a pin's converter can be a node with a
    // higher NID than the pin, so this cannot be done inside the loop above.
    for nid in 0..MAX_NODES {
        let w = ws[nid];
        if !w.present || w.kind != WT_PIN || w.pincap & PINCAP_OUTPUT == 0 {
            continue;
        }
        let dev = ((w.pincfg >> 20) & 0x0F) as u8;
        let gross = ((w.pincfg >> 28) & 0x03) as u8;
        let portc = ((w.pincfg >> 30) & 0x03) as u8;
        // Port connectivity 1 is "no physical connection" — a pin the board does not wire to
        // anything. It is walked and printed, and it is never a tone candidate.
        if portc == 0x1 {
            continue;
        }
        if dev == DEV_SPEAKER && out.speaker_pin.is_none() {
            out.speaker_pin = Some(w.nid);
        }
        if dev == DEV_HP_OUT && out.hp_pin.is_none() {
            out.hp_pin = Some(w.nid);
        }
        // RANK. The brief's target is the INTERNAL SPEAKER; the QEMU fixture codec exposes a
        // line-out and no speaker at all, so the ranking is written as a preference over output
        // devices rather than as a speaker-only match — and the chosen device is PRINTED on the
        // walk line, so a reader always knows which of the three a given boot drove.
        let rank: u8 = match (dev, gross) {
            (DEV_SPEAKER, 0x1) => 0, // internal speaker — the rMBP's target
            (DEV_SPEAKER, _) => 1,
            (DEV_HP_OUT, _) => 2,
            (DEV_LINE_OUT, _) => 3, // the QEMU hda-duplex codec's only output
            _ => continue,
        };
        let rank = rank + if w.caps & WCAP_DIGITAL != 0 { 8 } else { 0 };
        let seq = (w.pincfg & 0x0F) as u8;
        if let Some(p) = find_path(ws, w.nid) {
            let better = match best {
                None => true,
                Some((r, sq, _, _)) => rank < r || (rank == r && seq < sq),
            };
            if better {
                best = Some((rank, seq, p, dev));
            }
        } else {
            serial_println!(
                "[hda] pin=0x{:02x} dev={} output-capable but NO converter reachable within {} hops — not a tone candidate",
                w.nid, pin_device_name(dev), MAX_PATH_DEPTH
            );
        }
    }
    if let Some((_, _, p, dev)) = best {
        out.path = Some(p);
        out.path_dev = dev;
    }
    Some(out)
}
// ════════════════════════════════════════════════════════════════════════════════════════════════
// Step 1 — claim the controller
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Report the function's config state raw, enable memory decode AND bus master, then map BAR0
/// uncacheable.
///
/// **Bus Master IS enabled**: HDA has no PIO data path at all — the controller masters the bus to
/// fetch the CORB, to write the RIRB, to fetch the BDL and to fetch sample data. A driver that
/// mapped BAR0 without bus master would program everything correctly and watch the RIRB write
/// pointer never move. [HDA-SPEC §1.2]
///
/// **BAR0 is the register block**, at config offset 0x10, and it may be a 64-bit BAR — unlike the
/// AHCI ABAR case, where the register block is the LAST BAR of the header and therefore cannot be.
/// [HDA-SPEC §2.1]
fn take(bus: u8, slot: u8, func: u8, vend: u16, devid: u16, a: &mut Audit) -> Option<u64> {
    let bar0_raw = unsafe { crate::arch::pci::read_config_32(bus, slot, func, 0x10) };
    let command = unsafe { crate::arch::pci::read_config_16(bus, slot, func, 0x04) };

    if bar0_raw & 0x1 != 0 {
        serial_println!(
            "[hda] bdf {}:{}.{} {:04x}:{:04x} BAR0 is an I/O BAR (io={:#x}) — not an HDA register block, skipped",
            bus, slot, func, vend, devid, bar0_raw & 0xFFFF_FFFC
        );
        return None;
    }
    let base = if bar0_raw & 0x06 == 0x04 {
        let hi = unsafe { crate::arch::pci::read_config_32(bus, slot, func, 0x14) };
        ((bar0_raw & 0xFFFF_FFF0) as u64) | ((hi as u64) << 32)
    } else {
        (bar0_raw & 0xFFFF_FFF0) as u64
    };
    if base == 0 {
        serial_println!(
            "[hda] bdf {}:{}.{} {:04x}:{:04x} BAR0 unassigned by firmware — no MMIO probe",
            bus, slot, func, vend, devid
        );
        return None;
    }

    if command & 0x0006 != 0x0006 {
        unsafe { crate::arch::pci::write_config_16(bus, slot, func, 0x04, command | 0x0006) };
        a.cfg += 1;
        let after = unsafe { crate::arch::pci::read_config_16(bus, slot, func, 0x04) };
        serial_println!(
            "[hda] claim bdf {}:{}.{} cmd {:#06x} -> {:#06x} (mem-decode + bus-master; DMA is the only data path HDA has)",
            bus, slot, func, command, after
        );
        if after & 0x0006 != 0x0006 {
            serial_println!(
                "[hda] claim bdf {}:{}.{} decode/bus-master did not stick (cmd={:#06x}) — controller not claimable",
                bus, slot, func, after
            );
            return None;
        }
    }

    // Identity-map the register block Uncacheable — the same seam `drivers/ahci.rs`, `drivers/sdhc.rs`
    // and the GPU drivers use. Creating a mapping is a page-table edit, not a device access; the
    // controller sees nothing. 0x2000 covers the global registers (0x00..0x80) and 32 stream
    // descriptors at 0x20 each plus the alias window above them; the identity map's leaves are
    // 2 MiB, so this types the containing leaf UC either way. [TREE]
    crate::arch::memory::map_mmio_window(base, 0x2000);
    serial_println!("[hda] map bdf {}:{}.{} bar0={:#x} len={:#x} uncacheable", bus, slot, func, base, 0x2000);
    Some(base)
}

/// [HDA-SPEC §4.2.2 / §3.3.7] Controller reset. Both engines are stopped first (a controller the
/// firmware left running would keep DMAing across the reset window on some silicon), `CRST` is
/// driven low and observed low, then driven high and observed high, and the specification's 521 µs
/// codec-discovery window is waited out before `STATESTS` is read.
fn reset(base: u64, a: &mut Audit) -> Option<u16> { #[cfg(feature = "hda-tone")] if let Some(s) = amp::warm(base) { return Some(s); } // AUDIO8 (B329) M1: while the speaker amp is HELD the link is not reset (a CRST is a codec reset: GPIO/pin/power drop = the pop); the stream is still reset per run by stream::rearm's SRST
    w8(base, REG_CORBCTL, 0);
    w8(base, REG_RIRBCTL, 0);
    a.ctrl += 2;

    let gctl = r32(base, REG_GCTL);
    w32(base, REG_GCTL, gctl & !GCTL_CRST);
    a.ctrl += 1;
    if !wait_us(1000, || r32(base, REG_GCTL) & GCTL_CRST == 0) {
        serial_println!("[hda] reset REFUSED reason=crst-would-not-assert gctl={:#010x}", r32(base, REG_GCTL));
        return None;
    }
    // The specification requires the reset be held; 100 µs is comfortably past the link's settling
    // requirement and is what every controller this file has been run against needs.
    delay_us(100);

    w32(base, REG_GCTL, r32(base, REG_GCTL) | GCTL_CRST);
    a.ctrl += 1;
    if !wait_us(1000, || r32(base, REG_GCTL) & GCTL_CRST != 0) {
        serial_println!("[hda] reset REFUSED reason=crst-would-not-deassert gctl={:#010x}", r32(base, REG_GCTL));
        return None;
    }

    // [HDA-SPEC §4.3] Codecs report their presence within 521 µs of CRST reading 1. Reading
    // STATESTS before that window closes is how a driver decides a codec is absent that is merely
    // slow; the wait is unconditional and is not a poll.
    delay_us(600);
    let statests = r16(base, REG_STATESTS);
    // STATESTS is RW1C: the presence bits are LATCHES, and leaving them set would make a later
    // reader see a state change that already happened. Read first, then clear what was read.
    w16(base, REG_STATESTS, statests);
    a.ctrl += 1;
    Some(statests)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Entry point — one pass, at enumeration time. Called from `drivers/pci.rs`.
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// The whole driver, in one pass. Every exit path stops the CORB and RIRB DMA engines.
pub fn probe() { if !crate::hw::gate(crate::hw::Probe::Hda) { census(); return; } #[cfg(feature = "hda-tone")] if start_reattach() { return; } // ZENBOOKSURVEY (zenbook-ledger Z1): the codec drive (the CS4206-measured GPIO policy) stays off a positively identified non-Apple machine. ZENBOOKACP (zenbook-ledger Z25): there the read-only codec CENSUS runs instead (`census`, file tail; it prints `[hda] absent` when no controller is found). NETSPLIT (B852) M3: a WARM stream open re-attaches (no reset, no walk); the rule is `start_reattach` at the file tail
    let mut a = Audit::default();
    let found = crate::drivers::pci::PciScanner::audio_inventory();
    if found.is_empty() {
        serial_println!("[hda] absent");
        return;
    }

    // ONE controller. A machine with two HDA functions (a discrete GPU's HDMI audio beside the
    // PCH's analog one) is real — the bench rMBP has exactly that shape — so the census prints
    // every one and this loop claims the FIRST that resets and answers, then stops. Driving two at
    // once is an arc 3 question, not a thing to do quietly here.
    for (bus, slot, func, vend, devid) in found.iter().copied() {
        let base = match take(bus, slot, func, vend, devid, &mut a) {
            Some(b) => b,
            None => continue,
        };

        let gcap = r16(base, REG_GCAP);
        let oss = (gcap >> 12) & 0x0F;
        let iss = (gcap >> 8) & 0x0F;
        let bss = (gcap >> 3) & 0x1F;
        let ok64 = gcap & 0x1;
        let vmaj = r8(base, REG_VMAJ);
        let vmin = r8(base, REG_VMIN);
        serial_println!(
            "[hda] gcap={:#06x} oss={} iss={} bss={} nsdo={} 64ok={} version={}.{}",
            gcap, oss, iss, bss, (gcap >> 1) & 0x3, ok64, vmaj, vmin
        );
        if oss == 0 {
            serial_println!("[hda] REFUSED reason=no-output-streams gcap={:#06x} — nothing to program", gcap);
            continue;
        }

        // HDARING (B811) M1: the device's rings are taken BEFORE the controller reset, so a reset never runs under
        // another holder's verb (a pump revenant's, a volume key's); busy past the verb bound -> this probe is skipped.
        let Some(mut rings) = ring::own(base) else {
            serial_println!("[hda] rings busy bound_ms={} -> probe skipped (HDARING B811: one owner of the CORB/RIRB pair)", VERB_BOUND_US / 1000);
            continue;
        };
        let statests = match reset(base, &mut a) {
            Some(s) => s,
            None => continue,
        };
        let mut codecs = [0u8; MAX_CODECS];
        let mut ncodecs = 0usize;
        for c in 0..MAX_CODECS {
            if statests & (1 << c) != 0 {
                codecs[ncodecs] = c as u8;
                ncodecs += 1;
            }
        }
        serial_println!(
            "[hda] reset crst={} statests={:#06x} codecs={:?}",
            r32(base, REG_GCTL) & GCTL_CRST, statests, &codecs[..ncodecs]
        );
        if ncodecs == 0 {
            serial_println!("[hda] REFUSED reason=no-codec statests={:#06x} — the link reported no codec after the 521us discovery window", statests);
            continue;
        }

        if !ring::bring_up(&mut rings, &mut a) {
            continue;
        }

        // The widget table is one node-address space per codec, reused across codecs — 256 widgets
        // of a few dozen bytes is ~14 KiB of stack if it were a local, so it is boxed on the heap.
        let mut ws: alloc::boxed::Box<[Widget; MAX_NODES]> =
            alloc::boxed::Box::new([Widget::default(); MAX_NODES]);

        let mut total_nodes = 0u32;
        let mut total_dacs = 0u32;
        let mut total_pins = 0u32;
        let mut chosen: Option<CodecWalk> = None;
        let mut spk_line = 0xFFu16;
        let mut hp_line = 0xFFu16;

        for ci in 0..ncodecs {
            for w in ws.iter_mut() {
                *w = Widget::default();
            }
            let cw = match walk_codec(&mut *rings, codecs[ci], &mut ws, &mut a) {
                Some(c) => c,
                None => {
                    serial_println!("[hda] codec={} walk INCOMPLETE — the codec stopped answering", codecs[ci]);
                    continue;
                }
            };
            total_nodes += cw.nodes;
            total_dacs += cw.dacs;
            total_pins += cw.pins;
            if let Some(p) = cw.speaker_pin {
                if spk_line == 0xFF {
                    spk_line = p as u16;
                }
            }
            if let Some(p) = cw.hp_pin {
                if hp_line == 0xFF {
                    hp_line = p as u16;
                }
            }
            if cw.path.is_some() && chosen.is_none() {
                chosen = Some(cw);
            }
        }

        // The summary. `speaker_pin`/`hp_pin` print as `none` rather than as a zero when the codec
        // has no pin of that device class: 0x00 is a legal NID and must never be confused with an
        // absence (LAWS §5, "a zero is a fact about the data or about the pattern").
        let path_desc = match chosen.as_ref().and_then(|c| c.path.as_ref()) {
            Some(p) => {
                let mut nodes = [0u8; MAX_PATH_DEPTH];
                nodes[..p.len as usize].copy_from_slice(&p.nodes[..p.len as usize]);
                serial_println!(
                    "[hda] path codec={} dac=0x{:02x} -> {:?} -> pin=0x{:02x} dev={} hops={}",
                    chosen.as_ref().map(|c| c.cad).unwrap_or(0xFF),
                    p.dac, &nodes[..p.len as usize], p.pin,
                    pin_device_name(chosen.as_ref().map(|c| c.path_dev).unwrap_or(0xFF)),
                    p.len
                );
                "found"
            }
            None => "none",
        };
        if spk_line == 0xFF {
            serial_println!(
                "[hda] walk codecs={} nodes={} dacs={} pins={} speaker_pin=none hp_pin={} path={}",
                ncodecs, total_nodes, total_dacs, total_pins,
                if hp_line == 0xFF { alloc::format!("none") } else { alloc::format!("0x{:02x}", hp_line) },
                path_desc
            );
        } else {
            serial_println!(
                "[hda] walk codecs={} nodes={} dacs={} pins={} speaker_pin=0x{:02x} hp_pin={} path={}",
                ncodecs, total_nodes, total_dacs, total_pins, spk_line,
                if hp_line == 0xFF { alloc::format!("none") } else { alloc::format!("0x{:02x}", hp_line) },
                path_desc
            );
        }
        a.line("walk");

        // The arc 1 verdict. Printed only here, on a controller that reset, answered and was
        // walked — so its silence is "no HDA controller answered", never "the walk passed".
        let arc1_ok = ncodecs > 0 && total_nodes > 0 && total_dacs > 0 && total_pins > 0;
        serial_println!(
            ":: HDA: codecs={} nodes={} dacs={} pins={} path={} -> {} ::",
            ncodecs, total_nodes, total_dacs, total_pins, path_desc,
            if arc1_ok { "armed" } else { "declined" }
        ); #[cfg(feature = "hda-tone")] run_tone(base, &mut rings, iss as u8, chosen.as_ref(), &ws, &mut a); // ARC 2's ONE call site; above this file's arc-2 banner the only other `hda-tone` statements are NETSPLIT (B852)'s two line-neutral folds (probe's head, the capture line), both calls into the file tail. HERE because the tone must run on a walked controller and before the rings are stopped. FOLDED onto the arc-1 statement's closing line rather than given lines of its own so that arc 1's line numbering is identical with and without arc 2 — the same LINE-NEUTRAL discipline the hook in `drivers/pci.rs` uses, for the same `panic::Location` reason. The append goes BEFORE this line's first `//` (LEDGER P7 — after it the statement is a comment, compiles nothing, and the check stays green).

        vol::capture(base, chosen.as_ref(), &ws, &mut rings, &mut a); #[cfg(feature = "hda-tone")] walk_keep(base, iss as u8, chosen.as_ref(), &ws, &mut rings, &mut a); rings.stop(&mut a); // VOLKEYS: keep the output path. NETSPLIT (B852) M3: and the walk, for a warm stream open's re-attach
        a.line("end");
        // One controller per boot; see the comment at the top of this loop.
        return;
    }
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// ARC 2 — THE TONE. Everything below this line is `hda-tone`, and above it there is exactly ONE
// `hda-tone` call site (plus NETSPLIT B852's two folded calls), FOLDED onto existing lines inside `probe` so arc 1's line
// numbering does not move. Knob off, not one line below this banner is lexed — no stream-descriptor
// constant, no verb this driver needs only in order to make a noise, no sine generator, no BDL and
// no stream register write exists in the image, and no `core::panic::Location` above it can move.
// A file-tail split rather than a scatter of attributes, precisely so that claim is checkable by
// reading one line number instead of auditing thirty-odd cfgs.
// ═══════════════════════════════════════════════════════════════════════════════════════════════

#[cfg(feature = "hda-tone")]
mod tone {
    use super::*;

    // ── The arc-2 half of the register and verb transcription. It lives INSIDE this module, not
    // beside arc 1's table at the top of the file, so that the WHOLE of arc 2 — every constant,
    // the 4-bit verb form, the sine generator and the stream itself — is one contiguous file
    // tail. Knob off, nothing below this banner is lexed and no `panic::Location` above it can
    // move. [HDA-SPEC §3.3.35 ff., §7.3.3]
    // ── Stream descriptors, at 0x80 + n * 0x20. [HDA-SPEC §3.3.35 ff.] ──────────────────────────────
    pub const SD_BASE: u64 = 0x80;
    pub const SD_STRIDE: u64 = 0x20;
    pub const SD_CTL: u64 = 0x00; // 24-bit, read/written here as 8-bit low + 8-bit high [HDA-SPEC §3.3.35]
    pub const SD_STS: u64 = 0x03; //  8-bit                                             [HDA-SPEC §3.3.36]
    pub const SD_LPIB: u64 = 0x04; // 32-bit — Link Position In Buffer                  [HDA-SPEC §3.3.37]
    pub const SD_CBL: u64 = 0x08; // 32-bit — Cyclic Buffer Length                      [HDA-SPEC §3.3.38]
    pub const SD_LVI: u64 = 0x0C; // 16-bit — Last Valid Index                          [HDA-SPEC §3.3.39]
    pub const SD_FMT: u64 = 0x12; // 16-bit — Format                                    [HDA-SPEC §3.3.41]
    pub const SD_BDPL: u64 = 0x18; // 32-bit — BDL Pointer Lower                        [HDA-SPEC §3.3.42]
    pub const SD_BDPU: u64 = 0x1C; // 32-bit — BDL Pointer Upper                        [HDA-SPEC §3.3.43]
    pub const SDCTL_SRST: u32 = 1 << 0; // Stream Reset
    pub const SDCTL_RUN: u32 = 1 << 1; // Stream Run
    pub const SDCTL_IOCE: u32 = 1 << 2; // Interrupt On Completion Enable
    pub const SDSTS_BCIS: u8 = 1 << 2; // Buffer Completion Interrupt Status (RW1C)
    pub const SDSTS_FIFOE: u8 = 1 << 3; // FIFO Error (RW1C)
    pub const SDSTS_DESE: u8 = 1 << 4; // Descriptor Error (RW1C)
    pub const SDSTS_FIFORDY: u8 = 1 << 5; // FIFO Ready
    pub const VERB_SET_CONNECTION_SELECT: u32 = 0x701; //                       [HDA-SPEC §7.3.3.2]
    pub const VERB_GET_STREAM_CHANNEL: u32 = 0xF06; //                          [HDA-SPEC §7.3.3.11]
    pub const VERB_SET_STREAM_CHANNEL: u32 = 0x706; //                          [HDA-SPEC §7.3.3.11]
    pub const VERB_GET_PIN_CONTROL: u32 = 0xF07; //                             [HDA-SPEC §7.3.3.13]
    pub const VERB_SET_PIN_CONTROL: u32 = 0x707; //                             [HDA-SPEC §7.3.3.13]
    pub const VERB_GET_EAPD: u32 = 0xF0C; //                                    [HDA-SPEC §7.3.3.16]
    pub const VERB_SET_EAPD: u32 = 0x70C; //                                    [HDA-SPEC §7.3.3.16]
    pub const VERB_GET_POWER_STATE: u32 = 0xF05; //                             [HDA-SPEC §7.3.3.10]
    pub const VERB_GET_AMP_GAIN_MUTE: u32 = 0xB00; //                           [HDA-SPEC §7.3.3.7]
    pub const VERB_SET_AMP_GAIN_MUTE: u32 = 0x300; // 4-bit verb, 16-bit payload[HDA-SPEC §7.3.3.7]
    pub const VERB_GET_CONVERTER_FORMAT: u32 = 0xA00; //                        [HDA-SPEC §7.3.3.8]
    pub const VERB_SET_CONVERTER_FORMAT: u32 = 0x200; // 4-bit verb             [HDA-SPEC §7.3.3.8]
    pub const PARAM_IN_AMP_CAPS: u32 = 0x0D; //                                 [HDA-SPEC §7.3.4.10]
    pub const PARAM_OUT_AMP_CAPS: u32 = 0x12; //                                [HDA-SPEC §7.3.4.12]
    pub const PINCTL_OUT_ENABLE: u8 = 1 << 6; // [HDA-SPEC §7.3.3.13]
    pub const PINCTL_HP_ENABLE: u8 = 1 << 7;
    pub const EAPD_ENABLE: u8 = 1 << 1; // [HDA-SPEC §7.3.3.16]

    // ── HDAAMP: the GPIO group. [HDA-SPEC §7.3.3, verb identifiers 0xF15/0x715, 0xF16/0x716,
    // 0xF17/0x717; §7.3.4.14 for the parameter] The VERB NUMBER is the citable constant and is
    // written beside each name, because a reader checking this file against the specification's
    // verb table looks the identifier up, not the prose.
    //
    // ⚠ WHY THIS EXISTS AT ALL. On the bench codec (Cirrus CS4206, `vid=1013:4206`) BOTH internal
    // speaker pins report `eapd=0` — `PIN_CAPS` bit 16 CLEAR, measured on flight 11 — so the
    // external-amplifier bit this driver already drives is ABSENT on this part and cannot be the
    // thing that unmutes the speakers. The function group's GPIO pins are the only other codec-side
    // output the specification defines, and the specification gives NO map from a GPIO to a board's
    // amplifier: that wiring is the machine's, not the standard's, and this tree has no legal
    // source for it. So the arc does the one spec-legal thing available: it reads how many GPIOs
    // the codec DECLARES, drives the whole declared set as one, PRINTS every word it read and
    // wrote, and restores all three registers at stream stop. The ear answers whether the set
    // matters; the next flight narrows it. A codec that declares none (QEMU's `hda-duplex`) prints
    // `gpio … -> none` and is not written at all.
    pub const PARAM_GPIO_COUNT: u32 = 0x11; //                                  [HDA-SPEC §7.3.4.14]
    pub const VERB_GET_GPIO_DATA: u32 = 0xF15; //                               [HDA-SPEC §7.3.3]
    pub const VERB_SET_GPIO_DATA: u32 = 0x715;
    pub const VERB_GET_GPIO_ENABLE: u32 = 0xF16; //                             [HDA-SPEC §7.3.3]
    pub const VERB_SET_GPIO_ENABLE: u32 = 0x716;
    pub const VERB_GET_GPIO_DIRECTION: u32 = 0xF17; // 1 = output               [HDA-SPEC §7.3.3]
    pub const VERB_SET_GPIO_DIRECTION: u32 = 0x717;

    /// `PARAM_WIDGET_CAPS` bit 0 — Stereo. A stereo converter consumes BOTH channels of a
    /// two-channel stream, so its `SET_CONVERTER_STREAM_CHANNEL` starting channel is 0; a mono
    /// converter takes one, and then the association's sequence order IS the channel order.
    /// [HDA-SPEC §7.3.4.6, §7.3.3.11]
    pub const WCAP_STEREO: u32 = 1 << 0;

    /// How many pins of one association this arc drives at once. An internal stereo speaker pair is
    /// two; the bound is what keeps a malformed default-configuration table from turning the tone
    /// into a walk of every pin on the codec. [HDA-SPEC §7.3.3.31]
    pub const PAIR_MAX: usize = 2;

    /// Elapsed milliseconds since `start` (a `now_cycles()` reading). Arc 2 only: arc 1's every wait
    /// is a predicate with a microsecond budget, and nothing in the walk reports a duration.
    pub fn elapsed_ms(start: u64) -> u64 {
        let hz = crate::arch::apic::tsc_hz();
        if hz == 0 {
            return 0;
        }
        crate::arch::now_cycles().wrapping_sub(start).saturating_mul(1000) / hz
    }

    /// 48 kHz, 16-bit, stereo. `SDnFMT`/converter-format encoding: BASE=0 (48 kHz family),
    /// MULT=000, DIV=000, BITS=001 (16 bit), CHAN=0001 (two channels, encoded as count-1).
    /// [HDA-SPEC §3.3.41 table 53]
    pub const FMT_48K_16_STEREO: u16 = 0x0011;
    pub const SAMPLE_RATE: usize = 48_000;
    pub const TONE_HZ_BUILD: usize = parse_hz(option_env!("UNAOS_HDA_HZ")); // HDATONE3 (B218) M3: build-time knob, allow-list 220|440 (HDATONE6: 880 too), default 440
    /// HDATONE6 M3 — `tests hda220` / `hda880` set this for one run (0 = the build default).
    pub static HZ_OVERRIDE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    pub fn tone_hz() -> usize { let o = HZ_OVERRIDE.load(core::sync::atomic::Ordering::Relaxed); if o != 0 { o } else { TONE_HZ_BUILD } }
    /// HDATONE6 M1 — `UNAOS_HDA_GPIO=<mask>` (decimal or 0x hex, 0..=255) is the GPIO bits DRIVEN HIGH on a Cirrus codec; -1 = unset (default 0x08).
    pub const GPIO_KNOB: i32 = parse_gpio(option_env!("UNAOS_HDA_GPIO"));
    /// CS4206 on the rMBP 10,1 (Linux CS420X_MBP101): speaker amp = GPIO bit 3, headphone amp = GPIO bit 1 (uncertain recall: patch_cirrus.c gpio_eapd_speaker=8, gpio_eapd_hp=2).
    pub const CIRRUS_SPK_BIT: u8 = 0x08;
    pub const CIRRUS_HP_BIT: u8 = 0x02;
    const fn parse_gpio(s: Option<&str>) -> i32 {
        let Some(s) = s else { return -1 };
        let b = s.as_bytes();
        let (mut i, base) = if b.len() > 2 && b[0] == b'0' && (b[1] == b'x' || b[1] == b'X') { (2, 16u32) } else { (0, 10u32) };
        if i >= b.len() { return -1; }
        let mut v = 0u32;
        while i < b.len() {
            let c = b[i];
            let d = if c >= b'0' && c <= b'9' { (c - b'0') as u32 } else if base == 16 && c >= b'a' && c <= b'f' { (c - b'a') as u32 + 10 } else if base == 16 && c >= b'A' && c <= b'F' { (c - b'A') as u32 + 10 } else { return -1 };
            v = v * base + d;
            if v > 255 { return -1; }
            i += 1;
        }
        v as i32
    }
    /// One second. 48000 frames x 4 bytes = 192000, which is 1500 x 128 — the cyclic buffer length
    /// is a multiple of 128 bytes, as the specification requires. [HDA-SPEC §3.3.38]
    pub const FRAMES: usize = SAMPLE_RATE * SECS; // HDATONE3 M3: `UNAOS_HDA_SECS` 1..=3 (default 1); SECS x 192000 bytes stays a multiple of 128 and of the two BDL halves
    pub const PCM_BYTES: usize = FRAMES * 4;
    /// Moderate amplitude: about -8.5 dBFS (12288 of 32767). Flights 8-12 used 4096 (-18 dBFS),
    /// which Peter could not hear over a loud room on 2026-09-24 ("raise the volume on your test
    /// tone ... try not to scare people"): +9.5 dB, still 8.5 dB under full scale. A full-scale
    /// sine out of a cold boot is how you frighten an operator; this is not that.
    pub const AMPLITUDE: i32 = parse_amp(option_env!("UNAOS_HDA_AMP")); // HDATONE2 (rmbp-ledger B215): a BUILD-TIME knob, default 4096 — flight 13 heard 12288 as "sandpaper" (§3), so the flown level is the default and a flight sweeps 4096/8192/12288 with `UNAOS_HDA_AMP=<n>`, no rebuild of anything else; the amplitude used is on the wire (`[hda] tone … amp=`) and checked in the buffer (`:: HDA-PCM:`).
    /// HDATONE2: the flown default (flights 8-12), -18 dBFS.
    pub const AMPLITUDE_DEFAULT: i32 = 4096;
    /// HDATONE3 (B218) M1 — "Supported PCM Size, Rates" parameter. [HDA-SPEC §7.3.4.7]
    pub const PARAM_SUPPORTED_PCM: u32 = 0x0A;
    /// HDATONE3 M2 — 20 ms linear fade-in/-out at each end of the buffer (960 frames at 48 kHz).
    pub const FADE_FRAMES: usize = SAMPLE_RATE / 50;
    /// HDATONE3 M3 — tone length in seconds, `UNAOS_HDA_SECS` (1..=3, else 1).
    pub const SECS: usize = parse_secs(option_env!("UNAOS_HDA_SECS"));
    /// HDATONE3 M4 — `UNAOS_HDA_MEMBERS=1` forces ONE DAC member (the pair-walk is skipped).
    pub const FORCE_ONE_MEMBER: bool = parse_one(option_env!("UNAOS_HDA_MEMBERS"));
    const fn parse_hz(s: Option<&str>) -> usize {
        let Some(s) = s else { return 440 };
        let b = s.as_bytes();
        if b.len() == 3 && b[0] == b'2' && b[1] == b'2' && b[2] == b'0' { 220 } else if b.len() == 3 && b[0] == b'8' && b[1] == b'8' && b[2] == b'0' { 880 } else { 440 }
    }
    const fn parse_secs(s: Option<&str>) -> usize {
        let Some(s) = s else { return 1 };
        let b = s.as_bytes();
        if b.len() == 1 && b[0] >= b'1' && b[0] <= b'3' { (b[0] - b'0') as usize } else { 1 }
    }
    const fn parse_one(s: Option<&str>) -> bool {
        let Some(s) = s else { return false };
        let b = s.as_bytes();
        b.len() == 1 && b[0] == b'1'
    }
    /// HDATONE3 M1 — decode a converter format word to Hz: BASE bit 14 (0 = 48 kHz, 1 = 44.1 kHz),
    /// MULT bits 13:11 (x(m+1)), DIV bits 10:8 (/(d+1)). [HDA-SPEC §3.3.41 table 53]
    pub fn fmt_rate_hz(fmt: u32) -> u32 {
        let base = if fmt & 0x4000 != 0 { 44_100 } else { 48_000 };
        base * (((fmt >> 11) & 0x7) + 1) / (((fmt >> 8) & 0x7) + 1)
    }
    /// HDATONE3 M2 — the fade envelope in Q15 at frame `f` (0 at both buffer ends, 32768 mid-buffer).
    pub fn envelope_q15(f: usize) -> i32 {
        if f < FADE_FRAMES { ((f * 32768) / FADE_FRAMES) as i32 }
        else if f >= FRAMES - FADE_FRAMES { (((FRAMES - 1 - f) * 32768) / FADE_FRAMES) as i32 }
        else { 32768 }
    }
    /// HDATONE2: parse `UNAOS_HDA_AMP` at compile time — decimal, 1..=32767; anything else is the default,
    /// never a louder-than-asked or a silent tone (a `const fn`: no float, no alloc, no panic on bad input).
    const fn parse_amp(s: Option<&str>) -> i32 {
        let Some(s) = s else { return AMPLITUDE_DEFAULT };
        let b = s.as_bytes();
        if b.is_empty() || b.len() > 5 { return AMPLITUDE_DEFAULT; }
        let mut v: i32 = 0; let mut i = 0;
        while i < b.len() { let c = b[i]; if c < b'0' || c > b'9' { return AMPLITUDE_DEFAULT; } v = v * 10 + (c - b'0') as i32; i += 1; }
        if v < 1 || v > 32767 { AMPLITUDE_DEFAULT } else { v }
    }
    /// Two BDL entries, which is the minimum the specification allows, each half the buffer and
    /// each with IOC set. [HDA-SPEC §3.6.2]
    pub const BDL_ENTRIES: usize = 2;
    pub const BDL_BYTES: usize = BDL_ENTRIES * 16;
    pub const BDL_ALIGN: usize = 128;
    /// The stream tag written into `SDnCTL[23:20]` and into the converter's
    /// `SET_CONVERTER_STREAM_CHANNEL`. Tag 0 means "unused" — a stream programmed with tag 0 is a
    /// stream the link will never carry, which is exactly the go-red mutation this arc names.
    /// [HDA-SPEC §3.3.35, §7.3.3.11]
    pub const STREAM_TAG: u32 = 1;
    /// How long the stream is allowed to run before it is stopped and scored.
    pub const RUN_MS: u64 = 1200;

    /// A fixed-point sine over one period, computed without `libm` (the kernel has no float
    /// runtime): a 5th-order Taylor polynomial on the first quadrant, mirrored into the other
    /// three. `x` is the phase in units of 1/1024 of a full turn; the result is Q15.
    fn sin_q15(phase: u32) -> i32 {
        const Q: u32 = 256; // quarter turn
        let p = phase % (4 * Q);
        let (quad, off) = (p / Q, p % Q);
        let x = match quad {
            0 | 2 => off,
            _ => Q - off,
        };
        // x in [0, 256] maps to [0, pi/2]. Work in Q15 on the normalised argument t = x / 256.
        let t = (x as i64 * 32768) / Q as i64; // Q15 in [0, 1]
        // sin(pi/2 * t) approximated by the odd polynomial 1.5708 t - 0.6459 t^3 + 0.0796 t^5,
        // which is the minimax-flavoured Taylor truncation and is within 1e-4 over [0,1] — far
        // inside the quantisation of a 16-bit sample.
        let t2 = (t * t) >> 15;
        let t3 = (t2 * t) >> 15;
        let t5 = (t3 * t2) >> 15;
        let s = (51472 * t - 21166 * t3 + 2608 * t5) >> 15; // coefficients in Q15
        let s = s.clamp(-32768, 32767) as i32;
        if quad >= 2 { -s } else { s }
    }

    /// Fill the PCM buffer with a 440 Hz sine, interleaved stereo, 16-bit little-endian.
    pub fn fill(buf: u64) {
        for f in 0..FRAMES {
            // Phase in 1/1024-turn units, accumulated in integers so there is no drift.
            let phase = ((f * tone_hz() * 1024) / SAMPLE_RATE) as u32;
            let s = ((((sin_q15(phase) * AMPLITUDE) >> 15) * envelope_q15(f)) >> 15) as i16; // HDATONE3 M2: faded
            unsafe {
                core::ptr::write_volatile((buf + (f as u64) * 4) as *mut i16, s);
                core::ptr::write_volatile((buf + (f as u64) * 4 + 2) as *mut i16, s);
            }
        }
        check(buf); // HDATONE2 (B215): the buffer is read back against its own reference before the DMA ever sees it
    }

    /// HDATONE2 (rmbp-ledger B215) — READ THE BUFFER BACK against the reference: flight 13's "sandpaper"
    /// (§3) has three candidate mechanisms and the witness could not separate them; this line rules the
    /// sample-layout one in or out on every boot. Checks, over the first period (~109 frames at 440 Hz)
    /// and the whole buffer: (1) L == R on every frame (the interleave); (2) the peak equals AMPLITUDE
    /// within the Q15 polynomial's error (±2), never above it (no clipping of the SAMPLE); (3) frame 0 is
    /// 0 and the quarter-period frame (27) is within 3 % of the peak — the sine is a sine; (4) the
    /// byte order is little-endian (the low byte of frame 27's left sample is the value's low byte).
    /// `-> FAIL` is the harness's default FORBID. GO-RED: writing `s` only to the left channel reads
    /// `interleave=0`; `>> 14` reads `peak=` twice the amplitude.
    fn check(buf: u64) {
        let rd = |f: usize, ch: u64| -> i32 { unsafe { core::ptr::read_volatile((buf + (f as u64) * 4 + ch * 2) as *const i16) as i32 } };
        let (mut interleave, mut peak, mut min) = (true, 0i32, 0i32);
        for f in 0..FRAMES {
            let (l, r) = (rd(f, 0), rd(f, 1));
            if l != r { interleave = false; }
            if l > peak { peak = l; }
            if l < min { min = l; }
        }
        let qf = SAMPLE_RATE / tone_hz() / 4; // quarter period: 27 frames at 440 Hz, 54 at 220 Hz — inside the fade-in, so the reference is faded identically
        let q = rd(qf, 0);
        let q_ref = (AMPLITUDE * envelope_q15(qf)) >> 15;
        let lo = unsafe { core::ptr::read_volatile((buf + (qf as u64) * 4) as *const u8) } as i32;
        let (edge0, edge_last) = (rd(0, 0), rd(FRAMES - 1, 0));
        let peak_ok = (peak - AMPLITUDE).abs() <= 2 && (min + AMPLITUDE).abs() <= 2;
        let sine_ok = edge0 == 0 && edge_last == 0 && (q - q_ref).abs() <= q_ref * 3 / 100 + 2;
        let le_ok = lo == (q & 0xff);
        let ok = interleave && peak_ok && sine_ok && le_ok;
        serial_println!(
            ":: HDA-PCM: amp={} default={} peak={} min={} q27={} interleave={} peak_ok={} sine_ok={} le_ok={} frames={} hz={} secs={} fade_ms={} edge0={} edge_last={} -> {} ::",
            AMPLITUDE, AMPLITUDE_DEFAULT, peak, min, q, interleave as u8, peak_ok as u8, sine_ok as u8, le_ok as u8, FRAMES,
            tone_hz(), SECS, FADE_FRAMES * 1000 / SAMPLE_RATE, edge0, edge_last,
            if ok { "PASS" } else { "FAIL" }
        );
    }

    /// Every codec register this run changes, read before it is written and written back after.
    #[derive(Default, Clone, Copy)]
    pub struct Saved {
        pub pinctl: u8,
        pub pinctl_ok: bool,
        pub eapd: u8,
        pub eapd_ok: bool,
        pub fmt: u16,
        pub fmt_ok: bool,
        pub strm: u8,
        pub strm_ok: bool,
        pub power: [u8; MAX_PATH_DEPTH],
        pub power_ok: [bool; MAX_PATH_DEPTH],
        pub out_amp: [u16; MAX_PATH_DEPTH],
        pub out_amp_ok: [bool; MAX_PATH_DEPTH],
    }

    /// `SET_AMPLIFIER_GAIN_MUTE` payload. [HDA-SPEC §7.3.3.7 figure 74]
    /// bit15 set-output, bit14 set-input, bit13 left, bit12 right, bits11:8 index, bit7 mute,
    /// bits6:0 gain.
    pub fn amp_payload(output: bool, index: u8, mute: bool, gain: u8) -> u32 {
        let mut p: u32 = (1 << 13) | (1 << 12); // both channels
        if output { p |= 1 << 15 } else { p |= 1 << 14 }
        p |= ((index as u32) & 0xF) << 8;
        if mute {
            p |= 1 << 7;
        }
        p |= (gain as u32) & 0x7F;
        p
    }

    /// A moderate, unmuted gain from an amplifier-capability word: the 0 dB offset the codec
    /// itself declares (bits 6:0), clamped to the declared step count (bits 14:8). Never the
    /// maximum — this is a diagnostic tone. [HDA-SPEC §7.3.4.10, §7.3.4.12]
    pub fn moderate_gain(ampcaps: u32) -> u8 {
        let steps = ((ampcaps >> 8) & 0x7F) as u8;
        let offset = (ampcaps & 0x7F) as u8;
        if steps == 0 {
            return 0;
        }
        if offset == 0 || offset > steps { steps } else { offset }
    }
}

#[cfg(feature = "hda-tone")]
impl Rings {
    /// Issue a 4-bit-verb / 16-bit-payload command (`SET_CONVERTER_FORMAT`, `SET_AMP_GAIN_MUTE`).
    /// Arc 2 only: every verb the walk issues is the 12-bit form. [HDA-SPEC §7.3.1]
    fn cmd16(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, a: &mut Audit) -> Option<u32> {
        let word = ((cad as u32 & 0xF) << 28) | ((nid as u32) << 20) | ((verb << 8) | (payload & 0xFFFF)) & 0x000F_FFFF;
        self.issue(word, a)
    }
}

/// Program output stream 0, run it, prove it ran, stop it and restore everything.
///
/// `iss` is `GCAP.ISS` — the input stream descriptors come FIRST in the descriptor array, so output
/// stream 0's descriptor is at `0x80 + ISS * 0x20`. A driver that assumed descriptor 0 was an
/// output stream would program an INPUT engine and then report a stuck LPIB as a broken codec.
/// [HDA-SPEC §3.3.35]
#[cfg(feature = "hda-tone")]
fn run_tone(base: u64, rings: &mut Rings, iss: u8, walk: Option<&CodecWalk>, ws: &[Widget; MAX_NODES], a: &mut Audit) {
    use tone::*;
    if !TONE_NOW.load(core::sync::atomic::Ordering::Relaxed) { // HDATONE4 M3 (R77): the tone is a `tests hda` run, not a boot side-effect
        serial_println!("[hda] tone deferred :: R77: the tone runs from `tests hda` (hda::hda_tone_test), the census/walk above stays a boot fact ::");
        return;
    }
    let (cad, path) = match walk.and_then(|c| c.path.as_ref().map(|p| (c.cad, *p))) {
        Some(v) => v,
        None => {
            serial_println!("[hda] tone REFUSED reason=no-speaker-path");
            serial_println!(":: HDA-TONE: reason=no-speaker-path -> REFUSED ::");
            return;
        }
    };

    // ════════════════════════════════════════════════════════════════════════════════════════════
    // HDAAMP DEFECT 3 — AN ASSOCIATION IS A SET OF PINS, AND ARC 2 DROVE ONE OF THEM.
    //
    // Flight 11 measured two internal speaker pins on the CS4206, both `dev=speaker loc=internal`,
    // both with a converter of their own:
    //
    //     node=0x0a … pincfg=0x90100112 (… assoc=1 seq=2)  conns=[3]
    //     node=0x0b … pincfg=0x90100110 (… assoc=1 seq=0)  conns=[4]
    //
    // and the path line chose `dac=0x03 -> [10, 3] -> pin=0x0a`, i.e. the seq=2 member. WHY: the
    // rank in [`walk_codec`] is a function of (default device, gross location) ONLY. Both pins
    // score rank 0, the loop replaces `best` only on a STRICTLY smaller rank, so the first pin the
    // ascending-NID scan reaches wins — 0x0a, because 0x0a < 0x0b. Association and sequence were
    // decoded and PRINTED by arc 1 and then never consulted. [HDA-SPEC §7.3.3.31] makes sequence
    // the ordering WITHIN an association and sequence 0 its primary member, so the tie-break is not
    // a preference: it is the field the specification provides for exactly this question, and
    // `walk_codec` now breaks rank ties on it.
    //
    // But the deeper defect is that a tie-break still drives ONE pin. A two-member association IS
    // the stereo pair — that is what an association means — and a speaker pair is driven by binding
    // BOTH converters to the SAME stream tag. So arc 2 collects every output-capable pin of the
    // chosen pin's association that carries the same default device and has a converter of its
    // own, orders the members by sequence, and programs all of them.
    // ════════════════════════════════════════════════════════════════════════════════════════════
    let pin0 = ws[path.pin as usize];
    let assoc = ((pin0.pincfg >> 4) & 0x0F) as u8;
    let dev = ((pin0.pincfg >> 20) & 0x0F) as u8;
    let mut paths = [Path::default(); PAIR_MAX];
    let mut pseq = [0u8; PAIR_MAX];
    let mut pchan = [0u8; PAIR_MAX];
    paths[0] = path;
    pseq[0] = (pin0.pincfg & 0x0F) as u8;
    let mut np = 1usize;
    // Association 0 is "no association" and 15 is "not grouped"; neither is a pair, so neither is
    // walked for one. [HDA-SPEC §7.3.3.31]
    if assoc != 0x00 && assoc != 0x0F && !tone::FORCE_ONE_MEMBER { // HDATONE3 M4
        for nid in 0..MAX_NODES {
            if np >= PAIR_MAX {
                break;
            }
            let w = ws[nid];
            if !w.present || w.kind != WT_PIN || w.nid == path.pin {
                continue;
            }
            if w.pincap & PINCAP_OUTPUT == 0 {
                continue;
            }
            // Port connectivity 1 is "no physical connection" — the same exclusion arc 1's rank
            // makes, restated here because this scan does not go through it.
            if ((w.pincfg >> 30) & 0x03) as u8 == 0x1 {
                continue;
            }
            if ((w.pincfg >> 4) & 0x0F) as u8 != assoc || ((w.pincfg >> 20) & 0x0F) as u8 != dev {
                continue;
            }
            let p = match find_path(ws, w.nid) {
                Some(p) => p,
                None => continue,
            };
            // One converter per member. Two pins fed by ONE converter are not a stereo pair and
            // binding that converter twice would be the same write issued twice.
            let mut dup = false;
            for i in 0..np {
                if paths[i].dac == p.dac {
                    dup = true;
                }
            }
            if dup {
                continue;
            }
            paths[np] = p;
            pseq[np] = (w.pincfg & 0x0F) as u8;
            np += 1;
        }
    }
    // Sequence order. Insertion sort over at most `PAIR_MAX` members. [HDA-SPEC §7.3.3.31]
    for i in 1..np {
        let mut j = i;
        while j > 0 && pseq[j] < pseq[j - 1] {
            paths.swap(j, j - 1);
            pseq.swap(j, j - 1);
            j -= 1;
        }
    }
    // The starting channel each converter takes out of the two-channel stream. A STEREO converter
    // consumes both, so it starts at 0; asking a stereo converter for channels 1..2 of a
    // two-channel stream asks for a channel the stream does not carry. A MONO converter takes one,
    // and then sequence order is channel order. [HDA-SPEC §7.3.3.11, §7.3.4.6]
    for i in 0..np {
        pchan[i] = if ws[paths[i].dac as usize].caps & WCAP_STEREO != 0 { 0 } else { i as u8 };
    }
    for i in 0..np {
        serial_println!(
            "[hda] pair member={}/{} pin=0x{:02x} dac=0x{:02x} dev={} assoc={} seq={} chan={} stereo={} primary={}",
            i + 1, np, paths[i].pin, paths[i].dac, pin_device_name(dev), assoc, pseq[i], pchan[i],
            (ws[paths[i].dac as usize].caps & WCAP_STEREO != 0) as u8, (i == 0) as u8
        );
    }

    let sd = SD_BASE + (iss as u64) * SD_STRIDE; np = solo_trim(&mut paths, &mut pchan, np); // HDATONE5 M2: `tests hda1`/`hda2` keep ONE member
    let pcm = dma_alloc(PCM_BYTES, 128);
    let bdl = dma_alloc(BDL_BYTES, BDL_ALIGN);
    if pcm == 0 || bdl == 0 {
        serial_println!("[hda] tone REFUSED reason=dma-alloc pcm={:#x} bdl={:#x}", pcm, bdl);
        serial_println!(":: HDA-TONE: reason=dma-alloc -> REFUSED ::");
        return;
    }
    fill(pcm);

    // Two BDL entries, each half the cyclic buffer, each with IOC set so BCIS latches twice per
    // pass. [HDA-SPEC §3.6.2] Entry layout: address (64-bit), length (32-bit), flags (32-bit,
    // bit 0 = IOC).
    let half = (PCM_BYTES / BDL_ENTRIES) as u32;
    for i in 0..BDL_ENTRIES {
        let e = bdl + (i as u64) * 16;
        let addr = bus_addr(pcm) + (i as u64) * (half as u64);
        unsafe {
            core::ptr::write_volatile(e as *mut u32, (addr & 0xFFFF_FFFF) as u32);
            core::ptr::write_volatile((e + 4) as *mut u32, (addr >> 32) as u32);
            core::ptr::write_volatile((e + 8) as *mut u32, half);
            core::ptr::write_volatile((e + 12) as *mut u32, 1); // IOC
        }
    }
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    // ⚠ HDAAMP — THE BDL IS READ BACK AND PRINTED, ENTRY BY ENTRY. Flight 11 scored `bcis=0` on a
    // stream whose LPIB walked the whole cyclic buffer and wrapped, and the three candidate causes
    // of a missing completion latch — a wrong entry length, a wrong entry address, an IOC flag that
    // was never actually stored — are all facts about THESE SIXTEEN BYTES PER ENTRY and about
    // nothing else. Printing the write does not settle it; printing what the memory holds after the
    // fence does. `ioc=` is the bit whose absence would explain `bcis=0` outright. [HDA-SPEC §3.6.2]
    for i in 0..BDL_ENTRIES {
        let e = bdl + (i as u64) * 16;
        let (lo, hi, len, flags) = unsafe {
            (
                core::ptr::read_volatile(e as *const u32),
                core::ptr::read_volatile((e + 4) as *const u32),
                core::ptr::read_volatile((e + 8) as *const u32),
                core::ptr::read_volatile((e + 12) as *const u32),
            )
        };
        serial_println!(
            "[hda] bdl entry={}/{} addr={:#x} len={} ioc={} flags={:#010x} (readback)",
            i, BDL_ENTRIES - 1, ((hi as u64) << 32) | (lo as u64), len, flags & 1, flags
        );
    }

    // ════════════════════════════════════════════════════════════════════════════════════════════
    // HDAAMP DEFECT 2 — THE SPEAKER AMPLIFIER IS NOT AN EAPD PIN ON THIS CODEC.
    //
    // The function group is found FROM THE WIRE here rather than carried down from the walk: node 0
    // is asked for its subordinate node count and each function group for its type, which is three
    // verbs and keeps every arc-2 statement below this file's arc-2 banner. See the `PARAM_GPIO_COUNT`
    // block in `mod tone` for why a GPIO set is the only spec-legal move available.
    // ════════════════════════════════════════════════════════════════════════════════════════════
    let afg: Option<u8> = afg_find(rings, cad, a); // HDASTART (B869): the lookup is `afg_find` (file tail), shared with `walk_keep`
    // (function group, mask, data, direction, enable) as read BEFORE anything was driven.
    let mut gpio_saved: Option<(u8, u8, u8, u8, u8)> = None;
    let mut gpio_final: u8 = 0; // HDATONE6: the GPIO data readback after the drive, for the witness
    let mut pin_actual = [0xFu8; PAIR_MAX]; // HDATONE6 M2: each member pin's ACTUAL power state after settle (+ fallback)
    match afg.filter(|_| !amp::held()) { // AUDIO8 (B329) M1: the GPIO is driven only by the run that RAISES the amp; held runs skip the block
        None => if amp::held() { gpio_final = amp::gpio_now(); } else { serial_println!("[hda] gpio afg=none caps=0 -> none (no audio function group answered)") },
        Some(fg) => if gpio_none() { gpio_none_say(fg); } else { // ZENBOOKACPCODEC (zenbook-ledger Z43): the ALC294 arm's tone runs with GPIO_NONE set (Linux's 1043:1df3 quirk chains no GPIO fixup), so the drive below is skipped by name; GPIO_NONE is never set on the Cirrus path, whose body is unchanged (this arm's block is the else)
            let caps = rings.cmd(cad, fg, VERB_GET_PARAMETER, PARAM_GPIO_COUNT, a).unwrap_or(0);
            a.verbs_get += 1;
            // [HDA-SPEC §7.3.4.14] bits 7:0 GPIO count, 15:8 GPO count, 23:16 GPI count,
            // bit 30 GPI-unsolicited capable, bit 31 GPI-wake capable.
            let ngpio = (caps & 0xFF) as u8;
            let ngpo = ((caps >> 8) & 0xFF) as u8;
            let ngpi = ((caps >> 16) & 0xFF) as u8;
            if ngpio == 0 {
                serial_println!(
                    "[hda] gpio afg=0x{:02x} caps={:#010x} gpios=0 gpos={} gpis={} unsol={} wake={} -> none",
                    fg, caps, ngpo, ngpi, (caps >> 30) & 1, (caps >> 31) & 1
                );
            } else {
                let mask: u8 = if ngpio >= 8 { 0xFF } else { (1u8 << ngpio) - 1 };
                let d0 = rings.cmd(cad, fg, VERB_GET_GPIO_DATA, 0, a).unwrap_or(0) as u8;
                let dir0 = rings.cmd(cad, fg, VERB_GET_GPIO_DIRECTION, 0, a).unwrap_or(0) as u8;
                let en0 = rings.cmd(cad, fg, VERB_GET_GPIO_ENABLE, 0, a).unwrap_or(0) as u8;
                a.verbs_get += 3;
                gpio_saved = Some((fg, mask, d0, dir0, en0));
                // HDATONE6 M1 — boot 18: driving ALL FOUR GPIOs (data=0x0f) made member 0 tone, member 1 silent, both a screech.
                // Linux patch_cirrus.c drives the speaker-amp GPIO and the headphone-amp GPIO MUTUALLY EXCLUSIVELY (cs_automute:
                // gpio_data = speaker_on ? gpio_eapd_speaker : gpio_eapd_hp). On a Cirrus codec (vendor 0x1013) drive ONLY the speaker
                // bit high (default 0x08, `UNAOS_HDA_GPIO=<mask>` overrides), the HP bit is an output held LOW; any other vendor keeps the whole-set drive.
                let vend = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a).unwrap_or(0);
                a.verbs_get += 1;
                let cirrus = (vend >> 16) == 0x1013;
                let (drive_hi, drive_oe): (u8, u8) = if cirrus {
                    let hi = (if GPIO_KNOB >= 0 { GPIO_KNOB as u8 } else { CIRRUS_SPK_BIT }) & mask;
                    (hi, (hi | CIRRUS_HP_BIT) & mask)
                } else { (mask, mask) };
                // Enable, then direction, then data: a pin driven before it is an enabled output is
                // a write to a pin the codec is not yet driving. Restore runs in the mirror order.
                if rings.cmd(cad, fg, VERB_SET_GPIO_ENABLE, (en0 | drive_oe) as u32, a).is_some() {
                    a.verbs_set += 1;
                }
                if rings.cmd(cad, fg, VERB_SET_GPIO_DIRECTION, (dir0 | drive_oe) as u32, a).is_some() {
                    a.verbs_set += 1;
                }
                let data_w = if cirrus { (d0 & !drive_oe) | drive_hi } else { d0 | drive_hi };
                if rings.cmd(cad, fg, VERB_SET_GPIO_DATA, data_w as u32, a).is_some() {
                    a.verbs_set += 1;
                }
                let d1 = rings.cmd(cad, fg, VERB_GET_GPIO_DATA, 0, a).unwrap_or(0) as u8;
                let dir1 = rings.cmd(cad, fg, VERB_GET_GPIO_DIRECTION, 0, a).unwrap_or(0) as u8;
                let en1 = rings.cmd(cad, fg, VERB_GET_GPIO_ENABLE, 0, a).unwrap_or(0) as u8;
                a.verbs_get += 3;
                serial_println!(
                    "[hda] gpio afg=0x{:02x} caps={:#010x} gpios={} gpos={} gpis={} unsol={} wake={} mask={:#04x} enable={:#04x}->{:#04x} dir={:#04x}->{:#04x} data={:#04x}->{:#04x} stuck={} -> set",
                    fg, caps, ngpio, ngpo, ngpi, (caps >> 30) & 1, (caps >> 31) & 1, mask,
                    en0, en1, dir0, dir1, d0, d1,
                    // A pin that will not read back as driven is a pin the codec refused, and that
                    // is a different answer from "driven and the speaker is still silent".
                    (d1 & drive_hi != drive_hi || dir1 & drive_oe != drive_oe || en1 & drive_oe != drive_oe) as u8
                );
                serial_println!("[hda] gpio data={:#04x} speaker_bit={} hp_bit={} drive_hi={:#04x} drive_oe={:#04x} cirrus={} knob={}",
                    d1, (d1 >> 3) & 1, (d1 >> 1) & 1, drive_hi, drive_oe, cirrus as u8, GPIO_KNOB);
                gpio_final = d1;
            }
        }
    }

    // ── Save every register this run changes. ───────────────────────────────────────────────────
    amp::note(rings, base, cad, &paths[..np], gpio_saved.take(), gpio_final, a); let saved_ctl = (r8(base, sd + SD_CTL) as u32) | ((r8(base, sd + SD_CTL + 1) as u32) << 8)
        | ((r8(base, sd + SD_CTL + 2) as u32) << 16);
    let saved_fmt_reg = r16(base, sd + SD_FMT);
    let saved_bdpl = r32(base, sd + SD_BDPL);
    let saved_bdpu = r32(base, sd + SD_BDPU);
    let saved_cbl = r32(base, sd + SD_CBL);
    let saved_lvi = r16(base, sd + SD_LVI); let eapd_before = eapd_force(rings, cad, &paths, np, ws, a); // HDATONE5 M3: EAPD on, before/after printed

    let mut s = [Saved::default(); PAIR_MAX];
    let mut dac_actual = [0xFu8; PAIR_MAX]; // HDATONE4 M2: the DAC's ACTUAL power state after the settle poll (0xF = never read)
    let mut settled_ms = [0u64; PAIR_MAX];
    for m in 0..np {
        let (mpin, mdac) = (paths[m].pin, paths[m].dac);
        if let Some(v) = rings.cmd(cad, mpin, VERB_GET_PIN_CONTROL, 0, a) {
            a.verbs_get += 1;
            s[m].pinctl = (v & 0xFF) as u8;
            s[m].pinctl_ok = true;
        }
        if ws[mpin as usize].pincap & PINCAP_EAPD != 0 {
            if let Some(v) = rings.cmd(cad, mpin, VERB_GET_EAPD, 0, a) {
                a.verbs_get += 1;
                s[m].eapd = (v & 0xFF) as u8;
                s[m].eapd_ok = true;
            }
        }
        if let Some(v) = rings.cmd(cad, mdac, VERB_GET_CONVERTER_FORMAT, 0, a) {
            a.verbs_get += 1;
            s[m].fmt = (v & 0xFFFF) as u16;
            s[m].fmt_ok = true;
        }
        if let Some(v) = rings.cmd(cad, mdac, VERB_GET_STREAM_CHANNEL, 0, a) {
            a.verbs_get += 1;
            s[m].strm = (v & 0xFF) as u8;
            s[m].strm_ok = true;
        }
        for i in 0..paths[m].len as usize {
            let nid = paths[m].nodes[i];
            if ws[nid as usize].caps & WCAP_POWER_CTL != 0 {
                if let Some(v) = rings.cmd(cad, nid, VERB_GET_POWER_STATE, 0, a) {
                    a.verbs_get += 1;
                    s[m].power[i] = (v & 0xFF) as u8;
                    s[m].power_ok[i] = true;
                }
            }
            if ws[nid as usize].out_amp() {
                // GET_AMP_GAIN_MUTE payload: bit15 output, bit13 left. Read the left channel; the
                // two are written back together, which is what this driver set them to.
                if let Some(v) = rings.cmd16(cad, nid, VERB_GET_AMP_GAIN_MUTE, 0xA000, a) {
                    a.verbs_get += 1;
                    s[m].out_amp[i] = (v & 0xFFFF) as u16;
                    s[m].out_amp_ok[i] = true;
                }
            }
        }
    }

    // ── Program the codec side of every member of the association. ──────────────────────────────
    for m in 0..np {
        let p = paths[m];
        for i in 0..p.len as usize {
            let nid = p.nodes[i];
            let w = ws[nid as usize];
            if w.caps & WCAP_POWER_CTL != 0 {
                if rings.cmd(cad, nid, VERB_SET_POWER_STATE, 0, a).is_some() {
                    a.verbs_set += 1;
                }
                // HDATONE4 M2 — poll GET_POWER_STATE (bits 7:4 = ACTUAL) up to 50 ms until D0, re-issue the SET once
                // at 25 ms; the amp/format writes below only follow a settled node. [HDA-SPEC §7.3.3.10]
                let ts = crate::arch::now_cycles();
                let mut act = 0xFu8;
                let mut reissued = false;
                loop {
                    if let Some(v) = rings.cmd(cad, nid, VERB_GET_POWER_STATE, 0, a) {
                        a.verbs_get += 1;
                        act = ((v >> 4) & 0x0F) as u8;
                    }
                    let el = elapsed_ms(ts);
                    if act == 0 || el >= 50 {
                        break;
                    }
                    if el >= 25 && !reissued {
                        reissued = true;
                        if rings.cmd(cad, nid, VERB_SET_POWER_STATE, 0, a).is_some() {
                            a.verbs_set += 1;
                        }
                    }
                    delay_us(500);
                }
                let el = elapsed_ms(ts);
                serial_println!("[hda] power settle member={} nid=0x{:02x} actual=D{} settled_ms={} reissued={}", m, nid, act, el, reissued as u8);
                if nid == p.dac {
                    dac_actual[m] = act;
                    settled_ms[m] = el;
                }
                if nid == p.pin {
                    pin_actual[m] = act;
                    serial_println!("[hda] pin power member={} pin=0x{:02x} actual=D{} settled={}", m, nid, act, (act == 0) as u8);
                    if act != 0 {
                        act = pin_power_fallback(rings, cad, afg, p.dac, nid, a);
                        pin_actual[m] = act;
                    }
                }
            }
            // A selector on the path is pointed at the input the path actually took; a mixer is
            // left alone (it sums) and gets its INPUT amp unmuted instead.
            if w.kind == WT_SELECTOR && w.nconns > 1 {
                if rings.cmd(cad, nid, VERB_SET_CONNECTION_SELECT, p.sel[i] as u32, a).is_some() {
                    a.verbs_set += 1;
                }
            }
            if w.out_amp() {
                let caps = rings.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_OUT_AMP_CAPS, a).unwrap_or(0);
                a.verbs_get += 1;
                let g = moderate_gain(caps);
                if rings.cmd16(cad, nid, VERB_SET_AMP_GAIN_MUTE, amp_payload(true, 0, false, g), a).is_some() {
                    a.verbs_set += 1;
                }
            }
            if w.in_amp() && w.kind == WT_MIXER {
                let caps = rings.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_IN_AMP_CAPS, a).unwrap_or(0);
                a.verbs_get += 1;
                let g = moderate_gain(caps);
                if rings.cmd16(cad, nid, VERB_SET_AMP_GAIN_MUTE, amp_payload(false, p.sel[i], false, g), a).is_some() {
                    a.verbs_set += 1;
                }
            }
        }

        // The pin: output enable, plus the headphone amplifier when the pin declares one, plus EAPD
        // WHEN THE PIN DECLARES IT — on the bench codec neither speaker pin does, which is defect 2.
        // [HDA-SPEC §7.3.3.13, §7.3.3.16]
        let pincap = ws[p.pin as usize].pincap;
        let mut pinctl = PINCTL_OUT_ENABLE;
        if pincap & PINCAP_HP_DRIVE != 0 {
            pinctl |= PINCTL_HP_ENABLE;
        }
        if rings.cmd(cad, p.pin, VERB_SET_PIN_CONTROL, pinctl as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if pincap & PINCAP_EAPD != 0 {
            if rings.cmd(cad, p.pin, VERB_SET_EAPD, (s[m].eapd | EAPD_ENABLE) as u32, a).is_some() {
                a.verbs_set += 1;
            }
        }

        // The converter: format first, then the stream tag and this member's starting channel.
        // Order matters — a converter bound to a stream before its format is set can latch the old
        // format for the first buffer. [HDA-SPEC §7.3.3.8, §7.3.3.11]
        if rings.cmd16(cad, p.dac, VERB_SET_CONVERTER_FORMAT, FMT_48K_16_STEREO as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if rings.cmd(cad, p.dac, VERB_SET_STREAM_CHANNEL, (STREAM_TAG << 4) | pchan[m] as u32, a).is_some() {
            a.verbs_set += 1;
        }
    }

    // ⚠ READ THE BINDING BACK, because LPIB AND BCIS CANNOT SEE IT. Both of those witnesses live on
    // the CONTROLLER side: they say the stream engine fetched sample data and walked the BDL. They
    // say nothing about whether the LINK carries those samples to a converter. MEASURED, on the
    // `intel-hda` fixture: with the stream tag deliberately set to 0 — the "unused" tag, which no
    // link ever carries [HDA-SPEC §3.3.35] — the run still read `lpib=0 -> 44160 (max 191960)
    // bcis=2 fifo_ready=1` and would have scored PASS. So the tag is checked where it is actually
    // observable: EVERY member's converter is asked what it was bound to, and one member that did
    // not take the binding fails the whole run. [HDA-SPEC §7.3.3.11]
    let mut tag_ok = STREAM_TAG != 0;
    let mut tag_bound0 = 0xFFFF_FFFFu32;
    for m in 0..np {
        let tb = rings.cmd(cad, paths[m].dac, VERB_GET_STREAM_CHANNEL, 0, a).unwrap_or(0xFFFF_FFFF);
        a.verbs_get += 1;
        if m == 0 {
            tag_bound0 = tb;
        }
        let this_ok = tb != 0xFFFF_FFFF && ((tb >> 4) & 0x0F) == STREAM_TAG && (tb & 0x0F) == pchan[m] as u32;
        if !this_ok {
            tag_ok = false;
        }
        serial_println!(
            "[hda] bind member={} dac=0x{:02x} want_tag={} want_chan={} bound={:#04x} tag={} chan={} ok={}",
            m, paths[m].dac, STREAM_TAG, pchan[m], tb & 0xFF, (tb >> 4) & 0x0F, tb & 0x0F, this_ok as u8
        );
    }

    // ── HDAAMP — the codec-side readbacks a silent run cannot be diagnosed without. ─────────────
    // Flight 11 proved the CONTROLLER side ran (see the wrap arithmetic at the verdict below) and
    // Peter heard nothing, so every remaining suspect is a codec register: a node still in D3, a
    // muted or zero-gain amplifier, a pin whose output enable did not stick, or a converter whose
    // own format disagrees with `SDnFMT`. All four are readable and none of them were printed.
    for m in 0..np {
        let (mpin, mdac) = (paths[m].pin, paths[m].dac);
        let pwr_dac = rings.cmd(cad, mdac, VERB_GET_POWER_STATE, 0, a).unwrap_or(0xFFFF_FFFF);
        let pwr_pin = rings.cmd(cad, mpin, VERB_GET_POWER_STATE, 0, a).unwrap_or(0xFFFF_FFFF);
        a.verbs_get += 2;
        // [HDA-SPEC §7.3.3.10] response bits 3:0 = the state SET, bits 7:4 = the state ACTUALLY
        // reached. They differ on a node that is still settling or that refused the request, and
        // that difference is the whole reason both are printed.
        serial_println!(
            "[hda] power member={} dac=0x{:02x} set=D{} actual=D{} raw={:#04x} pin=0x{:02x} set=D{} actual=D{} raw={:#04x} entry_dac={:#04x} entry_pin={:#04x}",
            m, mdac, pwr_dac & 0x0F, (pwr_dac >> 4) & 0x0F, pwr_dac & 0xFF,
            mpin, pwr_pin & 0x0F, (pwr_pin >> 4) & 0x0F, pwr_pin & 0xFF,
            s[m].power[(paths[m].len as usize).saturating_sub(1)], s[m].power[0]
        );
        let amp_dac = rings.cmd16(cad, mdac, VERB_GET_AMP_GAIN_MUTE, 0xA000, a).unwrap_or(0xFFFF_FFFF);
        let amp_pin = rings.cmd16(cad, mpin, VERB_GET_AMP_GAIN_MUTE, 0xA000, a).unwrap_or(0xFFFF_FFFF);
        let pinctl_back = rings.cmd(cad, mpin, VERB_GET_PIN_CONTROL, 0, a).unwrap_or(0xFFFF_FFFF);
        let fmt_conv = rings.cmd(cad, mdac, VERB_GET_CONVERTER_FORMAT, 0, a).unwrap_or(0xFFFF_FFFF);
        let pcm_caps = rings.cmd(cad, mdac, VERB_GET_PARAMETER, PARAM_SUPPORTED_PCM, a).unwrap_or(0xFFFF_FFFF); // HDATONE3 M1
        a.verbs_get += 5;
        serial_println!(
            "[hda] amp member={} dac=0x{:02x} raw={:#06x} mute={} gain={} pin=0x{:02x} raw={:#06x} mute={} out_amp={} pinctl={:#04x} out_en={} hp_en={} fmt_conv={:#06x} fmt_want={:#06x} fmt_match={} rate={} fmt_rd={:#06x} pcmcaps={:#010x}",
            m, mdac, amp_dac & 0xFFFF, (amp_dac & 0x80 != 0) as u8, amp_dac & 0x7F,
            mpin, amp_pin & 0xFFFF, (amp_pin & 0x80 != 0) as u8, ws[mpin as usize].out_amp() as u8,
            pinctl_back & 0xFF,
            (pinctl_back & PINCTL_OUT_ENABLE as u32 != 0) as u8,
            (pinctl_back & PINCTL_HP_ENABLE as u32 != 0) as u8,
            fmt_conv & 0xFFFF, FMT_48K_16_STEREO,
            ((fmt_conv & 0xFFFF) == FMT_48K_16_STEREO as u32) as u8,
            fmt_rate_hz(fmt_conv & 0xFFFF), fmt_conv & 0xFFFF, pcm_caps
        );
    }

    // ── Program the stream descriptor. [HDA-SPEC §3.3.35 ff.] ───────────────────────────────────
    // Stream reset, which the specification requires before a descriptor is reprogrammed.
    if play::gate(base, sd, iss, rings, cad, &paths[..np], &pchan[..np], a) { return; } let _ = saved_ctl; // PLAYWAV (R75): LINE-NEUTRAL fold — a `play` request takes the stream here (the tone has powered/unmuted/bound everything above). AUDIO7 (B313): play re-arms through stream::rearm too
    // AUDIO7 (B313) M2 — the tone's own stop/SRST/descriptor block is gone: BOTH the tone and `play` call
    // `stream::rearm`, which stops (RUN cleared and observed), pulses SRST, clears STS, flushes the PCM buffer
    // and the BDL out of the CPU cache, clears PCIe No-Snoop + TCSEL, rewrites BDPL/U CBL LVI FMT and the tag,
    // then re-binds the codec path with the converter format = the SAME word as SDxFMT, and prints the M1
    // `run=<n> pre:` / `post:` / `diff` lines. These lines stay as comments so the file's line numbers hold.
    let rr = stream::rearm(rings, &stream::Params { base, sd, cad, bdl, bdl_bytes: BDL_BYTES, buf: pcm, buf_bytes: PCM_BYTES, cbl: PCM_BYTES as u32, lvi: (BDL_ENTRIES - 1) as u16, fmt: FMT_48K_16_STEREO, tag: STREAM_TAG, paths: &paths[..np], chan: &pchan[..np] }, "tone", a);
    let (srst_set, srst_clr) = (rr.srst_set, rr.srst_clr);
    //
    // (was) w32 SD_BDPL/SD_BDPU = bdl
    // (was) w32 SD_CBL = PCM_BYTES
    // (was) w16 SD_LVI = BDL_ENTRIES - 1
    // (was) w16 SD_FMT = FMT_48K_16_STEREO
    // (was) STS W1C — now inside stream::rearm, so BCIS, FIFOE and DESE below are still facts about THIS run.
    // (was) w8 SD_STS
    // Stream number into bits 23:20 of SDnCTL — written by stream::rearm and again with RUN below.
    // (was) w8 SD_CTL+2 = tag, w8 SD_CTL = IOCE
    // (was) a.stream += 7 — stream::rearm counts its own writes.

    let fmt_back = r16(base, sd + SD_FMT); let disc = disc_read(base, sd, rings, cad, &paths, np, a); // HDATONE5 M1
    let cbl_back = r32(base, sd + SD_CBL);
    let lvi_back = r16(base, sd + SD_LVI);
    serial_println!(
        "[hda] tone arm sd={} (iss={} => descriptor {}) fmt={:#06x}(readback {:#06x}) cbl={}(readback {}) lvi={}(readback {}) bdl={:#x} pcm={:#x} bytes={} tag={} srst={}/{} ctl={:#010x} ioce={}",
        0, iss, iss, FMT_48K_16_STEREO, fmt_back, PCM_BYTES, cbl_back, BDL_ENTRIES - 1, lvi_back, bdl, pcm, PCM_BYTES,
        STREAM_TAG, srst_set as u8, srst_clr as u8,
        (r8(base, sd + SD_CTL) as u32) | ((r8(base, sd + SD_CTL + 1) as u32) << 8) | ((r8(base, sd + SD_CTL + 2) as u32) << 16),
        (r8(base, sd + SD_CTL) & SDCTL_IOCE as u8 != 0) as u8
    );

    // ── RUN. ────────────────────────────────────────────────────────────────────────────────────
    amp::ramp_prep(rings, cad, &paths[..np], a); let lpib0 = r32(base, sd + SD_LPIB); #[cfg(feature = "hda-sie")] let sie_saved = sie_arm(base, iss, a); // HDASIE (B207): INTCTL.SIE[desc] set — and ONLY that bit; GIE/CIE stay as read — immediately before RUN, so the question B130 left (does SIE gate the SDnSTS.BCIS LATCH on the 7-series PCH the way RIRBCTL.RINTCTL gates RINTFL?) is answered by the `bcis=` this very run prints. Same-line, cfg-gated: knob-off bytes unchanged.
    w8(base, sd + SD_CTL, SDCTL_IOCE as u8 | SDCTL_RUN as u8);
    a.stream += 1;
    let ctl_running = (r8(base, sd + SD_CTL) as u32)
        | ((r8(base, sd + SD_CTL + 1) as u32) << 8)
        | ((r8(base, sd + SD_CTL + 2) as u32) << 16);
    // HDATONE4 M1 — the RUN write's read-back. Flight 15 read `ctl_running=0x00140004` (RUN clear) on the SAME
    // instant and still ran, so the FIRST read is not the verdict: poll up to 2 ms for RUN, and re-assert the
    // whole 24-bit SDnCTL (tag byte included) up to 3 times if it never shows. QEMU's hda-duplex never drops it.
    let mut run_readback_ok = ctl_running & SDCTL_RUN != 0;
    let mut run_reasserts = 0u32;
    let mut run_ctl = ctl_running;
    {
        let tr = crate::arch::now_cycles();
        while !run_readback_ok && run_reasserts <= 3 {
            while elapsed_ms(tr) < 2 && !run_readback_ok {
                run_ctl = (r8(base, sd + SD_CTL) as u32) | ((r8(base, sd + SD_CTL + 1) as u32) << 8) | ((r8(base, sd + SD_CTL + 2) as u32) << 16);
                run_readback_ok = run_ctl & SDCTL_RUN != 0;
            }
            if run_readback_ok || run_reasserts == 3 {
                break;
            }
            run_reasserts += 1;
            w8(base, sd + SD_CTL + 2, (STREAM_TAG << 4) as u8);
            w8(base, sd + SD_CTL, SDCTL_IOCE as u8 | SDCTL_RUN as u8);
            a.stream += 2;
        }
    }
    serial_println!("[hda] run ctl={:#010x} readback={:#010x} run_bit={} reasserts={}", ctl_running, run_ctl, (run_ctl & SDCTL_RUN != 0) as u8, run_reasserts);
    amp::ramp(rings, true, a); let t0 = crate::arch::now_cycles(); // AUDIO8 (B329) M2: the DAC out amp ramps 0 -> the rearm's gain over ~10 ms after RUN
    let mut stall_reasserts = 0u32;
    let mut bcis = 0u32;
    let mut lpib_max = lpib0;
    let mut fifo_ready = 0u8;
    // ⚠ HDAAMP — LPIB WRAPS, AND FLIGHT 11 IS THE PROOF THAT NOT COUNTING THE WRAPS MISREADS THE
    // RUN AS A STALL. `SDnLPIB` is a position INSIDE the cyclic buffer, so it returns to 0 every
    // `SDnCBL` bytes [HDA-SPEC §3.3.37]. Reporting only its final value turns a stream that
    // consumed more than one buffer into a number smaller than the one it started from, which is
    // exactly how flight 11's `lpib=0 -> 38396 (max 192000)` reads as "stopped at 38396 of 192000"
    // when it means "walked the whole 192000-byte buffer, wrapped, and was 38396 bytes into the
    // second pass". Counting the wraps here turns the position into BYTES CONSUMED, which is the
    // quantity the run actually claims and the one a rate can be computed from.
    let mut wraps = 0u32;
    let mut prev = lpib0;
    loop {
        let sts = r8(base, sd + SD_STS);
        if sts & SDSTS_FIFORDY != 0 {
            fifo_ready = 1;
        }
        if sts & SDSTS_BCIS != 0 {
            bcis += 1;
            w8(base, sd + SD_STS, SDSTS_BCIS);
            a.stream += 1;
        }
        let l = r32(base, sd + SD_LPIB);
        if l < prev {
            wraps += 1;
        }
        prev = l;
        if l > lpib_max {
            lpib_max = l;
        }
        // HDATONE4 M1: LPIB still at its start 100 ms in (boot 16: 1200 ms of lpib=0) -> re-assert RUN, at most 3 times.
        if lpib_max == lpib0 && wraps == 0 && stall_reasserts < 3 && elapsed_ms(t0) >= 100 * (stall_reasserts as u64 + 1) {
            stall_reasserts += 1;
            w8(base, sd + SD_CTL + 2, (STREAM_TAG << 4) as u8);
            w8(base, sd + SD_CTL, SDCTL_IOCE as u8 | SDCTL_RUN as u8);
            a.stream += 2;
            serial_println!("[hda] run stall reassert n={} lpib={} sts={:#04x} ctl={:#04x}", stall_reasserts, l, sts, r8(base, sd + SD_CTL));
        }
        if elapsed_ms(t0) >= RUN_MS {
            break;
        }
        core::hint::spin_loop();
    }
    let run_ms = elapsed_ms(t0);
    let lpib_end = r32(base, sd + SD_LPIB);
    let sts_end = r8(base, sd + SD_STS); amp::ramp(rings, false, a); // AUDIO8 (B329) M2: ramp down and mute BEFORE the stream stops

    // ── STOP, then restore every register this function changed. ────────────────────────────────
    w8(base, sd + SD_CTL, 0);
    a.stream += 1;
    wait_us(10_000, || r8(base, sd + SD_CTL) & SDCTL_RUN as u8 == 0);
    w8(base, sd + SD_CTL, SDCTL_SRST as u8);
    a.stream += 1;
    wait_us(10_000, || r8(base, sd + SD_CTL) & SDCTL_SRST as u8 != 0);
    w8(base, sd + SD_CTL, 0);
    a.stream += 1;
    wait_us(10_000, || r8(base, sd + SD_CTL) & SDCTL_SRST as u8 == 0);

    w32(base, sd + SD_BDPL, saved_bdpl);
    w32(base, sd + SD_BDPU, saved_bdpu);
    w32(base, sd + SD_CBL, saved_cbl);
    w16(base, sd + SD_LVI, saved_lvi);
    w16(base, sd + SD_FMT, saved_fmt_reg);
    w8(base, sd + SD_STS, SDSTS_BCIS | SDSTS_FIFOE | SDSTS_DESE);
    w8(base, sd + SD_CTL + 2, ((saved_ctl >> 16) & 0xFF) as u8);
    w8(base, sd + SD_CTL + 1, ((saved_ctl >> 8) & 0xFF) as u8);
    w8(base, sd + SD_CTL, (saved_ctl & 0xFF) as u8 & !(SDCTL_RUN as u8));
    a.stream += 9; #[cfg(feature = "hda-sie")] sie_restore(base, iss, sie_saved, bcis, a); // HDASIE (B207): INTCTL back to the value read before the arm, with a readback, after the stream is stopped and reset — the mirror-order restore every other register on these lines gets.

    for m in 0..(if amp::held() { 0 } else { np }) { // AUDIO8 (B329) M1: no per-run codec restore while the amp is held (amp::shutdown restores the pins)
        let p = paths[m];
        if s[m].strm_ok && rings.cmd(cad, p.dac, VERB_SET_STREAM_CHANNEL, s[m].strm as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if s[m].fmt_ok && rings.cmd16(cad, p.dac, VERB_SET_CONVERTER_FORMAT, s[m].fmt as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if s[m].eapd_ok && rings.cmd(cad, p.pin, VERB_SET_EAPD, s[m].eapd as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if s[m].pinctl_ok && rings.cmd(cad, p.pin, VERB_SET_PIN_CONTROL, s[m].pinctl as u32, a).is_some() {
            a.verbs_set += 1;
        }
        for i in 0..p.len as usize {
            let nid = p.nodes[i];
            if s[m].out_amp_ok[i] {
                let mute = s[m].out_amp[i] & 0x80 != 0;
                let gain = (s[m].out_amp[i] & 0x7F) as u8;
                if rings.cmd16(cad, nid, VERB_SET_AMP_GAIN_MUTE, amp_payload(true, 0, mute, gain), a).is_some() {
                    a.verbs_set += 1;
                }
            }
            if s[m].power_ok[i] {
                if rings.cmd(cad, nid, VERB_SET_POWER_STATE, s[m].power[i] as u32, a).is_some() {
                    a.verbs_set += 1;
                }
            }
        }
    }
    // The GPIO set goes back in the mirror order of the drive: data, then direction, then enable.
    if !amp::held() { eapd_restore(rings, cad, &paths, np, &eapd_before, a); } if let Some((fg, mask, d0, dir0, en0)) = gpio_saved {
        if rings.cmd(cad, fg, VERB_SET_GPIO_DATA, d0 as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if rings.cmd(cad, fg, VERB_SET_GPIO_DIRECTION, dir0 as u32, a).is_some() {
            a.verbs_set += 1;
        }
        if rings.cmd(cad, fg, VERB_SET_GPIO_ENABLE, en0 as u32, a).is_some() {
            a.verbs_set += 1;
        }
        let d1 = rings.cmd(cad, fg, VERB_GET_GPIO_DATA, 0, a).unwrap_or(0) as u8;
        a.verbs_get += 1;
        serial_println!(
            "[hda] gpio afg=0x{:02x} mask={:#04x} restored data={:#04x} dir={:#04x} enable={:#04x} readback={:#04x} match={}",
            fg, mask, d0, dir0, en0, d1, (d1 == d0) as u8
        );
    }

    // ── Score it. ───────────────────────────────────────────────────────────────────────────────
    // ⚠ HDAAMP — THE VERDICT'S SECOND WITNESS IS NOW "THE BDL WAS WALKED TO ITS END", NOT "BCIS
    // LATCHED", AND THAT IS A CORRECTION MEASURED ON METAL, NOT A WEAKENING. The claim has always
    // been "the stream ran", with two independent witnesses because either alone is weak: LPIB can
    // be read mid-fetch on a stream that stalls immediately after, so the second witness has to say
    // that the engine reached the END of a descriptor. `BCIS` said that on QEMU. On the bench
    // controller (Intel 7-series PCH, 8086:1e20) it did NOT: flight 11 read `bcis=0` with IOC set
    // in both BDL entries and `SDnCTL.IOCE` set — and on the same run LPIB walked the entire
    // 192000-byte cyclic buffer, wrapped, and reached 38396 of the next pass in 1200 ms. That is
    // 230396 bytes, 191997 B/s, against the 192000 B/s a 48 kHz 16-bit stereo stream must consume:
    // the engine was not merely past the end of a descriptor, it was past the end of the BUFFER, at
    // exactly the link rate, for the whole run. A WRAP IS A STRICTLY STRONGER WITNESS THAN A BCIS
    // LATCH — it is a full pass of every descriptor in the list — so the term is `wraps > 0 ||
    // bcis > 0`, and a controller whose completion latch does not work no longer votes a running
    // stream down. `bcis` stays on the wire, unscored on its own, because the next rung is why this
    // silicon does not latch it (hda.md §6, the INTCTL.SIE hypothesis).
    //
    // The RATE is printed and deliberately NOT a verdict term: the QEMU fixture's `audiodev none`
    // backend has no reason to consume at wall-clock rate and gating on a tolerance band there is
    // how a gate becomes a flake. On metal the number is the whole diagnosis.
    let consumed_i = (wraps as i64) * (PCM_BYTES as i64) + (lpib_end as i64) - (lpib0 as i64);
    let consumed = if consumed_i < 0 { 0u64 } else { consumed_i as u64 };
    let expect_bps = (SAMPLE_RATE * 4) as u64;
    let rate_bps = if run_ms > 0 { consumed.saturating_mul(1000) / run_ms } else { 0 };
    let advanced = wraps > 0 || lpib_max > lpib0 || lpib_end != lpib0;
    let walked = wraps > 0 || bcis > 0;
    let ok = advanced && walked && tag_ok && sts_end & SDSTS_FIFOE == 0 && sts_end & SDSTS_DESE == 0;
    serial_println!(
        "[hda] tone stream=0 lpib={} -> {} (max {}) bcis={} fifo_ready={} run_ms={} sts={:#04x} fifoe={} dese={} cbl={} tag={} tag_bound={:#04x} tag_ok={} wraps={} consumed={} rate_bps={} expect_bps={} members={} ctl_running={:#010x}",
        lpib0, lpib_end, lpib_max, bcis, fifo_ready, run_ms, sts_end,
        (sts_end & SDSTS_FIFOE != 0) as u8, (sts_end & SDSTS_DESE != 0) as u8, PCM_BYTES, STREAM_TAG,
        tag_bound0 & 0xFF, tag_ok as u8, wraps, consumed, rate_bps, expect_bps, np, ctl_running
    );
    let dac_d0 = (0..np).all(|m| dac_actual[m] == 0);
    let settled_max = (0..np).map(|m| settled_ms[m]).max().unwrap_or(0);
    serial_println!(
        ":: HDA-TONE: lpib_advanced={} walked={} wraps={} bcis={} tag_ok={} fifo_ready={} run_ms={} members={} -> {} :: amp={} :: run_bit={} run_readback_ok={} dac_pwr={} settled_ms={} gpio={:#04x} hp_gpio={} spk_gpio={} pin_pwr=[D{},D{}] run_reasserts={} stall_reasserts={} sdfmt={:#06x} chan={:?} eapd={:?} vendor={:04x}:{:04x} ::", // HDATONE2 (B215): the amplitude flown, as a SECOND `::` segment so `members=N -> PASS ::` stays contiguous for every scorer
        advanced as u8, walked as u8, wraps, bcis, tag_ok as u8, fifo_ready, run_ms, np,
        if ok { "PASS" } else { "FAIL" }, tone::AMPLITUDE,
        (run_ctl & SDCTL_RUN != 0) as u8, run_readback_ok as u8, if dac_d0 { "D0" } else { "D3" }, settled_max, gpio_final, (gpio_final >> 1) & 1, (gpio_final >> 3) & 1, pin_hex(pin_actual[0]), if np > 1 { pin_hex(pin_actual[1]) } else { '-' }, run_reasserts, stall_reasserts,
        disc.sdfmt, &disc.chan[..np], &disc.eapd[..np], disc.vendor >> 16, disc.vendor & 0xFFFF
    );
    stream::verdict_tone(advanced); amp::amp_release(amp::TONE); amp::witness(); a.line("tone");
}

// ===================== BOOTSLOW (rmbp-ledger B201) — THE PROBE, AFTER THE ROOT =====================
//
// `probe()` used to run inside `arch::x86_64::pci::init`, on the boot core, after the internal SD
// card had registered and before the SCHED-X86 handoff started the service loop that binds the root.
// Flight 12 measured what that ordering cost: `[hda] tone arm` at 7116 ms, `:: HDA-TONE: … run_ms=1200
// … -> PASS ::` at 8325 ms, `BPACE: gui t=8344ms` — 1.2 s of audio fixture between a disk being
// present and anything being allowed to root the OS on it. The tone serves nothing the root needs.
//
// So the call moved to the device-service pass (`main.rs`, all three x86 loops) and runs ONCE, after
// the root pass has a verdict (`fs::bootdisk::root_pass_open`). Nothing in `probe` needed the boot
// core: it takes its own PCI inventory, maps its own BAR, allocates its own DMA, and every wait in
// this file is a bounded TSC spin (module docs), which runs the same in a scheduled kernel task as it
// did with interrupts masked. The content of `probe` — every register, every witness — is unchanged.

/// BOOTSLOW — `probe()` once, from a device-service pass, after the root pass's verdict.
pub fn probe_after_root() {
    if ring::parked() { return; } ring::leg_maybe(); if start_busy() { return; } // PUMPHDA (B1091): a stream start runs on the `hda-start` task — the hda step returns before `play::service` until it is done (file tail). HDARING (B811) M3: the hda step (NETSPLIT B852: its own, P_HDA) is off the pump while parked; the gatesteal2 leg's park point (idle = one load)
    #[cfg(feature = "hda-tone")] play::service(); static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false); // PLAYWAV (R75): the stream's refill tick (idle = one atomic load), LINE-NEUTRAL fold
    if DONE.load(core::sync::atomic::Ordering::Relaxed) || !crate::fs::bootdisk::root_pass_open("hda") || !crate::boot::services_gate("hda") || bar_holds() { // KVMLAT2 (B576): and not before the bar's first paint (`bar_holds`, file tail). FIRSTBOOT (R77): no HDA bring-up (the boot tone) before the Desktop stage. LINE-NEUTRAL fold.
        return;
    }
    crate::boot::note_start("hda"); if DONE.swap(true, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    serial_println!(
        "[hda] probe deferred-start at={}ms :: BOOTSLOW: the HDA bring-up runs after the root pass, not on the boot core ::",
        crate::arch::ms()
    );
    probe();
}

// ===================== HDASIE (rmbp-ledger B207) — THE ONE-KNOB FLIGHT B130 LEFT OPEN =====================
//
// Flight 11 read `bcis=0` on a stream that ran at the link rate with IOC set in both BDL entries and
// `SDnCTL.IOCE` set: the 7-series PCH (8086:1e20) did not latch `SDnSTS.BCIS`. QEMU's controller does.
// This driver has one precedent for a latch gated by an interrupt-CONTROL bit: `RIRBCTL.RINTCTL`
// gates the `RIRBSTS.RINTFL` latch, not only the interrupt (hda.md §2.4, measured). The symmetric
// candidate is `INTCTL.SIE[n]` [HDA-SPEC §3.3.14] gating the `SDnSTS.BCIS` latch. `INTCTL` was this
// driver's audited never-written register, so the experiment is its own knob (`UNAOS_HDASIE=1`,
// feature `hda-sie`, implies `hda-tone`), default OFF, and it changes exactly one thing: the SIE bit
// of the ONE descriptor the tone runs on is set right before RUN and restored right after STOP.
// `GIE` (bit 31) and `CIE` (bit 30) are never touched, so no interrupt can reach the CPU either way —
// this is a latch experiment, not an interrupt arc. THE MEASUREMENT is the `bcis=` on the tone line
// of the same run; the verdict below is deliberately NOT about it (a latch that still does not fire
// is the finding, not a defect of this code): `:: HDA-SIE:` PASSes when the register was restored
// to the value read before the arm. `sie_set=` says whether the write stuck (a read-only bit on some
// part would read 0 and is then its own finding). Both functions are file-tail and cfg-gated, both
// call sites are same-line, so the knob-off image is byte-identical (`./arroyo knoboff hda-sie`).
#[cfg(feature = "hda-sie")]
fn sie_arm(base: u64, iss: u8, a: &mut Audit) -> u32 {
    let before = r32(base, REG_INTCTL);
    let bit = 1u32 << (iss as u32 & 31);
    w32(base, REG_INTCTL, before | bit);
    a.intctl += 1;
    let after = r32(base, REG_INTCTL);
    serial_println!(
        "[hda] intctl sie desc={} bit={:#010x} before={:#010x} want={:#010x} after={:#010x} set={} gie={} cie={}",
        iss, bit, before, before | bit, after, (after & bit != 0) as u8, (after >> 31) & 1, (after >> 30) & 1
    );
    before
}

#[cfg(feature = "hda-sie")]
fn sie_restore(base: u64, iss: u8, saved: u32, bcis: u32, a: &mut Audit) {
    let bit = 1u32 << (iss as u32 & 31);
    let armed = r32(base, REG_INTCTL);
    w32(base, REG_INTCTL, saved);
    a.intctl += 1;
    let after = r32(base, REG_INTCTL);
    let restored = after == saved;
    serial_println!(
        "[hda] intctl restore desc={} armed={:#010x} saved={:#010x} after={:#010x} restored={} bcis_with_sie={}",
        iss, armed, saved, after, restored as u8, bcis
    );
    serial_println!(
        ":: HDA-SIE: desc={} sie_set={} restored={} bcis={} -> {} ::",
        iss, (armed & bit != 0) as u8, restored as u8, bcis, if restored { "PASS" } else { "FAIL" }
    );
}

#[cfg(feature = "hda-sie")]
impl Audit {
    fn line(&self, stage: &str) {
        serial_println!(
            "[hda] audit stage={} wrote-cfg={} wrote-ctrl={} wrote-stream={} verbs-get={} verbs-set={} wrote-intctl={}(sie) wrote-wallclk=0(audited) wrote-dplbase=0(audited)",
            stage, self.cfg, self.ctrl, self.stream, self.verbs_get, self.verbs_set, self.intctl
        );
    }
}

// ===================== VOLKEYS — THE OUTPUT AMPLIFIER, DRIVEN AFTER THE PROBE =====================
//
// The probe walks the codec, finds the output path (pin -> ... -> DAC) and, under `hda-tone`, sets the
// amplifiers for a diagnostic tone. Nothing kept the path afterwards, so nothing could set a volume.
// `vol::capture` (one same-line call at the end of `probe`, before `rings.stop`) records the controller
// base, the codec address and each path node that declares an OUTPUT amp with its step count (amp caps
// bits 14:8). `vol::apply(level, muted)` then issues one SET_AMPLIFIER_GAIN_MUTE per such node
// (both channels): gain = level * steps / 16, mute bit = the mute flag. The verbs go through the device's one
// CORB/RIRB pair (`ring::hold`, HDARING B811: re-attached, or re-programmed after the probe stopped it); the apply runs from the device-service pass, never
// from the key decoder. Returns the number of verbs the codec answered. [HDA-SPEC §7.3.3.7, §7.3.4.12]
pub mod vol {
    use super::*;
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    pub(super) static BASE: AtomicU64 = AtomicU64::new(0);
    pub(super) static CAD: AtomicU32 = AtomicU32::new(0);
    /// Per path node: bit16 valid, bits15:8 steps, bits7:0 nid.
    const Z: AtomicU32 = AtomicU32::new(0);
    pub(super) static NODES: [AtomicU32; MAX_PATH_DEPTH] = [Z; MAX_PATH_DEPTH];

    pub(super) fn capture(base: u64, walk: Option<&CodecWalk>, ws: &[Widget; MAX_NODES], rings: &mut Rings, a: &mut Audit) {
        let Some(w) = walk else { return };
        let Some(p) = w.path.as_ref() else { return };
        let mut n = 0u32;
        for i in 0..p.len as usize {
            let nid = p.nodes[i];
            if !ws[nid as usize].out_amp() {
                continue;
            }
            let caps = rings.cmd(w.cad, nid, VERB_GET_PARAMETER, 0x12, a).unwrap_or(0); // PARAM_OUT_AMP_CAPS
            let steps = (caps >> 8) & 0x7F;
            NODES[i].store((1 << 16) | (steps << 8) | nid as u32, Ordering::Relaxed);
            n += 1;
        }
        CAD.store(w.cad as u32, Ordering::Relaxed);
        BASE.store(if n > 0 { base } else { 0 }, Ordering::Relaxed);
        serial_println!("[hda] vol path captured amps={} cad={}", n, w.cad);
    }

    /// True once `capture` found at least one output amp to drive.
    pub fn ready() -> bool {
        BASE.load(Ordering::Relaxed) != 0
    }

    /// Set every captured output amp to `level`/16 (or mute). Returns verbs answered (0 = none issued).
    pub fn apply(level: u8, muted: bool) -> u32 {
        let base = BASE.load(Ordering::Relaxed);
        if base == 0 {
            return 0;
        }
        let cad = CAD.load(Ordering::Relaxed) as u8;
        let mut a = Audit::default();
        let Some(mut rings) = super::ring::hold(base, &mut a) else { return 0 }; // HDARING (B811): the device's one pair, re-attached
        let mut ok = 0u32;
        for slot in NODES.iter() {
            let v = slot.load(Ordering::Relaxed);
            if v & (1 << 16) == 0 {
                continue;
            }
            let (nid, steps) = ((v & 0xFF) as u8, (v >> 8) & 0xFF);
            let gain = (level.min(16) as u32 * steps / 16) as u8;
            let payload = super::tone_free_amp_payload(muted, gain);
            let word = ((cad as u32 & 0xF) << 28) | ((nid as u32) << 20) | (0x3 << 16) | payload;
            if rings.issue(word, &mut a).is_some() {
                ok += 1;
            }
        }
        ok
    }
}

/// SET_AMPLIFIER_GAIN_MUTE payload, output amp, both channels (the `tone` module's `amp_payload` is
/// `hda-tone`-gated, so this file-tail copy keeps VOLKEYS independent of that knob).
fn tone_free_amp_payload(mute: bool, gain: u8) -> u32 {
    (1 << 15) | (1 << 13) | (1 << 12) | if mute { 1 << 7 } else { 0 } | (gain as u32 & 0x7F)
}

// ===================== HDATONE4 M3 — THE TONE IS A TEST, NOT A BOOT SIDE-EFFECT (R77) =====================
// `probe()` at boot still resets, walks and censuses the codec; `run_tone` returns at its first line unless
// `TONE_NOW` is set. `hda_tone_test()` sets it and re-runs the probe (the controller is reset and re-walked, as at
// boot; `vol::capture` re-records the same path), then clears it. Returns true when a `:: HDA-TONE: … -> PASS ::`
// line was printed by that run. Registration: `crate::tests::register("hda", …)` was not present at this tree
// (tests.rs is firstboot3's) — the compiler executor registers `"hda"` -> `hda::hda_tone_test` at merge.
#[cfg(feature = "hda-tone")]
static TONE_NOW: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test() {
    TONE_NOW.store(true, core::sync::atomic::Ordering::Relaxed); TONE_WALK.store(true, core::sync::atomic::Ordering::Relaxed); // NETSPLIT (B852) M3: `tests hda` keeps its FULL probe (reset + walk), even after a stream open
    probe();
    TONE_NOW.store(false, core::sync::atomic::Ordering::Relaxed); TONE_WALK.store(false, core::sync::atomic::Ordering::Relaxed);
}

// ===================== HDATONE5 — THE SCREECH SURVIVED THE RATE READBACK (boot 17) =====================
// M1 `disc_read` prints the discriminators FLIGHT17 §2 (b)-(g) left: SDxFMT vs the converter's format, each DAC's stream/channel
// word, each output pin's EAPD (read even where PIN_CAPS says "not capable"), the AFG power state, GPIO data/dir/enable, the codec
// vendor/device. M2 `tests hda1` / `tests hda2` play ONE member (0 then 1). M3 `eapd_force` writes EAPD bit 1 on every member pin
// (before/after printed) — and on a Cirrus (0x1013) codec names the Linux patch_cirrus.c GPIO policy. All read-only except EAPD.
#[cfg(feature = "hda-tone")]
static SOLO: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// 0 = both members (default), 1 = member 0 alone, 2 = member 1 alone.
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_solo(n: u8) {
    SOLO.store(n, core::sync::atomic::Ordering::Relaxed);
    hda_tone_test();
    SOLO.store(0, core::sync::atomic::Ordering::Relaxed);
}
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_m0() { hda_tone_test_solo(1); }
/// HDATONE6 M3 — `tests hda`: member 0 ONLY (the one that sounds) until both work. `tests hdaboth` is the old pair run.
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_default() {
    serial_println!("[hda] tests hda members=1 default=solo-primary (member 0 = DAC 0x04 -> pin 0x0b; `tests hdaboth` = both members, `hda2` = member 1)");
    hda_tone_test_solo(1);
}
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_both() { hda_tone_test_solo(0); }
/// HDATONE6 M3 — pitch checks on member 0 only.
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_220() { hda_hz_run(220); }
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_880() { hda_hz_run(880); }
#[cfg(feature = "hda-tone")]
fn hda_hz_run(hz: usize) {
    serial_println!("[hda] tests hda{} members=1 hz={} (member 0 only)", hz, hz);
    tone::HZ_OVERRIDE.store(hz, core::sync::atomic::Ordering::Relaxed);
    hda_tone_test_solo(1);
    tone::HZ_OVERRIDE.store(0, core::sync::atomic::Ordering::Relaxed);
}
#[cfg(feature = "hda-tone")]
fn pin_hex(x: u8) -> char { if x < 10 { (b'0' + x) as char } else { '?' } }
/// HDATONE6 M2 — a member pin that stays D3 after its own SET_POWER_STATE D0: some Cirrus pins follow the AFG / their DAC. Set D0 on the
/// AFG, the member's DAC, then the pin again; poll the pin up to 50 ms; print what happened; returns the pin's actual state.
#[cfg(feature = "hda-tone")]
fn pin_power_fallback(rings: &mut Rings, cad: u8, afg: Option<u8>, dac: u8, pin: u8, a: &mut Audit) -> u8 {
    if let Some(fg) = afg {
        if rings.cmd(cad, fg, VERB_SET_POWER_STATE, 0, a).is_some() { a.verbs_set += 1; }
    }
    if rings.cmd(cad, dac, VERB_SET_POWER_STATE, 0, a).is_some() { a.verbs_set += 1; }
    if rings.cmd(cad, pin, VERB_SET_POWER_STATE, 0, a).is_some() { a.verbs_set += 1; }
    let ts = crate::arch::now_cycles();
    let mut act = 0xFu8;
    loop {
        if let Some(v) = rings.cmd(cad, pin, tone::VERB_GET_POWER_STATE, 0, a) { a.verbs_get += 1; act = ((v >> 4) & 0x0F) as u8; }
        let el = tone::elapsed_ms(ts);
        if act == 0 || el >= 50 { break; }
        delay_us(500);
    }
    serial_println!("[hda] pin power fallback pin=0x{:02x} via afg={:?} dac=0x{:02x} actual=D{} settled={} ms={}", pin, afg, dac, act, (act == 0) as u8, tone::elapsed_ms(ts));
    act
}
#[cfg(feature = "hda-tone")]
pub fn hda_tone_test_m1() { hda_tone_test_solo(2); }

/// M2: keep ONE member when a solo run is armed; returns the new member count. `chan` of the survivor is 0 (it is alone in the stream).
#[cfg(feature = "hda-tone")]
fn solo_trim(paths: &mut [Path; tone::PAIR_MAX], pchan: &mut [u8; tone::PAIR_MAX], np: usize) -> usize {
    let sel = SOLO.load(core::sync::atomic::Ordering::Relaxed) as usize;
    if sel == 0 || np < 2 {
        if sel != 0 {
            serial_println!("[hda] tone member-solo={} IGNORED members={} (a solo run needs the pair)", sel - 1, np);
        }
        return np;
    }
    let k = if sel >= 2 { 1 } else { 0 };
    paths[0] = paths[k];
    pchan[0] = 0;
    serial_println!("[hda] tone member-solo={} pin=0x{:02x} dac=0x{:02x} (the other member is NOT bound to the stream)", k, paths[0].pin, paths[0].dac);
    1
}

/// M3: EAPD on every member pin, written whether or not PIN_CAPS says capable (CS4206: capable bit clear on 0x0a/0x0b). Returns the
/// pre-write EAPD words for `eapd_restore`.
#[cfg(feature = "hda-tone")]
fn eapd_force(rings: &mut Rings, cad: u8, paths: &[Path; tone::PAIR_MAX], np: usize, ws: &[Widget; MAX_NODES], a: &mut Audit) -> [u32; tone::PAIR_MAX] {
    use tone::*;
    let mut before = [0xFFFF_FFFFu32; PAIR_MAX];
    let vid = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a).unwrap_or(0);
    a.verbs_get += 1;
    let cirrus = (vid >> 16) == 0x1013;
    if cirrus {
        // Linux sound/pci/hda/patch_cirrus.c (CS420x): the speaker amp is switched by codec GPIOs, not by EAPD — `gpio_eapd_hp` /
        // `gpio_eapd_speaker` bit masks per Apple model fixup (cs420x_fixup_gpio_13 / _23, cs4208_fixup_gpio0 …), `gpio_mask/dir/data`
        // written at init and `cs_automute` flips the speaker bit when no headphone is plugged. The exact bits per MacBook model are NOT
        // verified here; the driver's whole-GPIO-set drive (`[hda] gpio … -> set`) covers every bit and its `stuck=` field is the proof.
        serial_println!("[hda] eapd cirrus vendor={:04x}:{:04x} linux=patch_cirrus.c speaker-amp=GPIO (gpio_eapd_speaker mask per model fixup; automute flips it) -> GPIO set above, EAPD written too", vid >> 16, vid & 0xFFFF);
    }
    for m in 0..np {
        let pin = paths[m].pin;
        let b = rings.cmd(cad, pin, VERB_GET_EAPD, 0, a).unwrap_or(0xFFFF_FFFF);
        a.verbs_get += 1;
        before[m] = b;
        if rings.cmd(cad, pin, VERB_SET_EAPD, ((b & 0xFF) as u8 | EAPD_ENABLE) as u32, a).is_some() {
            a.verbs_set += 1;
        }
        let after = rings.cmd(cad, pin, VERB_GET_EAPD, 0, a).unwrap_or(0xFFFF_FFFF);
        a.verbs_get += 1;
        serial_println!("[hda] eapd member={} pin=0x{:02x} pincap_eapd={} vendor={:04x}:{:04x} cirrus={} before={:#04x} after={:#04x} stuck={}",
            m, pin, (ws[pin as usize].pincap & PINCAP_EAPD != 0) as u8, vid >> 16, vid & 0xFFFF, cirrus as u8, b & 0xFF, after & 0xFF, (after & 0x02 == 0) as u8);
    }
    before
}

/// Undo `eapd_force` (stream stopped).
#[cfg(feature = "hda-tone")]
fn eapd_restore(rings: &mut Rings, cad: u8, paths: &[Path; tone::PAIR_MAX], np: usize, before: &[u32; tone::PAIR_MAX], a: &mut Audit) {
    for m in 0..np {
        if before[m] != 0xFFFF_FFFF && rings.cmd(cad, paths[m].pin, tone::VERB_SET_EAPD, before[m] & 0xFF, a).is_some() {
            a.verbs_set += 1;
        }
    }
}

/// M1 result, folded into the `:: HDA-TONE:` witness.
#[cfg(feature = "hda-tone")]
#[derive(Clone, Copy)]
struct Disc { sdfmt: u16, chan: [u8; tone::PAIR_MAX], eapd: [u8; tone::PAIR_MAX], vendor: u32 }
#[cfg(feature = "hda-tone")]
impl Disc {
    fn zero() -> Disc { Disc { sdfmt: 0, chan: [0xFF; tone::PAIR_MAX], eapd: [0xFF; tone::PAIR_MAX], vendor: 0 } }
}

/// M1: read-only discriminators, run after the stream descriptor is armed and before RUN.
#[cfg(feature = "hda-tone")]
fn disc_read(base: u64, sd: u64, rings: &mut Rings, cad: u8, paths: &[Path; tone::PAIR_MAX], np: usize, a: &mut Audit) -> Disc {
    use tone::*;
    let mut d = Disc::zero();
    d.sdfmt = r16(base, sd + SD_FMT);
    d.vendor = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a).unwrap_or(0);
    a.verbs_get += 1;
    for m in 0..np {
        let conv = rings.cmd(cad, paths[m].dac, VERB_GET_CONVERTER_FORMAT, 0, a).unwrap_or(0xFFFF_FFFF);
        let sc = rings.cmd(cad, paths[m].dac, VERB_GET_STREAM_CHANNEL, 0, a).unwrap_or(0xFFFF_FFFF);
        let ep = rings.cmd(cad, paths[m].pin, VERB_GET_EAPD, 0, a).unwrap_or(0xFFFF_FFFF);
        a.verbs_get += 3;
        d.chan[m] = (sc & 0x0F) as u8;
        d.eapd[m] = (ep & 0xFF) as u8;
        serial_println!("[hda] sdfmt={:#06x} conv={:#06x} match={} member={}", d.sdfmt, conv & 0xFFFF, (conv & 0xFFFF == d.sdfmt as u32) as u8, m);
        serial_println!("[hda] stream-id member={} dac=0x{:02x} tag={} chan={} raw={:#04x} (want tag={} stereo-chan=0) eapd={:#04x} pin=0x{:02x}",
            m, paths[m].dac, (sc >> 4) & 0x0F, sc & 0x0F, sc & 0xFF, STREAM_TAG, ep & 0xFF, paths[m].pin);
    }
    // The AFG: power state and the GPIO trio, read now (the stream is armed, the amp is as the tone will have it).
    let mut afg = 0x01u8;
    if let Some(sub) = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a) {
        afg = ((sub >> 16) & 0xFF) as u8;
        a.verbs_get += 1;
    }
    let pw = rings.cmd(cad, afg, VERB_GET_POWER_STATE, 0, a).unwrap_or(0xFFFF_FFFF);
    let gd = rings.cmd(cad, afg, VERB_GET_GPIO_DATA, 0, a).unwrap_or(0xFFFF_FFFF);
    let ge = rings.cmd(cad, afg, VERB_GET_GPIO_ENABLE, 0, a).unwrap_or(0xFFFF_FFFF);
    let gr = rings.cmd(cad, afg, VERB_GET_GPIO_DIRECTION, 0, a).unwrap_or(0xFFFF_FFFF);
    a.verbs_get += 4;
    serial_println!("[hda] afg=0x{:02x} power=D{} actual=D{} gpio data={:#04x} enable={:#04x} dir={:#04x} vendor={:04x}:{:04x} (rd at tone arm)",
        afg, pw & 0x0F, (pw >> 4) & 0x0F, gd & 0xFF, ge & 0xFF, gr & 0xFF, d.vendor >> 16, d.vendor & 0xFFFF);
    d
}

// ===================== PLAYWAV (R75) — THE SEAMS hda_play.rs NEEDS (one small tail block) =====================
// The streaming PCM path + WAV player live in `drivers/hda_play.rs`, declared here as a CHILD module so it reaches
// the private `Rings`/`Path`/register helpers. `run_tone` calls `play::gate(..)` once (same-line fold before its SDnCTL
// reset) and returns when it takes the stream; `probe_after_root` calls `play::service()` (same-line fold at its top).
#[cfg(feature = "hda-tone")]
#[path = "hda_play.rs"]
pub mod play;

/// POWERMENU (R75) M1: quiet the controller before the ACPI call.
pub mod powerdown {
    use super::*;
    use core::sync::atomic::Ordering;
    /// Clear RUN on every stream descriptor (input then output engines) of the controller the volume path captured.
    /// `false` = no controller was captured (nothing to stop), never a failure.
    pub fn stop() -> bool { #[cfg(feature = "hda-tone")] amp::shutdown(); // AUDIO8 (B329): drop a held amp, restore the member pins — the only widget-path restore
        let base = vol::BASE.load(Ordering::Relaxed);
        if base == 0 { return false; }
        let gcap = r32(base, 0x00) & 0xFFFF;
        let streams = ((gcap >> 12) & 0xF) + ((gcap >> 8) & 0xF) + ((gcap >> 4) & 0x1F); // OSS + ISS + BSS
        for i in 0..streams as u64 {
            let sd = 0x80 + 0x20 * i; // SD_BASE + stride
            w8(base, sd, r8(base, sd) & !0x02); // SDCTL.RUN
        }
        true
    }
}
// AUDIO7 (B313): the one stream discipline (rearm / run / the per-run register snapshot) tone and play share.
#[cfg(feature = "hda-tone")]
#[path = "hda_stream.rs"]
pub mod stream;
// AUDIO8 (B329): the speaker amp as a HELD state (raised by the first play, dropped after an idle hold-off), the DAC
// out-amp ramp, and the AUDIO8 witness. Tail statement, so no existing line moves.
#[cfg(feature = "hda-tone")]
#[path = "hda_amp.rs"]
pub mod amp;

// ===================== BEZEL (B405) — THE AMP, READ BACK =====================
// The volume bezel shows what the codec HOLDS, not a second mixer state: one GET_AMPLIFIER_GAIN_MUTE
// (verb 0xB, payload bit15 output, bit13 left, index 0) on the first output amp `vol::capture` recorded,
// over the same CORB/RIRB rings `vol::apply` drives. Returns `(level 0..=16, muted, gain, steps)`; the level
// inverts `apply`'s `gain = level * steps / 16` (the least level that writes this gain). `None`: no captured
// amp, no rings, or no answer. [HDA-SPEC §7.3.3.7]
pub fn vol_readback() -> Option<(u8, bool, u8, u8)> {
    let base = vol::BASE.load(core::sync::atomic::Ordering::Relaxed);
    if base == 0 {
        return None;
    }
    let v = vol::NODES.iter().map(|n| n.load(core::sync::atomic::Ordering::Relaxed)).find(|v| v & (1 << 16) != 0)?;
    let (nid, steps) = ((v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8);
    let cad = vol::CAD.load(core::sync::atomic::Ordering::Relaxed) as u8;
    let mut a = Audit::default();
    let mut rings = ring::hold(base, &mut a)?; // HDARING (B811): the device's one pair, re-attached
    let word = ((cad as u32 & 0xF) << 28) | ((nid as u32) << 20) | (0xB << 16) | (1 << 15) | (1 << 13);
    let r = rings.issue(word, &mut a)?;
    let (muted, gain) = (r & 0x80 != 0, (r & 0x7F) as u8);
    let level = if steps == 0 { 16 } else { ((gain as u32 * 16).div_ceil(steps as u32)).min(16) as u8 };
    Some((level, muted, gain, steps))
}

// ===================== KVMLAT2 (rmbp-ledger B576) — THE BRING-UP WAITS FOR THE BAR =====================
//
// Image 26's KVM boot (docs/dev/evidence/qemu-image26/serial.log): `[boot] phase=desktop … at=12737ms`, then
// `[hda] probe deferred-start at=12960ms` and the whole codec walk, then `[desktop] built at=login ok bar_ms=425`
// (12737 + 425 = 13162 ms) and `:: JOBSCAN: … bar_ms=425 … -> FAIL` (bound 200, `fs/jobs.rs`). `probe_after_root`
// runs in the usb-pump's `hda` step (NETSPLIT B852; was `net-hda`) and `desktopbuild::service` in its `desktop-app` step of the SAME loop
// (main.rs, the device-service pass), so the walk's ~200 ms sat inside the bar's first paint. The bring-up now
// waits until `desktopbuild::settled()` (the desktop built and its first paint read back), bounded by JOBSCAN's
// own fallback, `fs::jobs::BAR_WAIT_MS` after this gate first opened (the services' open): a desktop that never
// settles costs the tone that bound, never the tone. Without a desktop object (`wc` off) or without `/jobs`'s
// module (`unafs` off) nothing waits. Said once: `[hda] probe after-bar waited_ms=<n> why=<settled|timeout>`.

/// KVMLAT2 (B576): `true` while the HDA bring-up must still wait for the bar's first paint.
fn bar_holds() -> bool {
    #[cfg(all(feature = "wc", feature = "unafs"))]
    {
        use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire}};
        static T0: AtomicU64 = AtomicU64::new(0);
        static SAID: AtomicBool = AtomicBool::new(false);
        let now = crate::arch::ms().max(1);
        let t0 = match T0.compare_exchange(0, now, AcqRel, Acquire) { Ok(_) => now, Err(v) => v };
        let waited = now.saturating_sub(t0);
        let settled = crate::video::desktopbuild::settled();
        if !settled && waited < crate::fs::jobs::BAR_WAIT_MS {
            return true;
        }
        if !SAID.swap(true, AcqRel) {
            serial_println!("[hda] probe after-bar waited_ms={} why={}", waited, if settled { "settled" } else { "timeout" });
        }
        false
    }
    #[cfg(not(all(feature = "wc", feature = "unafs")))]
    {
        false
    }
}

// ===================== HDARING (rmbp-ledger B811) — THE DEVICE OWNS ITS ONE CORB/RIRB PAIR =====================
//
// Flight 37 boot 3 (docs/dev/evidence/rmbp-0915/flight37/FLIGHT37.md §7): after the first pump restart every verb
// timed out (`[hda] verb TIMEOUT word=0x008f0009 corbwp=0x0013 corbrp=0x0000 … corbctl=0x00`, 69 of them), net-hda
// overran PUMPWEDGE's 2 s, the pump was restarted again, 32 times. The measured cause: FOUR owners of the one pair —
// `probe()` (fresh buffers per call, stopped at its end), `vol::RINGS` (initialised once, never re-synced),
// `amp::svc_rings` (its own buffers, stopped after each use) and a GATESTEAL2 revenant running beside the fresh pump —
// so a CORB one owner stopped and re-pointed was trusted as running by another. Now the DEVICE owns the pair:
// [`own`] allocates it once per boot behind ONE lock, [`attach`] RE-ATTACHES to a pair running on its buffers (the
// hardware's WP/RP are the truth; an orphan answer is drained and its latch acked) and programs only a pair that is
// not running on them, and a verb's 100 ms bound (VERB_BOUND_US) latches a device stall every later verb fails fast
// on until ONE probe verb answers (at most once per RETRY_MS). [`parked`] is the hda step's half of the pump's step park (NETSPLIT B852: P_HDA, apart from `net`)
// (sched.rs `singleton_step_parked`, HDARING M3). Blueprint: audio.md BP-audio-19, cores.md BP-cores-21.

/// CHARTER: Stria — driver (HDARING, rmbp-ledger B811): the controller's ONE command/response ring pair, owned by the device for the boot.
pub mod ring {
    use super::*;
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::{AcqRel, Acquire, Relaxed, Release}};

    /// The pair. `corb == 0` until the first [`own`] allocates it; one controller per boot (`probe` claims one).
    static DEV: crate::sync::Mutex<Rings> = crate::sync::Mutex::new(Rings::EMPTY);
    /// A held pair: every `fn(.., rings: &mut Rings, ..)` takes `&mut hold` by deref.
    pub(super) type Hold = crate::sync::MutexGuard<'static, Rings>;

    /// A stalled device retries (re-program + one probe verb) at most this often.
    const RETRY_MS: u64 = 1000;
    static STALLED: AtomicBool = AtomicBool::new(false);
    static EPISODE: AtomicBool = AtomicBool::new(false);
    static STALL_T0: AtomicU64 = AtomicU64::new(0);
    static RETRY_AT: AtomicU64 = AtomicU64::new(0);
    static FAILFAST: AtomicU32 = AtomicU32::new(0);
    static REATTACH: AtomicU32 = AtomicU32::new(0);
    static DRAINED: AtomicU32 = AtomicU32::new(0);
    static DRAINED_LAST: AtomicU32 = AtomicU32::new(0);

    /// Take the device's pair, bounded by the verb bound (never an unbounded spin: a holder that does not come back —
    /// a revenant on a dead core — costs a caller 100 ms and a skip). Allocates the two buffers on the FIRST call only.
    /// Touches no register — except a POISONED take (the last holder died inside its hold): [`poisoned`] re-attaches.
    pub(super) fn own(base: u64) -> Option<Hold> {
        let start = crate::arch::now_cycles();
        let budget = cycles_us(VERB_BOUND_US);
        let mut g = loop {
            if let Some(g) = DEV.try_lock() {
                break g;
            }
            if crate::arch::now_cycles().wrapping_sub(start) >= budget {
                return None;
            }
            core::hint::spin_loop();
        };
        if g.corb == 0 {
            let corb = dma_alloc(CORB_BYTES, RING_ALIGN);
            let rirb = dma_alloc(RIRB_BYTES, RING_ALIGN);
            if corb == 0 || rirb == 0 {
                serial_println!(
                    "[hda] rings REFUSED reason=dma-alloc corb={:#x} rirb={:#x} — the controller is left reset and idle",
                    corb, rirb
                );
                return None;
            }
            g.corb = corb;
            g.rirb = rirb;
        }
        if g.base != base {
            g.base = base;
            g.corb_wp = 0;
            g.rirb_rp = 0;
        }
        if DEV.take_poison() { poisoned(&mut g); } Some(g) // NETSPLIT (B852) HDAPOISON: a holder that died inside its hold left the shadow WP/RP stale; re-attach before anyone issues
    }

    /// RE-ATTACH to the pair as the hardware holds it, or program it. Running on OUR buffers (CORBCTL.RUN,
    /// RIRBCTL.DMAEN, both lower bases ours): the shadow WP/RP are re-read from CORBWP/RIRBWP — an answer that landed
    /// after its verb's bound (a timed-out or orphaned verb) is DRAINED and counted — and RIRBSTS is acked (an unacked
    /// RINTFL with RINTCNT=1 stops the command fetch); never a program while RUN is set on our buffers. Otherwise (a
    /// reset's CRST, any `stop`, firmware state, bases elsewhere) [`Rings::program`] on the same buffers.
    pub(super) fn attach(r: &mut Rings, a: &mut Audit) -> bool {
        let b = r.base;
        let ours = r8(b, REG_CORBCTL) & CORBCTL_RUN != 0
            && r8(b, REG_RIRBCTL) & RIRBCTL_DMAEN != 0
            && r32(b, REG_CORBLBASE) == (bus_addr(r.corb) & 0xFFFF_FFFF) as u32
            && r32(b, REG_RIRBLBASE) == (bus_addr(r.rirb) & 0xFFFF_FFFF) as u32;
        if !ours {
            return r.program(a);
        }
        let hw_wp = r16(b, REG_CORBWP) & 0xFF;
        let hw_rirb = r16(b, REG_RIRBWP) & 0xFF;
        let n = hw_rirb.wrapping_sub(r.rirb_rp & 0xFF) & 0xFF;
        if n != 0 {
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            let v = unsafe { core::ptr::read_volatile((r.rirb + (hw_rirb as u64) * 8) as *const u32) };
            DRAINED.fetch_add(n as u32, Relaxed);
            DRAINED_LAST.store(v, Relaxed);
        }
        r.corb_wp = hw_wp;
        r.rirb_rp = hw_rirb;
        w8(b, REG_RIRBSTS, RIRBSTS_RINTFL | RIRBSTS_OIS);
        a.ctrl += 1;
        REATTACH.fetch_add(1, Relaxed);
        true
    }

    /// `probe()`'s bring-up, after its controller reset: a reset is a fresh start, so a latched stall is cleared, then
    /// [`attach`] (after CRST that is a program; after `amp::warm`'s no-reset path, a re-attach).
    pub(super) fn bring_up(r: &mut Rings, a: &mut Audit) -> bool {
        STALLED.store(false, Release);
        EPISODE.store(false, Release);
        attach(r, a)
    }

    /// The pair for one operation outside `probe` (`vol::apply`, `vol_readback`, `amp::svc_rings`, the step park):
    /// [`own`] + the stall gate + [`attach`]. A stalled device answers `None` at once until RETRY_MS has passed; then
    /// ONE recovery — re-program the same buffers, one probe verb — clears the stall when the codec answers.
    pub(super) fn hold(base: u64, a: &mut Audit) -> Option<Hold> {
        let mut g = own(base)?;
        if STALLED.load(Acquire) {
            let now = crate::arch::ms();
            if now < RETRY_AT.load(Relaxed) {
                FAILFAST.fetch_add(1, Relaxed);
                return None;
            }
            RETRY_AT.store(now + RETRY_MS, Relaxed);
            if !g.program(a) {
                return None;
            }
            STALLED.store(false, Release); // tentatively: the probe verb's own timeout re-latches it
            let v = g.issue(probe_word(), a)?;
            EPISODE.store(false, Release);
            serial_println!(
                "[hda] ring answered after_stall_ms={} vendor={:#010x} failfast={} reattach={} drained={} (HDARING B811)",
                now.saturating_sub(STALL_T0.load(Relaxed)), v, FAILFAST.load(Relaxed), REATTACH.load(Relaxed), DRAINED.load(Relaxed)
            );
            return Some(g);
        }
        if !attach(&mut g, a) {
            return None;
        }
        Some(g)
    }

    /// `Rings::issue`'s gate: `true` (counted) while the device's stall is latched.
    pub(super) fn failfast() -> bool {
        if STALLED.load(Acquire) {
            FAILFAST.fetch_add(1, Relaxed);
            return true;
        }
        false
    }

    /// `Rings::issue`'s timeout: latch the device's stall (said once per episode).
    pub(super) fn stall(word: u32) {
        STALLED.store(true, Release);
        if !EPISODE.swap(true, AcqRel) {
            let now = crate::arch::ms();
            STALL_T0.store(now, Relaxed);
            RETRY_AT.store(now + RETRY_MS, Relaxed);
            serial_println!(
                "[hda] ring stalled word={:#010x} bound_ms={} -> fail-fast until a probe verb answers (retry_ms={}, HDARING B811)",
                word, VERB_BOUND_US / 1000, RETRY_MS
            );
        }
    }

    /// GET_PARAMETER VENDOR_ID on the root node of the captured codec.
    pub(super) fn probe_word() -> u32 {
        let cad = vol::CAD.load(Relaxed) & 0xF;
        (cad << 28) | (VERB_GET_PARAMETER << 8) | PARAM_VENDOR_ID
    }

    /// ONE probe verb through [`hold`]; `None` = no captured controller, the pair busy, or no answer.
    fn probe_verb() -> Option<u32> {
        let base = vol::BASE.load(Relaxed);
        if base == 0 {
            return None;
        }
        let mut a = Audit::default();
        let mut g = hold(base, &mut a)?;
        g.issue(probe_word(), &mut a)
    }

    /// PUMPPARK (B839) M2 — hda's unpark probe (NETSPLIT B852: its own step): ONE probe verb ([`probe_verb`]) answered. The pump loop's gate
    /// (sched.rs `singleton_step_go`) runs it at the park's `until`.
    fn probe_answers() -> bool {
        probe_verb().is_some()
    }

    /// HDARING M3, PUMPPARK (B839) M2 — registers the hda step's probe ([`probe_answers`]) once; the pump loop parks the
    /// whole step (sched.rs `singleton_step_go`), so this only honours a park that landed between that gate and here:
    /// `true` = return now (off the pump).
    pub(super) fn parked() -> bool {
        use crate::video::lag::P_HDA;
        static REG: AtomicBool = AtomicBool::new(false);
        if !REG.swap(true, Relaxed) {
            crate::arch::sched::singleton_step_probe(P_HDA, probe_answers);
        }
        crate::arch::sched::singleton_step_parked(P_HDA).is_some()
    }

    // ── `tests gatesteal2` LEG 3 (sched.rs): the pump killed with a verb in flight inside the hda step ──────────────────
    /// 0 idle, 1 post-and-park armed, 2 the fresh instance's check armed.
    static LEG: AtomicU8 = AtomicU8::new(0);
    /// 0 none, 1 the check's verb answered, 2 it did not.
    static LEG_DONE: AtomicU8 = AtomicU8::new(0);
    static LEG_DRAINED0: AtomicU32 = AtomicU32::new(0);
    static LEG_REATTACH0: AtomicU32 = AtomicU32::new(0);
    static LEG_VENDOR: AtomicU32 = AtomicU32::new(0);

    /// The leg's park point (top of `probe_after_root`, idle = one load). Armed 1: the singleton takes the pair,
    /// POSTS GET_PARAMETER REVISION_ID and lets the pair go WITHOUT its answer (the verb in flight), then parks
    /// (`singleton_hold_in(P_HDA)`). Armed 2: the restarted pump takes the pair (a RE-ATTACH that must drain the
    /// orphan) and asks GET_PARAMETER VENDOR_ID.
    pub(super) fn leg_maybe() {
        match LEG.load(Acquire) {
            1 => {
                if !crate::arch::sched::singleton_hold_armed() || LEG.compare_exchange(1, 0, AcqRel, Relaxed).is_err() {
                    return;
                }
                {
                    let mut a = Audit::default();
                    if let Some(mut g) = hold(vol::BASE.load(Relaxed), &mut a) {
                        LEG_DRAINED0.store(DRAINED.load(Relaxed), Relaxed);
                        LEG_REATTACH0.store(REATTACH.load(Relaxed), Relaxed);
                        let cad = vol::CAD.load(Relaxed) & 0xF;
                        g.post((cad << 28) | (VERB_GET_PARAMETER << 8) | PARAM_REVISION_ID, &mut a);
                    }
                }
                crate::arch::sched::singleton_hold_in(crate::video::lag::P_HDA);
            }
            2 => {
                if LEG.compare_exchange(2, 0, AcqRel, Relaxed).is_err() {
                    return;
                }
                let r = probe_verb();
                LEG_VENDOR.store(r.unwrap_or(0), Relaxed);
                LEG_DONE.store(if r.is_some() { 1 } else { 2 }, Release);
            }
            _ => {}
        }
    }

    /// The leg runs only on a controller whose output path was captured (`vol::BASE`).
    #[cfg(feature = "wc")]
    pub fn leg_ready() -> bool {
        vol::BASE.load(Relaxed) != 0
    }
    #[cfg(feature = "wc")]
    pub fn leg_arm() {
        LEG_DONE.store(0, Release);
        LEG.store(1, Release);
    }
    #[cfg(feature = "wc")]
    pub fn leg_check_arm() {
        LEG.store(2, Release);
    }
    #[cfg(feature = "wc")]
    pub fn leg_off() {
        LEG.store(0, Release);
    }
    /// `(answered, reattach_ok, drained since the post, vendor)`: reattach_ok iff the pair re-attached and drained
    /// the orphan since the post and the VENDOR_ID answer is a plausible id that is not the drained REVISION_ID.
    #[cfg(feature = "wc")]
    pub fn leg_result() -> (bool, bool, u32, u32) {
        let done = LEG_DONE.load(Acquire);
        let v = LEG_VENDOR.load(Relaxed);
        let drained = DRAINED.load(Relaxed).wrapping_sub(LEG_DRAINED0.load(Relaxed));
        let reat = REATTACH.load(Relaxed).wrapping_sub(LEG_REATTACH0.load(Relaxed));
        let ok = done == 1 && reat >= 1 && drained >= 1 && v != 0 && v != u32::MAX && v != DRAINED_LAST.load(Relaxed);
        (done == 1, ok, drained, v)
    }

    // ── NETSPLIT (rmbp-ledger B852) HDAPOISON: `DEV`'s poison checked at the take (STACKGUARD3's `take_poison`, sdhc
    // `card_lock`'s shape). A holder force-released on its death (`release_task`) can leave a verb posted and the
    // shadow CORB WP / RIRB RP behind the hardware; the recovery is HDARING's own [`attach`] (re-read CORBWP/RIRBWP,
    // drain the orphan, ack RIRBSTS — or a program on the same buffers). A controller in reset is left to its caller's
    // reset/bring-up, which programs the pair anyway.
    fn poisoned(g: &mut Rings) {
        if g.corb == 0 || g.base == 0 {
            serial_println!("[hda] ring poisoned -> recovered=none (no pair) (NETSPLIT B852 HDAPOISON)");
            return;
        }
        if r32(g.base, REG_GCTL) & GCTL_CRST == 0 {
            serial_println!("[hda] ring poisoned -> recovered=reset (controller in reset: the caller's bring-up programs the pair) (NETSPLIT B852 HDAPOISON)");
            return;
        }
        let d0 = DRAINED.load(Relaxed);
        let mut a = Audit::default();
        let ok = attach(g, &mut a);
        serial_println!(
            "[hda] ring poisoned -> reattached ok={} drained={} stalled={} (NETSPLIT B852 HDAPOISON: DEV's last holder died inside its hold)",
            ok as u8, DRAINED.load(Relaxed).wrapping_sub(d0), STALLED.load(Acquire) as u8
        );
    }
}

// ── NETSPLIT (rmbp-ledger B852) M3: a WARM stream open re-attaches instead of re-probing ─────────────────────────────
// `play::start` (hda_play.rs, AUDIOSINK's file, untouched) sets TONE_NOW and calls `probe()`: a full probe — rings, reset,
// bring-up, walk every codec, then `run_tone` -> `play::gate` -> `stream::rearm`. The rule, decided HERE (probe's head):
// RE-ATTACH iff (1) the call is a stream open (TONE_NOW && !TONE_WALK: `tests hda` sets TONE_WALK and keeps its full
// probe, so a `tests hda` after a stream open still resets and walks — the fixture never hides a cold-walk regression);
// (2) a full probe this boot kept a walk with an output path ([`WALKED`]); (3) `amp::warm(base)` — the amp HELD on that
// controller with the link out of reset, the exact predicate under which `reset()` already skips CRST, so this never
// removes a reset the full probe would have done; (4) `ring::hold` takes the pair (re-attach or reprogram + the stall
// gate); (5) the codec answers VENDOR_ID with the kept vendor. Then `run_tone` on the kept walk (its `play::gate` resets
// and programs the stream) and `rings.stop`, as probe's end. Otherwise the full probe runs, and says why.
// LOCKS: [`WALKED`] is a LEAF — written by `walk_keep` under `ring::DEV` (inside probe), read by `start_reattach` ALONE
// (copied out and dropped before `ring::hold`). Never DEV under WALKED; nothing under WALKED but the heap.
#[cfg(feature = "hda-tone")]
static TONE_WALK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
// HDASTART (rmbp-ledger B869, MEASURE: PASS) — the NETSPLIT rule above, extended. STARTCOLD: condition (3) no longer sends
// a cold amp to the full probe — a start after the amp's hold-off runs `probe()`'s own sequence in order (`ring::own` ->
// `reset` (CRST: the amp is cold) -> the kept codec in STATESTS -> `ring::bring_up`) and then REPLAYS the kept walk: the
// walk's ONE state-changing verb (the audio function group's SET_POWER_STATE D0, `walk_codec`) and `run_tone` on the kept
// widget table (every pin / power / selector / amp / EAPD / GPIO / converter verb a stream needs is already run_tone's).
// A warm amp keeps NETSPLIT's path (`ring::hold`, no CRST, no D0). WALKSTALE: condition (5) is `walk_check` — VENDOR_ID,
// the function group's SUBSYSTEM_ID and the kept path pin's CONFIG_DEFAULT, all three against the kept walk; a codec that
// answers differently is a swapped or reset codec: the kept walk is DISCARDED (under DEV: DEV -> WALKED, the allowed
// direction) and the full probe walks (`why=walk-stale`). Readers: `tests sinkall`'s start leg (`start_counts`).
#[cfg(feature = "hda-tone")]
struct Walked {
    base: u64,
    iss: u8,
    vendor: u32,
    afg: u8,
    ssid: u32,
    walk: CodecWalk,
    ws: alloc::boxed::Box<[Widget; MAX_NODES]>,
}
#[cfg(feature = "hda-tone")]
static WALKED: crate::sync::Mutex<Option<Walked>> = crate::sync::Mutex::new(None);
#[cfg(feature = "hda-tone")]
static START_REATTACH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static START_WALK: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static START_CRST: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static START_REPLAYED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// GET_SUBSYSTEM_ID (the implementation identification, on the audio function group). [HDA-SPEC §7.3.3.30]
#[cfg(feature = "hda")]
const VERB_GET_SUBSYSTEM_ID: u32 = 0xF20;

/// probe's end (the capture line): keep the walk that found an output path, with its witnesses — the codec's VENDOR_ID,
/// the audio function group ([`afg_find`]) and its SUBSYSTEM_ID (HDASTART B869; the path pin's CONFIG_DEFAULT is the
/// kept `ws` entry). No path, no function group or a witness unanswered FORGETS any kept walk — so a walk that fails
/// after `start_reattach`'s stale discard leaves `WALKED` None: never a half-kept walk. `rings` is held (DEV -> WALKED).
#[cfg(feature = "hda-tone")]
fn walk_keep(base: u64, iss: u8, walk: Option<&CodecWalk>, ws: &[Widget; MAX_NODES], rings: &mut Rings, a: &mut Audit) {
    let kept = 'k: {
        let Some(w) = walk.filter(|w| w.path.is_some()) else { break 'k None };
        let Some(vendor) = rings.cmd(w.cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a) else { break 'k None };
        let Some(afg) = afg_find(rings, w.cad, a) else { break 'k None };
        let Some(ssid) = rings.cmd(w.cad, afg, VERB_GET_SUBSYSTEM_ID, 0, a) else { break 'k None };
        a.verbs_get += 2;
        Some((*w, vendor, afg, ssid))
    };
    let Some((w, vendor, afg, ssid)) = kept else {
        *WALKED.lock() = None;
        return;
    };
    let mut k = WALKED.lock();
    match k.as_mut() {
        Some(kept) => {
            kept.ws.copy_from_slice(&ws[..]);
            (kept.base, kept.iss, kept.vendor, kept.afg, kept.ssid, kept.walk) = (base, iss, vendor, afg, ssid, w);
        }
        None => {
            let mut b: alloc::boxed::Box<[Widget; MAX_NODES]> = alloc::boxed::Box::new([Widget::default(); MAX_NODES]);
            b.copy_from_slice(&ws[..]);
            *k = Some(Walked { base, iss, vendor, afg, ssid, walk: w, ws: b });
        }
    }
}

/// probe's head. `true` = the stream open was served by a re-attach (probe returns); `false` = run the full probe.
/// Warm amp: `ring::hold`, no CRST (NETSPLIT B852). Cold amp: `ring::own` -> `reset` (CRST) -> `ring::bring_up`, then
/// the walk's D0 replayed (HDASTART B869). Both: `walk_check`, then `run_tone` on the kept walk and `stop`.
#[cfg(feature = "hda-tone")]
fn start_reattach() -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    if !TONE_NOW.load(Relaxed) || TONE_WALK.load(Relaxed) {
        return false; // the boot probe, `tests hda`: the full probe, nothing said
    }
    let t0 = crate::arch::ms();
    let mut ws: alloc::boxed::Box<[Widget; MAX_NODES]> = alloc::boxed::Box::new([Widget::default(); MAX_NODES]);
    let kept = {
        let k = WALKED.lock();
        k.as_ref().map(|k| {
            ws.copy_from_slice(&k.ws[..]);
            (k.base, k.iss, k.vendor, k.afg, k.ssid, k.walk)
        })
    }; // WALKED dropped here, before the pair is taken
    let why = 'w: {
        let Some((base, iss, vendor, afg, ssid, walk)) = kept else { break 'w "no-walk" };
        let Some(pin) = walk.path.map(|p| p.pin) else { break 'w "no-walk" };
        let pincfg = ws[pin as usize].pincfg;
        let mut a = Audit::default();
        let crst = amp::warm(base).is_none(); // the amp dropped after its hold-off (or the link is in reset): a cold start
        let mut g = if !crst {
            let Some(g) = ring::hold(base, &mut a) else { break 'w "rings" };
            g
        } else {
            let Some(mut g) = ring::own(base) else { break 'w "rings" };
            let Some(st) = reset(base, &mut a) else { break 'w "crst" };
            if st & (1u16 << (walk.cad & 0x0F)) == 0 || !ring::bring_up(&mut g, &mut a) {
                break 'w "crst";
            }
            g
        };
        if let Err(why) = walk_check(&mut g, walk.cad, afg, pin, (vendor, ssid, pincfg), &mut a) {
            if why == "walk-stale" {
                *WALKED.lock() = None; // DEV -> WALKED (the allowed direction); the full probe re-walks and re-keeps
            }
            break 'w why;
        }
        let v0 = a.verbs_set;
        if crst && g.cmd(walk.cad, afg, VERB_SET_POWER_STATE, 0, &mut a).is_some() {
            a.verbs_set += 1; // the walk's one state-changing verb, replayed after the CRST
        }
        run_tone(base, &mut g, iss, Some(&walk), &ws, &mut a);
        g.stop(&mut a);
        let replayed = a.verbs_set.wrapping_sub(v0);
        START_REATTACH.fetch_add(1, Relaxed);
        if crst {
            START_CRST.fetch_add(1, Relaxed);
        }
        START_REPLAYED.fetch_add(replayed, Relaxed);
        serial_println!(
            "[hda] start reattach=1 walk=0 crst={} replayed={} ms={} vendor={:#010x} ssid={:#010x} pincfg={:#010x} (HDASTART B869: {} amp, the kept walk replayed, no re-walk)",
            crst as u8, replayed, crate::arch::ms().saturating_sub(t0), vendor, ssid, pincfg,
            if crst { "cold" } else { "warm" }
        );
        return true;
    };
    START_WALK.fetch_add(1, Relaxed);
    serial_println!("[hda] start reattach=0 walk=1 why={} (NETSPLIT B852 M3, HDASTART B869: the full probe runs)", why);
    false
}

/// WALKSTALE (HDASTART B869): the codec on the link is the kept walk's — VENDOR_ID (node 0), SUBSYSTEM_ID (the audio
/// function group) and the kept path pin's CONFIG_DEFAULT. `Err("codec")` = no answer; `Err("walk-stale")` = answered
/// differently (a swapped or reset codec), said once with both words.
#[cfg(feature = "hda-tone")]
fn walk_check(g: &mut Rings, cad: u8, afg: u8, pin: u8, kept: (u32, u32, u32), a: &mut Audit) -> Result<(), &'static str> {
    let Some(vendor) = g.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a) else { return Err("codec") };
    let ssid = g.cmd(cad, afg, VERB_GET_SUBSYSTEM_ID, 0, a).unwrap_or(0);
    let pincfg = g.cmd(cad, pin, VERB_GET_CONFIG_DEFAULT, 0, a).unwrap_or(0);
    a.verbs_get += 3;
    if (vendor, ssid, pincfg) == kept {
        return Ok(());
    }
    serial_println!(
        "[hda] start walk-stale vendor={:#010x}->{:#010x} ssid={:#010x}->{:#010x} pincfg={:#010x}->{:#010x} -> kept walk discarded (HDASTART B869)",
        kept.0, vendor, kept.1, ssid, kept.2, pincfg
    );
    Err("walk-stale")
}

/// The codec's audio function group, from the wire: node 0's subordinate node count, then each function group's type
/// (HDAAMP's lookup, moved out of `run_tone` by HDASTART B869 so `walk_keep` shares it). [HDA-SPEC §7.3.4.3, §7.3.4.4]
#[cfg(feature = "hda")]
fn afg_find<V: Verbs>(rings: &mut V, cad: u8, a: &mut Audit) -> Option<u8> {
    let sub = rings.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a)?;
    a.verbs_get += 1;
    let start = ((sub >> 16) & 0xFF) as u8;
    let count = (sub & 0xFF) as u8;
    for i in 0..count {
        let fg = start.wrapping_add(i);
        if let Some(t) = rings.cmd(cad, fg, VERB_GET_PARAMETER, PARAM_FUNCTION_TYPE, a) {
            a.verbs_get += 1;
            if t & 0x7F == FG_TYPE_AUDIO {
                return Some(fg);
            }
        }
    }
    None
}

/// `(re-attached stream opens, fully probed stream opens, cold re-attaches (CRST), verbs replayed)` since boot
/// (`tests sinkall`'s start leg reads the deltas; HDASTART B869 added the last two).
#[cfg(feature = "hda-tone")]
pub fn start_counts() -> (u32, u32, u32, u32) {
    use core::sync::atomic::Ordering::Relaxed;
    (START_REATTACH.load(Relaxed), START_WALK.load(Relaxed), START_CRST.load(Relaxed), START_REPLAYED.load(Relaxed))
}

// ── ZENBOOKACP (zenbook-ledger Z25, MEASURE: PASS) — the read-only codec CENSUS — TAIL-APPENDED ─────────────────────
// `probe`'s gate arm: on a POSITIVELY identified non-Apple machine (`hw::gate(Probe::Hda)` false — the Zenbook UM5606W)
// the drive path (walk_codec's D0, run_tone's pin / EAPD / the whole-set GPIO drive, all hda-tone) never runs; this
// census runs instead. Per HDA function (`audio_inventory`, subclass 03: on the Zenbook 1002:1640 HDMI and 1022:15e3,
// which hosts the ALC294; the ACP 1022:15e2 is class 0480 and only printed): `take` -> `ring::own` (the ONE pair,
// BP-audio-19) -> `census_link` (the link out of reset: GCTL.CRST raised ONLY if found 0 — a raise, never a reset pulse —
// then the 521 us discovery window; STATESTS read, never cleared) -> `ring::bring_up` -> per codec `census_codec`: GET
// verbs only (VENDOR_ID, `afg_find`, GET_SUBSYSTEM_ID, the AFG's SUBNODE_COUNT) -> `Rings::stop` -> `census_unlink`
// (CRST back to 0 iff this census raised it). `[hda] audit stage=census … verbs-set=0` is the live witness of zero codec
// writes. Linux keys its UM5606WA quirk (1043:1df3, ALC294_FIXUP_BASS_SPEAKER_15: pin 0x15's connection list -> DACs
// 0x02/0x03) on the CONTROLLER's PCI subsystem id, so the line carries `pcissid=` (config 0x2C) beside the codec's
// `subsys=`. LOCKS: `ring::DEV` per controller, nothing taken under it; vol::BASE / WALKED / play::ST untouched.

/// The codec verb door: `Rings` (the live CORB/RIRB) and the KAT's fake codec. `afg_find` is generic over it.
trait Verbs {
    fn cmd(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, a: &mut Audit) -> Option<u32>; #[cfg(feature = "hda-tone")] fn live(&self) -> bool { false } // ZENBOOKACPDEPOP (Z60): true only on the live door (`Rings`), so a KAT fake never runs the depop
}

impl Verbs for Rings { #[cfg(feature = "hda-tone")] fn live(&self) -> bool { true } // ZENBOOKACPDEPOP (Z60)
    fn cmd(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, a: &mut Audit) -> Option<u32> {
        Rings::cmd(self, cad, nid, verb, payload, a)
    }
}

/// One codec's census answers.
struct Census {
    vid: u32,
    ssid: u32,
    afg: u8,
    nodes: u32,
}

/// The census of every HDA function on the bus (`probe`'s gate-false arm). Prints `[hda] absent` with no controller.
fn census() {
    let mut a = Audit::default();
    let found = crate::drivers::pci::PciScanner::audio_inventory();
    if found.is_empty() {
        serial_println!("[hda] absent");
        return;
    }
    for (bus, slot, func, vend, devid) in found.iter().copied() {
        let Some(base) = take(bus, slot, func, vend, devid, &mut a) else { continue };
        let pss = unsafe { crate::arch::pci::read_config_32(bus, slot, func, 0x2C) };
        let Some(mut rings) = ring::own(base) else {
            serial_println!("[hda] census ctrl={:04x}:{:04x} rings busy bound_ms={} -> parked", vend, devid, VERB_BOUND_US / 1000);
            continue;
        };
        let gctl = r32(base, REG_GCTL);
        let (raised, statests) = match census_link(base, gctl, &mut a) {
            Ok(x) => x,
            Err(why) => {
                serial_println!("[hda] census ctrl={:04x}:{:04x} why={} gctl={:#010x} -> parked", vend, devid, why, r32(base, REG_GCTL));
                continue;
            }
        };
        let (codecs, n) = codecs_of(statests); let mut armed = false; // ZENBOOKACPCODEC (Z43): set when the ALC294 arm armed this controller's codec (the link then stays up)
        serial_println!(
            "[hda] census ctrl={:04x}:{:04x} bdf={}:{}.{} crst={} raised={} statests={:#06x} codecs={}",
            vend, devid, bus, slot, func, gctl & GCTL_CRST, raised as u8, statests, n
        );
        if n == 0 {
            serial_println!(
                "[hda] census ctrl={:04x}:{:04x} codecs=0 why={} -> parked",
                vend, devid, if raised { "no-codec" } else { "statests-clear" }
            );
        } else {
            if ring::bring_up(&mut rings, &mut a) {
                for &cad in &codecs[..n] {
                    match census_codec(&mut *rings, cad, &mut a) {
                        Ok(c) => { serial_println!(
                            "[hda] census codec={} vid={:04x}:{:04x} subsys={:04x}:{:04x} afg=0x{:02x} nodes={} ctrl={:04x}:{:04x} pcissid={:04x}:{:04x} -> parked",
                            cad, c.vid >> 16, c.vid & 0xFFFF, c.ssid >> 16, c.ssid & 0xFFFF, c.afg, c.nodes,
                            vend, devid, pss & 0xFFFF, pss >> 16
                        ); census_more(base, &mut *rings, cad, &c, &mut a, &mut armed); } // ZENBOOKACPCODEC (Z43): the pin configs (GET only), then on 10ec:0294 the ALC294 arm (file tail)
                        Err("silent") => serial_println!("[hda] census codec={} -> silent", cad),
                        Err(why) => serial_println!("[hda] census codec={} why={} -> parked", cad, why),
                    }
                }
            }
            rings.stop(&mut a);
        }
        alc_unlink(base, raised, armed, &mut a); // ZENBOOKACPCODEC (Z43): census_unlink unless the ALC294 arm armed (a CRST drop is a codec reset)
    }
    a.line("census"); alc_level(); // ZENBOOKACPCODEC (Z43): the volume knob on the armed path, DEV free
}

/// Does the census have to raise the link? Only a link found IN reset (GCTL.CRST = 0) [HDA-SPEC §3.3.7].
fn link_raises(gctl: u32) -> bool {
    gctl & GCTL_CRST == 0
}

/// The link out of reset, the census's way: CRST raised only when found 0 (the controller's registers are held in
/// reset until then), observed 1 within 1 ms, then the codec-discovery window (521 us, `reset`'s 600). A live link is
/// not written. Returns `(raised, STATESTS)`; STATESTS is read, never cleared.
fn census_link(base: u64, gctl: u32, a: &mut Audit) -> Result<(bool, u16), &'static str> {
    let raised = link_raises(gctl);
    if raised {
        w32(base, REG_GCTL, gctl | GCTL_CRST);
        a.ctrl += 1;
        if !wait_us(1000, || r32(base, REG_GCTL) & GCTL_CRST != 0) {
            census_unlink(base, true, a);
            return Err("crst-would-not-deassert");
        }
        delay_us(600);
    }
    Ok((raised, r16(base, REG_STATESTS)))
}

/// The controller as found: CRST back to 0 iff the census raised it.
fn census_unlink(base: u64, raised: bool, a: &mut Audit) {
    if !raised {
        return;
    }
    w32(base, REG_GCTL, r32(base, REG_GCTL) & !GCTL_CRST);
    a.ctrl += 1;
    let _ = wait_us(1000, || r32(base, REG_GCTL) & GCTL_CRST == 0);
}

/// The codec addresses a STATESTS word names.
fn codecs_of(statests: u16) -> ([u8; MAX_CODECS], usize) {
    let mut c = [0u8; MAX_CODECS];
    let mut n = 0usize;
    for i in 0..MAX_CODECS {
        if statests & (1u16 << i) != 0 {
            c[n] = i as u8;
            n += 1;
        }
    }
    (c, n)
}

/// One codec, GET verbs only: VENDOR_ID (node 0), the audio function group (`afg_find`), its SUBSYSTEM_ID and its
/// SUBNODE_COUNT. `Err("silent")` = VENDOR_ID unanswered (no further verb).
fn census_codec<V: Verbs>(v: &mut V, cad: u8, a: &mut Audit) -> Result<Census, &'static str> {
    let Some(vid) = v.cmd(cad, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID, a) else { return Err("silent") };
    a.verbs_get += 1;
    let Some(afg) = afg_find(v, cad, a) else { return Err("no-afg") };
    let Some(ssid) = v.cmd(cad, afg, VERB_GET_SUBSYSTEM_ID, 0, a) else { return Err("no-ssid") };
    a.verbs_get += 1;
    let Some(sub) = v.cmd(cad, afg, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a) else { return Err("no-nodes") };
    a.verbs_get += 1;
    Ok(Census { vid, ssid, afg, nodes: sub & 0xFF })
}

/// `tests hdacensus`'s codec: an ALC294 at address 0 behind the verb door (vid 10ec:0294, one function group at 0x01,
/// type audio, ssid 1043:1df3; widgets 0x02.. — the count 0x23 is a FIXTURE value, not a measured ALC294 count).
/// Every verb is logged; one whose id is not a GET (0xFxx) counts as a SET.
struct FakeCodec {
    silent: bool,
    verbs: u32,
    sets: u32, pinctl: u8, eapd: u8, // ZENBOOKACPCODEC (Z43): pin 0x21's stored SET_PIN_CONTROL / SET_EAPD, read back by GET
}

impl Verbs for FakeCodec {
    fn cmd(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, _a: &mut Audit) -> Option<u32> {
        self.verbs += 1;
        if verb & 0xF00 != 0xF00 {
            self.sets += 1;
        }
        if self.silent || cad != 0 {
            return None;
        }
        if nid == 0x21 && verb == 0x707 { self.pinctl = payload as u8; } if nid == 0x21 && verb == 0x70C { self.eapd = payload as u8; } // ZENBOOKACPCODEC (Z43)
        match (nid, verb, payload) {
            (0x00, VERB_GET_PARAMETER, PARAM_VENDOR_ID) => Some(0x10ec_0294),
            (0x00, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT) => Some(0x0001_0001),
            (0x01, VERB_GET_PARAMETER, PARAM_FUNCTION_TYPE) => Some(0x0000_0101),
            (0x01, VERB_GET_SUBSYSTEM_ID, 0) => Some(0x1043_1df3),
            (0x01, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT) => Some(0x0002_0023),
            // ZENBOOKACPCODEC (Z43): the walk/arm fixture, shaped on Linux's ALC294 topology (no loopback mixer: the pins
            // wire straight to DACs 0x02/0x03) — FIXTURE values, not a metal dump. Two DACs, the internal speaker 0x14 and
            // the headphone jack 0x21 (OUT, HP drive, presence detect, EAPD), both listing [0x02, 0x03].
            (0x00, VERB_GET_PARAMETER, PARAM_REVISION_ID) => Some(0x0010_0002),
            (0x02 | 0x03, VERB_GET_PARAMETER, PARAM_WIDGET_CAPS) => Some(0x0000_0405),
            (0x14 | 0x21, VERB_GET_PARAMETER, PARAM_WIDGET_CAPS) => Some(0x0040_058d),
            (0x14, VERB_GET_PARAMETER, PARAM_PIN_CAPS) => Some(0x0001_0010),
            (0x21, VERB_GET_PARAMETER, PARAM_PIN_CAPS) => Some(0x0001_001c),
            (0x14, VERB_GET_CONFIG_DEFAULT, 0) => Some(0x9017_0110),
            (0x21, VERB_GET_CONFIG_DEFAULT, 0) => Some(0x0321_1020),
            (0x14 | 0x21, VERB_GET_PARAMETER, PARAM_CONNECTION_LEN) => Some(0x0000_0002),
            (0x14 | 0x21, VERB_GET_CONNECTION_ENTRY, 0) => Some(0x0000_0302),
            (0x21, 0xF07, 0) => Some(self.pinctl as u32),
            (0x21, 0xF0C, 0) => Some(self.eapd as u32),
            (_, 0xF05, 0) => Some(0x0000_0000),
            (_, 0x705 | 0x701 | 0x707 | 0x70C, _) => Some(0),
            _ => None,
        }
    }
}

/// ZENBOOKACP (Z25): `tests hdacensus` — the census over a fake codec behind the verb door (a fake MMIO CORB/RIRB
/// would test nothing: no RAM register file advances RIRBWP). Cases: alc294 (the answers, 5 verbs, 0 sets), silent
/// (one verb, Err("silent")), statests (the codec list), plan (CRST raised only when found 0).
pub fn census_selftest() {
    let mut a = Audit::default();
    let mut f = FakeCodec { silent: false, verbs: 0, sets: 0, pinctl: 0, eapd: 0 };
    let got = census_codec(&mut f, 0, &mut a);
    let (vid, ssid, afg, nodes) = match &got {
        Ok(c) => (c.vid, c.ssid, c.afg, c.nodes),
        Err(_) => (0, 0, 0, 0),
    };
    let alc = got.is_ok() && vid == 0x10ec_0294 && ssid == 0x1043_1df3 && afg == 0x01 && nodes == 0x23 && f.verbs == 5 && f.sets == 0;
    let mut s = FakeCodec { silent: true, verbs: 0, sets: 0, pinctl: 0, eapd: 0 };
    let silent = matches!(census_codec(&mut s, 0, &mut a), Err("silent")) && s.verbs == 1 && s.sets == 0;
    let (_, n1) = codecs_of(0x0001);
    let (c5, n5) = codecs_of(0x0005);
    let (_, n0) = codecs_of(0x0000);
    let statests = n1 == 1 && n5 == 2 && c5[0] == 0 && c5[1] == 2 && n0 == 0;
    let plan = link_raises(0x0000_0100) && !link_raises(0x0000_0101);
    let cases = [("alc294", alc), ("silent", silent), ("statests", statests), ("plan", plan)];
    let mut ok = 0usize;
    let mut first: Option<&str> = None;
    for (name, r) in cases {
        serial_println!("[hda] census kat case={} {}", name, if r { "ok" } else { "FAIL" });
        if r {
            ok += 1;
        } else if first.is_none() {
            first = Some(name);
        }
    }
    match first {
        None => serial_println!(
            ":: HDACENSUS: codecs={} vid={:04x}:{:04x} subsys={:04x}:{:04x} afg=0x{:02x} nodes={} sets={} cases={}/{} -> PASS ::",
            n1, vid >> 16, vid & 0xFFFF, ssid >> 16, ssid & 0xFFFF, afg, nodes, f.sets + s.sets, ok, cases.len()
        ),
        Some(name) => serial_println!(":: HDACENSUS: codecs={} cases={}/{} -> FAIL :: case={} ::", n1, ok, cases.len(), name),
    }
    #[cfg(feature = "hda-tone")] { path_selftest(); } // ZENBOOKACPCODEC (Z43): HDAPATH rides the typed `tests hdacensus` (HDACENSUS above unchanged; HDAPATH-TYPED owed)
}

// ── ZENBOOKACPCODEC (zenbook-ledger Z43, MEASURE: PASS) — the census's pin configs and the ALC294 headphone ARM — TAIL ──
// (a) `census_pins` (cfg `hda`, GET verbs only, the census's own audit): every pin of the audio function group with its
// CONFIG_DEFAULT, `[hda] pin 0x<nid> cfg=0x<..> dev=<…>`, on every codec the census meets (q35's hda-duplex too).
// (b) THE ARM (cfg `hda-tone`, the drive knob; on 10ec:0294 only, so the q35 lane's codec is never driven): `alc_arm` =
// the ONE walker (`walk_codec`, generic over `Verbs` like `afg_find`) -> the walk's headphone pin -> the ONE path builder
// (`find_path`) -> `path_on` (D0 on the path, CONNECTION_SELECT on a non-mixer node with >1 connection — ALC294's pins
// pick their DAC themselves, Linux: `mixer_nid = 0`, no loopback mixer —, pin ctl OUT|HP, EAPD iff PINCAP_EAPD, each read
// back). NO GPIO verb (Linux's 1043:1df3 quirk ALC294_FIXUP_BASS_SPEAKER_15 chains no GPIO fixup), no COEF, no stream;
// the output amps are `vol`'s (`vol::capture` on the headphone path, `vol::apply` after the census drops DEV). The arm
// has its own audit (`stage=alc294`), so the census's `verbs-set=0` stays the census's. An armed codec keeps the link
// up (`alc_unlink`: a CRST drop is a codec reset). (c) `tests hda` on the Zenbook (TONE_NOW && TONE_WALK) re-arms and
// plays `run_tone` through the headphone path with GPIO_NONE set (run_tone's GPIO arm skips by name). A stream open
// (TONE_NOW alone) re-arms and plays: ZENBOOKACPPLAY Z47, tail. Owed: -AMPS, -COPROC, -JACK, -DEPOP (Linux's
// `alc294_hp_init` COEF depop), -BASS (pin 0x15), HDAPATH-TYPED. LOCKS: everything below runs under census's
// `ring::own` hold (probe's task; run_tone's `play::ST` under DEV as in probe); the statics are atomics.

/// The arm's level when no desktop status exists (video::status's own default, status.rs `VOL_LEVEL`).
#[cfg(not(feature = "wc"))]
const ALC_LEVEL_DEFAULT: u8 = 12;
/// Set by an arm; `alc_level` applies the volume once, after the census's per-controller loop released DEV.
static ALC_LEVEL_DUE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// ZENBOOKACPCODEC (Z43) (a): every pin's default configuration, GET verbs only. Returns the pins printed.
fn census_pins<V: Verbs>(v: &mut V, cad: u8, afg: u8, a: &mut Audit) -> u32 {
    let Some(sub) = v.cmd(cad, afg, VERB_GET_PARAMETER, PARAM_SUBNODE_COUNT, a) else { return 0 };
    a.verbs_get += 1;
    let start = ((sub >> 16) & 0xFF) as u16;
    let count = (sub & 0xFF) as u16;
    let mut pins = 0u32;
    for i in 0..count {
        let nid16 = start + i;
        if nid16 as usize >= MAX_NODES {
            break;
        }
        let nid = nid16 as u8;
        let Some(caps) = v.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_WIDGET_CAPS, a) else { continue };
        a.verbs_get += 1;
        if ((caps >> 20) & 0x0F) as u8 != WT_PIN {
            continue;
        }
        let Some(cfg) = v.cmd(cad, nid, VERB_GET_CONFIG_DEFAULT, 0, a) else { continue };
        a.verbs_get += 1;
        serial_println!("[hda] pin 0x{:02x} cfg={:#010x} dev={}", nid, cfg, pin_device_name(((cfg >> 20) & 0x0F) as u8));
        pins += 1;
    }
    pins
}

/// After one codec's census line: its pins, then (hda-tone, 10ec:0294) the ALC294 arm.
fn census_more(base: u64, rings: &mut Rings, cad: u8, c: &Census, a: &mut Audit, armed: &mut bool) {
    let _ = census_pins(rings, cad, c.afg, a);
    #[cfg(feature = "hda-tone")]
    {
        if c.vid == ALC294 {
            alc_census_arm(base, rings, cad, c.afg, armed);
        }
    }
    #[cfg(not(feature = "hda-tone"))]
    let _ = (base, armed);
}

/// The census's unlink, except for an armed codec: its state lives only while CRST=1.
fn alc_unlink(base: u64, raised: bool, armed: bool, a: &mut Audit) {
    if armed {
        if raised {
            serial_println!("[hda] alc294 link kept crst=1 raised=1 -> the codec keeps its state (a CRST drop is a codec reset)");
        }
        return;
    }
    census_unlink(base, raised, a);
}

/// The volume knob on the armed path (`vol::apply`, which takes `ring::hold` itself), once per arm.
fn alc_level() {
    if !ALC_LEVEL_DUE.swap(false, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    #[cfg(feature = "wc")]
    let (lv, muted) = crate::video::status::volume();
    #[cfg(not(feature = "wc"))]
    let (lv, muted) = (ALC_LEVEL_DEFAULT, false);
    let n = vol::apply(lv, muted);
    serial_println!("[hda] alc294 vol level={} muted={} answered={}", lv, muted as u8, n);
}

/// The codec the arm keys on: Realtek ALC294 (VENDOR_ID 10ec:0294), the Zenbook UM5606W's.
#[cfg(feature = "hda-tone")]
const ALC294: u32 = 0x10ec_0294;
/// 0 = no arm yet this boot, 1 = armed, 2 = parked or held.
#[cfg(feature = "hda-tone")]
static ALC_ARMED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// Set only around the ALC arm's `run_tone`: its GPIO arm then skips the drive (`gpio_none_say`). Never set on Cirrus.
#[cfg(feature = "hda-tone")]
static GPIO_NONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "hda-tone")]
fn gpio_none() -> bool {
    GPIO_NONE.load(core::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "hda-tone")]
fn gpio_none_say(fg: u8) {
    serial_println!("[hda] alc294 gpio-policy=none afg=0x{:02x} -> not driven (Linux 1043:1df3 chains no GPIO fixup)", fg);
}

/// One arm's answers. `eapd`: 0 = the pin is not EAPD-capable, 1 = on (read back), 2 = written and read back off.
#[cfg(feature = "hda-tone")]
struct AlcArm {
    walk: CodecWalk,
    path: Path,
    d0: bool,
    hp: bool,
    eapd: u8,
}

/// The arm over the verb door: the walk, the headphone pin, its path, the path on.
#[cfg(feature = "hda-tone")]
fn alc_arm<V: Verbs>(v: &mut V, cad: u8, afg: u8, ws: &mut [Widget; MAX_NODES], b: &mut Audit) -> Result<AlcArm, &'static str> {
    let walk = walk_codec(v, cad, ws, b).ok_or("walk")?;
    let hp = walk.hp_pin.ok_or("no-hp")?;
    let path = find_path(ws, hp).ok_or("no-path")?; alc_depop_due(v, cad, hp, b); // ZENBOOKACPDEPOP (Z60): Linux alc294_hp_init once per boot, before path_on drives the HP pin (file tail)
    let (d0, hp_on, eapd) = path_on(v, cad, afg, &path, ws, b);
    Ok(AlcArm { walk, path, d0, hp: hp_on, eapd })
}

/// The path on: the function group read back at D0 (the walk set it), every power-controlled path node set to D0 and
/// read back (bounded: 100 x 500 us), a non-mixer node with >1 connection pointed at the input the path took, a mixer's
/// input amp unmuted at 0 dB, the pin's OUT (+ HP when PINCAP_HP_DRIVE) enable, EAPD iff PINCAP_EAPD. Returns
/// `(d0, hp, eapd)`. SET_AMP_GAIN_MUTE's 4-bit verb goes through `Verbs::cmd` unchanged (`Rings::cmd` builds
/// `verb << 8 | payload`, `cmd16`'s word for a 16-bit payload). [HDA-SPEC §7.3.3.2, .7, .10, .13, .16]
#[cfg(feature = "hda-tone")]
fn path_on<V: Verbs>(v: &mut V, cad: u8, afg: u8, p: &Path, ws: &[Widget; MAX_NODES], b: &mut Audit) -> (bool, bool, u8) {
    use tone::*;
    fn d0<V: Verbs>(v: &mut V, cad: u8, nid: u8, set: bool, b: &mut Audit) -> bool {
        if set && v.cmd(cad, nid, VERB_SET_POWER_STATE, 0, b).is_some() {
            b.verbs_set += 1;
        }
        for _ in 0..100 {
            let Some(r) = v.cmd(cad, nid, tone::VERB_GET_POWER_STATE, 0, b) else { return false };
            b.verbs_get += 1;
            if (r >> 4) & 0x0F == 0 {
                return true;
            }
            delay_us(500);
        }
        false
    }
    let mut on = d0(v, cad, afg, false, b);
    for i in 0..p.len as usize {
        let nid = p.nodes[i];
        let w = ws[nid as usize];
        if w.caps & WCAP_POWER_CTL != 0 && !d0(v, cad, nid, true, b) {
            on = false;
        }
        if w.kind != WT_MIXER && w.nconns > 1 {
            if v.cmd(cad, nid, VERB_SET_CONNECTION_SELECT, p.sel[i] as u32, b).is_some() {
                b.verbs_set += 1;
            }
        }
        if w.kind == WT_MIXER && w.in_amp() {
            let caps = v.cmd(cad, nid, VERB_GET_PARAMETER, PARAM_IN_AMP_CAPS, b).unwrap_or(0);
            b.verbs_get += 1;
            if v.cmd(cad, nid, VERB_SET_AMP_GAIN_MUTE, amp_payload(false, p.sel[i], false, (caps & 0x7F) as u8), b).is_some() {
                b.verbs_set += 1;
            }
        }
    }
    let pin = p.pin;
    let pincap = ws[pin as usize].pincap;
    let mut pinctl = PINCTL_OUT_ENABLE;
    if pincap & PINCAP_HP_DRIVE != 0 {
        pinctl |= PINCTL_HP_ENABLE;
    }
    if v.cmd(cad, pin, VERB_SET_PIN_CONTROL, pinctl as u32, b).is_some() {
        b.verbs_set += 1;
    }
    let back = v.cmd(cad, pin, VERB_GET_PIN_CONTROL, 0, b).unwrap_or(0);
    b.verbs_get += 1;
    let hp = back & PINCTL_OUT_ENABLE as u32 != 0 && back & PINCTL_HP_ENABLE as u32 != 0;
    let eapd = if pincap & PINCAP_EAPD == 0 {
        0u8
    } else {
        let e0 = v.cmd(cad, pin, VERB_GET_EAPD, 0, b).unwrap_or(0) as u8;
        b.verbs_get += 1;
        if v.cmd(cad, pin, VERB_SET_EAPD, (e0 | EAPD_ENABLE) as u32, b).is_some() {
            b.verbs_set += 1;
        }
        let e1 = v.cmd(cad, pin, VERB_GET_EAPD, 0, b).unwrap_or(0) as u8;
        b.verbs_get += 1;
        if e1 & EAPD_ENABLE != 0 { 1 } else { 2 }
    };
    (on, hp, eapd)
}

/// The live arm (census, 10ec:0294): first census of the boot and every `tests hda` census arm; any other census keeps.
#[cfg(feature = "hda-tone")]
fn alc_census_arm(base: u64, rings: &mut Rings, cad: u8, afg: u8, armed: &mut bool) {
    use core::sync::atomic::Ordering::Relaxed;
    let state = ALC_ARMED.load(Relaxed);
    let due = alc_due(TONE_NOW.load(Relaxed), TONE_WALK.load(Relaxed), state); // ZENBOOKACPPLAY (Z47): keep / arm / tone / play (file tail)
    if due == AlcDue::Keep {
        *armed = state == 1;
        let open = TONE_NOW.load(Relaxed);
        serial_println!(
            "[hda] alc294 kept armed={} stream-open={} -> {}",
            (state == 1) as u8, open as u8, if open { "not played (arm held)" } else { "kept" }
        );
        return;
    }
    let mut b = Audit::default();
    let mut ws: alloc::boxed::Box<[Widget; MAX_NODES]> = alloc::boxed::Box::new([Widget::default(); MAX_NODES]);
    match alc_arm(rings, cad, afg, &mut ws, &mut b) {
        Ok(r) => {
            let ok = r.d0 && r.hp;
            serial_println!(
                "[hda] alc294 d0={} path=0x{:02x}->0x{:02x} hp={} eapd={} -> {}",
                if r.d0 { "ok" } else { "no" }, r.path.dac, r.path.pin, if r.hp { "on" } else { "off" },
                match r.eapd { 1 => "on", 2 => "off", _ => "none" },
                if ok { "armed" } else if !r.d0 { "held why=d0" } else { "held why=hp" }
            );
            if ok {
                let hp_walk = CodecWalk { path: Some(r.path), path_dev: DEV_HP_OUT, ..r.walk };
                vol::capture(base, Some(&hp_walk), &ws, rings, &mut b);
                serial_println!("[audio] sink hda alc294 path=0x{:02x}->0x{:02x} -> ready", r.path.dac, r.path.pin);
                ALC_ARMED.store(1, Relaxed);
                ALC_LEVEL_DUE.store(true, Relaxed);
                *armed = true;
                b.line("alc294");
                match due {
                    AlcDue::Tone => alc_tone(base, rings, &hp_walk, &ws, &mut b),
                    AlcDue::Play => alc_play(base, rings, &hp_walk, &ws, r.path),
                    _ => {}
                }
                return;
            }
            ALC_ARMED.store(2, Relaxed);
        }
        Err(why) => {
            ALC_ARMED.store(2, Relaxed);
            serial_println!("[hda] alc294 why={} -> parked", why);
        }
    }
    b.line("alc294");
}

/// `tests hda` on the armed headphone path: output stream 0 after the GCAP.ISS input descriptors, `run_tone` with the
/// GPIO policy `none`.
#[cfg(feature = "hda-tone")]
fn alc_tone(base: u64, rings: &mut Rings, walk: &CodecWalk, ws: &[Widget; MAX_NODES], b: &mut Audit) {
    use core::sync::atomic::Ordering::Relaxed;
    let gcap = r16(base, REG_GCAP);
    let (oss, iss) = ((gcap >> 12) & 0x0F, (gcap >> 8) & 0x0F);
    if oss == 0 {
        serial_println!("[hda] alc294 tone=refused why=no-output-streams gcap={:#06x}", gcap);
        return;
    }
    GPIO_NONE.store(true, Relaxed);
    run_tone(base, rings, iss as u8, Some(walk), ws, b);
    GPIO_NONE.store(false, Relaxed);
}

/// ZENBOOKACPCODEC (Z43): `tests hdapath` (and the tail of `tests hdacensus`) — the census's pin configs and the ALC294
/// arm over the fake codec behind the verb door. Cases: pins (2 pins, 0 sets), arm (d0, path 0x02->0x21, hp, EAPD, 6
/// sets: the AFG D0, 0x21 D0, 0x21 select, 0x02 D0, pin ctl, EAPD), silent (Err, 0 sets).
#[cfg(feature = "hda-tone")]
pub fn path_selftest() {
    let mut a = Audit::default();
    let mut f = FakeCodec { silent: false, verbs: 0, sets: 0, pinctl: 0, eapd: 0 };
    let pins = census_pins(&mut f, 0, 0x01, &mut a) == 2 && f.sets == 0;
    let mut ws: alloc::boxed::Box<[Widget; MAX_NODES]> = alloc::boxed::Box::new([Widget::default(); MAX_NODES]);
    let mut g = FakeCodec { silent: false, verbs: 0, sets: 0, pinctl: 0, eapd: 0 };
    let (d0, path) = match alc_arm(&mut g, 0, 0x01, &mut ws, &mut a) {
        Ok(r) => (r.d0, r.path.dac == 0x02 && r.path.pin == 0x21 && r.hp && r.eapd == 1),
        Err(_) => (false, false),
    };
    let arm = d0 && path && g.sets == 6;
    for w in ws.iter_mut() {
        *w = Widget::default();
    }
    let mut s = FakeCodec { silent: true, verbs: 0, sets: 0, pinctl: 0, eapd: 0 };
    let silent = alc_arm(&mut s, 0, 0x01, &mut ws, &mut a).is_err() && s.sets == 0;
    let cases = [("pins", pins), ("arm", arm), ("silent", silent)];
    let mut ok = 0usize;
    let mut first: Option<&str> = None;
    for (name, r) in cases {
        serial_println!("[hda] hdapath kat case={} {}", name, if r { "ok" } else { "FAIL" });
        if r {
            ok += 1;
        } else if first.is_none() {
            first = Some(name);
        }
    }
    match first {
        None => serial_println!(":: HDAPATH: d0=ok path=ok sets={} cases={}/{} -> PASS ::", g.sets, ok, cases.len()),
        Some(name) => serial_println!(":: HDAPATH: cases={}/{} -> FAIL :: case={} ::", ok, cases.len(), name),
    }
    alc_due_selftest(); alc_depop_selftest(); // ZENBOOKACPPLAY (Z47): its own line, outside HDAPATH's count; ZENBOOKACPDEPOP (Z60): the depop kat, its own line
}

// ── ZENBOOKACPPLAY (zenbook-ledger Z47, MEASURE: PASS) — the mixer's HDA stream on the ALC294 arm — TAIL ──
// Owner: Stria (CODEX §2), the HDA driver's one stream. Measured at 1f955b273: `play::start` (hda_play.rs) sets
// TONE_NOW + REQ_RATE and calls `probe()`, which on the Zenbook is the census; `alc_census_arm`'s kept branch returned
// before `run_tone`, so `play::gate` never took the stream (`no speaker path / stream not armed`). The stream setup is
// already ONE fn (`stream::rearm`, the tone's and `gate`'s) and the path ONE type (`Path`), so nothing is hoisted: a
// stream open (TONE_NOW alone) re-runs the arm and the same `alc_tone` -> `run_tone` dispatch `tests hda` uses, and
// `run_tone`'s `play::gate` fold takes the stream (REQ_RATE != 0). A held/parked arm keeps the kept line. Owed:
// ZENBOOK-ACP-DEPOP (Linux `alc294_hp_init` is COEF read-modify-write + a polled read + sleeps, not a pure write list),
// ZENBOOK-ACP-WARM (an open re-walks the codec), -AMPS, -COPROC, -JACK, -BASS, -CAPTURE. LOCKS: as the arm's (census's
// `ring::own` hold; `play::armed_facts` takes `play::ST` under DEV, the direction probe -> run_tone -> gate takes).

/// What a census arm call does on 10ec:0294.
#[cfg(feature = "hda-tone")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AlcDue {
    /// Already armed (or held) and nothing asked for a sound: the kept line.
    Keep,
    /// The first arm of the boot (no tone, no stream).
    Arm,
    /// `tests hda` (TONE_NOW && TONE_WALK): arm, then the tone.
    Tone,
    /// A stream open (`play::start`: TONE_NOW alone) on an armed or untried codec: arm, then `play::gate` via run_tone.
    Play,
}

/// The decision, pure: `state` is ALC_ARMED (0 untried, 1 armed, 2 parked or held).
#[cfg(feature = "hda-tone")]
fn alc_due(tone_now: bool, tone_walk: bool, state: u8) -> AlcDue {
    if tone_now && tone_walk {
        return AlcDue::Tone;
    }
    if tone_now && state != 2 {
        return AlcDue::Play;
    }
    if state == 0 { AlcDue::Arm } else { AlcDue::Keep }
}

/// A stream open on the armed headphone path: the tone's dispatch (run_tone hands the stream to `play::gate`), then
/// the one line saying whether the stream was armed, with its own audit.
#[cfg(feature = "hda-tone")]
fn alc_play(base: u64, rings: &mut Rings, walk: &CodecWalk, ws: &[Widget; MAX_NODES], path: Path) {
    let mut p = Audit::default();
    alc_tone(base, rings, walk, ws, &mut p);
    match play::armed_facts() {
        Some((rate, entries)) => serial_println!(
            "[hda] play start path=0x{:02x}->0x{:02x} fmt=48k16s2 rate={} bdl={} -> armed", path.dac, path.pin, rate, entries
        ),
        None => serial_println!("[hda] play start path=0x{:02x}->0x{:02x} -> refused why=not-armed", path.dac, path.pin),
    }
    p.line("play");
}

/// The decision's KAT (`tests hdacensus`, after HDAPATH, its own line so HDAPATH's `cases=3/3` holds).
#[cfg(feature = "hda-tone")]
fn alc_due_selftest() {
    let keep = alc_due(false, false, 1) == AlcDue::Keep && alc_due(false, false, 2) == AlcDue::Keep;
    let arm = alc_due(false, false, 0) == AlcDue::Arm;
    let tone = alc_due(true, true, 1) == AlcDue::Tone && alc_due(true, true, 2) == AlcDue::Tone;
    let play = alc_due(true, false, 1) == AlcDue::Play && alc_due(true, false, 0) == AlcDue::Play;
    let held = alc_due(true, false, 2) == AlcDue::Keep;
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    serial_println!(
        "[hda] alcplay kat keep={} arm={} tone={} play={} held={} -> {}",
        w(keep), w(arm), w(tone), w(play), w(held), w(keep && arm && tone && play && held)
    );
}

// ── ZENBOOKACPDEPOP (zenbook-ledger Z60, MEASURE: PASS) — Linux alc294_hp_init before the first HP drive — TAIL ──
// Owner: Stria (CODEX §2), the HDA driver's one codec door. Linux (sound/hda/codecs/realtek/alc269.c `alc294_hp_init`,
// run once by `alc294_init` BEFORE `alc_default_init` re-drives the pins): HP pin AMP_OUT_MUTE, 100 ms, pin ctl 0, COEF
// 0x6f &= ~0xf (depop manual), COEFEX 0x58/0x00 |= 0x8000 (depop start), poll COEFEX 0x58/0x01 bit 0x80 up to 20 x 50
// ms, COEF 0x6f = (.. & ~0xf) | 0xb (depop auto), 50 ms. COEF and COEFEX are ONE verb pair (realtek.c
// `__alc_read_coefex_idx` / `__alc_write_coefex_idx`: SET_COEF_INDEX then GET_PROC_COEF / SET_PROC_COEF on a NID);
// plain COEF is NID 0x20, COEFEX 0x58 is the hidden vendor widget 0x58. The seat: `alc_arm`, between `find_path` (the
// walk's HP pin; the walk set the AFG D0) and `path_on` (which re-drives pin ctl OUT|HP; `vol::apply` and run_tone's
// amp loop unmute the pin, path node 0) — Linux's order. Once per boot (`DEPOP_DONE`), live door only (`Verbs::live`),
// so the HDAPATH KAT's fake never sees it. Owed: ZENBOOK-ACP-RESUME (again after S3/S4), DEPOP-YIELD. LOCKS: the arm's
// (census's `ring::own` hold, probe's task); the latch is an atomic.

/// Set by the first live depop of the boot (Linux `spec->done_hp_init`), refused or not; never retried.
#[cfg(feature = "hda-tone")]
static DEPOP_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Realtek SET_COEF_INDEX / SET_PROC_COEF (4-bit verbs, 16-bit payload) and GET_PROC_COEF. [Linux hda_verbs.h]
#[cfg(feature = "hda-tone")]
const VERB_SET_COEF_INDEX: u32 = 0x500;
#[cfg(feature = "hda-tone")]
const VERB_SET_PROC_COEF: u32 = 0x400;
#[cfg(feature = "hda-tone")]
const VERB_GET_PROC_COEF: u32 = 0xC00;

/// Read Realtek coefficient `idx` behind `nid` (0x20 = COEF, 0x58 = COEFEX): SET_COEF_INDEX then GET_PROC_COEF.
#[cfg(feature = "hda-tone")]
fn coef_read<V: Verbs>(v: &mut V, cad: u8, nid: u8, idx: u32, b: &mut Audit) -> Option<u32> {
    v.cmd(cad, nid, VERB_SET_COEF_INDEX, idx & 0xFFFF, b)?;
    b.verbs_set += 1;
    let r = v.cmd(cad, nid, VERB_GET_PROC_COEF, 0, b)?;
    b.verbs_get += 1;
    Some(r & 0xFFFF)
}

/// Write Realtek coefficient `idx` behind `nid`: SET_COEF_INDEX then SET_PROC_COEF.
#[cfg(feature = "hda-tone")]
fn coef_write<V: Verbs>(v: &mut V, cad: u8, nid: u8, idx: u32, val: u32, b: &mut Audit) -> Option<()> {
    v.cmd(cad, nid, VERB_SET_COEF_INDEX, idx & 0xFFFF, b)?;
    b.verbs_set += 1;
    v.cmd(cad, nid, VERB_SET_PROC_COEF, val & 0xFFFF, b)?;
    b.verbs_set += 1;
    Some(())
}

/// One depop's answers. `step` 0 = every step answered; else the step that refused and `why`.
#[cfg(feature = "hda-tone")]
struct Depop {
    before: u32,
    after: u32,
    poll_ms: u32,
    step: u8,
    why: &'static str,
}

/// Linux `alc294_hp_init` over the verb door, steps 1..6 (see the block head). `sleep(v, ms)` is the wait: the live
/// door's `delay_us`, the KAT's log. A door that does not answer stops the sequence at that step (`timeout`: `Rings`
/// returns None only on its 100 ms verb bound); a poll still busy after 20 x 50 ms is step 5 `poll-timeout` and step 6
/// still runs, as in Linux.
#[cfg(feature = "hda-tone")]
fn alc294_depop<V: Verbs, S: FnMut(&mut V, u32)>(v: &mut V, cad: u8, hp: u8, b: &mut Audit, mut sleep: S) -> Depop {
    fn halt(mut d: Depop, n: u8) -> Depop {
        d.step = n;
        d.why = "timeout";
        d
    }
    let mut d = Depop { before: 0, after: 0, poll_ms: 0, step: 0, why: "" };
    let Some(_) = v.cmd(cad, hp, tone::VERB_SET_AMP_GAIN_MUTE, 0xb080, b) else { return halt(d, 1) }; // AMP_OUT_MUTE
    b.verbs_set += 1;
    sleep(&mut *v, 100);
    let Some(_) = v.cmd(cad, hp, tone::VERB_SET_PIN_CONTROL, 0, b) else { return halt(d, 2) };
    b.verbs_set += 1;
    let Some(c) = coef_read(v, cad, 0x20, 0x6f, b) else { return halt(d, 3) };
    d.before = c;
    let Some(()) = coef_write(v, cad, 0x20, 0x6f, c & !0x000F, b) else { return halt(d, 3) };
    let Some(x) = coef_read(v, cad, 0x58, 0x00, b) else { return halt(d, 4) };
    let Some(()) = coef_write(v, cad, 0x58, 0x00, (x & !0x8000) | 0x8000, b) else { return halt(d, 4) };
    let Some(mut p) = coef_read(v, cad, 0x58, 0x01, b) else { return halt(d, 5) };
    let mut i = 0;
    while i < 20 && p & 0x0080 != 0 {
        sleep(&mut *v, 50);
        d.poll_ms += 50;
        let Some(q) = coef_read(v, cad, 0x58, 0x01, b) else { return halt(d, 5) };
        p = q;
        i += 1;
    }
    if p & 0x0080 != 0 {
        d.step = 5;
        d.why = "poll-timeout";
    }
    let Some(y) = coef_read(v, cad, 0x20, 0x6f, b) else { return halt(d, 6) };
    d.after = (y & !0x000F) | 0x000B;
    let Some(()) = coef_write(v, cad, 0x20, 0x6f, d.after, b) else { return halt(d, 6) };
    sleep(&mut *v, 50);
    d
}

/// `alc_arm`'s hook: the first live arm of the boot runs the depop before `path_on` drives the HP pin. One line.
#[cfg(feature = "hda-tone")]
fn alc_depop_due<V: Verbs>(v: &mut V, cad: u8, hp: u8, b: &mut Audit) {
    if !v.live() || DEPOP_DONE.swap(true, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let d = alc294_depop(v, cad, hp, b, |_: &mut V, ms: u32| delay_us(ms as u64 * 1000));
    match d.step {
        0 => serial_println!("[hda] depop alc294 coef6f=0x{:04x}->0x{:04x} poll_ms={} -> ok", d.before, d.after, d.poll_ms),
        5 if d.why == "poll-timeout" => serial_println!("[hda] depop step=5 -> REFUSED why=poll-timeout({}ms)", d.poll_ms),
        n => serial_println!("[hda] depop step={} -> REFUSED why={}", n, d.why),
    }
}

/// The depop KAT's codec: logs every verb (nid, verb, payload) and every sleep (0xFF, 0, ms); keeps the coefficient
/// index per NID; answers COEF 0x20/0x6f and COEFEX 0x58/0x00 from its store and 0x58/0x01 busy (0x80) for `busy` reads.
#[cfg(feature = "hda-tone")]
struct DepopFake {
    silent: bool,
    idx20: u32,
    idx58: u32,
    c6f: u32,
    c58_0: u32,
    busy: u32,
    log: [(u8, u32, u32); 96],
    n: usize,
}

#[cfg(feature = "hda-tone")]
impl DepopFake {
    fn new(silent: bool, busy: u32) -> DepopFake {
        DepopFake { silent, idx20: 0, idx58: 0, c6f: 0x1234, c58_0: 0x0102, busy, log: [(0, 0, 0); 96], n: 0 }
    }
    fn push(&mut self, nid: u8, verb: u32, payload: u32) {
        if self.n < self.log.len() {
            self.log[self.n] = (nid, verb, payload);
        }
        self.n += 1;
    }
    fn verbs(&self) -> usize {
        self.log[..self.n.min(self.log.len())].iter().filter(|e| e.0 != 0xFF).count()
    }
}

#[cfg(feature = "hda-tone")]
impl Verbs for DepopFake {
    fn cmd(&mut self, cad: u8, nid: u8, verb: u32, payload: u32, _a: &mut Audit) -> Option<u32> {
        self.push(nid, verb, payload);
        if self.silent || cad != 0 {
            return None;
        }
        match (nid, verb) {
            (_, 0x300) | (_, 0x707) => Some(0),
            (0x20, 0x500) => { self.idx20 = payload; Some(0) }
            (0x58, 0x500) => { self.idx58 = payload; Some(0) }
            (0x20, 0xC00) if self.idx20 == 0x6f => Some(self.c6f),
            (0x20, 0x400) if self.idx20 == 0x6f => { self.c6f = payload; Some(0) }
            (0x58, 0xC00) if self.idx58 == 0x00 => Some(self.c58_0),
            (0x58, 0x400) if self.idx58 == 0x00 => { self.c58_0 = payload; Some(0) }
            (0x58, 0xC00) if self.idx58 == 0x01 => {
                if self.busy > 0 {
                    self.busy -= 1;
                    Some(0x0080)
                } else {
                    Some(0)
                }
            }
            _ => None,
        }
    }
}

/// ZENBOOKACPDEPOP (Z60): the depop KAT (`tests hdacensus`, after the alcplay kat, its own line). order: the whole verb
/// and sleep sequence; rmw: the masks on 0x6f and 0x58/0x00; poll: bounded at 20 x 50 ms and step 6 still runs; nack:
/// a silent door stops at step 1.
#[cfg(feature = "hda-tone")]
fn alc_depop_selftest() {
    const S: u8 = 0xFF;
    const EXPECT: [(u8, u32, u32); 24] = [
        (0x21, 0x300, 0xb080), (S, 0, 100), (0x21, 0x707, 0),
        (0x20, 0x500, 0x6f), (0x20, 0xC00, 0), (0x20, 0x500, 0x6f), (0x20, 0x400, 0x1230),
        (0x58, 0x500, 0x00), (0x58, 0xC00, 0), (0x58, 0x500, 0x00), (0x58, 0x400, 0x8102),
        (0x58, 0x500, 0x01), (0x58, 0xC00, 0), (S, 0, 50),
        (0x58, 0x500, 0x01), (0x58, 0xC00, 0), (S, 0, 50),
        (0x58, 0x500, 0x01), (0x58, 0xC00, 0),
        (0x20, 0x500, 0x6f), (0x20, 0xC00, 0), (0x20, 0x500, 0x6f), (0x20, 0x400, 0x123b), (S, 0, 50),
    ];
    let mut a = Audit::default();
    let mut f = DepopFake::new(false, 2);
    let d = alc294_depop(&mut f, 0, 0x21, &mut a, |f: &mut DepopFake, ms: u32| f.push(S, 0, ms));
    let order = f.n == EXPECT.len() && f.log[..EXPECT.len()] == EXPECT;
    let rmw = d.before == 0x1234 && d.after == 0x123b && f.c6f == 0x123b && f.c58_0 == 0x8102;
    let mut t = DepopFake::new(false, 99);
    let e = alc294_depop(&mut t, 0, 0x21, &mut a, |f: &mut DepopFake, ms: u32| f.push(S, 0, ms));
    let reads = t.log[..t.n.min(t.log.len())].iter().filter(|x| x.0 == 0x58 && x.1 == 0xC00).count();
    let poll = d.step == 0 && d.poll_ms == 100
        && e.step == 5 && e.why == "poll-timeout" && e.poll_ms == 1000 && reads == 22 && t.verbs() == 56 && t.c6f == 0x123b;
    let mut s = DepopFake::new(true, 0);
    let g = alc294_depop(&mut s, 0, 0x21, &mut a, |f: &mut DepopFake, ms: u32| f.push(S, 0, ms));
    let nack = g.step == 1 && g.why == "timeout" && s.n == 1;
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    serial_println!(
        "[hda] depop kat verbs={} order={} rmw={} poll={} nack={} -> {}",
        f.verbs(), w(order), w(rmw), w(poll), w(nack), w(order && rmw && poll && nack)
    );
}

// ===================== PUMPHDA (rmbp-ledger B1091) — THE STREAM START LEAVES THE HID PUMP — TAIL-APPENDED =====================
// Flight 39 boot 1 (docs/dev/evidence/rmbp-0915/flight39/FLIGHT39.md §2): the usb-pump died 42 times in 8 minutes, every
// death on its `hda` step. Measured (design /root/unaos-bench/scratch/cloud/wave36/pumphda/design.md): the step's
// `probe_after_root` -> `play::service` -> `r3_tick` ran the mixer's PENDING stream `start` (-> `probe` -> `start_reattach`)
// SYNCHRONOUSLY on the pump — 12-67 ms early, then 6.9-15.5 s (`[hda] start … ms=7733`); PUMPWEDGE's 2 s bound (right: HID
// was off) re-homed the pump; the fresh pump called `start` again beside the revenant still inside it holding `ring::DEV`
// (R3S stays PENDING until `start` returns), forever. Now `r3_tick` (its `start` line, same-line fold) asks
// [`start_off_pump`]: on the pump, the start is POSTED to ONE `hda-start` task — PRTSCROFFPUMP's post-once shape
// (video/prtscr.rs `capture_post`), SMALLFIX8's off-pump core (`xhci_worker_cpu(0)`, never the pump's), PUMPSTACK's
// `PUMP_PATH_STACK_SIZE` — which runs `r3_tick` ITSELF (the unchanged pending branch: `start`, R3S's handle filter, the
// closed-while-coming-up stop). While it runs the pump's hda step returns before `play::service` ([`start_busy`], the
// park line's fold), so the amp's idle drop, the alert and the refill never interleave with a start (the exclusion the
// pump gave when the start ran on it). Not the pump (a fixture's or the shell's `service`), or no such core: inline, as
// before. Blueprint: audio.md BP-audio-19 (e).

/// PUMPHDA — a stream start is in flight on the `hda-start` task (set by the post's CAS, cleared by the worker's exit).
#[cfg(feature = "hda-tone")]
static PH_BUSY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// PUMPHDA — the worker's tid while it runs its tick (its own `r3_tick` runs `start` inline).
#[cfg(feature = "hda-tone")]
static PH_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "hda-tone")]
static PH_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "hda-tone")]
static PH_CPU: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static PH_POSTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static PH_DONE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "hda-tone")]
static PH_INLINE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// PUMPHDA — the last posted start's wall ms (post to done, the witness's delay included).
#[cfg(feature = "hda-tone")]
static PH_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// PUMPHDA — `tests pumphda`'s one-shot delay before the worker's tick (0 = none; swapped to 0 by the worker).
#[cfg(feature = "hda-tone")]
static PH_SLOW_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "hda-tone")]
static PH_STUCK_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "hda-tone")]
static PH_INLINE_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// PUMPHDA — a worker past this is said once per post (the stream stays pending; the pump keeps HID).
#[cfg(feature = "hda-tone")]
const PH_STUCK_MS: u64 = 60_000;

/// PUMPHDA — the pump's hda step returns before `play::service` while a start runs off the pump (idle = one load).
#[cfg(feature = "hda-tone")]
fn start_busy() -> bool {
    PH_BUSY.load(core::sync::atomic::Ordering::Acquire)
}

/// PUMPHDA — no stream start without `hda-tone`: never busy.
#[cfg(not(feature = "hda-tone"))]
#[inline]
fn start_busy() -> bool {
    false
}

/// PUMPHDA — `r3_tick`'s door before its `start` (`tick` = `r3_tick`): `true` = the caller returns now (the start is the
/// `hda-start` task's), `false` = run `start` here (the worker's own tick, a caller that is not the pump, or no worker core).
#[cfg(feature = "hda-tone")]
pub(super) fn start_off_pump(tick: fn()) -> bool {
    use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
    let me = crate::arch::sched::current_id().unwrap_or(0);
    if me != 0 && me == PH_TID.load(Acquire) {
        return false;
    }
    if PH_BUSY.load(Acquire) {
        let age = crate::arch::ms().saturating_sub(PH_T0.load(Relaxed));
        if age >= PH_STUCK_MS && !PH_STUCK_SAID.swap(true, AcqRel) {
            serial_println!(
                "[hda] start on=task stuck ms={} cpu={} (PUMPHDA B1091: the stream stays pending; the pump keeps HID)",
                age, PH_CPU.load(Relaxed)
            );
        }
        return true;
    }
    if !crate::arch::sched::singleton_is_current() {
        return false;
    }
    let pump = crate::hidstall::pump_cpu();
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != pump) else {
        PH_INLINE.fetch_add(1, Relaxed);
        if !PH_INLINE_SAID.swap(true, Relaxed) {
            serial_println!("[hda] start on=pump (no worker core apart from the pump's c{}: the start stays inline as before)", pump);
        }
        return false;
    };
    if PH_BUSY.compare_exchange(false, true, AcqRel, Acquire).is_err() {
        return true;
    }
    PH_T0.store(crate::arch::ms(), Relaxed);
    PH_CPU.store(cpu as u32, Relaxed);
    PH_STUCK_SAID.store(false, Relaxed);
    PH_TID.store(0, Release);
    PH_POSTS.fetch_add(1, Relaxed);
    crate::arch::sched::spawn_stack("hda-start", start_worker, tick as usize, cpu, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::PUMP_PATH_STACK_SIZE);
    true
}

/// PUMPHDA — `hda-start`: run the posted `r3_tick` (its pending branch runs `start` here), say it, clear the busy word, exit.
#[cfg(feature = "hda-tone")]
fn start_worker(t: usize) {
    use core::sync::atomic::Ordering::{AcqRel, Relaxed, Release};
    // SAFETY: `t` is the `fn()` `start_off_pump` passed as its spawn argument, unchanged (fs/bootlog.rs `flusher`'s round trip).
    let tick: fn() = unsafe { core::mem::transmute::<usize, fn()>(t) };
    PH_TID.store(crate::arch::sched::current_id().unwrap_or(0), Release);
    let slow = PH_SLOW_MS.swap(0, AcqRel);
    if slow != 0 {
        crate::arch::sched::sleep_ms(slow);
    }
    tick();
    let ms = crate::arch::ms().saturating_sub(PH_T0.load(Relaxed));
    PH_LAST_MS.store(ms, Relaxed);
    let posts = PH_POSTS.load(Relaxed);
    PH_DONE.fetch_add(1, Relaxed);
    serial_println!(
        "[hda] start on=task cpu={} from=pump ms={} posts={} slow_ms={} (PUMPHDA B1091: the stream open left the hid pump; the pump only polls the busy word)",
        PH_CPU.load(Relaxed), ms, posts, slow
    );
    PH_TID.store(0, Release);
    PH_BUSY.store(false, Release);
}

/// PUMPHDA — `(posts, done, inline, last start's ms)` since boot (`tests pumphda` reads the deltas).
#[cfg(feature = "hda-tone")]
pub fn pumphda_counts() -> (u32, u32, u32, u64) {
    use core::sync::atomic::Ordering::Relaxed;
    (PH_POSTS.load(Relaxed), PH_DONE.load(Relaxed), PH_INLINE.load(Relaxed), PH_LAST_MS.load(Relaxed))
}

/// PUMPHDA — the next posted start waits `ms` before its tick (0 disarms).
#[cfg(feature = "hda-tone")]
fn start_slow_arm(ms: u64) {
    PH_SLOW_MS.store(ms, core::sync::atomic::Ordering::Release);
}

/// PUMPHDA — the pump's wedge deaths (PUMPWEDGE's edge, GATESTEAL2's count); None without the watch (`wc`).
#[cfg(all(feature = "hda-tone", feature = "wc"))]
fn pumphda_deaths() -> Option<u32> {
    Some(crate::sessionwedge::gatesteal2_rehome().1)
}

#[cfg(all(feature = "hda-tone", not(feature = "wc")))]
fn pumphda_deaths() -> Option<u32> {
    None
}

/// PUMPHDA — `tests pumphda`: a kernel source (`play::fixture_source`) is opened and the PUMP's hda step (never this fixture: it does not
/// call `service`) picks the mixer's HDA start up; the start is forced 2500 ms slow (past PUMPWEDGE's WEDGE_MS) by the
/// worker's one-shot delay. PASS iff the start was posted and done off the pump, took >= the delay, and no restart and no
/// wedge death landed across it.
#[cfg(feature = "hda-tone")]
pub fn pumphda_selftest() {
    const SLOW: u64 = 2_500;
    const WAIT_MS: u64 = 12_000;
    const NO_OPEN_MS: u64 = 4_000;
    if crate::arch::sched::singleton_step_parked(crate::video::lag::P_HDA).is_some() {
        serial_println!(":: PUMPHDA: -> SKIP(parked) :: (PUMPHDA B1091: the hda step is parked; nothing would pick the start up)");
        return;
    }
    // The pump picks the start up: before its first pass, or while another fixture holds it, there is nobody to (SR10668).
    #[cfg(feature = "wc")]
    {
        let t0 = crate::arch::ms();
        while crate::sessionwedge::pump_age_ms().is_none_or(|a| a >= crate::sessionwedge::WEDGE_MS) {
            if crate::arch::ms().saturating_sub(t0) > 1_000 {
                serial_println!(":: PUMPHDA: -> SKIP(pump-not-running) :: (no pass of the usb-pump in the last {} ms)", crate::sessionwedge::WEDGE_MS);
                return;
            }
            crate::arch::sched::sleep_ms(20);
        }
    }
    let (p0, d0, i0, _) = pumphda_counts();
    let o0 = crate::audio::mixer::hda_opens();
    let r0 = crate::arch::sched::singleton_restarts();
    let k0 = pumphda_deaths();
    start_slow_arm(SLOW);
    let opened_ok = play::fixture_source("player").is_ok();
    let t0 = crate::arch::ms();
    while opened_ok {
        let _ = play::fixture_feed(96_000);
        let (p, d, i, _) = pumphda_counts();
        let el = crate::arch::ms().saturating_sub(t0);
        if d != d0 || i != i0 || el > WAIT_MS {
            break;
        }
        if p == p0 && crate::audio::mixer::hda_opens() == o0 && el > NO_OPEN_MS {
            break;
        }
        crate::arch::sched::sleep_ms(20);
    }
    start_slow_arm(0);
    play::stop();
    let (p1, d1, i1, last) = pumphda_counts();
    let (posts, done, inline) = (p1.wrapping_sub(p0), d1.wrapping_sub(d0), i1.wrapping_sub(i0));
    let opened = crate::audio::mixer::hda_opens().wrapping_sub(o0);
    let restarts = crate::arch::sched::singleton_restarts().wrapping_sub(r0);
    let deaths = match (k0, pumphda_deaths()) { (Some(a), Some(b)) => Some(b.wrapping_sub(a)), _ => None };
    let start_ms = if done != 0 { last } else { 0 };
    let verdict = if !opened_ok {
        "SKIP(no-codec)"
    } else if inline != 0 {
        "SKIP(no-worker-core)"
    } else if opened == 0 && posts == 0 {
        "SKIP(sink)"
    } else if posts >= 1 && done >= 1 && start_ms >= SLOW && restarts == 0 && deaths.unwrap_or(0) == 0 {
        "PASS"
    } else {
        "FAIL"
    };
    let mut dw = alloc::string::String::new();
    match deaths { Some(n) => { let _ = core::fmt::Write::write_fmt(&mut dw, format_args!("+{}", n)); } None => dw.push('-') }
    serial_println!(
        ":: PUMPHDA: opened={} posts={} done={} inline={} start_ms={} slow_ms={} restarts=+{} deaths={} -> {} :: (PUMPHDA B1091: the stream start on its own task, the pump stamping through it)",
        opened, posts, done, inline, start_ms, SLOW, restarts, dw, verdict
    );
}
