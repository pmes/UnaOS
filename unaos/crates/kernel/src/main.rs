#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

extern crate alloc;

use core::panic::PanicInfo;
use unaos_kernel::serial_println;
use unaos_boot_info::BootInfo;

#[unsafe(no_mangle)]
#[cfg(target_arch = "x86_64")]
pub extern "sysv64" fn _start(boot_info: &'static mut BootInfo) -> ! {
    unaos_kernel::prof::note_boot_stack(); kernel_main(boot_info)
}

// UEFI aarch64 entry (default): the bootloader hands us a BootInfo with the MMU already on.
#[unsafe(no_mangle)]
#[cfg(all(target_arch = "aarch64", not(feature = "baremetal")))]
pub extern "C" fn _start(boot_info: &'static mut BootInfo) -> ! {
    // STACKGUARDPAGE (SR10306): off the firmware's stack, onto one with a guard page. `boot_info` is not on the old one.
    extern "C" fn enter(boot_info: &'static mut BootInfo) -> ! {
        kernel_main(boot_info)
    }
    let (_, _, _, top) = unaos_kernel::arch::stackguard::core_stack(0);
    unsafe { core::arch::asm!("mov sp, {top}", "mov x29, xzr", "mov x30, xzr", "b {enter}", top = in(reg) top, enter = sym enter, in("x0") boot_info, options(noreturn)) }
}

// Bare-metal aarch64 entry (`baremetal` feature): the Raspberry Pi GPU ROM loads our flat
// kernel8.img to 0x80000 and jumps to `_start` at EL2 with x0 = DTB pointer, MMU off, no stack.
// `.text.boot` is placed first by pi-baremetal.ld so `_start` is at the load address. It parks
// secondary cores (the firmware starts only core 0 at the kernel, but guard anyway), zeroes BSS,
// sets SP to the linker-reserved stack, and tail-calls `__rust_boot` with the DTB pointer.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
core::arch::global_asm!(
    r#"
    .section .text.boot, "ax", %progbits
    .globl _start
_start:
    mrs   x1, mpidr_el1
    and   x1, x1, #0xff          // Aff0 = core id (Pi 4 is a single cluster)
    cbnz  x1, .Lpark             // only core 0 proceeds
    mov   x19, x0                // save the DTB pointer across the BSS clear
    // zero BSS: [__bss_start, __bss_end)
    adrp  x0, __bss_start
    add   x0, x0, #:lo12:__bss_start
    adrp  x2, __bss_end
    add   x2, x2, #:lo12:__bss_end
.Lbss:
    cmp   x0, x2
    b.hs  .Lstack
    str   xzr, [x0], #8
    b     .Lbss
.Lstack:
    adrp  x0, __stack_top
    add   x0, x0, #:lo12:__stack_top
    mov   sp, x0
    mov   x0, x19                // DTB pointer as the first argument
    bl    __rust_boot
.Lpark:
    wfe
    b     .Lpark
"#
);

#[unsafe(no_mangle)]
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub extern "C" fn __rust_boot(dtb: u64) -> ! {
    // SP is set and BSS is zeroed (by _start). The firmware handed us off at EL2; drop the boot core
    // to EL1 (the standard OS level) BEFORE the MMU, so enable_mmu and every lock/atomic below run in
    // the EL1&0 regime on Normal-cacheable memory. Then enable the MMU, synthesize the BootInfo UEFI
    // would normally provide, and enter the shared kernel path.
    unsafe { unaos_kernel::arch::boot::drop_to_el1() };
    unsafe { unaos_kernel::arch::boot::mmu_init() };
    let boot_info = unaos_kernel::arch::boot::build_boot_info(dtb);
    kernel_main(boot_info)
}

// `bootlog` halts before the GUI, `usbdebug` loops forever before it, `baremetal` enters a
// serial-only loop (or hands the GUI to scheduled tasks) instead, and `tegra` stops at the early
// platform stop below (Jetson Orin has no GIC/timer driver yet) — all make the GUI/main-loop code
// below unreachable in those builds.
#[cfg_attr(any(feature = "bootlog", feature = "usbdebug", feature = "baremetal", feature = "tegra"), allow(unreachable_code))]
fn kernel_main(boot_info: &'static mut BootInfo) -> ! {
    // BPACE origin. The FIRST instruction of the kernel proper, before any subsystem exists, so the
    // ledger's `t=0` is as close to "the kernel got control" as this function can get. On x86 the
    // rdtsc value read here is the counter since RESET, so it is also — approximately — the cost of
    // firmware + bootloader, the one boot phase this kernel can never instrument from the inside.
    // Approximately: the TSC's zero is the last processor reset, which on a warm boot need not be
    // the moment power was applied. Read the number as an upper bound on pre-kernel time, not as a
    // measurement of firmware. Heap-free and lock-light, so it is safe this early.
    unaos_kernel::bootpace::record("entry"); #[cfg(all(target_arch = "aarch64", feature = "orinfurn"))] tegra_stk_anchor(); // ORIN-STKDEPTH — the FIRST of two SP reads whose difference is a boot-core stack DEPTH in bytes. Anchored on the same statement `bootpace` calls "the FIRST instruction of the kernel proper", which is the earliest stable point on the frame chain `kernel_main -> tegra_early_stop -> tegra_desk_furn`; the second read is beside `tegra_desk_furn`'s `[orinfurn] arm` line. See the ORIN-STKDEPTH block at this file's tail for what the number is and — at length — what it is NOT. ⚠ LINE-NEUTRAL append, and `#[cfg]`-erased on every arch and every build without `orinfurn`, so no panic `Location` moves and the knob-off image is untouched.

    // 0-WC. VPERF-WC HOIST (bootpace.md §11). Retype the framebuffer's identity-map leaves to
    //     Write-Combining BEFORE the console's first paint instead of after it.
    //
    //     `fbcon::init` ends by calling `memory::set_framebuffer_wc` — but it BEGINS with
    //     `fill_screen(BG_DEFAULT)`, a full-surface clear of every visible pixel (2880x1800x4 =
    //     20.7 MB on the bench panel) written one dword at a time. Ordered as it was, that clear
    //     paid the UNCACHEABLE rate the retype exists to escape (~160 MB/s vs ~1.47 GB/s measured,
    //     §10d), and it is the largest term inside `BPACE: heap d=253ms`. Nothing in the retype
    //     depends on fbcon: it needs only the base/length pair, which BootInfo already carries
    //     here, and it already ran at exactly this point in boot — inside a call three lines below.
    //
    //     `set_framebuffer_wc` is self-latching (`FB_WC_DONE`) and no-ops on a zero base/length, so
    //     the call left in place at the end of `fbcon::init` becomes an idempotent second call and
    //     the retype still happens exactly once. The two BPACE stamps (`fb-wc`, `fb-wc-done`) sit
    //     inside the latch and therefore MOVE with the retype — which is how the ledger says on its
    //     own wire which of the two orderings a build has.
    //
    //     Watched side effect: the `:: x86 fb-wc: retyped N leaf(s) ... ::` line is now emitted
    //     before fbcon is ready, so it reaches serial/FTDI but is no longer painted on the panel.
    //     It was never durable on glass anyway — under the old ordering the clear preceded it, and
    //     under this one the clear follows it.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::memory::set_framebuffer_wc(
        boot_info.framebuffer_addr,
        boot_info.framebuffer_size as u64,
    );

    // 0. Framebuffer log sink FIRST — mirror every serial_println! (and panics) to the screen,
    //    so boot diagnostics are visible on real hardware that has no serial port. No-op if the
    //    firmware gave us no framebuffer. The GUI repaints over it later on a successful boot.
    unaos_kernel::video::fbcon::init(
        boot_info.framebuffer_addr,
        boot_info.framebuffer_size,
        boot_info.framebuffer_info,
    );

    // 0a. WRITER-SEED (x86). `video::WRITER` and fbcon are two handles to the SAME physical
    //     framebuffer, and `WRITER` is the one every panel-geometry consumer reads (`wm`'s
    //     composite path, `cursor`, `screen`, `desktop_uefi::activate`). Until this seam existed, x86
    //     seeded it only far down `kernel_main` (step 3's `framebuffer_addr != 0` block), which is
    //     AFTER the Kepler takeover runs — so `desktop_uefi::activate` found `is_ready() == false` and
    //     declined the console window on metal (`[wc-x] activate DECLINE reason=fb-not-ready`)
    //     while fbcon was fully live on the very same surface. A `WRITER` that lies about the
    //     panel is a general defect, not a compositor one, so this is UNCONDITIONAL — not gated on
    //     `wc`. It takes the identical BootInfo triple fbcon just took, so the two handles cannot
    //     disagree by construction; `FrameBufferInfo.stride` is in PIXELS on both sides (the byte
    //     pitch fbcon witnesses is `stride * bytes_per_pixel`, derived at print time), so there is
    //     no unit conversion to get wrong. Precedent: the aarch64 tegra path already pairs
    //     `fbcon::init` with the same `WRITER.lock().init` on the same triple (JD2, below); the
    //     later step-3 seeding stays exactly as it is and is now an idempotent re-init.
    #[cfg(target_arch = "x86_64")]
    if boot_info.framebuffer_addr != 0 && boot_info.framebuffer_size != 0 {
        unaos_kernel::video::WRITER.lock().init(
            boot_info.framebuffer_addr as usize,
            boot_info.framebuffer_size,
            boot_info.framebuffer_info,
        );
        let i = boot_info.framebuffer_info;
        unaos_kernel::bootlog_println!(
            ":: video: WRITER seeded base={:08X} len={} panel={}x{} stride={}px pitch={}B bpp={} ::",
            boot_info.framebuffer_addr,
            boot_info.framebuffer_size,
            i.width,
            i.height,
            i.stride,
            i.stride * i.bytes_per_pixel,
            i.bytes_per_pixel,
        );
    }

    // 0a2. EDID-CARRY. The UEFI bootloader reads the panel's EDID (ACTIVE protocol, then
    //      DISCOVERED) to pick the display mode, and until now kept only the native width and
    //      height out of it — the pixel clock and the h/v blanking and sync numbers, which is what
    //      programming a display pipe actually needs, were read and dropped inside the bootloader.
    //      `BootInfo::edid_block` now carries the 128-byte base block, and this is where it is
    //      published (`video::edid_block()`) and witnessed.
    //
    //      UNCONDITIONAL, on both arches and every build, for the same reason the WRITER seed above
    //      is: a panel descriptor that exists only under one feature flag cannot be read from a
    //      metal capture of the build that is actually flown. It must also be able to say NO — on
    //      QEMU and on the Pi's bare-metal path there is no EDID protocol at all, and the line
    //      prints `present=0` there. Runs before `arch::memory::init` consumes `boot_info`.
    unaos_kernel::video::init_edid(
        &boot_info.edid_block,
        boot_info.edid_block_valid,
        boot_info.edid_total_len,
    );

    // 0b. Jetson Orin Nano (tegra): install the kernel's own MMU (JM3), bring up the GIC + timer on the
    //     boot core (JM4), then drop EL2 -> EL1 and run the scheduler + CAPSTONE at EL1 (JM6). The
    //     UEFI-handoff tables map RAM but NOT the Tegra peripheral MMIO (JM2 R4: the kernel faulted on its
    //     first UARTC read), so `tegra_early_stop` first calls `mmu_tegra::init` to map RAM Normal-WB + the
    //     Tegra device window Device-nGnRE — which is what lets the serial path drive UARTC — then brings
    //     up the Tegra234 GIC-600 + the generic timer (their GIC bases sit in that mapped device window)
    //     and proves the timer PPI at EL2, and finally (JM6) drops the boot core EL2 -> EL1 and runs the
    //     M4 CAPSTONE cooperatively at EL1. It diverges before the rest of `kernel_main` (heap/GUI and
    //     Orin userspace/SMP — later arcs), so everything below is unreachable on tegra (covered by the
    //     fn's `allow(unreachable_code)`). `tegra` is off in every QEMU build, so this is inert there and
    //     the regression logs are byte-identical.
    #[cfg(all(feature = "tegra", target_arch = "aarch64"))]
    tegra_early_stop(boot_info);

    // Gated on intel-ivb + x86_64 too, not just unaos_ivb: drivers::gpu does not exist on
    // aarch64 (this exact gate was dropped once before and broke the aarch64 check — keep it).
    #[cfg(all(feature = "unaos_ivb", feature = "intel-ivb", target_arch = "x86_64"))]
    if boot_info.igpu_trace_valid && boot_info.kelf.present() { // CRAWLC: the ivb tail sits after `kelf` (464..); a loader older than KELFHASH wrote it at 424, so without the loader's verdict the tail is absent
        unaos_kernel::drivers::gpu::igpu::set_boot_traces(
            boot_info.igpu_trace_0,
            boot_info.igpu_trace_1, 
            boot_info.igpu_trace_2,
            boot_info.gmux_trace_0
        );
    }

    // 1. Core Hardware Init (GDT, IDT, local APIC for x86_64, GIC for aarch64)
    unaos_kernel::init();

    // 3. Framebuffer Info Extraction
    // Extract info before memory initialization consumes the BootInfo reference
    let framebuffer_addr = boot_info.framebuffer_addr;
    let framebuffer_size = boot_info.framebuffer_size;
    let info = boot_info.framebuffer_info;

    // Extract DTB info before memory init consumes boot_info
    let dtb_addr = boot_info.dtb_addr;
    let dtb_size = boot_info.dtb_size;

    // ACPI RSDP (x86_64) before memory init consumes boot_info
    #[cfg(target_arch = "x86_64")]
    let rsdp_addr = boot_info.rsdp_addr; #[cfg(target_arch = "x86_64")] let bootclock = (boot_info.tsc_loader_entry, boot_info.tsc_loader_read, boot_info.tsc_loader_jump); #[cfg(target_arch = "x86_64")] let loader_stages = boot_info.loader_stages; #[cfg(target_arch = "x86_64")] let kelf_verdict = boot_info.kelf; #[cfg(target_arch = "x86_64")] unaos_kernel::hw::set_smbios(boot_info.smbios_ptr); // ZENBOOKSURVEY (zenbook-ledger Z1): the loader's tagged SMBIOS pointer, stored for `hw::platform` (resolved at `pci.rs init`). KELFHASH (B709): the loader's hash verdict, lifted beside the stage record (printed at `calib`, below). BOOTCLOCK (rmbp-ledger A12): the loader's three raw rdtsc stamps, lifted HERE for the reason the two extractions above state — `memory::init` at :295 consumes `boot_info`, and the witness cannot print until `apic::calibrate` has measured the TSC rate, which is ~500 lines further down. Copied as a plain `(u64,u64,u64)`, so nothing borrows the struct past this point. ⚠ LINE-NEUTRAL fold and `#[cfg]`-erased on aarch64: no source line is added ahead of any existing `panic::Location`, so the aarch64 kernel images do not move (the field does not exist on aarch64 at all — see crates/boot-info).

    // SPLASH-1 (x86 GUI builds only): paint the ray-traced prism boot splash NOW — before the
    // slow bring-up (ACPI, SMP, xHCI enumeration) — replacing the blank pre-GUI panel while boot
    // works. Allocation-free (pre-heap by design); one background fill + the traced rays, so it
    // does not slow boot measurably. fbcon's QUIET-PANEL milestone lines paint over it (they stay
    // the boot witness surface); the GUI's background paint replaces it at handoff. Never on
    // usbdebug/witness/bootlog builds — their panels carry the boot log, and the test/bench
    // batteries stay byte-identical.
    #[cfg(all(
        target_arch = "x86_64",
        any(feature = "wc", not(any(feature = "usbdebug", feature = "bootlog", feature = "witness")))
    ))]
    if framebuffer_addr != 0 {
        unaos_kernel::splash::gop_stage(framebuffer_addr as usize, framebuffer_size, info);
    }

    // EDID/mode-selection diagnostics (read before memory::init consumes boot_info); only the
    // bootlog build uses them, so gate the extraction to avoid unused-field warnings elsewhere.
    #[cfg(feature = "bootlog")]
    let (edid_native_w, edid_native_h, edid_source, mode_action) = (
        boot_info.edid_native_width,
        boot_info.edid_native_height,
        boot_info.edid_source,
        boot_info.mode_action,
    );

    // INSTALL-SELF: publish the boot volume's FAT serial into the installer's boot-device guard BEFORE
    // memory::init consumes boot_info. This is the whole handoff — the bootloader read the serial off
    // the ESP it loaded this kernel from, and from here on the installer can recognize (and refuse to
    // erase) the device the system is running from. Gated exactly like `crate::install` itself, so a
    // build without an installer is byte-identical to baseline. 0 (aarch64, or an unidentifiable boot
    // volume) disarms the guard with a witness line; it never blocks a boot.
    #[cfg(any(feature = "installdemo", feature = "install_target", feature = "piinstall"))]
    unaos_kernel::install::selfguard::set_boot_volume_serial(boot_info.boot_volume_serial);

    // BOOTROOT (orin 22, was FRGUARD/GR21): the SAME field, published a second time — into the block
    // layer. Deliberately not sharing INSTALL-SELF's copy above: that one is gated on the installer
    // features, which no bench or boot build carries, and that is exactly why its
    // `:: install: boot volume serial …` witness appears ZERO times across the 30-boot capture at
    // capture/rmbp-gr16-s73. A guard whose own input is invisible on the wire can be neither trusted
    // nor falsified, so this arm carries its own publication and its own witness.
    //
    // UN-GATED, on every target. It used to be `cfg(x86_64 + sdhcblk)` with the note "gated to the
    // builds that compile the guard, so every other target is untouched" — true while the only
    // reader was the x86 Default-write substitution guard, and FALSE the moment the datum became a
    // shared seam. That sentence is the one rmbp 16 asked be rewritten rather than left to rot, and
    // this is the rewrite.
    //
    // ⚠ WHAT IT IS NOT: it is not how `/` is chosen. BOOTROOT's root walk (`fs::bootdisk`) takes NO
    // hint from the loader — Peter, 2026-09-08: "WTF does it matter what method I choose to boot?
    // You are assuming too much." The kernel brings up every disk driver the board has, enumerates
    // every FAT volume on every source, and binds the disk carrying the file whose bytes ARE this
    // kernel's `.text` window. A serial the firmware handed over is precisely the assumption that
    // walk exists to avoid making.
    //
    // WHAT IT IS: the seam its two real consumers need — INSTALL-SELF and FRGUARD both have to know
    // which volume the loader came off so they can refuse to erase or substitute it, and rmbp asked
    // that the seam be arch-neutral rather than x86-shaped. `fat::locate_boot_volume` is its one
    // lookup. A build with no loader (Pi bare-metal `kernel8`, which synthesizes its own BootInfo)
    // publishes nothing here and roots perfectly well without it; a loader that could not identify
    // its medium publishes 0, the disarmed sentinel, and nothing about the root changes either.
    unaos_kernel::drivers::block::set_boot_volume_serial(boot_info.boot_volume_serial);

    // JC3 (virt/UEFI, GICv3 only): capture the firmware RAM-GiB map from boot_info BEFORE memory::init
    // consumes it (it takes the `&'static mut`), so the EL2->EL1 drop below can build the boot core's EL1
    // identity map. Runtime-gated on `is_v3()` so the GICv2 virt run computes nothing beyond the cheap GIC
    // check; compiled only on the `virt` build (baremetal has boot.rs; tegra keeps its EL2 regime).
    #[cfg(all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra")))]
    let jc3_ram_gib_mask = if unaos_kernel::arch::gic::is_v3() {
        unaos_kernel::arch::boot_virt::ram_gib_mask(boot_info)
    } else {
        0
    };

    // 4. Global Heap Allocation (Phase 3 Memory Translation)
    unaos_kernel::frames::stage(&*boot_info); unaos_kernel::arch::memory::init(boot_info); unaos_kernel::frames::init(); unaos_kernel::shell::callouts(); // MEMROOM: the ring KDF's frames run (or the heap K under frames-none), before the first ring-3 spawn. FRAMES (BIGWIN F1): staged before memory::init consumes boot_info, built after the heap; SAME-LINE fold
    unaos_kernel::bootlog_println!(":: KERNEL HEAP ALLOCATED ::"); unaos_kernel::census::boot_banner(); /* CENSUSBANNER (SR10260): the census banner on EVERY census build, not only a `login` one */ #[cfg(feature = "witness")] unaos_kernel::fs::bootdisk::unafsroot_selftest(); // UNAFSROOT (orin 26): HOMESOIL leg 6 on the boot path — the ONE heap-up line x86, virt and the Pi all pass through, so `test`/`test-arm` execute the root layout rule (nothing under walk_and_witness runs on a headless boot: measured `[vfs]` 0 lines on both captures). Same-line append, code before the comment; witness-free media compile none of it. The tegra path has its own heap line (tegra_early_stop) and is untouched.
    unaos_kernel::bootpace::record("heap");

    // VPERF M3 EARLY-ATTACH (bench QoL, Peter's word 2026-07-16): usbdebug builds attach the
    // fbcon cached-RAM shadow the moment the heap exists, so the ENTIRE boot log scrolls in
    // cached RAM instead of read-modify-write uncached VRAM (the pre-shadow scroll dominated
    // sitting wall-clock on the rMBP). GUI builds still never attach — the Screen back buffer
    // owns the heap budget there — and the original post-heap attach site below remains as an
    // idempotent no-op.
    #[cfg(all(target_arch = "x86_64", feature = "usbdebug"))]
    unaos_kernel::video::fbcon::attach_shadow();

    // 4a. aarch64 SMP (bare-metal Pi 4): release the 3 parked Cortex-A72 secondary cores from the
    // firmware spin-table. Each brings up its own MMU + exception vectors and (Milestone 1) reports
    // in over serial, then idles. The BSP continues below as the hardware-service core.
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    unaos_kernel::arch::smp::start_secondaries();

    // 4a'. aarch64 SMP on the QEMU `virt` GICv3 path (JC2): bring the 3 PSCI-parked secondaries online
    // via PSCI CPU_ON + per-core GICv3 bring-up, proven by cross-core SGI. Compile-gated off every Pi
    // image (baremetal implies pi), and runtime-gated on GICv3 detection so the plain GICv2 virt run
    // stays single-core (byte-identical to baseline). The APs park in WFI; there is no scheduler on the
    // virt path (it is baremetal-gated + EL1-coupled — see the JC2 brief). Uses only static state (no
    // heap). dtb_addr/dtb_size (captured above) let it confirm the PSCI conduit from the live DTB.
    //
    // Additionally gated OFF for the `tegra` build. An esp-jetson kernel is a not-baremetal build
    // whose `ID_AA64PFR0_EL1.GIC` reads v3 on Orin silicon, so without this gate the kick-off would
    // run and walk the hardcoded QEMU-`virt` `GICR_BASE` (0x080A_0000) — unmapped MMIO on Tegra234.
    // (The tegra early stop above already diverges before reaching here, but this compile-time gate
    // is the load-bearing guarantee: even if that stop later moves, the tegra image never touches the
    // virt GICR. JM3 brings up the real Orin redistributor.)
    #[cfg(all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra")))]
    if unaos_kernel::arch::gic::is_v3() {
        unaos_kernel::arch::boot_virt::build_el2_root(jc3_ram_gib_mask); // STACKGUARDPAGE (SR10306)
        unaos_kernel::arch::smp_virt::start_secondaries(dtb_addr, dtb_size);

        // ORIN-NET-1 (QEMU graceful-skip WITNESS, `UNAOS_PCIEPROBE=1`): run the SAME read-only PCIe
        // census on the virt GICv3 path so the arc has a runnable QEMU gate. The QEMU virt DTB has a
        // generic `pci-host-ecam-generic` node but NO Tegra234 root complex, so the census dumps the
        // generic controller and reports "no Tegra234 PCIe RC (graceful)" for the config gate — then
        // CAPSTONE completes below. Metal RAM map is the JC3 mask. Compiled out knob-off, so the
        // default virt regression is byte-identical to baseline. See arch_arm64.md §ORIN-NET-1.
        #[cfg(feature = "pcieprobe")]
        unaos_kernel::arch::pcie_probe::census(&unaos_kernel::arch::pcie_probe::PcieCtx {
            dtb_addr,
            dtb_size,
            ram_gib_mask: jc3_ram_gib_mask,
        });

        // ORIN-NET-2 (QEMU graceful-skip WITNESS, `UNAOS_PCIE2=1`): same read-only recon on the virt
        // GICv3 path. The GICv3 handoff leaves dtb_addr=0, so census2 hits its "no DTB handed off —
        // recon SKIPPED (graceful)" line and returns before any MMIO; CAPSTONE completes below.
        // Compiled out knob-off. See arch_arm64.md §ORIN-NET-2.
        #[cfg(feature = "pcie2")]
        unaos_kernel::arch::pcie_probe::census2(&unaos_kernel::arch::pcie_probe::PcieCtx {
            dtb_addr,
            dtb_size,
            ram_gib_mask: jc3_ram_gib_mask,
        });

        // ORIN-NET-3 (QEMU PS-widen mapping WITNESS, `UNAOS_PCIE3=1`): the metal TCR widen is only
        // programmed on the tegra boot, but the DECISION it changes — `map_mmio_window`'s reach
        // ceiling — is exercised here. The witness inverts NET-2's regression: the controller-0 ECAM
        // (~184 GiB) that NET-2 refused must now be REACHABLE, and refusal must persist above the
        // reachable range. Prints `ORIN-NET-3 PS-widen witness: PASS`. Compiled out knob-off. See
        // arch_arm64.md §ORIN-NET-3.
        #[cfg(feature = "pcie3")]
        unaos_kernel::arch::pcie_probe::ps_widen_witness();

        // ORIN-NET-4 (QEMU witness, `UNAOS_NET4=1` without `UNAOS_TEGRA=1`): QEMU virt models no
        // Tegra234 RC, so the RTL8168 driver has no device to claim. The `not(tegra)` build of
        // `net4_bringup` prints one honest line recording that the driver is compiled-present but its
        // bring-up is metal-only, and returns before any MMIO — keeping the GICv3 regression run
        // unperturbed. Compiled out knob-off. See arch_arm64.md §ORIN-NET-4.
        #[cfg(all(feature = "net4", not(feature = "tegra")))]
        unaos_kernel::arch::rtl8168_tegra::net4_bringup(dtb_addr, dtb_size, jc3_ram_gib_mask);

        // ORIN-SDMMC-1 (QEMU witness, `UNAOS_SDMMC=1` without `UNAOS_TEGRA=1`): QEMU models no Tegra234
        // SDMMC controller, so the microSD recon has nothing to census. The `not(tegra)` build of
        // `sdmmc_census` prints one honest compiled-present line and returns before any MMIO — keeping the
        // GICv3 regression run unperturbed. Compiled out knob-off. See arch_arm64.md §ORIN-SDMMC.
        #[cfg(all(feature = "sdmmc", not(feature = "tegra")))]
        unaos_kernel::arch::sdmmc_tegra::sdmmc_census(dtb_addr, dtb_size, jc3_ram_gib_mask);

        // AARCH64-VNET (QEMU witness, `UNAOS_VNET=1`): drive a `virtio-net-device` on the `virt`
        // machine's virtio-mmio bus end-to-end — the QEMU-testable proof of the aarch64 smoltcp seam
        // NET-4 built (identical ring → phy::Device → Interface → ICMP-echo shape, with REAL packets
        // over slirp). Runs HERE, at EL2 before the JC3 drop, where the heap is up and the virtio-mmio
        // window (0x0a00_0000, low-1-GiB Device map) is reachable; the bounded ICMP-ping witness
        // completes synchronously and emits a self-checking PASS/FAIL line. Needs `UNAOS_VNET=1`'s
        // `-netdev user -device virtio-net-device` QEMU args (added in arroyo behind the same knob).
        // Compiled out knob-off => the GICv3 regression run is byte-identical. See arch_arm64.md
        // §AARCH64-VNET.
        #[cfg(feature = "vnet")]
        unaos_kernel::arch::virtio_net::vnet_bringup();

        // JC3: with the JC2 SMP proof complete (the secondaries are parked at EL2 in their WFI loop), drop
        // the BOOT CORE EL2 -> EL1 and run the scheduler + full M4 CAPSTONE there — the QEMU-testable proof
        // that the scheduler and all six sync primitives run at EL1 on the GICv3 `virt` path. Sequenced
        // AFTER the SMP proof so the two never fight (the APs are parked before the BSP changes its EL);
        // only the BSP drops (the APs stay at EL2). This DIVERGES — the boot core becomes the CAPSTONE core
        // and never returns — so the GICv3 virt run ENDS here (no GUI/USB below); the GICv2 (!is_v3) run is
        // untouched and falls through to the normal boot path.
        //
        // Detach fbcon first: after the drop the boot core's EL1 map covers only RAM + the low peripheral
        // window (PL011/GIC), and the firmware framebuffer may live outside both (e.g. a high PCI BAR), so
        // a serial_println! that mirrored to it would fault at EL1. Serial itself (PL011, in the mapped
        // Device window) stays live, so the CAPSTONE log is captured regardless.
        unaos_kernel::arch::kstack::ensure(); /* STACKGUARDPAGE (SR10306): here, where all four cores are at EL2 */ unaos_kernel::video::fbcon::detach(); #[cfg(all(feature = "login", not(feature = "skip_xhci")))] virt_users_pass(dtb_addr, dtb_size); // ARMUSERS (rmbp-ledger B188) — the users service on the GICv3 virt path. This branch diverges into `run_capstone_boot_core` below, BEFORE `arch::pci::init` and the storage pass of the shared main loop that carries `users::service` (further down this fn), so until this fold `login`+`loginst` on `UNAOS_GICV3=1 ./arroyo test-arm` compiled every aarch64 fixture and ran none. Here, at EL2 with the heap up and the drop not yet taken — the VNET precedent above. See `virt_users_pass` at this file's tail. ⚠ LINE-NEUTRAL fold, CODE BEFORE COMMENT (P7).
        serial_println!(
            ":: JC3: SMP proof done; dropping the virt boot core EL2 -> EL1 for the scheduler + CAPSTONE ::"
        );
        unsafe { unaos_kernel::arch::boot_virt::drop_to_el1(jc3_ram_gib_mask) }; #[cfg(not(feature = "virt_tick"))] unaos_kernel::arch::timer::set_not_live(); // SOCKCLOSE (SR10749): as the Orin's drop: the timer is off here, and a wait that sleeps on it (a socket call's `rest`) never came back
        // Now at EL1 with the MMU live and DAIF masked. Re-seed this core's per-CPU block (now TPIDR_EL1)
        // and install the EL1 exception vectors (VBAR_EL1), then run CAPSTONE cooperatively (never returns).
        unaos_kernel::arch::percpu::init(0); #[cfg(feature = "virt_el0")] unaos_kernel::arch::sched::mark_el1_core(); // JV1 — THE EL0-EL1CORE STAMP, and without it the whole arc is inert. `spawn_user` filters placement through `EL1_CORE_MASK`, which a core writes ONLY by measuring its own `CurrentEL` in `mark_el1_core`; `boot_tegra` stamps on the JM6 drop, `boot_virt` never did, and `sched.rs`'s own comment said so ("drops to EL1 through `boot_virt` ... so it stamps nothing"). MEASURED before this line existed: `:: SCHED: EL0 placement REFUSED (spawn) 'el0-hello' req=0 — no core at EL1 is a candidate ::` with `el1cores=0x0` in the rollup, on a boot where the user window installed and the blob loaded — everything else worked and the task was simply never placed. Position is the tegra site verbatim and for the tegra reasons: AFTER `percpu::init` (the stamp needs `cpu_index`, and TPIDR_EL1 is RESET-UNKNOWN on this core until that re-seed) and ABOVE `virt_el0_start_maybe()` (an unstamped mask refuses the pinned spawn). `mark_el1_core` re-measures `CurrentEL` itself and stamps nothing if it is not EL1, so the filter fails CLOSED if this ever moves above the drop. Gated `virt_el0` and NOT unconditional: on a knob-off virt boot the stamp would flip the `[el0core] rollup` witness from `el1cores=0x0` to `0x1` with no EL0 spawn path in the build to justify it — a changed line in a run this arc must leave byte-identical. FOLDED, code-before-comment: `main.rs` panic `Location`s must not shift.
        unaos_kernel::arch::exceptions::install(); unaos_kernel::arch::stackguard::ensure(); virt_el0_start_maybe(); #[cfg(feature = "virt_tick")] unaos_kernel::arch::timer::virt_tick_start(); // VIRTPREEMPT (orin 17) — the EL1 PERIODIC TICK, folded onto this line for the same `panic::Location` reason as its neighbours, and LAST on it on purpose: `virt_tick_start` ends by unmasking IRQ permanently, so every statement before it (the vector install, the user-window install, the EL0 spawns) is staged with IRQs still masked and the first tick cannot land inside `mmu_tegra_el0::install()`. It must be AFTER `exceptions::install()` (VBAR_EL1 has to point at the real table before an IRQ is taken at EL1) and AFTER `boot_virt::drop_to_el1`, whose `msr cntp_ctl_el0, xzr` this deliberately does NOT remove — the drop still disarms and this re-arms from EL1, exactly the JM6/ORIN-BSPTICK pairing, which the same drop's CNTHCTL_EL2.EL1PCTEN|EL1PCEN makes legal. `boot_virt.rs` is unchanged by this arc. See timer.rs tail §VIRTPREEMPT. JV1 — EL0 ON VIRT, staged HERE and nowhere else. It must be AFTER `exceptions::install()`, which is what puts the real `VBAR_EL1` in place for the `SVC` the EL0 task takes, and AFTER `boot_virt::drop_to_el1`, because `mmu_tegra_el0::install()` hangs its user window off the LIVE `TTBR0_EL1` and that root is not the EL1 one until the drop. It must be BEFORE `run_capstone_boot_core`, which never returns. Pre-staging onto the queue is the SUPPORTED shape, not a workaround: `capstone_queue_pre_staged` exists precisely so the two priority witnesses (which DRAIN the queue) stand down when tasks are already staged, so the EL0 task cannot be eaten before CAPSTONE runs. FOLDED onto this line, and code-before-comment, for the `panic::Location` reason this file's other tail-defined knobs cite — a source line added here shifts every later Location in `main.rs` and moves the knob-off `kernel8.img` hash.
        unaos_kernel::arch::sched::run_capstone_boot_core(0);
    }

    // 4b. aarch64 scheduler (M3a): a cooperative round-robin smoke test on the boot core — spawn a
    // few kernel threads that yield to each other and exit, proving the context switch + run queue.
    // No interrupts required, so it runs in QEMU too. Runs BEFORE preemption is on (stays cooperative).
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    unaos_kernel::arch::sched::demo_cooperative();

    // 4c. aarch64 scheduler (M3b): turn on preemption and put a workload on the secondary cores.
    // On metal each AP's tasks are timer-preempted (they interleave); in QEMU there is no Group-1
    // delivery, so the APs run their tasks to completion sequentially. The BSP is never scheduled —
    // it continues below as the GUI/hardware-service core.
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    {
        let online = unaos_kernel::arch::smp::online_secondaries();

        // INROUTE: the router selftest runs HERE — before `start_aps`, and therefore before the first user
        // slot in this boot exists. Its correctness depends on OWNING the global input focus and
        // `pal::EVENT_QUEUE` for the length of the test, and this is the only point in the boot where that
        // ownership is structural rather than hoped for. See `input_router_selftest` for the race this
        // placement closes.
        input_router_selftest();
        // SERIAL-FOCUS: the source-split fixture, immediately after the router selftest and for the
        // same structural reason — it fakes GUI focus onto an ASID and must be the only owner of the
        // global focus while it measures. It runs SECOND because `input_router_selftest` asserts a
        // `GUI_SENT` delta of its own, and this one must not perturb that window.
        #[cfg(feature = "witness")]
        serial_focus_selftest();

        if !online.is_empty() {
            unaos_kernel::video::fbcon::glass_arm(); // GLASSTASK (SR10335): no task draws what it prints
        }
        unaos_kernel::arch::sched::start_aps(&online);
        if !online.is_empty() {
            unaos_kernel::video::fbcon::glass_start(unaos_kernel::arch::sched::CPU_AUTO);
        }

        // U11-M2b (U11-REAP ORDERING FIX): the deferred-free REAPER is spawned HERE — the first point in
        // the boot where a scheduled core exists — and NOT down in the panel-service block it used to live
        // in. Its own doc comment states the invariant it depends on ("Spawned at BOOT ... so it already
        // exists before any orphan is queued"), and the old site did not honour it: the panel block runs
        // AFTER `rast_demo_maybe()`, while the whole EL0 fixture cascade — U11-reap included — is
        // already running on the APs. A teardown-orphaned chain queued by that fixture therefore waited on
        // a service that did not exist yet, and U11-reap's bounded CHECKPOINT-3 poll passed only when the
        // raster demo happened to finish inside it: 4.5 s of demo (PASS, by half a second) vs 9.5 s with
        // `UNAOS_PIDESK=1 UNAOS_PIRAST=1` (deterministic FAIL, the chain freed 300+ lines after the
        // verdict). Availability of a kernel service must not be a function of demo/panel composition.
        // Placement is unchanged (`spawn_auto`, load-balanced, SCHED-3b); only ONLINE_MASK's AP set is
        // registered at this point, so the reaper can never be placed on the not-yet-scheduling BSP. It
        // blocks on `REAPER_SEM` until something is queued, so an early spawn costs an idle task and no
        // duty cycle. Unconditional (no framebuffer gate): a panel-less boot has teardown orphans too.
        unaos_kernel::arch::sched::spawn_stack(
            "orphan-reaper",
            unaos_kernel::arch::syscall::orphan_reaper,
            0, unaos_kernel::arch::sched::CPU_AUTO, unaos_kernel::arch::sched::DEEP_STACK_SIZE,
        );

        // M6g Part B: probe the microSD (EMMC2 first, legacy SDHCI fallback) and register it as the block
        // backend. Synchronous, on the BSP, BEFORE the M6b demo — single-threaded mailbox use (the boot
        // framebuffer call is long done) and deterministic serial placement: its two lines land early,
        // before the demo lines. The M6g loader (spawned below) later reads the FAT volume off this card.
        #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
        unaos_kernel::drivers::emmc2::probe();

        // ONECARD-PI: name the ONE medium this system runs from, immediately after the backend that
        // serves it is registered — the card's geometry, its FAT program volume, its native volume's
        // extent, and the USB census. Unconditional (not behind `witness`): the claim "UnaOS boots
        // and runs from a single card" is a property of a DEFAULT boot, so a default boot is exactly
        // the capture that has to carry its evidence. One line, reads only. See the function doc for
        // why the audit produced a witness rather than a fix.
        #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
        unaos_kernel::drivers::emmc2::onecard_witness();

        // PI-SHELL-LS (witness battery): prove the Pi shell's `ls` lists the native unafs volume — the
        // same store PI-NET-15 serves at `/fs/`. The verb is panel-only on the bench, so this exercises
        // the exact `pi_ls_collect` listing headlessly and emits the `:: ls1: /: ... ::` witness a
        // `UNAOS_PI=1 ./arroyo kernel8-test` capture can verify. Quiet default boots compile none of it.
        #[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
        unaos_kernel::shell::pi_ls_witness();

        // MIDDEN-M1 (witness battery): the shell's interpreter is now `unaos/libs/sys/midden_core`,
        // shared with the Ring 3 `midden` handler. The live `:: [midden] ... ::` line needs a
        // keystroke and the headless gates type nothing, so this drives the SAME `plan()` the
        // prompt drives — core-answer, host-routing, `.elf`-elided resolution, and verb-beats-
        // program precedence — over a synthetic volume, in the uniform `:: TSTE: ... ::` shape.
        // Arch-neutral by construction (the core carries no `cfg`), so the identical four lines
        // land on the x86 battery below.
        #[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
        unaos_kernel::shell::midden_witness();

        // INSTALL-PI: the installer engine's first LIVE end-to-end execution — GPT → FAT32 → payload copy
        // → sha extent-verify onto the emmc2 microSD just censused above. Three-gate escalation (census /
        // scratch-ladder / destructive-confirm), all `piinstall*`-gated, so a default build compiles NONE
        // of this and this call site vanishes. In QEMU `raspi4b` the SD slot carries a DEDICATED BLANK
        // scratch image (the `./arroyo kernel8-install` witness), never the battery fixture.
        #[cfg(feature = "piinstall")]
        unaos_kernel::install::pi::run();

        // PIUSB-33: the SPLIT USB bring-up. The RC + xHCI HARDWARE bring-up (brcmstb RC reset/PERST/CNR
        // settle → controller halted-but-decoding + ports powered) already ran EARLY, inside
        // `piusb::bringup` in build_boot_info — the P38-proven single-threaded pre-V3D/pre-GENET/pre-panel
        // context. Metal P39/P40/P41 proved the first RC APB read HARD-STALLS on ANY core in the deferred
        // post-panel context; P43 exonerated firmware power/clock; so the RC read must live in the early
        // context. `piusb::bringup_task(0)` now runs the DEFERRED half ONLY: the heap-backed DMA-side walk
        // (`enumerate` — rings/interrupter, RS=1, port/HID/storage enumeration), which touches the xHCI BAR
        // MMIO (not the stalling RC APB) and needs the heap. It runs on the BSP AFTER the GUI/input/render
        // tasks are spawned (see the call just before the BSP idles), so the panel is live while it walks.
        // HERE we handle only the no-AP / serial-only fallback that never spawns those GUI tasks: enumerate
        // synchronously before the shared BSP loop below polls the controller. QEMU raspi4b census-skips.
        #[cfg(feature = "piusb")]
        if online.is_empty() {
            unaos_kernel::arch::piusb::bringup_task(0);
        }

        // PI-GENET: the BCM2711 on-board Gigabit Ethernet (GENET v5) + smoltcp bind — the Pi's FIRST
        // network path. DTB-resolves the register base, poison-honest probes SYS_REV_CTRL to classify
        // whether this build models GENET (QEMU raspi4b MAY), brings up UMAC + PHY + TDMA/RDMA rings,
        // and binds a smoltcp Device + DHCP/ping. Post-heap on the BSP (rings need the heap). Graceful
        // skip on an absent decode. Default OFF => this call + the module vanish (byte-identical).
        #[cfg(feature = "genet")]
        unaos_kernel::arch::genet::genet_bringup(dtb_addr, dtb_size);

        // M6b: EL0 fault isolation + per-page user permissions. Four EL0 programs on one AP (never
        // the unscheduled BSP): hello (must still work — the code page is user-RX), then three that
        // each provoke a specific fault the kernel must answer by KILLING THE TASK, not halting —
        // a write to kernel RAM, a write to the now-read-only code page, a jump into the UXN stack
        // page. A verdict task on a DIFFERENT core (a wedged demo core must still produce a FAIL
        // line — the guarantee needs >= 2 online APs; the spawn log below discloses the cores, so
        // a degraded single-AP boot is visible) demands the exact outcome split. Flow: copy the blob (code page still RW) -> warm
        // the demo core's TLB with the OLD mapping (so a broken broadcast TLBI is deterministically
        // visible on metal instead of silently passing) -> protect (the kernel's first live
        // page-table update + TLBI) -> spawn. All synchronous exceptions: fully QEMU-verifiable.
        //
        // DEFAULT-QUIET: the whole M6b/M6e/M6d/M6f/M6g + U4/U5/U6/U6b/U7 EL0 fixture flow (U7 in turn
        // cascades U9/U10/U10c/U10d/U11/U11-defer/U11-reap + the K*/F2/F3/BANDY/unafs selftests) re-proves
        // long-metal-confirmed facts on every kernel8 boot — behind the `witness` battery knob. The APs
        // (start_aps above) + the boot-honesty CAPSTONE workload + emmc2 probe stay unconditional, so a
        // quiet default boot reaches the shell with CAPSTONE + device lines only.
        #[cfg(feature = "witness")]
        if let Some(&cpu) = online.first() {
            let demo = unaos_kernel::arch::syscall::setup();
            unaos_kernel::arch::sched::spawn(
                "tlb-warm",
                unaos_kernel::arch::syscall::tlb_warm,
                0,
                cpu,
            );
            // Bounded BSP wait for the warm-up (~500 ms; QEMU: microseconds). Proceed on timeout —
            // the demo still runs; only the deterministic TLBI detection is degraded.
            let t0 = unaos_kernel::arch::timer::cntpct();
            let budget = unaos_kernel::arch::timer::cntfrq() / 2;
            while !unaos_kernel::arch::syscall::TLB_WARMED
                .load(core::sync::atomic::Ordering::Acquire)
                && unaos_kernel::arch::timer::cntpct().wrapping_sub(t0) < budget
            {
                core::hint::spin_loop();
            }
            unaos_kernel::arch::syscall::protect();
            unaos_kernel::arch::sched::spawn_user("el0-hello", demo.hello, demo.sp, cpu);
            unaos_kernel::arch::sched::spawn_user("el0-wild-write", demo.wild_write, demo.sp, cpu);
            unaos_kernel::arch::sched::spawn_user("el0-code-write", demo.code_write, demo.sp, cpu);
            unaos_kernel::arch::sched::spawn_user("el0-stack-exec", demo.stack_exec, demo.sp, cpu);
            let vcpu = online.get(1).copied().unwrap_or(cpu);
            unaos_kernel::arch::sched::spawn(
                "m6b-verdict",
                unaos_kernel::arch::syscall::verdict,
                0,
                vcpu,
            );
            serial_println!(
                ":: M6b: EL0 fault-isolation demo — 4 programs on core {}, verdict on core {} ::",
                cpu,
                vcpu
            );

            // M6e: preemptible EL0. `spawn_user` now starts the task with IRQ UNMASKED (SPSR 0x240)
            // and `__vec_irq` banks SP_EL0, so the generic timer can preempt a running EL0 task. The
            // spinner is a long, register-only, syscall-free user loop on the demo core; on metal the
            // timer preempts it mid-loop — it interleaves with the co-located capstone/kernel tasks
            // and `aarch64_irq_handler` counts each EL0 IRQ; the m6e-verdict on the sibling core
            // reports the count. Metal-only: QEMU raspi4b delivers no Group-1 timer IRQ, so the
            // spinner runs its bounded loop uninterrupted there (count stays 0), never hanging the
            // regression. The verdict shares `vcpu` with the M6b verdict / capstone workers and polls
            // via `yield_now`.
            serial_println!(":: M6e: EL0 preemptible (SP_EL0 banked; spawn_user I-unmasked) ::");
            unaos_kernel::arch::sched::spawn_user("el0-spin", demo.spin, demo.sp, cpu);
            unaos_kernel::arch::sched::spawn(
                "m6e-verdict",
                unaos_kernel::arch::syscall::m6e_verdict,
                0,
                vcpu,
            );

            // M6d: per-task address spaces (ASIDs) + per-task user stacks. Allocate four PRIVATE
            // address-space slots (own translation-table branch + own 16 KiB backing at the SAME VAs,
            // ASID-tagged) and drop four user tasks onto them via `spawn_user_slot`: two read distinct
            // slot-private sentinels at the identical VA (same-VA isolation), one WRITES and reads back
            // its own stack (the capability this arc unlocks — impossible on the shared window), one
            // spins-then-reads through SP (SP_EL0 fidelity across preemption on metal). Unlike M6b/M6e,
            // isolation is visible WITHOUT interrupts, so the same-VA/stack lines are fully QEMU-provable;
            // a deterministic kernel-side nG probe (folded into the same-VA PASS) is the metal detector.
            // The verdict shares `vcpu` with the M6b/M6e verdicts.
            if let Some(m6d) = unaos_kernel::arch::syscall::m6d_setup() {
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-samevaA", m6d.same_va, m6d.sp, m6d.ttbr0_a, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-samevaB", m6d.same_va, m6d.sp, m6d.ttbr0_b, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-stackwrite", m6d.stack_write, m6d.sp, m6d.ttbr0_stack, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-spsentinel", m6d.sp_sentinel, m6d.sp, m6d.ttbr0_sp, cpu,
                );
                unaos_kernel::arch::sched::spawn(
                    "m6d-verdict",
                    unaos_kernel::arch::syscall::m6d_verdict,
                    0,
                    vcpu,
                );
            } else {
                serial_println!(":: M6d: slot allocation failed — per-task address-space demo SKIPPED ::");
            }

            // M6f: validated user pointers (copy_from_user/copy_to_user) + a wider syscall surface
            // (YIELD/SLEEP_MS/GETPID/GETINFO). Four user fixtures on PRIVATE slots (the getinfo fixture
            // writes its stack via copy_to_user, forbidden on the shared window): a well-behaved getinfo
            // round-trip (copy_to_user then read-back matches SYS_GETPID), a hostile-pointer fixture whose
            // four bad pointers must each ERROR-RETURN -EFAULT (never a kill), and a yield/sleep pair that
            // cooperatively interleaves on `cpu` (the two must share a core to interleave under QEMU, which
            // has no preemption). Verdict on the sibling `vcpu`. M6d holds 4 slots, M6f takes the other 4 —
            // exactly the 8-slot cap. Essentially QEMU-provable (validation + copies under ASIDs the metal
            // already proved); the per-task preempt counter goes > 0 on metal (rides along with M6g).
            if let Some(m6f) = unaos_kernel::arch::syscall::m6f_setup() {
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-getinfo", m6f.getinfo, m6f.sp, m6f.ttbr0_getinfo, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-hostile", m6f.hostile, m6f.sp, m6f.ttbr0_hostile, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-yield", m6f.yield_prog, m6f.sp, m6f.ttbr0_yield, cpu,
                );
                unaos_kernel::arch::sched::spawn_user_slot(
                    "el0-sleep", m6f.sleep_prog, m6f.sp, m6f.ttbr0_sleep, cpu,
                );
                unaos_kernel::arch::sched::spawn(
                    "m6f-verdict",
                    unaos_kernel::arch::syscall::m6f_verdict,
                    0,
                    vcpu,
                );
            } else {
                serial_println!(":: M6f: slot allocation failed — validated-user-pointer demo SKIPPED ::");
            }

            // M6g: load a program FROM STORAGE and run it at EL0 — the Pi twin of x86 U2. A kernel task
            // on `vcpu` (a scheduled sibling of the demo core): it waits for the M6f verdict, mounts the
            // FAT volume off the SD card the Part-B probe registered, reads HELLO.BIN (the M6c blob bytes,
            // carried onto the boot media), copies it into a fresh M6d slot, and drops it to EL0. The
            // loaded bytes are untrusted — contained by EL0 + per-page perms + the M6b fault-kill net. It
            // doubles as its own verdict. No-op (one skip line) when no SD block device was registered.
            // STACKFIX (LEDGER SR10277): 32 KiB. On 16 KiB it kept 256 B on QEMU raspi4b (16128 used, no interrupt in it).
            // The stack goes to the FAT load and `map_image_into_slot` -> `stamp_machine_store` -> `bootdisk::survey`. Metal
            // adds a sector read's USB rescue (4112 B, off the ELF) and one interrupt (5776, `stacks::FLOOR`): 26016 of
            // 32768, 6752 B left. The ELF's direct calls alone give 13680 without USB: 2448 B of the use is indirect calls.
            unaos_kernel::arch::sched::spawn_stack(
                "m6g-loader",
                unaos_kernel::arch::syscall::m6g_loader,
                0,
                vcpu, 48 * 1024, // SR10335: 20,976 B with the mount table's calls followed left 6,016 of 32 KiB
            );

            // U4: the process model + per-process handle table — sys_spawn (returns a HANDLE) + sys_wait
            // (reaps by handle). A gated kernel task on `vcpu` (the m6g-loader idiom), with the demo core
            // `cpu` passed as its arg: it waits for the M6g loader to finish (so its lines print first AND the
            // M6d/M6f/M6g slots have freed), builds the PARENT's and ORPHAN's slots, and spawns both on `cpu`.
            // The parent's two sys_spawns load HELLO.BIN off the SD card into fresh slots and run them in user mode
            // as CHILDREN co-located on `cpu`, each installed as a handle in the parent's table; sys_wait
            // reaps each by handle (a scheduler wake — QEMU-testable). The orphan's sys_wait on an unheld
            // handle returns -ECHILD (structural ownership). The launcher folds the verdict. (Deferred to
            // run-time because M6d+M6f hold all 8 slots at BSP-wiring time; they free as their fixtures exit
            // — hence the M6g gate.)
            unaos_kernel::arch::sched::spawn(
                "u4-launch",
                unaos_kernel::arch::syscall::u4_launcher,
                cpu,
                vcpu,
            );

            // U5: handles as CAPABILITIES — the enforcement layer on top of U4's handle STRUCTURE. A gated
            // kernel task on `vcpu` (the u4-launch idiom), demo core `cpu` as its arg: it waits for the U4
            // verdict (U4_LAUNCH_DONE), builds + pre-endows a single fixture slot, and runs `el0-u5cap` on
            // `cpu`. That fixture proves, against its own per-process table, the four user-observable
            // capability semantics — a console cap writes; a write-LESS cap gets -EACCES; a grant cannot
            // exceed the granter's rights (attenuation) while a subset grant works; a revoked handle is
            // -EACCES — and the launcher then proves the fifth kernel-side: the fixture's handle row is
            // cleared on slot teardown (no stale capability outlives its ASID). Fully QEMU-verifiable (pure
            // syscall logic; no disk). Gated after U4 for the same reason U4 gates after M6g — the 8 slots
            // free as the prior fixtures exit.
            unaos_kernel::arch::sched::spawn(
                "u5-launch",
                unaos_kernel::arch::syscall::u5_launcher,
                cpu,
                vcpu,
            );

            // U6: the general OBJECT TABLE — the (kind, target, rights) descriptor + first-free allocation for
            // ALL kinds, killing U5's fixed CONSOLE_FD pin. A gated kernel task on `vcpu` (the u5-launch idiom),
            // demo core `cpu` as its arg: it waits for the U5 verdict (U5_LAUNCH_DONE), builds a fixture slot,
            // runs the kernel-side object-table checks (File/Socket kinds resolve; the reserved-index allocator
            // survives the exact console-vs-child interleaving U5 couldn't), then runs `el0-u6spawn` on `cpu` —
            // the printing spawner U5 couldn't serve: it prints, spawns 2 children (distinct auto-allocated
            // handles, off the reserved console index), prints AGAIN (the console cap survived the spawns), and
            // reaps both by handle. Gated after U5 for the same reason U5 gates after U4 — the 8 slots free as
            // the prior fixtures exit. Fully QEMU-verifiable (its children load off the SD, like U4).
            unaos_kernel::arch::sched::spawn_stack(
                "u6-launch",
                unaos_kernel::arch::syscall::u6_launcher,
                cpu,
                vcpu, unaos_kernel::arch::sched::DEEP_STACK_SIZE,
            );

            // U6b: real File handles — SYS_OPEN/SYS_READ routed through the object table, making U6a's `File`
            // scaffold real (the first resource syscall on a non-Console object; the precursor to UnaFS grants).
            // A gated kernel task on `vcpu` (the u6-launch idiom), demo core `cpu` as its arg: it waits for the
            // U6 verdict (U6_LAUNCH_DONE), builds a fixture slot, pre-endows it (a File handle WITHOUT CAP_READ
            // + a Socket handle WITH CAP_READ) and plants the expected on-disk prefix, then runs `el0-u6bfile`
            // on `cpu`. That fixture opens HELLO.BIN, reads it through the returned File capability and verifies
            // the bytes, then proves the SYS_READ CHECK denies both a no-CAP_READ File (rights arm) and a
            // non-File Socket (kind arm) with -EACCES. Gated after U6 for the same reason U6 gates after U5 —
            // the 8 slots free as the prior fixtures exit. Fully QEMU-verifiable (reads the SD, like U4/U6).
            unaos_kernel::arch::sched::spawn_stack(
                "u6b-launch",
                unaos_kernel::arch::syscall::u6b_launcher,
                cpu,
                vcpu, unaos_kernel::arch::sched::DEEP_STACK_SIZE,
            );

            // U7: cross-process capability transfer — the first CROSS-process op on the object table. A
            // gated kernel task on `vcpu` (the u6b-launch idiom), demo core `cpu` as its arg: it waits for
            // the U6b verdict (U6B_LAUNCH_DONE), builds TWO fixture slots, and orchestrates the delegation
            // script — the parent SYS_XFERs an attenuated Console cap into the child's per-ASID inbox (an
            // over-rights transfer is refused), the child SYS_RECVs it into its OWN handle row and PRINTS
            // through it, the parent then revokes the transfer (sender-owned record) and the child's next
            // use is -EACCES. The launcher also proves the single-writer invariant kernel-side (the child's
            // row is byte-clear while the deposit sits in its inbox) and that teardown leaves no descriptor,
            // inbox slot, or transfer record behind. Fully QEMU-verifiable (cooperative SYS_YIELD polling).
            // U7STK (PARITY §6.1b), resized by STACKFIX (LEDGER SR10277) — this ONE task gets a RIGHT-SIZED kernel
            // stack, not the blanket 16 KiB `sched::TASK_STACK_SIZE`. What the number rests on:
            //
            //   * 32 KiB (the old size) OVERRAN with a card present. `[u7stk] at=after:k1_persist` read hw=32768
            //     headroom=0 in every carded capture from 2026-12-14 on, with `[redzone] LOW-REDZONE TRAVERSED
            //     task=69:u7-launch`. There was no guard page then: past the 1 KiB absorber the overrun wrote into the
            //     heap block below, without a fault.
            //   * The chain is the UnaFS bind on the launcher's own stack, frame sizes read off the aarch64 ELF
            //     (llvm-objdump): k1_persist_launcher 1392 + native_rebuild_into_owned 1488 + native_acl_list 3616
            //     + prebind 9376 + bind_mount 3232 + mount_on 5328 + UnaFS::mount_keyed 6304 = 30736 B before the
            //     first sector read. A passphrase-keyed volume adds argon2, 15936 B.
            //   * Static worst case over the launcher's direct-call graph (k2_liveenf -> prefs -> bootdisk survey ->
            //     bind -> argon2): 51488 B. Indirect calls and IRQ frames are not in it. Without a bind: 24368 B
            //     (the measured mark without a bind is 13200 B).
            //   * METAL TAKES A PATH QEMU CANNOT: the USB-storage route (`xhci::bot_transfer -> bot_rescue_escalate ->
            //     ... -> wm::composite`) is a 5520 B subtree QEMU raspi4b (no xHCI) never runs.
            //
            // 64 KiB is the smallest power of two over the 51488 B worst case (14048 B left). The bind itself now runs on
            // its own `unafs-bind` task for any caller with less than `BIND_STACK` left (`fs/unafs.rs`, THE RULE), so this
            // size is the margin for the launcher's other cascades, and `:: STACKS:` (stacks.rs) fails the lane if any
            // task traverses its absorber again. The cost is 32 KiB of heap for one task.
            //
            const U7_LAUNCH_STACK_SIZE: usize = 64 * 1024;
            // STACKFIX (LEDGER SR10277): `tests-src` is spawned below when there is a panel (an AP is online here already),
            // unless this image stops in the boot-log or usb-debug loop first. The launcher waits for it only then.
            #[cfg(all(feature = "baremetal", not(any(feature = "login", feature = "bootlog", feature = "usbdebug"))))]
            if framebuffer_addr != 0 {
                unaos_kernel::tests::battery_expect();
            }
            unaos_kernel::arch::sched::spawn_stack(
                "u7-launch",
                unaos_kernel::arch::syscall::u7_launcher,
                cpu,
                vcpu,
                U7_LAUNCH_STACK_SIZE,
            );
        }
    }

    // 4b. ACPI: discover the CPU topology (MADT) for SMP bring-up. x86_64 only — aarch64
    // discovers CPUs via the DTB. Degrades gracefully to uniprocessor if ACPI is absent.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::acpi::init(rsdp_addr);

    // 4b'. VT-d / IOMMU check (F5): the kernel DMAs untranslated, identity-mapped heap buffers to
    // xHCI/e1000. If firmware has DMA remapping ENABLED, that DMA is blocked — report it before USB
    // bring-up so a metal boot sees the cause instead of a silent xHCI failure.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::acpi::dmar_report(rsdp_addr);

    // 4b''. Timebase reference: prove the ACPI PM timer (fixed 3.579545 MHz) is live before we
    // calibrate the TSC / APIC timer against it. On a serial-less laptop this line is the evidence
    // the calibration clock works; "STUCK?" or "not found" means the timebase stays uncalibrated.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::acpi::pm_timer_report(rsdp_addr);

    // 4b''''. BOOTFADT: name the FADT RESET_REG / RESET_VALUE the `reboot` verb will write, while the
    // console pump is still alive. On the rMBP the verb's own witnesses never reach the FTDI cable
    // (the reset lands before the next device-service pass), so this line is the only record of what
    // the ladder will do on this machine. Read-only.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::acpi_power::reset_report();

    // BPACE: the whole ACPI phase — MADT topology discovery, the DMAR/IOMMU report and the PM-timer
    // liveness probe. Stamped HERE rather than immediately after `acpi::init` so the next stamp's
    // `d=` is the calibration alone and nothing else. x86-only, like the three calls it closes.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::bootpace::record("acpi");

    // 4b'''. Calibrate the TSC and the local-APIC timer against the PM timer, so tick-based timing
    // (scheduler sleeps, net RTO) and cycle-based busy-wait budgets become real wall-clock on this
    // machine's unknown Ivy Bridge crystal. Must precede SMP/scheduler bring-up so the APs inherit
    // the calibrated timer. No-op (fixed fallbacks) if the PM timer is absent.
    #[cfg(target_arch = "x86_64")]
    if let Some(pm) = unaos_kernel::arch::acpi::pm_timer(rsdp_addr) {
        unaos_kernel::arch::apic::calibrate(&pm);
    }

    // BPACE: calibration done — and, more importantly, the moment `counter_hz()` stops returning 0.
    // Every stamp BEFORE this one was still taken in raw counter ticks; they only become
    // milliseconds because the conversion happens at print time, downstream of this call.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::bootpace::record("calib"); #[cfg(target_arch = "x86_64")] bootclock_report(bootclock); unaos_kernel::clock::rtc_boot(); #[cfg(target_arch = "x86_64")] unaos_kernel::loaderstage::report(loader_stages, bootclock.0); #[cfg(target_arch = "x86_64")] unaos_kernel::tests::kelf_note(kelf_verdict); // KELFHASH (B709): `[boot] kelf slot= hash= sha=`, kept for `tests kelfhash`. LOADERSTALL (B490): the `:: LOADER:` line beside BOOTCLOCK. BOOTCLOCK: the ONE line, emitted at the first instant the kernel can convert a cycle count honestly — `apic::calibrate` ran three lines up, so `bootpace::origin_hz()` stops returning 0 exactly here. Earlier would mean either raw cycles or a guessed Hz; later would mean after the first `BPACE` block (`service_dump` runs in the main loop, far below), and this line is meant to be read BEFORE it. LINE-NEUTRAL fold, x86-gated; the fn is at this file's tail — see its header.

    // 4c. SMP: start the application processors (INIT-SIPI-SIPI). Each AP brings up its own
    // per-CPU GDT/TSS + local APIC, then waits to enter its scheduler loop; the BSP continues to
    // drive everything below. `start_aps` also runs the post-bring-up SMP smoke test while the
    // APs are still idle.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::arch::smp::start_aps();

    // BPACE: application processors up (INIT-SIPI-SIPI + the post-bring-up smoke test).
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::bootpace::record("smp");

    // 4d. Scheduler: now that SMP verification has run against idle APs, initialise the per-CPU
    // run queues, turn scheduling on, and spawn a small demo workload across the APs to exercise
    // preemption / cooperative yield / task exit. The BSP itself is never scheduled — it stays
    // the hardware-service core in the loop below.
    #[cfg(target_arch = "x86_64")]
    {
        unaos_kernel::arch::sched::init();

        // PULSE-NCPU (metal defect fix): turn scheduling on UNCONDITIONALLY — a quiet (non-witness,
        // non-sched_demo) GUI boot previously never called `enable()`, so the APs stayed parked in
        // `wait_and_run`, their busy/idle counters stayed frozen forever, and the vug/pulse CPU
        // meter honestly rendered 7 of 8 cores as PARKED dashes — reading on the panel as "1 CPU"
        // while a battery build's serial said "scheduling enabled on 7 AP(s)". Enabling is the
        // default-quiet law's shape — enable the feature, don't gate it behind a test knob: the APs
        // idle inside `run()` (sti;hlt), the idle counters tick, and pulse reflects every online
        // CPU. Prints nothing; the witness/demo paths below still call enable()/start_demo()
        // idempotently.
        unaos_kernel::arch::sched::enable();
        if !unaos_kernel::arch::smp::online_aps().is_empty() {
            unaos_kernel::video::fbcon::glass_start(unaos_kernel::arch::sched::CPU_AUTO); // GLASSTASK (SR10335)
        }

        // U2 Part-0c: kernel-side boundary fixtures (no ring 3). Fire a self-NMI through the real
        // IPI path and confirm it was taken on the dedicated NMI IST stack (the honest B3 evidence),
        // and unit-exercise the canonical-`rcx` guard's refusal logic. Both need only the local APIC
        // + IDT/GDT (all up by now), not the scheduler, so they run here before the ring-3 demos.
        // DEFAULT-QUIET: re-proofs of metal-confirmed facts — behind the `witness` battery knob.
        #[cfg(feature = "witness")]
        {
            unaos_kernel::tests::register("u20c", unaos_kernel::arch::syscall::nmi_self_fire); // QUIETBOOT2 (B325, R80): a boot fixture — `tests u20c` fires it.
            unaos_kernel::tests::register("canonguard", unaos_kernel::arch::syscall::canonical_guard_selftest); // QUIETBOOT2 (B325, R80): a boot fixture — `tests canonguard` fires it.
        }

        // MIDDEN-M1 (witness battery): the x86 half of the shell-core fixture — see the aarch64
        // call site for what it proves. It needs no hardware at all (a synthetic volume), so it
        // sits with the other kernel-side boundary fixtures rather than with the storage probes.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::shell::midden_witness();

        // CLOCK-X1 (M3): the x86 wall-clock timebase witness — the SAMPLE half. Runs after
        // `apic::calibrate` (step 4b''') so the invariant TSC is calibrated; silent if this machine
        // has no invariant TSC. GR18 made it pay-as-you-go: it used to block here until it saw the
        // uptime second advance, which cost a uniform draw over the 1 Hz edge (18–976 ms measured
        // across eight metal boots) and WAS the whole `BPACE: sched d=` delta. It now samples and
        // returns; the verdict is delivered by `clock_x1_poll()` from the first service pass, which
        // is already seconds past the edge. See bootpace.md §8e.
        unaos_kernel::arch::syscall::clock_x1_witness();

        // LOGWIT-1 (witness + logts): the CLOCK-2b tap prefix's own fixture. Every other timestamped
        // line on a bench capture is only as trustworthy as the claim that the prefix reaches the FTDI
        // ring — the rMBP has no 16550, so the cable's ring IS the evidence, and the only thing that
        // ever attested to the tap was that it compiled. This emits a nonce marker, reads the capture
        // ring back through `ftdi::peek_recent`, and asserts the marker returned wearing a well-formed
        // 12-column prefix; it rejects an unprefixed and a malformed copy of its own marker first, so a
        // vacuous matcher reports FORBID rather than a green PASS. Runs HERE because the prefix's
        // monotonic form needs `calib` (step 4b''') behind it — earlier and the honest reading would
        // be the `?ms` form, which passes but proves less.
        #[cfg(all(feature = "witness", feature = "logts"))]
        unaos_kernel::tests::register("logwit", unaos_kernel::logts::logwit1); // BOOTVERDICTS (B472, R80): `tests logwit`, never at boot

        // SNTP-X86 GATE (witness battery): the deterministic x86 SNTP client battery — canned datagrams
        // through the shared parser + the `crate::clock` anchor path, no NIC/network required. Proves x86
        // SNTP correctness under `./arroyo test` in any environment (the live boot sync in `service_net`
        // stays honest-but-INCOMPLETE under hermetic slirp). Prints `:: SNTP-X86-GATE: ... PASS [w=0x1f] ::`.
        #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "smolnet"))]
        unaos_kernel::tests::register("sntp", unaos_kernel::smolnet::sntp_x86_gate); // QUIETBOOT2 (B325, R80): `tests sntp` fires it — and the canned reply no longer sets the boot's clock to 2026-07-22 (boot 20 did).

        // SOCK-8 GATE (witness battery): the deterministic x86 DNS client battery — canned datagrams
        // through the shared `crate::net_dns` parser, no NIC/network required. Proves x86 DNS parsing
        // (well-formed A / truncated / compression-loop / rcode) under `./arroyo test` in any environment
        // (the live boot resolve in `service_net` stays a bonus). Prints `:: DNS-X86-GATE: ... PASS [w=0xf] ::`.
        #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "smolnet"))]
        unaos_kernel::tests::register("dns", unaos_kernel::smolnet::dns_x86_gate); #[cfg(all(feature = "smolnet", target_arch = "x86_64"))] unaos_kernel::tests::register("netfetch", || { let _ = unaos_kernel::net_fetch::parse_gate(); });

        // U1a: x86 ring-3 round-trip (the aarch64 M6a equivalent). Turn scheduling on (the default
        // test build never enables the feature-gated demo below, so the APs would otherwise idle in
        // `wait_and_run`), map the ring-3 window, then drop a scheduled task to ring 3 on an AP: it
        // runs an embedded routine that does `sys_write("hello from ring 3\n")` then `sys_exit(0)`
        // via SYSCALL/SYSRET, and the scheduler reclaims it. The BSP then waits (bounded) for the
        // round-trip and prints the verdict itself — see `await_verdict`: BSP-quiet so the AP's
        // SYSCALL/hello lines reach the (serial-less) framebuffer console uncontended and the demo
        // lands contiguously in the photographed boot log. All synchronous + QEMU-verifiable; metal
        // verification is a later arc boundary.
        // DEFAULT-QUIET: the whole U1a/U1b/U2-0a/U3/U3.5 ring-3 fixture flow re-proves metal-confirmed
        // facts every boot — behind the `witness` battery knob. (`sched::enable()` lives inside this
        // block; the opt-in `sched_demo` path self-enables via `start_demo`, so a quiet default boot
        // simply leaves the APs idle.)
        #[cfg(feature = "witness")]
        {
            let online = unaos_kernel::arch::smp::online_aps();
            // WITCORE: ask the placement module, not `.first()`. This block runs BEFORE the SCHED-X86
            // handoff publishes a split, so `worker_cpu(0)` resolves to `online_aps()[0]` — identical
            // to the old `.first()` — but the rule is now stated in exactly one place, and a later
            // reordering that moved this block after the handoff would stop aiming at the render core
            // instead of silently landing on it.
            if let Some(cpu) = unaos_kernel::arch::smp::worker_cpu(0) {
                unaos_kernel::arch::sched::enable(); if !cfg!(feature = "tests-at-boot") { unaos_kernel::tests::register("u3", unaos_kernel::arch::syscall::u3_probe_once); } else { // QUIETBOOT (R80): the ring-3 battery + SERWIT-1 run at boot only on a tests-at-boot lane; the CR3 probe is `tests u3`.
                let demo = unaos_kernel::arch::syscall::setup();
                serial_println!(":: U1a: ring-3 demo — user task on core {} ::", cpu);
                unaos_kernel::arch::sched::spawn_user("u1a-hello", demo.hello, demo.sp, cpu);
                unaos_kernel::arch::syscall::await_verdict();

                // U1b: fault isolation. Drop three fault fixtures to ring 3 on the same core — each
                // provokes a specific fault (write to a kernel VA, write to the RO code page, exec
                // from the NX stack) the fault handler must answer with a task-KILL, not a kernel
                // halt. Ring 3 is cooperative (IF-masked), so they run FIFO to death one after
                // another; the BSP then waits (bounded, BSP-quiet) and prints the verdict. This is
                // the x86 mirror of aarch64 M6b.
                serial_println!(
                    ":: U1b: fault-isolation demo — 3 fault fixtures on core {} ::",
                    cpu
                );
                unaos_kernel::arch::sched::spawn_user("u1b-wild-write", demo.wild_write, demo.sp, cpu);
                unaos_kernel::arch::sched::spawn_user("u1b-code-write", demo.code_write, demo.sp, cpu);
                unaos_kernel::arch::sched::spawn_user("u1b-stack-exec", demo.stack_exec, demo.sp, cpu);
                unaos_kernel::arch::syscall::await_u1b_verdict();

                // U2 Part-0a: the TF+SYSCALL DoS fixture (becomes live the moment ring 3 can run
                // arbitrary loaded code). A ring-3 program arms `RFLAGS.TF` then `SYSCALL`; the
                // pending single-step #DB lands on the syscall-entry stub at CPL 0 (or, on some
                // platforms, in ring 3). The dedicated #DB IST + resume-or-kill policy neutralizes
                // it — the kernel must NOT halt. Runs after the U1b verdict so its (resumed/killed)
                // accounting can't perturb the U1b split; BSP-quiet verdict, kernel alive after.
                serial_println!(":: U2-0a: TF+SYSCALL DoS fixture on core {} ::", cpu);
                unaos_kernel::arch::sched::spawn_user("u2-tf-syscall", demo.tf_syscall, demo.sp, cpu);
                unaos_kernel::arch::syscall::await_u2_0a_verdict();

                // U3: per-process address spaces (CR3) — the x86 mirror of aarch64 M6d. First the
                // deterministic kernel isolation probe (two slots, same VA, distinct sentinels, swap
                // CR3 and read — no ring 3), then two ring-3 tasks each in its OWN address space, each
                // reading its slot-private sentinel — exercises the CR3 dispatch + teardown end to end.
                unaos_kernel::arch::syscall::u3_probe_once();
                unaos_kernel::arch::syscall::u3_run_fixture(cpu);

                // U3.5: preemptible ring 3 (the x86 twin of aarch64 M6e) — completes U3. Drop a
                // PREEMPTIBLE ring-3 spinner (never syscalls) plus a kernel co-task on the same core:
                // the timer evicts the spinner so the co-task runs (the DoS fix), and the spinner's
                // private-CR3 counter keeps climbing across preemptions (correct resume through the
                // CR3-at-dispatch path). A watchdog reaps the spinner via the scheduler. Runs LAST so
                // the preemptible task can't perturb the cooperative U1a/U1b/U2/U3 ordering above.
                unaos_kernel::arch::syscall::u3_5_run_fixture(cpu);

                // SERWIT-1: the serial transport's own fixture — the one gate that is about the
                // INSTRUMENT rather than the thing being instrumented. Every other `PASS` on this wire
                // is only as trustworthy as the wire, and the wire used to drop lines silently under
                // contention (`_print`'s `try_lock` failure branch discarded the line, with no counter
                // anywhere in the tree to notice). One worker per online AP, all released together so
                // their bursts genuinely overlap, then the BSP asserts the conservation law
                // `submitted == emitted + dropped + in_flight` with `dropped == 0`. The `[serwit]`
                // lines are sequence-numbered so the assertion can be falsified from the log itself
                // (`awk '/\[serwit\]/' target/serial.log | wc -l` == cores x burst) — a counter that
                // only ever agreed with itself would prove nothing.
                serwit1_run(&online); } // QUIETBOOT: closes the tests-at-boot arm.
            } else {
                serial_println!(":: U1a: no application processors online — ring-3 demo SKIPPED ::");
            }
        }

        // The demo workload (incl. the RwLock self-test) uses tick-based timing. The APIC timer is
        // now calibrated to a real 1 kHz (see step 4b'''), so it runs at normal speed on metal —
        // no more multi-minute stall. It's still just a QEMU-verified smoke test, so keep it opt-in
        // (UNAOS_SCHED_DEMO=1 -> `sched_demo` feature); by default the scheduler initializes but no
        // demo threads spawn. Never in usbdebug.
        #[cfg(all(feature = "sched_demo", not(feature = "usbdebug")))]
        {
            let online = unaos_kernel::arch::smp::online_aps();
            unaos_kernel::arch::sched::start_demo(&online);
        }
    }

    // BPACE (M4): scheduler bring-up returned — per-CPU run queues, `sched::enable()`, the
    // CLOCK-X1 witness, and (on a `witness` build only) the whole ring-3 fixture flow. On the quiet
    // build that reaches metal this is init+enable+clock witness and nothing else, so `d=` here is
    // expected to be small; it exists so that "small" is a MEASUREMENT rather than an assumption.
    #[cfg(target_arch = "x86_64")]
    unaos_kernel::bootpace::record("sched");

    // 4e. Prove the global ms-clock is real: with every core now online and ticking at 1 kHz, the
    // shared `ticks()` clock must still advance at ~1000 Hz (only the BSP drives it). This is the
    // wall-clock assertion the calibration hinges on — a reading of ~N×1000 would betray an SMP
    // over-count. Surfaced on the framebuffer for the serial-less metal boot.
    #[cfg(target_arch = "x86_64")]
    if let Some(pm) = unaos_kernel::arch::acpi::pm_timer(rsdp_addr) {
        unaos_kernel::arch::apic::report_tick_rate(&pm);
    }

    // 5. Motherboard Hardware Interconnects (xHCI/USB bring-up).
    //    Skippable via the `skip_xhci` Cargo feature (UNAOS_SKIP_XHCI=1) so the video stack still
    //    comes up promptly on real hardware where firmware/SMM may still own the xHCI controller
    //    (no BIOS->OS handoff on this branch) and never reflect our reset writes — which would
    //    otherwise stall boot in the bounded timeout loops before the first GUI frame paints.
    // BOT-PARK: the USB retry ladder's global-floor arithmetic, checked on every boot of every
    // arch. Deliberately OUTSIDE the `skip_xhci` split below: it needs no controller, and the Pi
    // kernel8 battery — the gate that has to hold this line — is a `skip_xhci` build.
    unaos_kernel::drivers::xhci::bot_park_selftest();
    #[cfg(not(feature = "skip_xhci"))]
    unaos_kernel::arch::pci::init(dtb_addr, dtb_size); #[cfg(all(target_arch = "x86_64", feature = "wc", not(feature = "skip_xhci")))] unaos_kernel::video::desktop_uefi::gop_ignite(); // GOPIGNITE (zenbook-ledger Z10): the compositor's ignition on a GOP-only x86 machine (no Kepler takeover to call `desktop_uefi::activate`), at the Kepler seam's instant (inside the post-PCI window, before the `pci-usb` stamp). Silent unless `hw::platform()` (resolved in `pci.rs init`) is the Zenbook, so QEMU and the rMBP run byte-identical paths. ⚠ LINE-NEUTRAL fold, `#[cfg]`-erased on aarch64 and on every build without `wc`.
    // BPACE: PCI scan + xHCI controller bring-up returned. This is the SYNCHRONOUS half of USB; the
    // per-port enumeration that follows is asynchronous and stamps itself from the main loop. On a
    // `skip_xhci` build this tag is absent — the asymmetry the doc's "did not run (b)" reading uses.
    #[cfg(not(feature = "skip_xhci"))]
    unaos_kernel::bootpace::record("pci-usb");
    #[cfg(feature = "skip_xhci")]
    {
        let _ = (dtb_addr, dtb_size);
        serial_println!(":: xHCI bring-up SKIPPED (skip_xhci feature): video only, no USB ::");
    }

    // Boot-log mode: hold the fbcon boot log on screen (no GUI takeover, no background paint) so
    // it can be photographed on serial-less hardware. Dump the effective framebuffer geometry and
    // pixel format — i.e. the result of the bootloader's EDID/GOP mode selection — then halt.
    #[cfg(feature = "bootlog")]
    {
        let fmt = match info.pixel_format {
            unaos_boot_info::PixelFormat::Rgb => "Rgb",
            unaos_boot_info::PixelFormat::Bgr => "Bgr",
            unaos_boot_info::PixelFormat::U8 => "U8",
            _ => "Unknown",
        };
        serial_println!(":: ============== BOOT LOG MODE ============== ::");
        serial_println!(
            ":: framebuffer {}x{}  stride={}px  bpp={}  fmt={} ::",
            info.width, info.height, info.stride, info.bytes_per_pixel, fmt
        );
        serial_println!(
            ":: fb_addr={:#x}  fb_size={}  stride*h*bpp={} ::",
            framebuffer_addr,
            framebuffer_size,
            info.stride * info.height * info.bytes_per_pixel
        );
        let edid_src = match edid_source {
            1 => "ACTIVE-protocol",
            2 => "DISCOVERED-protocol",
            _ => "none",
        };
        let action = match mode_action {
            1 => "set EDID-native mode",
            2 => "set fallback linear mode",
            3 => "headless (no linear fb)",
            4 => "headless (no GOP protocol)",
            _ => "kept firmware current mode",
        };
        serial_println!(":: EDID read: source={}  native={}x{} ::", edid_src, edid_native_w, edid_native_h);
        serial_println!(":: mode selection: {} ::", action);
        serial_println!(":: GUI suppressed; boot log held on screen. Power off when done. ::");
        unaos_kernel::arch::hlt_loop();
    }

    // Bare-metal Pi 4: booted straight from the microSD slot via the GPU ROM, no UEFI. Phase 2 asks
    // the VideoCore GPU for a framebuffer over the mailbox (in build_boot_info), so on a Pi with HDMI
    // `framebuffer_addr` is now non-zero and we fall through to the GUI path below (which, with APs
    // online, is handed to the scheduled input+render tasks; the BSP idles). If the mailbox
    // allocation failed (or a headless config), fall back to the Phase-1 serial-only console.
    #[cfg(feature = "baremetal")]
    if framebuffer_addr == 0 {
        let _ = (framebuffer_size, info); // unused on the serial-only path
        serial_println!(":: UnaOS bare-metal — Pi 4 microSD-slot boot, serial console (no framebuffer) ::");
        serial_println!(":: heartbeat live; type and I echo. ::");
        loop {
            while let Some(b) = unaos_kernel::arch::poll_input() {
                // Echo; map CR to CRLF so a serial terminal advances lines.
                if b == b'\r' {
                    unaos_kernel::serial_print!("\r\n");
                } else {
                    unaos_kernel::serial_print!("{}", b as char);
                }
            }
            unaos_kernel::hlt();
        }
    } else {
        serial_println!(":: UnaOS bare-metal — Pi 4, VideoCore framebuffer up; starting GUI ::");
    }

    // USB bring-up debug view (serial-less hardware): keep the boot log on the framebuffer (no GUI
    // takeover, no fbcon detach) and run the full main-loop USB path, printing each input event.
    // So external USB storage/keyboard/mouse enumeration AND live input are visible + photographable
    // on metal. (Net service is intentionally skipped here so a non-e1000 NIC isn't poked.)
    //
    // USBDBG-INVERT — **THIS BLOCK IS NO LONGER THE TERMINAL STATE OF AN x86 DESKTOP BUILD**, and the
    // cfg above is where that inversion is spelled. Peter's ruling (2026-08-19): *a diagnosis card
    // must be THE REAL DESKTOP plus instruments, not a parallel half-desktop.* The evidence is three
    // patches deep and each one only bought back a piece of the desktop this loop had replaced —
    // USBDBG-CURSOR gave it an arrow, USBDBG-ROUTE gave it clicks, and metal boot 6 then found the
    // shell window greyed and dead because the console SERVICE lives in the GUI loop this loop never
    // reaches. There is no end to that list: it is the whole of `x86_render_service`, re-implemented
    // one incident at a time. So on `x86_64` + `wc` the block is COMPILED OUT and the boot proceeds
    // into the ordinary GUI takeover — the same SCHED-X86 handoff a non-usbdebug build takes — with
    // the debug capabilities riding INSIDE it behind the knob:
    //
    //   * the per-pass services this loop uniquely ran now have a home on the normal path (see the
    //     service-mapping notes at `usb_pump`; every one of them was already there except the
    //     boot-milestone re-dump, whose gate this arc widened to `witness OR usbdebug`);
    //   * the `USB-DEBUG:` event lines ride the real drains — `usbdebug_event_print` is called from
    //     `x86_render_service` and from the inline BSP GUI loop, keyed on the RAW report and printed
    //     BEFORE routing, so the card prints AND routes rather than printing INSTEAD of routing;
    //   * the `PTR:` press witnesses were never this loop's: they print from inside the EHCI HID
    //     service (`drivers/ehci`), which every x86 path polls, so they are loop-independent;
    //   * `USBDBG-INVERT` itself prints at the GUI takeover, so the wire names the regime.
    //
    // WHAT STILL COMPILES THIS BLOCK, and why the gate is the BUILD and not `desktop_uefi::is_active()`:
    // `usbdebug` WITHOUT `wc` (the knob's original purpose — pre-GUI bring-up on a card with no
    // compositor at all) and every aarch64 usbdebug build. Those regimes keep the print-only view
    // BYTE-FOR-BYTE, which is why the loop body below is otherwise untouched. A runtime gate was
    // considered and rejected: `desktop_uefi::activate` has exactly one caller (the Kepler takeover), so a
    // runtime test would make QEMU — where no Kepler exists — take the terminal loop, and the
    // inversion's own falsifier is a headless `UNAOS_USBDEBUG=1 UNAOS_WC=1` run reaching the GUI
    // selftests. A build that asks for the desktop gets the desktop, on metal and in QEMU alike.
    #[cfg(all(feature = "usbdebug", not(all(target_arch = "x86_64", feature = "wc"))))]
    {
        // VPERF M3: attach fbcon's cached-RAM shadow at the post-heap seam. From here the console
        // scrolls in cached RAM and the framebuffer only receives write-only blits — the
        // uncached-VRAM-read scroll (the rMBP's "nightmarishly slow" text output) is gone. This
        // is the LATE-ATTACH site by design: fbcon initialises pre-heap, and GUI builds never
        // reach this call (they detach fbcon instead; the Screen back buffer owns the heap
        // budget, so a second ~28 MiB shadow there would OOM the 48 MiB heap on metal).
        #[cfg(target_arch = "x86_64")]
        unaos_kernel::video::fbcon::attach_shadow();
        // Clear the boot spam so the (post-boot) hot-plug enumeration + live input own the screen.
        unaos_kernel::video::fbcon::clear();
        serial_println!(":: ============== USB DEBUG MODE ============== ::");
        serial_println!(":: Enumerating USB. Plug in a stick / keyboard / mouse, then type or move the mouse. ::");
        serial_println!(":: Watch for: 'MISSION SUCCESS' (storage), 'POINTER ... ABSOLUTE/RELATIVE', 'KEY', and the USB-DEBUG lines below. ::");
        loop {
            // WEDGE-8 (F3): a claimed LOAN — the synchronous BOT work below runs with no lock
            // held, so nothing that spins on the controller can ever wait out a preempted holder.
            // Busy (another context has the loan) skips this pass; the next one is milliseconds out.
            if let Ok(mut xhci) = unaos_kernel::drivers::xhci::claim() {
                xhci.poll_events();
                // BOOTPACE M2 — CONSOLE-FIRST: `service_ftdi` runs AHEAD of `service_storage`, so on
                // the pass that finally releases the deferred SCSI bring-up the console has already
                // armed and every line of that multi-second chain rides the live wire instead of the
                // FTDI capture ring's drop-oldest replay. Ordering only; both hooks are idempotent
                // no-ops when their work is not pending.
                xhci.service_ftdi();
                xhci.service_storage();
                xhci.service_hubs();
                xhci.service_hid_setproto();
                xhci.service_slot_disposal();
                xhci.service_enum();
            }
            // EHCI-3 (x86, ehcihid knob): poll the EHCI HID interrupt endpoints — the internal
            // rMBP keyboard/trackpad path. Same polled-service spot as the xHCI hooks above.
            #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
            unaos_kernel::drivers::ehci::service_ehci_hid();
            // KEYREPEAT-X86: synthesise a held key's repeat before this pass's drain below.
            #[cfg(target_arch = "x86_64")]
            x86_typematic_pump();
            // BATMON-1 (x86, smc knob): refresh the battery snapshot (throttled internally to ~1 s)
            // and emit the `:: SMC-BATT: ... ::` witness. This is the serial-less metal-sitting view
            // (fbcon mirrors serial to the screen), so the battery readout is on-screen here too.
            #[cfg(all(target_arch = "x86_64", feature = "smc"))]
            unaos_kernel::drivers::smc::battery::refresh_if_due();
            // STOR-1 (x86, irqstorage knob): storage service task + `bx-blockreq` self-test, so the
            // interrupt-driven path is exercised on the serial-less metal boot too. One-shot, gated on
            // storage; a no-op without the knob.
            #[cfg(all(target_arch = "x86_64", feature = "irqstorage"))]
            {
                unaos_kernel::drivers::xhci::irqstorage::start_service_once();
                unaos_kernel::drivers::xhci::irqstorage::selftest_once();
            }
            // Once storage is up, mount + log the FAT volume geometry (one-shot).
            unaos_kernel::fs::fat::probe_once();
            // BT-BOND M1 (holocron knob): the classed-record store's whole main-loop presence — one call,
            // here, beside `probe_once` and for the same reason that one is here rather than in a driver: the
            // deferred write MUST run with no driver lock held. The Bluetooth chain that produces the record
            // this store exists for runs inside `service_ehci_hid()` holding `EHCI_HID`, and the writable FAT
            // volume rides USB mass storage serviced from that same pass — so a filesystem write issued from
            // in there would contend the xHCI storage loan from inside the EHCI service pass AND hold the
            // internal keyboard and trackpad hostage for its duration. The producer marks RAM dirty under the
            // lock; THIS call site does the I/O. `flush_if_dirty` re-checks that invariant rather than trusting
            // the placement (it DEFERS while `EHCI_HID` is busy — it does not refuse; see HCR1), so a call site that gets it wrong
            // goes loud instead of wedging. One-shot inside: the pure fixtures fire on the first pass, the load
            // latches once storage is up, and the flush costs a relaxed atomic load per iteration thereafter.
            // Like `fatverb_storage_witness`, it sits at ALL THREE storage-ready passes this file carries,
            // because which pass a given build reaches depends on its knobs.
            #[cfg(feature = "holocron")]
            unaos_kernel::fs::holocron::service(); #[cfg(feature = "login")] unaos_kernel::fs::users::service(); #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] unaos_kernel::video::crystal::login::notice_service(); unaos_kernel::pwwire::refresh(); unaos_kernel::callout::pass(); /* READSIDE12 (SR10256): the settings pass on an image with no desktop pass */ /* CONSOLEFIX M2 (B365): a session notice closes itself on time, a queued one opens without waiting for a key */ /* CONSOLEFIX M3: the raw-key echoes' cached LOGIN13 state */ #[cfg(all(target_arch = "x86_64", feature = "btc"))] unaos_kernel::drivers::ehci::bthid::store_service(); // BTHID (B339): the bond store (attributes on <home>/.config/unaos/bt/<addr12>) loads and flushes HERE, outside the EHCI lock, beside holocron. LOGIN M1 — the user store loads once the root volume answers and the M1 fixture runs once; same pass, same reason as holocron. ⚠ LINE-NEUTRAL append.
            // PRTSCR: perform a pending Print Screen capture (`video::prtscr`). Here, beside
            // `probe_once` and `holocron::service`, and for the SAME reason those are here rather
            // than in a driver: the HID decoders detect the key edge while holding their controller
            // lock, and the writable FAT volume rides USB mass storage serviced from that same pass,
            // so an encode-and-write issued from in there would contend the storage loan from inside
            // the input pass and hold the internal keyboard and trackpad hostage for seconds. The
            // decoder sets a flag; THIS call site does the work. Ungated and arch-neutral, at all
            // THREE storage-ready passes this file carries, because which pass a given build reaches
            // depends on its knobs. Idle cost: one relaxed atomic load per iteration.
            unaos_kernel::video::prtscr::service();
            // PRTSCR-ST (prtscrst knob, default OFF): the capture's BOOT-TIME-WRITE witness — one
            // real capture through the same `capture()` the verb and the key call, then a read-back
            // of what landed on the medium. Here for the same reason `service` is here: it writes the
            // FAT volume and must do so with no driver lock held. It latches only on a pass that HAD
            // a volume, so an early pass before storage enumerates does not burn the one attempt.
            #[cfg(feature = "prtscrst")]
            unaos_kernel::video::prtscr::selftest_once();
            // SELFHOST-2 (x86, selfhost knob): verify the medium's own SRC.TGZ against SRC.SHA and
            // walk the tar, one-shot. It belongs beside `probe_once` for the same reason that one
            // does: it needs storage up and the volume lock free. Read-only throughout. Like the
            // FATVERB witness below, it sits at ALL THREE storage-ready passes — which one a given
            // x86 build reaches depends on its knobs, and this pass is the usbdebug one — with the
            // latch inside making it speak exactly once.
            #[cfg(all(target_arch = "x86_64", feature = "selfhost"))]
            unaos_kernel::selfhost::verify_source_once();
            // SDHC-4b (x86, sdhcblk knob): once `sdhc::bring_up` has registered the INTERNAL SD card
            // under its own block handle, mount it READ-ONLY and emit the witness (one-shot). Runs
            // here rather than in the bring-up so the card lock is released — the same reason
            // `probe_once` and `piusb27_service` run from the loop. Reads only: it is not a FAT writer.
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            unaos_kernel::fs::fat::sdhc_probe_once(); #[cfg(target_arch = "x86_64")] unaos_kernel::fs::bootdisk::root_pass_service(); // BOOTSLOW (rmbp-ledger B201): THE ROOT PASS — on the first pass that has a block source, bind the root by content (`fs::bootdisk::locate`, the one survey every caller uses) and give the probes that do not serve it (the Bluetooth campaign, the audio tone) their verdict. Beside the storage probes and ahead of every consumer below; at all THREE x86 service loops, because which loop a build reaches depends on its knobs and a loop without it would hold those probes until the settle. ⚠ LINE-NEUTRAL append, statement BEFORE the comment.
            // FATVERB: the shell's storage witness — the read verbs, the exec probe and the write
            // gate must all name the same handle, and a write verb must consult the gate before it
            // mutates. One-shot. It MUST run here and not with the other shell fixtures at step 5:
            // the adoption review's capture showed those legs firing before `pci::init` and before
            // the USB publish, so they read `handles=global=absent sdhc=absent` and passed on
            // all-false inputs. Placed after the two probes above, the census names real handles
            // and the legs have something to be wrong about. It drives real verbs against a
            // throwaway console and mutates nothing (its write leg targets an unresolvable name).
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::shell::fatverb_storage_witness();
            // WIFI-1 (wifi knob): the Broadcom/bcma firmware-load path — see the note at the second
            // loop site. Sits at all THREE storage-ready passes, like `fatverb_storage_witness`,
            // because which pass a given x86 build reaches depends on its knobs; the forward-only
            #[cfg(target_arch = "x86_64")] unaos_kernel::drivers::mt7925::service(); // ZENBOOKMT7925 (zenbook-ledger Z5): the MT7925 S1 probe rides this pass beside the Broadcom service call below (same forward-only shape; LINE-NEUTRAL, code before the comment, its own cfg alone on this line for GATE-FC2). state machine inside makes it speak exactly once. Read-only in arc 1.
            #[cfg(all(target_arch = "x86_64", feature = "wifi"))] unaos_kernel::wifi::service();
            #[cfg(all(target_arch = "x86_64", feature = "wifi", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::note_wifi_census(); #[cfg(all(target_arch = "x86_64", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::sticky_clear_post_enum(); // WIFISWEEP (rmbp-ledger B113, shut-out register §6 P7): SECSTA2's post-enumeration sticky clear, MOVED here from the tail of `pci::init` — see the note at the second loop site. First of the three storage-ready passes; both calls latch inside `pcihealth`, so whichever pass a given build reaches, each speaks exactly once. Appended to THIS line, before the comment: knob-off both are cfg-erased and no panic `Location` below moves.
            // PIUSB-27: on the USB storage-ready edge, mount the stick's FAT volume read-only under
            // /fs/usb and emit the witness (aarch64 Pi path; runs with the xHCI lock released).
            #[cfg(target_arch = "aarch64")]
            unaos_kernel::fs::fat::piusb27_service();
            // GUI-WITNESS M3: re-dump the boot-milestone ring to serial on growth. A usbdebug-class
            // run surfaces the exact recorder ring via serial (M3 proof path), including the FTDI/block
            // milestones recorded from inside this loop. Serial-only + bounded.
            unaos_kernel::bootlog::service_serial_dump();
            // BPACE: re-emit the boot-phase timing ledger whenever it grows. Ungated, deliberately —
            // see `bootpace::service_dump`. Cheap when idle (one snapshot + one length compare).
            unaos_kernel::bootpace::service_dump();
            // FBCON-PACE: retire any console damage the pacing gate is holding. THIS LANE NEVER
            // DETACHES (see the U2 note below — the usbdebug view keeps fbcon attached on purpose),
            // so `fbcon::detach`'s sync flush is unreachable here and a burst that stops mid-frame
            // would otherwise leave its last band owed until the next print — after boot, until the
            // operator types. The call is PACED, not forced: it can only move a present earlier
            // within the frame it was already going to happen in, never add one. Free on a clean
            // ledger, and a no-op on every build where the console is not routed into a window.
            unaos_kernel::video::fbcon::console_service();
            // FLIGHT-RECORDER (x86): flush the captured serial boot log to UNAOS.LOG (usbdebug metal
            // boot benefits from an on-disk log too). Gated on storage; throttled; never blocks boot.
            #[cfg(target_arch = "x86_64")]
            unaos_kernel::flight_recorder::service(); #[cfg(feature = "selfdiag")] unaos_kernel::bootwit::service(); // SELFDIAG M1 (B324): the armed desktop-ready boot-log write (same-line fold)
            // U2 (x86): also run the FAT loader HERE so its lines are VISIBLE on the serial-less
            // metal boot — the usbdebug view keeps fbcon attached (unlike the GUI loop, which detaches
            // it before U2 runs). Same one-shot gate; loads HELLO.BIN + prints `hello from disk` + the
            // U2 PASS line onto the framebuffer.
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::arch::syscall::u2_probe_once();
            // U4x (x86): the process model — sys_spawn (returns a HANDLE) + sys_wait (reaps by handle).
            // One-shot, gated on storage like U2; it pre-stages HELLO.BIN here (IF=1) then runs a parent
            // that spawns + reaps 2 children by handle, plus an orphan whose sys_wait(0) -> -ECHILD.
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::arch::syscall::u4x_probe_once();
            // U5x (x86): handles as CAPABILITIES — rights + the enforcement CHECK + grant/attenuate/revoke
            // + routed sys_write + teardown-clear. One-shot, gated on storage + after U4x; the fixture is
            // an inline blob (no FAT I/O).
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::arch::syscall::u5x_probe_once();
            // U6x (x86): the general OBJECT TABLE — (kind, target, rights) descriptors + first-free
            // allocation for ALL kinds, killing U5x's fixed CONSOLE_FD pin. One-shot, gated on storage +
            // after U5x; a printing spawner both prints AND spawns 2 children off the reserved console index
            // (the case U5x couldn't serve), plus kernel-side File/Socket-kind resolves.
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::arch::syscall::u6x_probe_once();
            // U6bx (x86): REAL File handles — SYS_OPEN mints a File capability from the BSP-staged set and
            // SYS_READ serves bytes through it gated by CAP_READ (the pi4 U6b twin; the staged source is
            // the honest x86 divergence — the IF-masked handler can't pump the hlt()-ing xHCI BOT read).
            // One-shot, gated on storage + after U6x.
            #[cfg(all(target_arch = "x86_64", feature = "witness"))]
            unaos_kernel::arch::syscall::u6bx_probe_once();
            unaos_kernel::drivers::xhci::log_summary_once(); #[cfg(all(target_arch = "x86_64", feature = "hda"))] unaos_kernel::drivers::hda::probe_after_root(); // BOOTSLOW (rmbp-ledger B201): the HDA bring-up and its 1.2 s tone, MOVED here from `arch/x86_64/pci.rs` (flight 12: 7116 -> 8325 ms on the boot core, between the SD card registering and the service loop that binds the root). One-shot, late in the pass, and only once the root pass has its verdict (`fs::bootdisk::root_pass_open`); at all THREE x86 service loops for the root pass's reason. ⚠ LINE-NEUTRAL append on its own cfg (GATE-FC2 lexes one cfg per line).
            // FBCON-PACE: the console's present census, once, HERE — beside the xHCI summary, i.e.
            // after enumeration and after the boot burst the pacing gate reshapes, so the numbers
            // cover the burst. This is the only place it is emitted on the bench lane: the census
            // used to ride `fbcon::console_flush`, which this lane never calls (no detach), and a
            // flush that now runs once per service pass must not print once per service pass.
            unaos_kernel::video::fbcon::console_pace_census_once();
            // VPERF (videobench knob, x86 only): the deterministic scripted scroll scenario —
            // one-shot, fires after the one-shot fixtures above have gone quiet, so the screen
            // settles on the scenario tail (what the DONE-gate screendump compares).
            #[cfg(all(target_arch = "x86_64", feature = "videobench"))]
            unaos_kernel::video::vperf::scenario_tick();
            // USBDBG-INVERT postscript — the drain of the PRESERVED regime, and it is a VIEWER
            // again, nothing more. USBDBG-ROUTE's `usbdebug_route`/`usbdebug_route_tail` and
            // USBDBG-CURSOR's `usbdebug_cursor_service` stood exactly here; all three were compiled
            // only under `usbdebug` + `wc` + `x86_64`, which is precisely the regime the inversion
            // moved onto the real desktop, so their call sites (and the helpers, and the auto-hide
            // edge that partnered the cursor service) are gone with them. On the path that still
            // compiles this loop there is no compositor to route to and no sprite to move — the
            // three patches were runtime no-ops here already (`desktop_uefi::is_active()` is false with no
            // Kepler takeover), so this deletion is behaviour-preserving for it.
            while let Some(event) = unaos_kernel::pal::next_event() {
                match event {
                    unaos_kernel::pal::Event::Key(c) => {
                        let ch = c as char;
                        let hide = unaos_kernel::pwwire::withhold_fresh(); /* CONSOLEFIX M3 (B365): the login screen, an adduser prompt, or a console line in its secret part (`holocron init `) */ if hide { serial_println!("USB-DEBUG: KEY withheld (LOGIN13: a password prompt or the login screen holds the keyboard; a typed secret is never printed)"); } else { serial_println!("USB-DEBUG: KEY class={}", unaos_kernel::pwwire::key_class(c)); let _ = ch; /* CONSOLEFIX M3: no key value on the wire */ } // LOGIN13 M2/M3 — `usbdebug` (on every flight image) printed every typed byte, the login screen's password included, which broke `video/login.rs`'s "NO TYPED BYTE REACHES THE WIRE". ⚠ LINE-NEUTRAL fold.
                    }
                    unaos_kernel::pal::Event::Mouse { x, y } => {
                        serial_println!("USB-DEBUG: MOUSE relative dx={} dy={}", x, y);
                    }
                    unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                        serial_println!("USB-DEBUG: MOUSE absolute x={} y={}", x, y);
                    }
                    _ => {}
                }
            }
            unaos_kernel::hlt();
        }
    }

    if framebuffer_addr != 0 {
        // Safety: the bootloader passed a valid, identity-mapped framebuffer base address
        // (physical_memory_offset == 0). The video surface addresses it directly.
        unaos_kernel::video::WRITER
            .lock()
            .init(framebuffer_addr as usize, framebuffer_size, info);

        unaos_kernel::video::init_panel(framebuffer_addr as usize, framebuffer_size, info);

        // WMRETILE — the READINESS RE-TILE. `wm::place` early-returns on `!is_ready()` and has only
        // window-lifecycle call sites (create/close/close_owner), so a window created before this
        // point is published unpositioned and at WMMINW's fit-UNBOUNDED birth scale, and nothing
        // ever revisits it. This is the missing fourth event: it gives every such row a real
        // `place_scale` and a real origin, then reclaims the boxes the re-tile abandoned.
        //
        // Placed AFTER `init_panel` so the whole video surface is published before the layout reads
        // it, and unconditional/un-gated for the same reason the WRITER seed at step 0a is: a row
        // laid out against no panel is a general defect, not a compositor one.
        //
        // A no-op on every boot with no pre-ready rows — one WRITER read and one table scan, then
        // return — which on x86 is EVERY boot, since step 0a seeds `WRITER` before anything can
        // mint a window. It is silent there too: the witness sits behind the same early return.
        unaos_kernel::video::wm::retile_on_ready();

        // UVUG-2: wire the SYS_FB_PRESENT seam to the real scan-out now that WRITER is initialized.
        // One registration call site; the hook centers a user program's presented off-screen surface
        // on the panel (see `video::screen::present_surface`). Same code on the baremetal and QEMU
        // kernel8 paths (both reach here with a live framebuffer). aarch64-only — the seam lives in
        // arch/aarch64/syscall.
        #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
        unaos_kernel::arch::aarch64::syscall::register_fb_present_hook(
            unaos_kernel::video::screen::present_surface,
        );
    } else {
        serial_println!(":: WARNING: No framebuffer detected ::");
    }

    // M5 (bare-metal aarch64): run the interactive OS on its own scheduler. Keyboard input and GUI
    // render become scheduled kernel threads on secondary cores, communicating over GUI_CHANNEL; the
    // BSP hands the framebuffer off (globals set above) and idles. Spawn BOTH here, together and only
    // once the framebuffer is ready, so the input producer never runs without its render consumer
    // (else a keystroke burst could fill the channel, block send(), and stall UART draining). Host
    // them on DIFFERENT APs (render on online.first(), input on online.last()) so the Channel
    // send/recv wakes cross-core — the metal-only path; with a single AP they coincide and cooperate.
    // Detach fbcon HERE (before the render task paints) so exactly one core writes the framebuffer.
    // If no AP came up (or the serial-only fallback took the early return), fall through to the shared
    // BSP loop below, which polls input + renders itself.
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    if framebuffer_addr != 0 {
        let online = unaos_kernel::arch::smp::online_secondaries();
        if let (Some(&render_cpu), Some(&input_cpu)) = (online.first(), online.last()) {
            GUI_CHANNEL.init(); #[cfg(all(feature = "login", feature = "desktop_firmware"))] { unaos_kernel::video::crystal::login::kb_wake_hook(|| if !SCREEN_APP_ACTIVE.load(core::sync::atomic::Ordering::Relaxed) { gui_send(unaos_kernel::pal::Event::Timer) }); } unaos_kernel::arch::sched::publish_role_split(render_cpu, input_cpu); // reserve waiter capacity on the BSP before the tasks block on it. KEYBOOT4 (B864): the login worker's outcome wakes the render task (status_tick's own Timer, its own gate; IRQ-safe, never waits on render). LINE-NEUTRAL ARM-SPLIT-PUBLISH (B1141): the split published lib-side for `sched::worker_cpu_apart` before the panel tasks spawn, one `[sched] split` line. LINE-NEUTRAL append, code first.
            // INROUTE: `input_router_selftest` used to run HERE. It does not any more — see its own doc
            // comment and the call site up in the `start_aps` block. The claim this comment used to make
            // ("EVENT_QUEUE is empty and no user slot is live") was false at this point in the boot: the
            // whole M6b..U7 fixture cascade is already spawned and running on the APs, holding ASIDs 1-8.
            unaos_kernel::tests::register("typematic", || { typematic_selftest(); unaos_kernel::pal::keyrepeat_selftest(); }); // UVUG-6: prove the dropped-KeyUp wedge is closed (report-level + guards)
            unaos_kernel::tests::register("inwedge", inwedge_selftest); // INWEDGE: prove the input router refuses a held panel lock instead of wedging the input core on it
            unaos_kernel::arch::serial::RX_READY.init(); // M5c: the RX-wake semaphore's waiter list
            if !desktop_firmware_activate_maybe() { unaos_kernel::video::fbcon::detach(); } #[cfg(not(all(feature = "pirast", feature = "desktop_firmware")))] rast_demo_maybe(); // RASTWIN-ARMED (PISPEC, pi-ledger PI23): on a desktop_firmware build the Pi demo no longer runs HERE, over the live witness cascade; it runs once at the armed seam (`rast_demo_armed_once`, file tail, called from the SHELLWIN-PI mint arm). CONSWIN-PI: the DESKTOP-READY seam rides the detach line on the same zero-source-lines discipline PI-RAST established, and it GUARDS the detach — `desktop_firmware_activate_maybe` answers true only when the console is ROUTED into a compositor window, and a routed console does not write the panel (`fbcon::draw_fb` hands back the window surface), so the one thing the detach exists to guarantee — exactly one core writing the panel — is already true and skipping it leaves the console window LIVE instead of freezing it at the handoff. Knob-off it is `#[inline(always)] false`, so this folds to the bare `detach(); rast_demo_maybe();` it has always been. // PI-RAST demo (no-op unless UNAOS_PIRAST=1) on the SAME source line as the detach it rides, so the wire-in adds ZERO source lines ahead of any panic Location — the pi knob-off byte-identity constraint (PI-V3D-1 bisect-proven). Helper defined at file tail; runs here because the panel is up, fbcon has just stopped mirroring, and the input/render service tasks below are not spawned yet (nothing else paints).
            // M5c: on metal, route + enable the PL011 RX interrupt (SPI 153) to the input core so the
            // input task is woken by the UART instead of polling. GICD config stays BSP-only (this is
            // global distributor state). A backstop task also periodically wakes the input service so
            // input still works (degraded to polling) if the SPI never delivers on some board. QEMU
            // raspi4b delivers no Group-1 IRQ (is_live() false) → skip both; the input task polls.
            if unaos_kernel::arch::timer::is_live() {
                unaos_kernel::arch::gic::enable_spi(
                    unaos_kernel::arch::serial::PL011_RX_INTID,
                    input_cpu,
                );
                unaos_kernel::arch::sched::spawn("rx-backstop", rx_backstop, 0, input_cpu);
                // PI-UI-2: the 1 Hz status-strip refresh pulse. Co-located on the input core (a
                // once-a-second wake, off the render core's frame-pacing critical path). Timer-gated
                // like rx-backstop: its sleep_ticks nap needs the live timer IRQ to wake.
                unaos_kernel::arch::sched::spawn_stack("status-tick", status_tick, 0, input_cpu, unaos_kernel::arch::sched::DEEP_STACK_SIZE); unaos_kernel::callout::spawn(input_cpu); /* READSIDE12 (SR10256): the settings pass, with or without Quarry */ // SR10299: 23728 B by direct calls on the desktop build
                // ELESSAR (SR10297): the desktop program's image read, digest and spawn, off the HID pump's pass.
                #[cfg(all(feature = "login", feature = "desktop_firmware"))]
                unaos_kernel::arch::sched::spawn_prio_stack("desk-start", unaos_kernel::video::wmcap::start_task, 0, input_cpu, unaos_kernel::arch::sched::PRIO_NORMAL, PUMP_PATH_STACK_SIZE);
                // PIUSB-26: the xHCI event pump on its own ~4 ms cadence (see `usb_pump`). Co-located
                // on the input core; timer-gated like the neighbours (its `sleep_ticks` nap needs the
                // live timer IRQ). In QEMU raspi4b (not spawned) the input task's poll-nap still pumps.
                // SCHED-PRIO: the HID-report path runs in the interactive SERVICE band. Its passes are
                // micro (see `[piusb26]` — a `poll_events` on an empty ring), it naps between them,
                // and it is the whole latency budget of a moving mouse: a pump pass that queues behind
                // a spinning vug is a pointer report that arrives late, which is the P73 symptom.
                unaos_kernel::arch::sched::spawn_prio_stack(
                    "usb-pump",
                    usb_pump,
                    0,
                    input_cpu,
                    unaos_kernel::arch::sched::PRIO_SERVICE, PUMP_PATH_STACK_SIZE, // STACKPOOL — the HID pump gets a RIGHT-SIZED kernel stack, the U7STK cure applied to the THIRD task SPIN-6 has convicted of running its own frame chain off the bottom of the blanket 16 KiB. Pi METAL only, dsktp boot 11 — QEMU raspi4b delivers no Group-1 timer IRQ on this path, so no preemption frame ever lands on this task's stack there and no gate in this tree can reproduce it: `[spin6] cpu=3 REFUSING corrupt switch-in: task=98:usb-pump ctx_sp=0x207df00 outside its stack [0x207e000,0x2082000)`, 256 B below its OWN low bound — and `ctx_sp` is a field of the heap `Task`, not a word on this stack, so a neighbour writing IN could not have produced it (see the tail block). THIS TASK IS PETER'S "close the quarry, reopen it -> wedge": the dock tile's reopen latch drains on the INPUT path (`wc_click_route` -> `strip::press_route` -> `quarry::service`), so a FAT directory listing and a compositor window create run on the HID pump's stack, on top of the BOT storage subtree that only started running to completion once his card actually mounted. Const + the discriminator + the four measurements at the file tail, and the arg FOLDED onto this line: knob-off line-neutrality, PARITY §5.3.
                );
            }
            // SCHED-PRIO — the two panel service tasks join the band (see `sched::PRIO_SERVICE` for
            // the policy, the non-starvation argument and the lock/inversion accounting).
            //
            //   * `input`  — the input ROUTER: drains the UART/HID source and posts into GUI_CHANNEL.
            //     Everything downstream of a keystroke or a pointer report is gated on this task
            //     getting the core.
            //   * `render` — the COMPOSITOR PASS OWNER: `Screen::flush` → `wm::service_damage`, the
            //     cursor bracket, and the deferred-erase queue's liveness guarantee. The triage
            //     measured its composites collapsing 0.99→0.43/s under a six-vug fleet and its
            //     WM-lock erase defers going 29%→76%; it was a round-robin peer of every one of those
            //     fleets, on a core they are also placed on.
            //
            // `rx-backstop`, `status-tick` and `orphan-reaper` deliberately STAY at PRIO_NORMAL: the
            // first two are coarse periodic pokes with no latency requirement (a late 4 Hz strip
            // sample is invisible), and the reaper is background block I/O. Elevating them would put
            // the strip's `format!` + full-width band fill ahead of the fleet for no panel benefit.
            unaos_kernel::arch::sched::spawn_prio_stack(
                "input",
                input_service,
                0,
                input_cpu,
                unaos_kernel::arch::sched::PRIO_SERVICE, PUMP_PATH_STACK_SIZE, // STACKPOOL — the input ROUTER takes the same size for the same reason, and it is not defensive: `input_service`'s poll-nap branch calls `pump_usb_into_gui()` (line 4301) — the identical function `usb-pump` faulted inside — so the quarry-reopen chain that ran task 98 off the bottom of its 16 KiB is reachable on THIS task's stack too. Which of the two takes it is a race the timer decides: on metal both exist and `usb-pump` gets there first at its ~4 ms cadence, but the poll-nap branch is the ONLY caller under QEMU raspi4b (`usb-pump` is timer-gated at spawn, line 1322, so it is never spawned there). Sizing one and not the other would have left the defect wearing the other task's name — and losing `input` is strictly worse: it is the sole drain of the UART/HID source, so its death takes the keyboard with it. Shared const, one rationale, at the file tail. ⚠ FOLDED onto the pre-existing arg line — PARITY §5.3.
            );
            unaos_kernel::arch::sched::spawn_prio_stack(
                "render",
                render_service,
                0,
                render_cpu,
                unaos_kernel::arch::sched::PRIO_SERVICE, RENDER_STACK_SIZE, // SHELLUP — the render task gets a RIGHT-SIZED kernel stack, the U7STK cure applied to the SECOND task SPIN-6 convicted of running its own frame chain off the bottom of the blanket 16 KiB. Pi METAL only, dsktp boot 10, BOTH flights — QEMU raspi4b delivers no timer IRQ on this path, so no preemption frame ever lands on this task's stack there and no gate in this tree can reproduce it: `[spin6] cpu=1 REFUSING corrupt switch-in: task=103:render ctx_sp=0x2089f80 outside its stack [0x208a000,0x208e000)`, 128 B below its own low bound (flight 2: 96 B). THE DROP IS WHAT MADE BOOT 10'S DESKTOP — this task is the sole `GUI_CHANNEL.recv()`, the sole serial-shell-inbox drain, and the only site that mints the shell window, so its death left `[click2] depth gui_chan=65 (sent=66 recv=1)` frozen for the rest of BOTH boots, no `[shellwin-pi]` line, no `[pulsewin] open`, and no shell answer on the wire. Const + rationale at the file tail and the arg FOLDED onto this line: knob-off line-neutrality, PARITY §5.3.
            ); #[cfg(not(feature = "login"))] unaos_kernel::arch::sched::spawn_prio_stack("tests-src", unaos_kernel::tests::loginless_task, 0, online.iter().copied().find(|c| *c != render_cpu && *c != input_cpu).unwrap_or(input_cpu), unaos_kernel::arch::sched::PRIO_NORMAL, RENDER_STACK_SIZE); /* KERNEL8CERT3 (SR10267): the login-less announce + tests-at-boot battery on its OWN one-shot task (a core that is neither render nor input when one is online) — on the render task it stalled the panel (no [click2] drain while it ran). LINE-NEUTRAL */
            // U11-M2b: the deferred-free REAPER used to be spawned HERE. It is not any more — it now goes up
            // in the `start_aps` block, before the EL0 fixture cascade that can orphan a chain (see the
            // U11-REAP ORDERING FIX comment at that call site for the deterministic FAIL this site caused).
            // The summary line below still reports its load-balanced (SCHED-3b) scheduling: by this point the
            // reaper has been placed, alongside the two panel services spawned just above.
            serial_println!(
                ":: INPUT on core {} + RENDER on core {} + orphan-reaper load-balanced scheduled (OS on its own scheduler; BSP idle) ::",
                input_cpu, render_cpu
            );
            // PIUSB-33: NOW run the DEFERRED half of the split — enumeration only, on the BOOT CORE, past
            // the GUI-task spawn above. The RC + xHCI hardware bring-up already ran EARLY in build_boot_info
            // (the P38-proven context; the RC APB read that P39/P40/P41 proved hard-stalls in this deferred
            // context is long done, `XHCI_READY` set). The input/render tasks are already live on the APs
            // (the panel is unblocked and painting), so `enumerate`'s heap-backed DMA-side walk (rings, RS=1,
            // port/HID/storage) runs here without freezing the panel — and it touches the xHCI BAR MMIO, not
            // the stalling RC APB, so the deferred context is safe for it. Runs once, publishes the xHCI
            // controller, and hands steady-state servicing to `usb_pump` (spawned above). QEMU census-skips.
            #[cfg(feature = "piusb")]
            unaos_kernel::arch::piusb::bringup_task(0);
            // SMP-BAL: after its boot duties the BSP joins the scheduler (steal-eligible kernel
            // tasks only land here; user/pinned never do) instead of parking in hlt_loop forever.
            unaos_kernel::arch::sched::run_bsp(0);
        }
    }

    // SCHED-X86 (x86_64): the same handoff, on this arch, for the same reason. The BSP hands the
    // panel to scheduled kernel services and then JOINS THE SCHEDULER instead of falling into the
    // inline GUI loop below — the loop that made `bg`/`run` place ring-3 tasks on a core which never
    // popped its run queue (metal: 2 BGRUN spawns, zero `SYS_WIN_CREATE`, zero `:: SYSCALL:`, both
    // kills burning the full KILL_CONFIRM_MS, `c0:0/0` beside `0/263` everywhere else).
    //
    // It must diverge HERE, before `let mut console` / `Screen::new` below: `x86_render_service`
    // builds its own ~28 MiB cached-RAM back buffer, and a second one on the BSP would OOM the 48 MiB
    // metal heap. Same placement, and the same reason, as the Pi's block above.
    //
    // Gated off under `rast`: the RAST-1 demo below drives the BSP's local `screen`, which does not
    // exist on this path. That knob keeps the inline loop.
    #[cfg(all(target_arch = "x86_64", not(feature = "rast")))]
    if framebuffer_addr != 0 {
        let online = unaos_kernel::arch::smp::online_aps();
        // Two DISTINCT cores or nothing. `XHCI_CONTROLLER` is a raw `unaos_kernel::sync::Mutex` and both the
        // service task and the render/shell task take it (the latter through `fat` block reads,
        // `pal::pump_and_poll` inside a full-screen app, and `lsusb`). Kernel tasks are preempted
        // like any other, so two preemptible takers of a raw spinlock on ONE core deadlock it: the
        // spinner cannot yield, so the holder it displaced can never be redispatched. Cross-core the
        // same contention is bounded spin and progresses. Declining the handoff is the honest
        // fallback — the inline loop below still works, it is only unscheduled.
        let split = match (online.first(), online.last()) {
            (Some(&render_cpu), Some(&svc_cpu)) if render_cpu != svc_cpu => {
                Some((render_cpu, svc_cpu))
            }
            _ => None,
        };
        if let Some((render_cpu, svc_cpu)) = split {
            // WITCORE: publish the split BEFORE anything is spawned, and emit the placement witness.
            // Every other site that needs a core (`smp::worker_cpu` for the cooperative ring-3 fixture
            // ladder, `smp::xhci_worker_cpu` for preemptible `XHCI_CONTROLLER` takers) asks that module
            // rather than re-deriving `online_aps().first()` — which, since SCHED-X86, silently named
            // the RENDER core. This call is what makes those answers correct: it must precede the
            // spawns, and it precedes `fbcon::detach()` so the `:: SCHED-X86 PLACE: ... ::` line also
            // lands on the panel of the serial-less metal boot.
            unaos_kernel::arch::smp::publish_sched_split(render_cpu, svc_cpu);

            // Reserve the channel's waiter capacity on the BSP, before any task can block on it —
            // otherwise the first park would grow a `VecDeque` (and take the heap lock) inside the
            // path that is proven not to allocate. Must precede the spawns.
            GUI_CHANNEL_X86.init();

            // USBDBG-INVERT — the regime witness, printed at the takeover it exists to prove. Ahead
            // of the detach below, so the line also lands on the panel of a serial-less diagnosis
            // card. A no-op line on every build without the knob (the whole fn is cfg'd out).
            #[cfg(all(feature = "usbdebug", feature = "wc"))]
            usbdebug_invert_witness();
            // The handoff milestones, replicated from below in their existing order and fired BEFORE
            // any task can paint. HANDOFF-CLEAN: record + detach strictly before the first console
            // frame, so the milestone's on-panel leg draws on the PRE-GUI panel and nothing paints
            // behind the GUI afterwards.
            unaos_kernel::bootlog::record("gui:handoff");
            // BPACE: the desktop-up number — the one every boot-pace trim is measured against. It
            // must keep landing on this path or the ledger silently loses its terminal stamp.
            unaos_kernel::bootpace::record("gui");
            // The GUI now owns the screen — stop fbcon mirroring serial onto the framebuffer, so
            // exactly one core writes the panel (a panic re-attaches).
            unaos_kernel::video::fbcon::detach();

            // The Pi's order: device service, then input, then render. `arg` carries the core index
            // so each task's own dispatch witness names the core it actually woke up on rather than
            // the one we intended.
            unaos_kernel::arch::sched::spawn_stack(
                "usb-pump",
                usb_pump,
                svc_cpu,
                svc_cpu,
                unaos_kernel::arch::sched::PRIO_NORMAL, unaos_kernel::arch::sched::PUMP_PATH_STACK_SIZE, // PUMPSTACK (rmbp-ledger B1006) — the x86 usb-pump comes off the BLANKET 16 KiB onto a MEASURED 32 KiB through the existing `spawn_stack` (RENDSTACK's shape, the render spawn below): flight 38 boot 1 halted it at `[stack] guard hit task=usb-pump size=16384 high=17712 holding=2` inside its prtscr step (the PNG encode, then the UnaFS write under the ticket). The Pi's `PUMP_PATH_STACK_SIZE` (this file's tail) is aarch64-only; the x86 twin and the numbers are the PUMPSTACK block at the tail of `arch/x86_64/sched.rs`, which also sizes the singleton RESTART the same. `input` stays 16 KiB: its x86 body only drains the event ring. ⚠ FOLDED, call RENAMED in place, line count unchanged; x86-only by the enclosing cfg.
            );
            unaos_kernel::arch::sched::spawn(
                "input",
                input_service,
                svc_cpu,
                svc_cpu,
                unaos_kernel::arch::sched::PRIO_NORMAL,
            );
            // WCSER-REHOME: record where the render role LIVES, as distinct from where the split
            // published it. They are the same today and stop being the same the moment a steal
            // declares this core dead — see `render_rehome_service`.
            RENDER_ROLE_CPU_X86.store(render_cpu, core::sync::atomic::Ordering::Relaxed); unaos_kernel::callout::spawn(svc_cpu); // READSIDE12 (SR10256): the settings pass, with or without Quarry
            unaos_kernel::arch::sched::spawn_stack(
                "render",
                x86_render_service,
                render_cpu,
                render_cpu,
                unaos_kernel::arch::sched::PRIO_NORMAL, unaos_kernel::arch::sched::RENDER_PATH_STACK_SIZE, // RENDSTACK — the render service comes off the BLANKET 16 KiB onto a MEASURED 32 KiB, the same cure and the same number the Pi applied to `usb-pump`/`input` after dsktp boot 11 (`PUMP_PATH_STACK_SIZE`, this file's tail). QUARRYX86-2 is what made it owed on this arch: its x86 click-router arm (`arch/x86_64/syscall.rs`) drains the dock's Quarry latch by calling `quarry::service()` -> `open()` — a panel read, two VFS `read_dir`s and a surface alloc — and the only two routers that reach it here are `kernel_main` (the BOOT stack, not a `Task` at all) and THIS task. The size comes from the `:: STACK: render high=` readings the `witness` probe now takes on the service dump's ~5 s cadence, not from the Pi's precedent: the RENDSTACK block at the tail of `arch/x86_64/sched.rs` carries the numbers and the margin. `TASK_STACK_SIZE` is untouched — sizing one deep path is the honest fix; raising the blanket charges every kernel task in the system for it. ⚠ FOLDED onto the pre-existing arg line with the call RENAMED in place, never a line added: this file's panic `Location`s are load-bearing and its line count is identical before and after. x86-only by construction — the whole `if` sits under `#[cfg(all(target_arch = "x86_64", not(feature = "rast")))]` (line 1510), so no aarch64 byte moves.
            );
            unaos_kernel::bootlog_println!(
                ":: SCHED-X86: RENDER on core {} + INPUT/usb-pump on core {} ({} AP(s) dispatching) — OS on its own scheduler ::",
                render_cpu, svc_cpu, online.len()
            );
            // The BSP joins the scheduler. Diverges — nothing below this line runs on this path.
            unaos_kernel::arch::sched::run_bsp(0);
        }
        unaos_kernel::bootlog_println!(
            ":: SCHED-X86: {} AP(s) dispatching — the render/service split needs 2 distinct cores; GUI stays inline on the BSP ::",
            online.len()
        );
    }

    let mut console = unaos_kernel::console::Console::new();

    // Build the double-buffered screen over the framebuffer. FrameBuffer is Copy, so we take a
    // handle and release the WRITER lock immediately. All GUI drawing now goes to a cached-RAM
    // back buffer; render() flushes only the damaged region to the (slow) framebuffer.
    let front_fb = *unaos_kernel::video::WRITER.lock();
    let mut screen = unaos_kernel::video::Screen::new(front_fb);

    // RAST-1/RAST-TEGRA (x86/virt + aarch64/virt, `rast` knob): run the software-rasterizer cube demo
    // through the panel `Screen` (call-never-edit), then hand the panel back. QEMU-witnessable path —
    // GICv2 virt + ramfb reaches here (Orin panel is wired in `tegra_early_stop`). Byte-identical off.
    #[cfg(all(feature = "rast", any(target_arch = "x86_64", all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra")))))] // `pi`/`tegra` are AARCH64 BOARD SELECTORS and may only subtract on aarch64. This is the virt/x86 arm of three; `rast_demo_maybe` and `rast_demo_maybe` are the others and BOTH carry `target_arch = "aarch64"` — this one did not, which was the defect: a build that set `pi` on x86 silently lost the demo AND kept the inline loop the `not(rast)` arm above hands off for, strictly worse than either branch. Folded onto this line to stay line-neutral (panic `Location` records embed line numbers; PARITY §5.3).
    {
        unaos_kernel::video::fbcon::detach();
        #[cfg(feature = "rastmc")] unaos_kernel::rast_demo::run_mc(&mut screen); unaos_kernel::rast_demo::run(&mut screen); // RASTPORT: the multi-core rung runs FIRST (1-core baseline + frame-pipelined pass, both unpaced) so the paced visible spin stays the last panel content — the same ordering the Orin call site uses, for the same reason. On the SAME SOURCE LINE as the `run` call it rides, so the wire-in adds ZERO source lines ahead of any panic Location (the PI-V3D-1 byte-identity convention); with `rastmc` off this folds to the bare `run(&mut screen);` RAST-1 has always had. NOTE this whole block is reached ONLY because `rast` compiles the SCHED-X86 handoff out (the `not(feature = "rast")` gate above) — with the handoff live, `run_bsp` diverges and nothing here runs. Deliberately gated identically to the sibling call (`not(pi)`, `not(tegra)`) so the REDSORT `pi`-leak fix covers BOTH call sites when it lands, rather than one.
    }

    let mut pal = unaos_kernel::pal::TargetPal::new(&mut screen);

    // GUI-WITNESS: the last milestone — the GUI is about to take the panel. Record it BEFORE the
    // detach so the ring captures the exact moment fbcon stops mirroring serial to the screen; from
    // here the `bootlog` shell verb is the operator's only witness surface (serial is silent on GUI
    // builds and the boot log is now painted over).
    //
    // HANDOFF-CLEAN (metal defect fix): record + detach STRICTLY BEFORE the first console paint.
    // The old order painted the console, then recorded this milestone — whose QUIET-PANEL on-panel
    // leg drew a text line straight onto the front framebuffer OVER the just-rendered prompt (the
    // "flash of text that garbles the prompt" Peter saw at the end of boot). Now the milestone
    // paints on the pre-GUI panel, detach flips GUI_ACTIVE, and NOTHING may paint behind the GUI
    // after this point (a panic still re-attaches).
    //
    // USBDBG-INVERT — the regime witness on the OTHER x86 takeover: this inline path is what a card
    // with fewer than two dispatching APs falls into, and a diagnosis card is exactly the kind of
    // machine that can land here, so the line must not be exclusive to the scheduled handoff.
    #[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
    usbdebug_invert_witness();
    unaos_kernel::bootlog::record("gui:handoff");
    // BPACE: the desktop-up number — the one the operator's stopwatch has been approximating. Every
    // trim this arc's successor considers is measured against `gui=` on the total line.
    unaos_kernel::bootpace::record("gui");

    // The GUI now owns the screen — stop fbcon mirroring serial output onto the framebuffer
    // (a panic re-enables it). Boot diagnostics up to this point stay on screen until the first
    // console frame below repaints.
    unaos_kernel::video::fbcon::detach();

    console.draw(&mut pal);
    pal.render();

    use unaos_kernel::pal::GneissPal;

    // CURSOR-HIDE: whether the console loop last drew the cursor, so the auto-hide transition
    // erases the sprite exactly once (the full-screen demos clear every frame and need no erase).
    let mut cursor_was_visible = false;

    loop {
        // Poll xHCI Controller, then run any deferred storage work (synchronous BOT
        // transactions run here, in a safe non-event context).
        // WEDGE-8 (F3): a claimed LOAN — the BOT work runs with no lock held; a Busy claim
        // (another context has the loan) skips this pass and the next frame retries.
        if let Ok(mut xhci) = unaos_kernel::drivers::xhci::claim() {
            xhci.poll_events();
            // BOOTPACE M2 — CONSOLE-FIRST: `service_ftdi` ahead of `service_storage`, so the console
            // is armed before the deferred SCSI bring-up (which `service_storage` now holds until the
            // enumeration queue drains) puts its multi-second chain on the wire. Ordering only.
            xhci.service_ftdi();
            xhci.service_storage();
            xhci.service_hubs();
            xhci.service_hid_setproto();
            xhci.service_slot_disposal();
            xhci.service_enum();
        }
        // EHCI-3 (x86, ehcihid knob): poll the EHCI HID interrupt endpoints (internal rMBP
        // keyboard/trackpad). Same polled-service spot as the xHCI hooks above.
        #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
        unaos_kernel::drivers::ehci::service_ehci_hid();
        // KEYREPEAT-X86: synthesise a held key's repeat before this pass's drain below.
        #[cfg(target_arch = "x86_64")]
        x86_typematic_pump();

        // STOR-1 (x86, irqstorage knob): bring up the interrupt-driven storage service task once a
        // block device is present (before the storage fixtures submit through it), then run the
        // `bx-blockreq` self-test once. Both are one-shot + gated on storage; a no-op without the knob.
        #[cfg(all(target_arch = "x86_64", feature = "irqstorage"))]
        {
            unaos_kernel::drivers::xhci::irqstorage::start_service_once();
            unaos_kernel::drivers::xhci::irqstorage::selftest_once();
        }
        // Once storage is up, mount + log the FAT volume geometry (one-shot). Runs with the xHCI
        // lock released; read_block re-locks it briefly, so there is no nested-lock hazard.
        unaos_kernel::fs::fat::probe_once();
        // BT-BOND M1 (holocron knob): the classed-record store's whole main-loop presence — one call,
        // here, beside `probe_once` and for the same reason that one is here rather than in a driver: the
        // deferred write MUST run with no driver lock held. The Bluetooth chain that produces the record
        // this store exists for runs inside `service_ehci_hid()` holding `EHCI_HID`, and the writable FAT
        // volume rides USB mass storage serviced from that same pass — so a filesystem write issued from
        // in there would contend the xHCI storage loan from inside the EHCI service pass AND hold the
        // internal keyboard and trackpad hostage for its duration. The producer marks RAM dirty under the
        // lock; THIS call site does the I/O. `flush_if_dirty` re-checks that invariant rather than trusting
        // the placement (it DEFERS while `EHCI_HID` is busy — it does not refuse; see HCR1), so a call site that gets it wrong
        // goes loud instead of wedging. One-shot inside: the pure fixtures fire on the first pass, the load
        // latches once storage is up, and the flush costs a relaxed atomic load per iteration thereafter.
        // Like `fatverb_storage_witness`, it sits at ALL THREE storage-ready passes this file carries,
        // because which pass a given build reaches depends on its knobs.
        #[cfg(feature = "holocron")]
        unaos_kernel::fs::holocron::service(); #[cfg(feature = "login")] unaos_kernel::fs::users::service(); #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] unaos_kernel::video::crystal::login::notice_service(); unaos_kernel::pwwire::refresh(); unaos_kernel::callout::pass(); /* READSIDE12 (SR10256): the settings pass on an image with no desktop pass */ /* CONSOLEFIX M2 (B365): a session notice closes itself on time, a queued one opens without waiting for a key */ /* CONSOLEFIX M3: the raw-key echoes' cached LOGIN13 state */ #[cfg(all(target_arch = "x86_64", feature = "btc"))] unaos_kernel::drivers::ehci::bthid::store_service(); // BTHID (B339): the bond store (attributes on <home>/.config/unaos/bt/<addr12>) loads and flushes HERE, outside the EHCI lock, beside holocron. LOGIN M1 — see the first pass. ⚠ LINE-NEUTRAL append.
        // PRTSCR: perform a pending Print Screen capture (`video::prtscr`). Here, beside
        // `probe_once` and `holocron::service`, and for the SAME reason those are here rather
        // than in a driver: the HID decoders detect the key edge while holding their controller
        // lock, and the writable FAT volume rides USB mass storage serviced from that same pass,
        // so an encode-and-write issued from in there would contend the storage loan from inside
        // the input pass and hold the internal keyboard and trackpad hostage for seconds. The
        // decoder sets a flag; THIS call site does the work. Ungated and arch-neutral, at all
        // THREE storage-ready passes this file carries, because which pass a given build reaches
        // depends on its knobs. Idle cost: one relaxed atomic load per iteration.
        unaos_kernel::video::prtscr::service();
        // PRTSCR-ST (prtscrst knob, default OFF): the capture's BOOT-TIME-WRITE witness — one
        // real capture through the same `capture()` the verb and the key call, then a read-back
        // of what landed on the medium. Here for the same reason `service` is here: it writes the
        // FAT volume and must do so with no driver lock held. It latches only on a pass that HAD
        // a volume, so an early pass before storage enumerates does not burn the one attempt.
        #[cfg(feature = "prtscrst")]
        unaos_kernel::video::prtscr::selftest_once();
        // SELFHOST-2 (x86, selfhost knob): the source-verify + tar walk, one-shot — see the note at
        // the first loop site. This is the pass a headless `test`/`test-fat` boot reaches.
        #[cfg(all(target_arch = "x86_64", feature = "selfhost"))]
        unaos_kernel::selfhost::verify_source_once();
        // SDHC-4b (x86, sdhcblk knob): mount the INTERNAL SD card READ-ONLY once it has registered
        // under its own block handle, and emit the witness (one-shot). See the note at the other loop
        // site: it reads only and never becomes a second x86 FAT mutator.
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        unaos_kernel::fs::fat::sdhc_probe_once(); #[cfg(target_arch = "x86_64")] unaos_kernel::fs::bootdisk::root_pass_service(); // BOOTSLOW (rmbp-ledger B201): THE ROOT PASS — on the first pass that has a block source, bind the root by content (`fs::bootdisk::locate`, the one survey every caller uses) and give the probes that do not serve it (the Bluetooth campaign, the audio tone) their verdict. Beside the storage probes and ahead of every consumer below; at all THREE x86 service loops, because which loop a build reaches depends on its knobs and a loop without it would hold those probes until the settle. ⚠ LINE-NEUTRAL append, statement BEFORE the comment.
        // FATVERB: the shell's storage witness (one-shot) — see the note at the first loop site.
        // This file carries THREE storage-ready passes and which one a given x86 build reaches
        // depends on its knobs, so the call sits at all three and the latch inside makes it speak
        // exactly once. Mutates nothing.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::shell::fatverb_storage_witness();
        // WIFI-1 (wifi knob): the Broadcom/bcma firmware-load path. Runs the PCI-config census once,
        // then — because the blob lives on the FAT volume the USB-storage device serves, which
        // enumerates asynchronously above — waits here for that device and stages the blob exactly
        // once. Forward-only and terminal: after one attempt it parks, so this costs a relaxed atomic
        // load per iteration for the rest of the boot. Read-only in arc 1 (no MMIO, no device write).
        // Like `fatverb_storage_witness` above, it sits at all THREE storage-ready passes this file
        #[cfg(target_arch = "x86_64")] unaos_kernel::drivers::mt7925::service(); // ZENBOOKMT7925 (zenbook-ledger Z5): the MT7925 S1 probe rides this pass beside the Broadcom service call below (same forward-only shape; LINE-NEUTRAL, code before the comment, its own cfg alone on this line for GATE-FC2). carries, because which pass a given x86 build reaches depends on its knobs.
        #[cfg(all(target_arch = "x86_64", feature = "wifi"))] unaos_kernel::wifi::service();
        #[cfg(all(target_arch = "x86_64", feature = "wifi", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::note_wifi_census(); #[cfg(all(target_arch = "x86_64", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::sticky_clear_post_enum(); // WIFISWEEP (rmbp-ledger B113, shut-out register §6 P7) — THE NOTE THE OTHER TWO SITES POINT AT. SECSTA2's second W1C clear of the root port's sticky latches used to be the last statement of `arch::x86_64::pci::init`, on the claim that it stood after "the LAST bus walk of the boot". It did not: `wifi::bus::census` (`wifi/bus.rs:125`) is a full `for bus in 0u16..256` x 32-slot config sweep reached from `wifi::service()` on the line above, and flight 8 measured it at 23516 ms against that clear at 23263 ms — 253 ms LATER — so the baseline the rung stored was taken BEFORE the boot's last walk, a config read to an absent function on bus 1 (the bus under the root port being sampled) master-aborts into that bridge's Secondary Status, and neither `relatch=secsta:2000` nor the storm's `d_secsta=2000 at n=1` could be attributed. HERE is the boot's real "all walks done" point on BOTH builds: with `wifi`, because the sweep has just returned on this very pass; without it, because `wifi::service` is cfg-erased and this is still below `init_network` → `find_device`, the last walk `pci::init` performs (`grep -rn '0\.\.=255\|0u16\.\.256' crates/kernel/src` — every other walker in the kernel is called from inside `pci::init`). `note_wifi_census` runs FIRST so `walks_since_enum=`/`walkers=` on the printed line name what ran since enumeration; both functions latch internally, so a loop site cannot double-count or re-baseline. Same BSP (`SCHED-X86: BSP entered run loop cpu=0`), same CF8 accessors, same `bar1wedge` knob, no new knob; GPACE samples `span` inside `pci::init`, which this call no longer runs in, so the pacing row it was placed to protect is untouched by construction. Appended to THIS line, before the comment: knob-off both statements are cfg-erased and no panic `Location` below moves. LINE SHAPE: `wifi::service()` was folded up onto its own `#[cfg]` attribute line so these two statements get a line of their own WITHOUT changing this file's line count (6/6 in `git diff --numstat`) — GATE-FC2 reads a reference's cfg as the union of every `#[cfg]` ON ITS LINE, so leaving these appended beside `wifi::service()` made `pub mod wifi` look declared wider than every path reaching it and failed `./arroyo check`.
        // PIUSB-27: on the USB storage-ready edge, mount the stick's FAT volume read-only under /fs/usb
        // and emit the witness (aarch64 Pi path; runs here with the xHCI lock released, like probe_once).
        #[cfg(target_arch = "aarch64")]
        unaos_kernel::fs::fat::piusb27_service(); #[cfg(all(target_arch = "aarch64", feature = "ga10bprobe5", feature = "witness"))] unaos_kernel::arch::ga10b_fw::fixture_service(); // GA10B-PROBE5 fixture (orin-0912b, `UNAOS_GA10B_PROBE5=1 ./arroyo test-arm`, witness only): the rung-5 firmware LOADER run on QEMU virt against the SYNTHETIC `GA10B/` + `GA10BBAD/` FAT image arroyo builds — GA10B/ must print `[ga10bfw] -> LOADED`, GA10BBAD/ must print `-> REFUSED reason=digest`. HERE because this is the storage-ready pass a headless test-arm boot reaches (the SELFHOST-2 note above) and the loader reads the stick through the VFS; the latch inside speaks once. Appended to THIS line, before the comment: knob-off it is cfg-erased and no panic `Location` below moves.
        // GUI-WITNESS M3 (witness knob): re-dump the boot-milestone ring to serial whenever it grows.
        // On QEMU (serial live) this makes the recorded ring — including the FTDI/block milestones that
        // land from inside this loop — verifiable in serial.log without keyboard input, the M3 proof
        // path. Absent from a real metal GUI build (not witness); there the `bootlog` shell verb reads
        // the same ring on-panel. Serial-only + bounded (one print per new milestone).
        // USBDBG-INVERT: `usbdebug` joins the gate here for the reason the scheduled pump's copy
        // gives — the terminal loop called this UNGATED, and an inverted card that falls into this
        // inline loop (fewer than two dispatching APs) must not lose the M3 proof path either.
        #[cfg(any(feature = "witness", feature = "usbdebug"))]
        unaos_kernel::bootlog::service_serial_dump();
        // BPACE: re-emit the boot-phase timing ledger whenever it grows. NOT under the `witness`
        // gate above, and that difference is the point: the media `./arroyo esp-x86` writes carries
        // neither `witness` nor `usbdebug`, so a gated ledger would be absent from the only build
        // that ever reaches the bench. The GUI loop is where the late tags (`stor-*`, `fat-mount`,
        // `fr-flush`, `ftdi-up`) land, and where the last full block is emitted onto the live wire.
        unaos_kernel::bootpace::service_dump();
        // FLIGHT-RECORDER (x86): flush the captured serial boot log to UNAOS.LOG on the FAT volume so
        // a consumer who booted the vm-image (no serial capture) can copy the log off afterward.
        // Gated on storage internally; re-flushes on growth, throttled; never blocks boot.
        #[cfg(target_arch = "x86_64")]
        unaos_kernel::flight_recorder::service(); #[cfg(feature = "selfdiag")] unaos_kernel::bootwit::service(); // SELFDIAG M1 (B324): the armed desktop-ready boot-log write (same-line fold)
        // WITSWEEP (SERWIT-2 reachability): on x86 the mirror-tap announcement + one-shot verdict ride
        // `flight_recorder::service()` (its first statement). That function is x86-only, so on aarch64
        // the whole `[mirror]`/`:: SERWIT-2 ::` block never reached the wire and the TSTE tap-drop
        // counters were write-only. Mirror the x86 placement here: this loop iteration is an IRQs-
        // unmasked, no-locks-held, non-print context, exactly the contract `mirror_service` states.
        // Always-on — SERWIT is law, not a knob. (The aarch64 BAREMETAL builds never reach this loop —
        // the scheduler path owns them; their call rides `pump_usb_into_gui`, see there.)
        #[cfg(target_arch = "aarch64")]
        unaos_kernel::serial_ring::mirror_service();
        // U2 (x86): once a block device is present, load HELLO.BIN off the FAT volume and run it in
        // ring 3 (one-shot, gated like probe_once). Must live HERE, in the main loop — not with the
        // pre-xHCI U1a/U1b demo — because `fat::mount()` needs the usb-storage block device that
        // enumerates asynchronously above. No-op on aarch64 / when no FAT volume is present.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::arch::syscall::u2_probe_once();
        // U4x (x86): the process model — sys_spawn (returns a HANDLE) + sys_wait (reaps by handle).
        // One-shot, gated on storage like U2; pre-stages HELLO.BIN here (IF=1 — the syscall handler is
        // IF-masked and the xHCI BOT pump hlt()s), then runs a parent that spawns + reaps 2 children by
        // handle, plus an orphan whose sys_wait(0) -> -ECHILD (per-process handle tables).
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::arch::syscall::u4x_probe_once();
        // U5x (x86): handles as CAPABILITIES — rights + the enforcement CHECK + grant/attenuate/revoke +
        // routed sys_write + teardown-clear. One-shot, gated on storage + after U4x; inline-blob fixture.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::arch::syscall::u5x_probe_once();
        // U6x (x86): the general OBJECT TABLE — (kind, target, rights) descriptors + first-free allocation
        // for ALL kinds, closing U5x's fixed CONSOLE_FD collision. One-shot, gated on storage + after U5x;
        // a printing spawner both prints AND spawns 2 children off the reserved console index (the case U5x
        // couldn't serve), plus a kernel-side File/Socket-kind + no-collision proof.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::arch::syscall::u6x_probe_once();
        // U6bx (x86): REAL File handles — SYS_OPEN mints a File capability from the BSP-staged set and
        // SYS_READ serves bytes through it gated by CAP_READ (the pi4 U6b twin; the staged source is the
        // honest x86 divergence — the IF-masked handler can't pump the hlt()-ing xHCI BOT read). One-shot,
        // gated on storage + after U6x.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::arch::syscall::u6bx_probe_once();
        // INSTALL-CORE (x86, installdemo knob): once the block device (the armed BLANK scratch disk
        // the builder attaches under UNAOS_INSTALLDEMO=1) is present, run the installer engine
        // end-to-end — blank-check, GPT write + parse-back verify, FAT32 format, copy-and-verify a
        // payload by re-reading every extent, the in-tree FAT read-back interop check, the negative
        // (1-byte-corruption-caught) test, and the post-write refusal guard — emitting the
        // `:: INSTALL: gpt+fat32+copy verify => PASS ::` witness. One-shot + gated on storage. No-op
        // (module absent) without the feature; never touches the boot ESP (a separate ide-hd).
        // INSTGUI supersedes the auto-probe: when the graphical installer is armed, the attended
        // Enter on its warning screen is the ONLY trigger — the engine must not fire on its own.
        #[cfg(all(target_arch = "x86_64", feature = "installdemo", not(feature = "instgui")))]
        unaos_kernel::install::install_probe_once();
        // INSTGUI: pick up disks that enumerate after the dialog opened (repaints only on change).
        #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "instgui"))]
        unaos_kernel::video::instgui::service();
        // One-shot USB topology dump to serial (enumeration diagnosis; `usbinfo` shows it live).
        unaos_kernel::drivers::xhci::log_summary_once();

        // Drain any frames the NIC has received into the network stack (no-op when
        // no NIC is present, e.g. on aarch64).
        unaos_kernel::drivers::e1000::service_net(); #[cfg(all(target_arch = "x86_64", feature = "hda"))] unaos_kernel::drivers::hda::probe_after_root(); // BOOTSLOW (rmbp-ledger B201): the HDA bring-up and its 1.2 s tone, MOVED here from `arch/x86_64/pci.rs` (flight 12: 7116 -> 8325 ms on the boot core, between the SD card registering and the service loop that binds the root). One-shot, late in the pass, and only once the root pass has its verdict (`fs::bootdisk::root_pass_open`); at all THREE x86 service loops for the root pass's reason. ⚠ LINE-NEUTRAL append on its own cfg (GATE-FC2 lexes one cfg per line).

        // aarch64 (UEFI, or the bare-metal no-AP fallback): poll the UART here and feed the event
        // queue, draining all pending bytes so a burst isn't spread one-per-frame. On bare-metal with
        // APs this loop is never reached — the scheduled input+render services own input and the BSP
        // idles above — so no two-readers-of-one-UART hazard.
        #[cfg(target_arch = "aarch64")]
        while let Some(byte) = unaos_kernel::arch::poll_input() {
            unaos_kernel::pal::push_event(unaos_kernel::pal::Event::Key(byte));
        }

        // Drain ALL queued input events this iteration, then present ONE frame below. A burst of
        // mouse-move reports (or fast typing) must not back up one-event-per-iteration behind the
        // framebuffer flush — at native resolution that flush is slow, so processing a single event
        // per loop made input lag badly (the cursor never caught up; typed text appeared seconds
        // late). Apply every pending event to the back buffer here; `render()` coalesces them.
        let mut had_event = false;
        loop {
            // WINX-7 — offer each event to the focused user app's input ring before the shell sees it.
            // `user_input_route` returns the event UNCHANGED when no app took it, and `Unknown` (never
            // `None`) when a ring consumed it: `None` is this loop's end-of-queue sentinel, so
            // returning it for a routed keystroke would truncate the drain at the first one.
            //
            // This GUI loop is shared, but the router is x86-only — aarch64 routes EL0 input from its
            // own path in `arch/aarch64` and has no `arch::x86_64` module to name, so the call is
            // split rather than gated inside the callee.
            //
            // CLICK-X86 — and a pointer BUTTON is ADDRESSED before it is DELIVERED. `user_input_route`
            // routes by FOCUS: whatever it is handed goes to whoever holds the keyboard. That is right
            // for a keystroke and wrong for a click, which belongs to the window UNDER THE CURSOR, so
            // `wc_click_route` runs first and hit-tests the press. It answers `true` only when it has
            // CONSUMED the event (a press on kernel furniture or on the bare desktop, and the release
            // that follows one); otherwise the ordinary path continues underneath it, addressed to
            // whatever focus the router just left in place — which on a raise is the newly focused
            // window, so `user_input_route` pushes the press into the ring of the window that was
            // clicked. Non-`Button` events are returned untouched, so keys and motion are unaffected.
            //
            // `Event::Unknown` for a consumed click, and never `Event::None`: `None` is this loop's
            // end-of-queue sentinel, so returning it would truncate the drain at the first click.
            //
            // WC-TAB/x86 — and TAB is judged BEFORE either router, because it is addressed to neither.
            // It belongs to the window system itself: `wc_focus_key` is the one keystroke that moves
            // focus rather than being delivered under it, and it must be intercepted ahead of
            // `user_input_route` or the focused app swallows the only exit from its own window (Boot
            // AH: 165 focus grants, 164 revokes, `kill <pid>` unreachable for the rest of the boot).
            // Ahead of `wc_click_route` too — that call reads the cursor and hit-tests, work a key
            // event has no business paying for; it returns `false` for any non-`Button` regardless.
            //
            // ONE interception covers BOTH directions on this arch, which is the divergence from
            // aarch64 worth naming. This pair runs on every event whatever holds focus (the focus test
            // is inside `user_input_enqueue`), so app -> shell and shell -> window pass through the
            // same line; the Pi needs a second entry point on its shell drain only because its router
            // is reached solely while an app has focus.
            // WMDIRECT — `raw` is hoisted out of this block because a live title-bar DRAG has to be
            // steered by the report the HARDWARE sent, not by what routing left of it. See the drag
            // tick after the match below for the whole argument.
            #[cfg(target_arch = "x86_64")]
            let (raw, ev) = {
                let raw = pal.poll_event();
                // USBDBG-INVERT — the debug view, PRINTED AND THEN ROUTED. The terminal loop this
                // replaces printed INSTEAD of routing; here the instrument reads the raw report on
                // its way past and consumes nothing, so a `usbdebug` card and a stock card route
                // identically. Compiled out without the knob.
                #[cfg(all(feature = "usbdebug", feature = "wc"))]
                usbdebug_event_print(raw);
                (raw, { if let unaos_kernel::pal::Event::Mouse { x, y } = raw { x86_ptr_install(x, y); } unaos_kernel::arch::x86_64::syscall::wc_route_event(raw) }) // PTRINSTALL3 (B117) — THE INSTALL ON THIS LOOP: a relative report is installed here, once, by the same `x86_ptr_install` the split's producer calls (`input_service`, :6165), BEFORE either router sees it — so a report a focused ring-3 app CONSUMES (the router answers `Unknown`, the `Mouse` arm below never runs, and `track_routed` is absolute-only since PTRINSTALL2) still moves the arrow, and a DECLINED one is not installed a second time because the `Mouse` arm's `move_rel` is cfg'd off this arch (:1944). One install per relative report on both branches; absolute reports untouched on both. ⚠ LINE-NEUTRAL fold, in every x86 image; the fn is at this file's tail.
            };
            #[cfg(not(target_arch = "x86_64"))]
            let ev = pal.poll_event();
            match ev {
                unaos_kernel::pal::Event::None => break,
                unaos_kernel::pal::Event::Key(c) => {
                    had_event = true;
                    // INSTGUI — while the installer dialog is open it owns the keyboard;
                    // the console resumes the moment it closes.
                    #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "instgui"))]
                    if unaos_kernel::video::instgui::consume_key(c) {
                        continue;
                    } #[cfg(feature = "login")] if unaos_kernel::fs::users::screen_key(c) { continue; } // LOGIN M3 — the login screen takes the key next, like the installer dialog above it. ⚠ LINE-NEUTRAL append.
                    // `handle_key` returns true if the command took over the whole screen (e.g.
                    // `vug`); stop draining this frame so a keystroke already queued behind Enter
                    // can't paint the console back over the full-screen output — present it alone,
                    // handle the rest next frame. (Shared with the scheduled render service.)
                    if handle_key(c, &mut console, &mut pal) {
                        break;
                    }
                }
                unaos_kernel::pal::Event::Mouse { x, y } => {
                    had_event = true;
                    // CURSOR-SAVE-UNDER (metal defect fix: trails across midden): restore the
                    // pixels stashed under the sprite, move, then stash-and-draw at the new
                    // position. The console repaints nothing per frame, so the sprite must be
                    // fully self-undoing — the old flat-color erase punched grey boxes through
                    // text and missed the drop shadow's overhang, smearing motion.
                    //
                    // CURSOR-X86: on this target these three verbs now drive the COMPOSITOR SPRITE
                    // (`video::cursor`, front buffer, above the window layer) rather than a
                    // back-buffer sprite — `pal::cursor::SPRITE_OWNS_PAINT` carries the whole
                    // argument. The sequence is unchanged and still correct: `move_rel` repaints the
                    // arrow at the new position on the report itself, and `draw_over` is the
                    // idempotent tail. What changed is that the arrow no longer needs the
                    // `pal.render()` below to reach the glass, and no longer disappears under a
                    // window.
                    //
                    // CURSOR-WCR — and the leading `restore` is gone WHERE THE SPRITE OWNS THE PAINT,
                    // because there it was `video::cursor::undraw()` immediately in front of a
                    // `repaint` whose own `undraw_locked` performs the same restore. Two restores,
                    // one of them wasted, is the cheap half of the cost; the expensive halves are
                    // that the standalone `undraw` cleans WHOLE SCANLINES (`flush_box`) where the
                    // repaint's union cleans only the sprite's columns, that it publishes the panel
                    // with the arrow taken down and not yet put back — the intermediate publication
                    // CURSOR-10 exists to remove — and that it issues a second
                    // `damage_intersecting` per report. Kept unconditionally on the back-buffer
                    // targets, where `restore` really is the only thing that takes the sprite off
                    // and `move_rel` paints nothing.
                    #[cfg(not(target_arch = "x86_64"))]
                    unaos_kernel::pal::cursor::restore(&mut pal);
                    #[cfg(target_arch = "x86_64")] let _ = (x, y); #[cfg(not(target_arch = "x86_64"))] unaos_kernel::pal::cursor::move_rel( // PTRINSTALL3 (B117): on x86 this report was installed at :1892 before it was routed, so this SHARED arm must not install it again (a `move_rel` here doubled the DECLINED branch); the bindings are consumed so the arm reads the same on both arches. aarch64 keeps this call — it is that arch's only install. ⚠ LINE-NEUTRAL fold.
                        x, y,
                        pal.width() as i32,
                        pal.height() as i32,
                    );
                    unaos_kernel::pal::cursor::draw_over(&mut pal);
                }
                unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                    had_event = true;
                    // CURSOR-SAVE-UNDER: absolute report (0..=32767 HID space), same sprite.
                    // CURSOR-WCR: leading restore dropped where the sprite owns the paint — see the
                    // relative arm above for the whole argument.
                    #[cfg(not(target_arch = "x86_64"))]
                    unaos_kernel::pal::cursor::restore(&mut pal);
                    unaos_kernel::pal::cursor::set_abs(
                        x, y,
                        pal.width() as i32,
                        pal.height() as i32,
                    );
                    unaos_kernel::pal::cursor::draw_over(&mut pal);
                }
                // CLICK-X86 — the PRESS arm. Before this arc the drain's `match` ended `_ => {}` with
                // no `Event::Button` arm at all: HID pushed presses onto the queue and this loop
                // popped and DISCARDED them, which is the whole of the "clicks get eaten" complaint on
                // this arch and the reason the "out-of-focus click stops my app" complaint could never
                // have had a mechanism either.
                //
                // Reaching this arm now means the press was NOT consumed by `wc_click_route` above and
                // NOT taken by a user ring — i.e. it is the SHELL's click. The shell on x86 has no
                // click model of its own yet (aarch64's `click1_dispatch` is that arch's scheduled
                // render service, which does not run here), so there is nothing to dispatch it to and
                // the arm is deliberately empty of policy. What it must do is count as activity, so
                // the loop presents this pass and does not `hlt` on a click; and the press is already
                // on the wire from the router's `[clickroute]` line, which is where the disposition is
                // recorded. When x86 grows a shell click model this is the one place it attaches.
                //
                // x86-gated: this loop is shared, and on aarch64 a Button still falls through the
                // catch-all exactly as it did (that arch routes clicks from its own drains), so this
                // arc leaves that target's behaviour untouched.
                #[cfg(target_arch = "x86_64")]
                unaos_kernel::pal::Event::Button(_mask) => {
                    had_event = true;
                }
                // Timer / Unknown: nothing to do.
                _ => {}
            }
            // WMDIRECT — **STEER A LIVE TITLE-BAR DRAG, OFF `raw`, AFTER THE ARMS ABOVE.**
            //
            // The predicate is the RAW report and NOT `ev`, and that distinction is the whole of this
            // line's correctness. `Event::Mouse`/`Event::MouseAbsolute` are PACKABLE, so whenever a
            // ring-3 app holds focus and its ring is not full, `user_input_route` consumes the report
            // and hands back `Event::Unknown` — it never reaches the pointer arms at all. A title-bar
            // grab GUARANTEES exactly that state, because the chrome arm of `wc_click_route_at` calls
            // `user_input_set_active(owner)` with the dragged window's own owner. Keyed on `ev`, the
            // drag would therefore be dead for every app window and alive only for the console and
            // the focus-exempt desktop row (whose arms take `set_active(0)`) — app-dependent,
            // nondeterministic (an app that stops draining fills its ring, the push fails, and the
            // drag springs to life mid-gesture), and with the release edge's unthrottled final
            // reposition TELEPORTING the window to wherever the hand let go.
            //
            // Placed after the `match` rather than beside the routers so that the cursor is FRESH on
            // both branches, which is the other half of it — `wc_drag_motion` reads the shared
            // `pal::cursor` position rather than the report's delta:
            //   * RELATIVE — the report was installed ONCE at :1892 (`x86_ptr_install`, PTRINSTALL3) before
            //     either router saw it, whoever holds focus; the `Mouse` arm above installs nothing on x86.
            //   * ABSOLUTE — consumed: `user_input_route` -> `pal::cursor::track_routed` (CURSOR-VUG);
            //     declined: the `MouseAbsolute` arm above has just applied it.
            // The 16 ms throttle measures real time rather than a doubled rate on every branch.
            //
            // Costs one `matches!` on non-pointer events and one atomic load when no drag is live,
            // which is every report on a boot where nobody grabbed a title bar.
            #[cfg(target_arch = "x86_64")]
            unaos_kernel::arch::x86_64::syscall::wc_route_tail(raw);
        }

        // CURSOR-HIDE: restore the pixels under the sprite once when the auto-hide delay
        // expires (reappearance is instant — the Mouse/MouseAbsolute arms above stamp the
        // activity clock before drawing).
        let cursor_vis = unaos_kernel::pal::cursor::visible();
        if cursor_was_visible && !cursor_vis {
            unaos_kernel::pal::cursor::restore(&mut pal);
        }
        cursor_was_visible = cursor_vis;

        // Nothing queued — sleep until the next interrupt (timer/xHCI) rather than busy-spin.
        if !had_event {
            unaos_kernel::hlt();
        }

        // Present this frame: flush the damaged region of the back buffer to the framebuffer.
        // No-op when nothing was drawn this iteration, so the idle (hlt) path stays cheap.
        pal.render();
    }
}

/// Jetson Orin Nano (Tegra234) platform bring-up — the `tegra` build's terminus. JM3 installs the
/// kernel's own MMU via `mmu_tegra::init` (RAM Normal-WB + the Tegra device window Device-nGnRE + a
/// fault vector), which is what lets the serial path drive UARTC. JM4 then brings up the Tegra234
/// GIC-600 + the ARM generic timer on the BOOT CORE and proves the timer PPI (INTID 30) delivers through
/// the GIC at EL2 (`verify_live`). **JM6** then drops the boot core **EL2 -> EL1** (`boot_tegra`, reusing
/// mmu_tegra's identity L1) and runs the full six-primitive M4 CAPSTONE cooperatively at EL1
/// (`sched::run_capstone_boot_core`) — the first time the scheduler runs on Orin silicon. Heap/memory
/// init and Orin *userspace* (EL0) are later arcs; SMP (PSCI CPU_ON) is parked (metal-blocked, see JM6/
/// JM5 notes at the call site), so JM6 is single-core and sidesteps that wall.
///
/// Diverges (so `kernel_main` is `!` on tegra and everything after the call site is unreachable —
/// covered by that fn's `allow(unreachable_code)`). `run_capstone_boot_core` never returns: it drains the
/// run queue (CAPSTONE 6/6) then idle-spins, so a headless serial capture gets the whole log. `tegra` is
/// off in every QEMU build, so this is never compiled into a regression run — its verdict is Orin metal.
#[cfg(all(feature = "tegra", target_arch = "aarch64"))]
fn tegra_early_stop(boot_info: &'static mut BootInfo) -> ! {
    // 1. Install the kernel's own MMU FIRST — SILENT. Nothing has printed yet (fbcon::init is
    //    print-free when fb_addr == 0), and the serial path cannot touch UARTC until this maps the
    //    Tegra device window. The FIRST serial byte of the whole kernel is the `mmu live` line below.
    let mmu = unaos_kernel::arch::mmu_tegra::init(boot_info); unaos_kernel::arch::serial::mark_mmio_ready(); unaos_kernel::drivers::block::set_boot_volume_serial(boot_info.boot_volume_serial); // DARKWIN-GUARD arm — window mapped; see tegra_darkwin_witness (tail). BOOTROOT (orin 22): the boot-volume-serial publish, folded onto THIS line. `kernel_main` calls `tegra_early_stop(boot_info)` at :190 and this fn is `-> !`, so the publish at :281 is DEAD CODE on a tegra image — a cfg widening alone would compile a seam nothing ever writes (ORIN-BOOTID, 72e2ecff, made the same fold for the same reason). It rides this line because `mark_mmio_ready()` immediately before it is what lets the witness reach UARTC at all, and because a same-line append moves no panic::Location. Every statement precedes the first `//` (the A9/PRTSCR-ORIN lesson). It does NOT decide the root: `fs::bootdisk` finds that by content — see the block at :255.
    serial_println!(
        ":: tegra: mmu live (EL{}) — RAM Normal-WB + Tegra Device-nGnRE mapped ::",
        mmu.el
    ); tegra_darkwin_witness(boot_info); // DARKWIN-GUARD witness + eaten-EDID re-emit (tail fn)
    serial_println!(
        ":: tegra: mmu regs — SCTLR {:#x}->{:#x} TCR={:#x} MAIR={:#x} TTBR0={:#x} RAM-GiB-mask={:#x} ::",
        mmu.sctlr_old,
        mmu.sctlr_new,
        mmu.tcr,
        mmu.mair,
        mmu.ttbr0,
        mmu.ram_gib_mask,
    );
    // XCARVE-3 (always-on correctness, one-shot witness): report the protected-carveout hole the MMU
    // just EXCLUDED (unmapped) from the cacheable map. Boot-21 proved PA 0x26b900000 is firewalled
    // carveout DRAM with no software writer — any cache traffic touching it raises the SNOC RAS — so the
    // window is left with no valid translation. Source names whether the DTB declared the reservation
    // (`DTB`) or we fell back to a bounded quirk (`QUIRK`). `hole_size == 0` ⇒ nothing excluded.
    if mmu.hole_size != 0 {
        // XCARVE-6: the excluded set is now the two QUIRK windows (0x26b9, 0xbe) plus every DTB
        // `/reserved-memory` carveout inside a RAM GiB. List EVERY window (no-silent-drop, XCARVE-5 law).
        serial_println!(
            ":: tegra: XCARVE-6 carveout exclusion — {} protected window(s) UNMAPPED from the cacheable map (SNOC-firewalled DRAM, no software writer) ::",
            mmu.hole_count,
        );
        for i in 0..mmu.hole_count {
            let (hb, hs, hsrc) = mmu.holes[i];
            if hs == 0 {
                continue;
            }
            let src = match hsrc {
                1 => "DTB /reserved-memory",
                // XCARVE-8: a QUIRK extent is a bounded GUESS (no readable register/DTB truth for the
                // undeclared windows) — say so in the banner so a refuting hit reads as "widen the guess".
                2 => "QUIRK (DTB silent; extent = bounded GUESS)",
                _ => "unknown",
            };
            serial_println!(
                ":: tegra:   window[{}] [{:#x},{:#x}) {} KiB @ GiB {} (source: {}) ::",
                i,
                hb,
                hb + hs,
                hs >> 10,
                hb >> 30,
                src,
            );
        }
        if mmu.hole_dropped != 0 {
            serial_println!(
                ":: tegra: XCARVE-6 WARNING — {} protected window(s) DROPPED (set/pool full); exclusion set INCOMPLETE — cacheable carveout may remain ::",
                mmu.hole_dropped,
            );
        }
    }
    // XCARVE-2 temporal bracket (RAS store-site hunt, `UNAOS_VUGRAS=1`): first bracket, right after the
    // MMU identity-maps RAM — the 0x26b900000 line is now cleanable. Heap/span-B are not carved yet, so
    // the span-B bisect witnesses "empty" here; the tripwire still fires. No-op knob-off.
    unaos_kernel::vugras::phase("post-mmu");
    // JB1f: install the full healed exceptions.rs vectors NOW — before fbcon starts mirroring —
    // retiring the unhealed early window the 2026-07-11 bench caught: the A78AE-1941500 phantom
    // struck fbcon's glyph loop (the boot's heaviest ifetch+store stretch) under mmu_tegra's
    // divergent Part-C probe-and-spin vectors, twice, ms after `panel LIVE`. From here every
    // EC=0-with-valid-D-side strike heals (`ic iallu` + retry) instead of dying; Part C now
    // covers only the silent MMU switch itself. Audited safe this early: the handler reads
    // CurrentEL (SR10306), serial is live (the banner above printed), the
    // fatal path busy-spins (timer::LIVE is still false), and the IRQ entries stay dormant —
    // install()'s HCR_EL2.AMO|IMO|FMO routing changes where a physical IRQ WOULD land, but DAIF
    // stays fully masked until JM4's enable_irq below, by which point the GIC is up.
    unaos_kernel::arch::percpu::init(0); /* STACKGUARDPAGE (SR10306): TPIDR_EL2 resets UNKNOWN and the fault entry follows it from the install on */ unaos_kernel::arch::exceptions::install(); #[cfg(feature = "orinwdt")] unaos_kernel::arch::wdt_tegra::boot_arm(); // ORIN-REBOOT: arm the TKE boot watchdog HERE — MMU device window live (the TKE is MMIO), serial live (the witness must land), vectors healed — so every later wedge (GIC, USB, panel, the drop) sits inside the covered window. Disarmed on the terminus line; knob-off the statement vanishes (APPENDED to this line, so no panic Location shifts).
    unaos_kernel::arch::stackguard::check_here(); // the EL2 root this core runs on until the drop; `stackguard::ensure` reads the EL1 one after it
    // JM7 (video): report the GOP the firmware handed off (addr=0 = headless boot, fbcon inert).
    // With a monitor connected, fbcon has been mirroring serial output onto this framebuffer since
    // kernel_main step 0 (under the UEFI map), and mmu_tegra just mapped its GiBs into BOTH tables
    // (the mask above includes them) — so the monitor is already showing this very boot log, and
    // keeps showing it across the EL1 drop.
    serial_println!(
        ":: tegra: JM7 — GOP fb addr={:#x} size={:#x} {}x{} stride={} bpp={} ::",
        boot_info.framebuffer_addr,
        boot_info.framebuffer_size,
        boot_info.framebuffer_info.width,
        boot_info.framebuffer_info.height,
        boot_info.framebuffer_info.stride,
        boot_info.framebuffer_info.bytes_per_pixel,
    );
    // JD1 (video): the JM7 GOP is BltOnly — no linear framebuffer — so the panel is dark even though
    // the firmware's DCE is still scanning out a live framebuffer from a DRAM carveout. INHERIT that
    // scanout (don't re-init the pipeline): the firmware's SIMPLEFB display-handoff published the
    // scanout base+geometry+format into the DTB (a `simple-framebuffer` node), so `jd1_survey` reads
    // it read-only (no display MMIO), maps the carveout Normal-WB into BOTH translation tables, paints
    // a test pattern, and brings fbcon online on it — from here every `serial_println!` (JB1a … JM4 …
    // and the EL1 CAPSTONE, across the JM6 drop) also paints onto the Orin panel. Headless (no handoff
    // published, or geometry fails sanity): `jd1_survey` returns None and this whole block is a no-op,
    // so the boot stays byte-identical to the pre-JD1 headless path. `tegra`-only → inert in QEMU.
    if let Some(fb) = unaos_kernel::arch::display_tegra::jd1_survey(
        boot_info.dtb_addr,
        boot_info.dtb_size,
        mmu.ram_gib_mask,
    ) {
        if unaos_kernel::arch::mmu_tegra::map_fb_region(fb.base, fb.len) {
            // Prove the inherited {base, stride, format} reach the panel before fbcon clears to black.
            unaos_kernel::arch::display_tegra::jd1_test_pattern(&fb);
            // fbcon online on the inherited scanout: fills black + starts mirroring the boot log. The
            // EL1 twin was patched by map_fb_region, and the tegra path never detaches fbcon (JM7), so
            // the mirror survives the JM6 EL2 -> EL1 drop and shows the CAPSTONE run live.
            unaos_kernel::video::fbcon::init(fb.base, fb.len, fb.info);
            // JD2: seed the shared GUI front-buffer handle with the same inherited scanout, so the
            // EL1 console pump (spawned below, alongside CAPSTONE) can build its double-buffered
            // `Screen` over it when the first keystroke arrives. fbcon and WRITER are handles to
            // the same physical framebuffer (the x86/pi pattern); until the console takes over,
            // only fbcon draws.
            unaos_kernel::video::WRITER.lock().init(fb.base as usize, fb.len, fb.info);
            // WMRETILE — the tegra twin of the readiness re-tile at step 3, and DEFENSIVE rather
            // than required. `tegra_early_stop` diverges before `kernel_main` step 3 ever runs, so
            // this is the only `WRITER` attachment the Orin boot reaches and the step-3 hook
            // cannot stand in for it — but nothing can mint a pre-ready row here TODAY either: the
            // heap and the scheduler both come up after this point, so the table is empty and the
            // call returns 0 on every current Orin boot. It is here so that the Orin path does not
            // silently regain the hole the moment window creation moves earlier than JD2, which is
            // exactly the direction that path is growing. Same no-op-when-empty terms; see
            // `wm::retile_on_ready`.
            unaos_kernel::video::wm::retile_on_ready();
            serial_println!(
                ":: tegra: JD1 — panel LIVE: inherited scanout mapped + fbcon mirroring the boot log ::"
            );
        } else {
            serial_println!(
                ":: tegra: JD1 — scanout base {:#x} not mappable (not DRAM GiB 2..63); headless ::",
                fb.base,
            );
        }
    }
    // JB1d: the A78AE erratum-1941500 probe/workaround (CPUECTLR_EL1[8]) — the EC=0 phantom's
    // leading suspect after the D-side read-back proved an I/D divergence. Prints MIDR + the bit
    // state BL31 left, sets it if clear. Runs before everything else so the whole boot (JB1b/c +
    // the drop + CAPSTONE) executes under the workaround.
    unaos_kernel::arch::mmu_tegra::a78ae_errata_probe();
    // JB1a: print the BPMP IPC geometry (shmem TX/RX, HSP mboxes, reserved-memory carveouts) from
    // the firmware DTB — a read-only RAM walk, no MMIO (the JX1 lesson: gated Tegra blocks are
    // EL3-fatal to touch, so the geometry gets VERIFIED off the firmware's own tree before the
    // JB1 IVC arc maps or touches anything).
    unaos_kernel::arch::fdt_tegra::jb1a_dump(
        boot_info.dtb_addr,
        boot_info.dtb_size,
        mmu.ram_gib_mask,
    );
    // JB1b: establish the BPMP IVC command channel and prove it with one MRQ_PING — the transport
    // every partition-ungate MRQ (XUSB, nvdisplay) rides on. Geometry is resolved from the same
    // DTB (never hardcoded); a missing/odd DTB shape prints and skips. Pre-drop, EL2, polled;
    // every new MMIO class prints before the first touch (the JX1 EL3-fatal discipline).
    //
    // `xusb_alive` gates the JB2b xHCI attach below: touching 0x0361_0000 without a completed
    // JB1c ungate is an EL3-fatal CBB abort (the JX1 lesson), so the attach runs ONLY on a boot
    // whose ungate proved the block alive.
    let mut xusb_alive = false;
    match unaos_kernel::arch::fdt_tegra::bpmp_geometry(
        boot_info.dtb_addr,
        boot_info.dtb_size,
        mmu.ram_gib_mask,
    ) {
        Some(geom) => {
            // JB1c: with the channel proven by the ping, ungate the XUSB host partition (power
            // domains -> clocks -> reset deassert, all ids read off the DTB's usb@3610000 node)
            // and re-probe the xHCI capability block that was EL3-fatal in JX1.
            if let Some(chan) = unaos_kernel::arch::bpmp_tegra::jb1b_ping(&geom) {
                // JB5 (attended bench): resolve the XUSB ids FIRST (a pure DTB read, no MMIO)
                // so the raw-handoff Falcon witness can run BEFORE any XUSB-affecting MRQ —
                // the whole point is to see the state UEFI handed over, untouched. A read-only
                // MRQ_PG GET_STATE guards the first MMIO touch (the JX1 gated-block rule); the
                // minimal BAR2 route is the one physically-unavoidable mutation (UEFI hands
                // FPCI over with BARs unprogrammed — see the JB5 block comment in xusb_tegra).
                let jb5_ids = unaos_kernel::arch::fdt_tegra::xusb_ids(
                    boot_info.dtb_addr,
                    boot_info.dtb_size,
                    mmu.ram_gib_mask,
                );
                if unaos_kernel::arch::xusb_tegra::JB5_PROBE {
                    match jb5_ids.as_ref() {
                        Some(ids) if unaos_kernel::arch::bpmp_tegra::jb5_pg_on(&chan, ids) => {
                            unaos_kernel::arch::xusb_tegra::jb5_bar2_route();
                            unaos_kernel::arch::xusb_tegra::jb5_witness("raw-handoff");
                            // JB6 probe: is CPUCTL=0xffffffff a stuck CSB page-select or a dead
                            // Falcon core? Read-only ARU/CSB sweep (only page-select writes).
                            unaos_kernel::arch::xusb_tegra::jb6_csb_sweep(); unaos_kernel::arch::xusb_tegra::jb11_fw_header_census("raw-handoff"); // JB11: the blob-free Falcon fw-header readout (BAR2 IOCTL_CFGTBL_READ) — always-on, its own bounded CNR wait, and an explicit all-ones = inherited-state-wall verdict. On the SAME line as the JB6 sweep so the wire-in adds ZERO source lines before any panic `Location` (the byte-identity convention documented at the main.rs tail) — non-tegra images are unmoved.
                            // JB7 (arc A): census the Falcon clocks' ACTUAL enabled state — jb1c
                            // only proves each MRQ_CLK ENABLE *acked*, not that the clock runs. A
                            // pure BPMP query on the untouched inherited handoff state; clock-gated
                            // vs reset-held. (The alternate FPCI/CFG CSB cross-read was tried on the
                            // first JB7 metal boot and is EL3-FATAL on the halted block — SError to
                            // BL31 — so it was removed; see the xusb_tegra JB7 note.)
                            unaos_kernel::arch::bpmp_tegra::jb7_clocks_query(&chan, ids);
                            // JB9-A probe point 1: FW liveness at raw handoff, CPUCTL-free
                            // (JB8: CPUCTL is a CSB priv-lock read, never a liveness witness).
                            unaos_kernel::arch::xusb_tegra::jb9_fw_alive("raw-handoff");
                            // JB9f: the inherit-run discriminator — MUST run here, before any
                            // UnaOS reset touches the controller: resume UEFI's own halted
                            // state (RS=1, no HCRST) and watch its inherited event ring for
                            // autonomous port-status-change posts.
                            unaos_kernel::arch::xusb_tegra::jb9f_inherit_run_probe();
                        }
                        Some(_) => serial_println!(
                            ":: tegra: JB5 — XUSB domain not ON at handoff; raw witness SKIPPED (JX1 rule) ::"
                        ),
                        None => {}
                    }
                }
                // JB0: fan next. The UEFI ExitBootServices teardown stopped the cooling fan
                // (it disabled the PWM3 clock + reset); restore it early so the SoC has
                // cooling for the rest of the boot. Cheapest teardown-restore (no power-gate),
                // rides the just-proven BPMP channel. Safety hygiene: a dead fan can't damage
                // the die (BL31/BPMP hardware thermal net), but this keeps it cool. (JB5 note:
                // the raw witness above deliberately precedes even this unrelated-PWM MRQ.)
                unaos_kernel::arch::bpmp_tegra::jb0_fan_on(&chan);
                match jb5_ids {
                    Some(ids) => {
                        xusb_alive =
                            unaos_kernel::arch::bpmp_tegra::jb1c_ungate_xusb(&chan, &ids);
                        // (JD4: the JB2c padctl re-power-up that ran here on pre-inherit boots was
                        // retired — on the JB9g/h inherit path the JB6 shim keeps UEFI from tearing
                        // the pads down, so they arrive live and the RMW was dead code.)
                    }
                    None => serial_println!(":: tegra: JB1c — no usb@3610000 ids in DTB; SKIP ::"),
                } #[cfg(feature = "jd1dc")] unaos_kernel::arch::display_tegra::jd1_dc_probe(&chan, boot_info.dtb_addr, boot_info.dtb_size, mmu.ram_gib_mask); #[cfg(feature = "ga10bprobe2")] unaos_kernel::arch::ga10b_probe::ga10bprobe2_run(&chan, boot_info.dtb_addr, boot_info.dtb_size, mmu.ram_gib_mask); #[cfg(feature = "ga10bprobe3")] unaos_kernel::arch::ga10b_probe::ga10bprobe3_run(&chan, boot_info.dtb_addr, boot_info.dtb_size, mmu.ram_gib_mask); #[cfg(feature = "ga10bprobe1")] unaos_kernel::arch::ga10b_probe::ga10bprobe1_run(&chan, boot_info.dtb_addr, boot_info.dtb_size, mmu.ram_gib_mask); // JD1-DC (UNAOS_JD1DC=1, default OFF) — the BPMP-guarded, READ-ONLY nvdisplay register probe; see the JD1-DC tail block in display_tegra.rs. THIS instruction is the only point in the boot where both of its ordering constraints hold: BPMP-FIRST (the `chan` this borrows was established by `jb1b_ping` ~60 lines up, and without it the MRQ_PG GET_STATE guard that earns the first read cannot be asked — which is why the probe could NOT stay at its old site inside `jd1_survey`), and JD1-FIRST (the scanout resolution, `map_fb_region`, `fbcon::init` and the `WRITER` seed are ~90 lines up, so panel + serial + shell are already live on a framebuffer resolved by a pure DTB RAM walk and a probe that goes wrong costs the experiment, not the boot). Last in the BPMP block so every other diagnostic has already reached the wire before the one read that could end it. Appended to this line, never a new one: knob-off it is cfg-erased and no panic `Location` below moves. GA10B-PROBE1 (UNAOS_GA10B_PROBE1=1, default OFF) — the first read-only GA10B iGPU probe rung: it borrows the SAME `chan` `jb1b_ping` established (BPMP-first: the rail gate that earns the first BAR0 read cannot be asked without it), reads the risk-ordered register list announce-first, and ENDS THE BOOT in PSCI SYSTEM_OFF (`power::shutdown`) per the cold-boot bench law — so it never returns and no later boot phase runs on a probe flight. Its own media by design (co-arming with other tegra knobs is not a supported flight). Appended to this line, never a new one: knob-off it is cfg-erased and no panic `Location` below moves. GA10B-PROBE2 (UNAOS_GA10B_PROBE2=1, default OFF; a SIBLING knob, not a dependent) — rung 2 of the GA10B ladder (docs/dev/evidence/orin14/GA10B-LADDER.md): BPMP power-on + clock-enable of the gpu@ node's domain and clocks, one PMC_BOOT_0 read behind an explicit pg=ON readback, symmetric restore, and it RETURNS — so it sits BEFORE rung 1's call (a co-armed image runs rung 2 then rung 1's SYSTEM_OFF; the rung-2 flight arms rung 2 alone and boots through to the desktop). Appended to this line, never a new one. GA10B-PROBE3 (UNAOS_GA10B_PROBE3=1 for rung 3 alone, =2 for rung 3 + rung 3b; default OFF; a THIRD sibling knob) — rungs 3 and 3b of the same ladder: the SAME BPMP power+clock bracket rung 2 proved, then the read-only pass over what the platform firmware left behind (fuses -> MC -> TOP -> GSP falcon v1 -> GSP priscv BCR -> PMU falcon2, the one new read aperture, LAST), and under `ga10bprobe3b` the ladder's FIRST GA10B MMIO WRITES (GSP engine reset assert/deassert, then one MAILBOX0 scratch write) — then symmetric restore and it RETURNS, like rung 2. It sits between rung 2's call and rung 1's for the same reason rung 2 does: rung 1's SYSTEM_OFF must never run in front of a rung that has to reach the desktop. GA10B-PROBE4 does NOT run here: its DMA window is seated by heap-guard (`memory::init`, ~60 lines below), which this board runs AFTER the BPMP block — the 4a boot 1 of 2026-09-11 read REFUSED reason=no-dma-window with the [ga10b4nc] census printing after the rung. Its call is appended to the post-heap-init line below, on a channel reopened from the same geometry without a second IVC sync.
            }
        }
        None => serial_println!(":: tegra: JB1b — geometry unresolved from DTB; SKIP ::"),
    }

    // 2. Boot banner: the same EL / CNTFRQ / MMU / DAIF snapshot `arch::boot_diagnostics` prints, read
    // straight from system registers (zero MMIO — cannot fault). Now the first REAL EL/CNTFRQ values
    // from Orin silicon (R4 crashed before this line); MMU reads `on` — our regime is live.
    let (el, cntfrq, sctlr, daif): (u64, u64, u64, u64);
    unsafe {
        let current_el: u64;
        core::arch::asm!("mrs {}, CurrentEL", out(reg) current_el, options(nomem, nostack, preserves_flags));
        el = (current_el >> 2) & 0b11;
        core::arch::asm!("mrs {}, CNTFRQ_EL0", out(reg) cntfrq, options(nomem, nostack, preserves_flags));
        core::arch::asm!("mrs {}, DAIF", out(reg) daif, options(nomem, nostack, preserves_flags));
        if el == 2 {
            core::arch::asm!("mrs {}, SCTLR_EL2", out(reg) sctlr, options(nomem, nostack, preserves_flags));
        } else {
            core::arch::asm!("mrs {}, SCTLR_EL1", out(reg) sctlr, options(nomem, nostack, preserves_flags));
        }
    }
    serial_println!(":: UnaOS aarch64 kernel — Jetson Orin Nano (Tegra234), headless serial console ::");
    serial_println!(
        ":: AARCH64 boot diag: EL={}  CNTFRQ={} Hz  MMU={}  DAIF(DAIF)={:#06b} ::",
        el,
        cntfrq,
        if sctlr & 1 != 0 { "on" } else { "off" },
        (daif >> 6) & 0b1111,
    );
    // 3. JM4: bring up the Tegra234 GIC-600 + generic timer on the BOOT CORE so the heartbeat is
    //    interrupt-driven. We reuse the shared, EL2-aware interrupt path piece by piece rather than
    //    calling `arch::init()` (which would reprint its own "Core Hardware Init" + boot-diag banner).
    //    `gic::init` now walks the Tegra234 GICD/GICR bases (mapped by mmu_tegra's L1[0] device window);
    //    everything else — the CNTP timer at INTID 30, the shared IRQ stub — is identical to the
    //    QEMU-virt/Pi path. The exceptions.rs vector table (VBAR + the HCR_EL2.IMO routing) has been
    //    live since the JB1f install right after the MMU banner, so `enable_irq` below is the only
    //    arming step left here. SMP/other cores are a later arc — boot core only.
    serial_println!(":: tegra: JM4 — bringing up Tegra234 GIC-600 + generic timer (boot core) ::");
    unaos_kernel::arch::percpu::init(0);
    unaos_kernel::arch::gic::init();
    unaos_kernel::arch::timer::init();
    unaos_kernel::arch::timer::diagnose();
    unaos_kernel::arch::exceptions::enable_irq();
    unaos_kernel::arch::timer::verify_live();

    // 3c. Initialize the GLOBAL HEAP before the scheduler. CAPSTONE allocates (per-primitive waiter
    //     queues via `CAP_*.init()`, and each task's stack via `spawn`), so the heap MUST be live before
    //     `run_capstone_boot_core`. On every other path `kernel_main` calls `memory::init` at its line 4;
    //     the tegra path DIVERGES here (in `tegra_early_stop`) BEFORE `kernel_main` reaches that call, so
    //     without this the first CAPSTONE allocation would hit the empty `#[global_allocator]` (Heap::empty)
    //     → null → `handle_alloc_error` → panic — invisible in QEMU (tegra is never compiled into a
    //     regression) and a dead box on the Orin boot the arc's verdict depends on. mmu_tegra mapped RAM
    //     Normal-WB (identity), so the heap region `memory::init` carves is coherent both here (EL2) and,
    //     unchanged, after the JM6 drop (EL1) — the allocator state lives in RAM the reused L1 also maps.
    // (dtb fields are Copy; grabbed before `memory::init` consumes the &'static mut borrow.)
    let (dtb_addr, dtb_size) = (boot_info.dtb_addr, boot_info.dtb_size);
    unaos_kernel::frames::stage(&*boot_info); unaos_kernel::arch::memory::init(boot_info); unaos_kernel::frames::init(); unaos_kernel::shell::callouts(); // MEMROOM: the ring KDF's frames run (or the heap K under frames-none), before the first ring-3 spawn. FRAMES (BIGWIN F1): staged before memory::init consumes boot_info, built after every Orin seat (heap, NET-4B, NET-4A, GA10B4); SAME-LINE fold
    unaos_kernel::bootlog_println!(":: KERNEL HEAP ALLOCATED ::"); unaos_kernel::census::boot_banner(); /* CENSUSBANNER (SR10247 round 3, review): the tegra path diverges before kernel_main's heap line, so it says the banner here too */ #[cfg(feature = "orindesk")] unaos_kernel::arch::display_tegra::orin_wm1(); // ORIN-WM1 — one wm window on the JD1 scanout (tail block)
    // XCARVE-2 temporal bracket: heap carved + span-B top published (`select_heap_region`). span-B now
    // covers the 0x26b900000 target, so this is the first bracket whose bisect can fire on the target.
    unaos_kernel::vugras::phase("post-heap-init"); #[cfg(feature = "ga10bprobe4a")] if let Some(g) = unaos_kernel::arch::fdt_tegra::bpmp_geometry(dtb_addr, dtb_size, mmu.ram_gib_mask) { if let Some(c) = unaos_kernel::arch::bpmp_tegra::chan_reopen(&g) { unaos_kernel::arch::ga10b_probe::ga10bprobe4_run(&c, dtb_addr, dtb_size, mmu.ram_gib_mask); } } // GA10B-PROBE4 (UNAOS_GA10B_PROBE4=1 for rung 4a alone, =2 for 4a then 4b; default OFF; a FOURTH sibling of the probe knobs) — rungs 4a/4b of the GA10B ladder, brief docs/dev/OS/08_VIDEO/GA10B-RUNG4-BRIEF.md. HERE, not in the BPMP block above, because the rung's own 2 MiB Normal-NC DMA window is seated by `select_heap_region` inside `memory::init` two lines up (the NET4A law; `[ga10b4nc]` census) — boot 1 of 2026-09-11 ran the rung in the BPMP block and read REFUSED reason=no-dma-window with the census printing after it. The BPMP channel is re-derived from the same DTB geometry by `chan_reopen` (addresses only; the IVC channel `jb1b_ping` established stays established — no second SYNC). 4a RETURNS (desktop behind it) unless the BCR self-locks or sticks (SYSTEM_OFF); 4b ends the machine in SYSTEM_OFF on every path. Appended to this line, never a new one: knob-off it is cfg-erased and no panic `Location` below moves.

    // ORIN-NET-1 (read-only PCIe/NIC census, `UNAOS_PCIEPROBE=1`): with the `pcieprobe` feature
    // armed, run the census HERE on the metal Orin — after JM4 (serial/heap live) and the mmu is up
    // (its RAM-GiB map gates the DTB deref), and BEFORE any of the JB2b xHCI work below (the census
    // is PCIe-only, independent of XUSB). Read-only: DTB census of every `pcie@` controller + a
    // guarded, poison-rejecting config-space liveness read for firmware-ENABLED controllers whose
    // aperture is already mapped (no new mapping, no fabric/config write). Compiled out knob-off, so
    // the default tegra image stays byte-identical to baseline. See arch_arm64.md §ORIN-NET-1.
    #[cfg(feature = "pcieprobe")]
    unaos_kernel::arch::pcie_probe::census(&unaos_kernel::arch::pcie_probe::PcieCtx {
        dtb_addr,
        dtb_size,
        ram_gib_mask: mmu.ram_gib_mask,
    });

    // ORIN-NET-2 (controller-0 link + device recon, `UNAOS_PCIE2=1`): with the `pcie2` feature armed,
    // run the recon HERE on the metal Orin — same preconditions as the NET-1 census (JM4 serial/heap
    // live, mmu up so the DTB deref and the `map_mmio_window` page-table patches are valid), before the
    // JB2b xHCI work. Reads controller-0 link state from the RP's DBI config space and, for a live link,
    // walks one level below; the ONLY writes are Device-nGnRE page-table mappings. Compiled out
    // knob-off, so the default tegra image stays byte-identical to baseline. See arch_arm64.md §ORIN-NET-2.
    //
    // ORIN-NET-3 (`UNAOS_PCIE3=1`, implies `pcie2`) extends this SAME `census2` call in place: the M1 PS
    // widen makes the ECAM reachable, and the metal `net3_*` path then performs the arc's three
    // fabric-write classes (appl LTSSM enable + BAR sizing, each logged before issue). See §ORIN-NET-3.
    #[cfg(feature = "pcie2")]
    unaos_kernel::arch::pcie_probe::census2(&unaos_kernel::arch::pcie_probe::PcieCtx {
        dtb_addr,
        dtb_size,
        ram_gib_mask: mmu.ram_gib_mask,
    });
    // XCARVE-2 temporal bracket: after the PCIe census/recon (NET-1/2/3). If the RAS fires between here
    // and post-heap-init, the store is in the PCIe bring-up window.
    unaos_kernel::vugras::phase("post-pcie");

    // ORIN-NET-4 (RTL8168/8111 GbE driver + smoltcp bind, `UNAOS_NET4=1`): with `net4` armed (implies
    // `pcie3`), run the driver bring-up HERE on the metal Orin — AFTER the NET-3 `census2` above has
    // widened the regime, enabled controller-0's LTSSM, and enumerated bus1:dev0:fn0. Claims the
    // Realtek device through the now-mapped ECAM, maps its register BAR, resets the MAC, brings up the
    // C+ RX/TX rings, reads the MAC, and binds a smoltcp phy::Device. Metal + tegra-gated (QEMU models
    // no Tegra234 RC). Compiled out knob-off => byte-identical to baseline. See arch_arm64.md §ORIN-NET-4.
    #[cfg(all(feature = "net4", feature = "tegra"))]
    unaos_kernel::arch::rtl8168_tegra::net4_bringup(dtb_addr, dtb_size, mmu.ram_gib_mask);
    // XCARVE-2 temporal bracket: after the NET-4 driver bring-up window (rings/DMA/MAC reset). If the RAS
    // fires between here and post-pcie, the store is in the NIC bring-up window. (Diagnostic line only —
    // does NOT touch the RTL8168 descriptor/ring code, which the sibling NET-4q arc owns.)
    unaos_kernel::vugras::phase("post-net");

    // ORIN-SDMMC-1 (`UNAOS_SDMMC=1`): the Tegra234 microSD-slot READ-ONLY recon on the metal Orin — the
    // installer line's first rung. Resolves the SDMMC controller from the live DTB, maps its window,
    // poison-honest CAPS probe, runs the SDHCI identification ladder (CID/CSD/capacity), and reads
    // sector 0 (CMD17) to classify MBR/GPT/FAT. READ-ONLY to the card by construction. Metal + tegra-gated
    // (QEMU models no Tegra234 SDMMC). Compiled out knob-off => byte-identical to baseline. See
    // arch_arm64.md §ORIN-SDMMC and scripts/orin-sdmmc1-bench.md.
    #[cfg(all(feature = "sdmmc", feature = "tegra"))]
    unaos_kernel::arch::sdmmc_tegra::sdmmc_census(dtb_addr, dtb_size, mmu.ram_gib_mask); #[cfg(all(feature = "sdmmcwrite", feature = "tegra"))] unaos_kernel::arch::sdmmc_tegra::sdmmc_write_probe(); // SDMMCWRITE (orin 14): the gap-#3 write probe — ONE CMD24 to a proven-free scratch sector + CMD17 read-back, directly after the census that published the card; appended to THIS line for knob-off byte identity (no line moves). See docs/dev/evidence/orin14/SDMMCWRITE.md. BOOTROOT (orin 22) removed the second statement that stood here — the ROOTFS knob's early VFS-root probe. The root is not probed early and is not a per-board knob any more: `fs::bootdisk::locate` runs inside `shell::vfs_mount_table`, where the mount table is actually built, and finds the disk that carries THIS kernel by comparing the kernel's own .text against every candidate file on every enumerated volume.

    // ORIN-SMP-7 (boot-state-context bisect) — the PRE-xHCI-takeover dispatch site. With `smpprobe`
    // armed to leg 25, the real 5-core wake fires HERE — after JM4 (GIC/timer/SMC/serial live) and
    // the heap, but BEFORE the JB2b `jb2b_attach` takeover / JB9i eviction below — so the woken cores
    // see a fabric the xHCI takeover has NOT yet mutated. Only leg 25 acts; every other armed value
    // is a silent no-op here and wakes at the post-takeover `smpprobe::run` site further down. The
    // dispatch position is the bisect's ONE variable (leg 24 = post-takeover, leg 25 = pre-takeover;
    // the pair brackets the takeover/eviction with no xusb_tegra.rs touch). Compiled out knob-off, so
    // the default tegra image stays byte-identical to baseline. See arch_arm64.md §ORIN-SMP-7.
    #[cfg(feature = "smpprobe")]
    unaos_kernel::arch::smpprobe::run_pre_xhci(&unaos_kernel::arch::smpprobe::ProbeCtx {
        dtb_addr,
        dtb_size,
        ram_gib_mask: mmu.ram_gib_mask,
    });

    // 3e. JB2b: platform-attach the shared xHCI driver at the XUSB block JB1c ungated, and pump
    //     the polled enumeration to a USB keyboard's armed interrupt-IN read — the Orin keyboard
    //     first-light arc. Runs HERE because it needs the heap (rings/contexts/buffers, step 3c)
    //     and the live EL2 timer (JM4 — the driver's bounded sync pumps `hlt()` between polls,
    //     and WFI needs the tick as its wake source; post-drop that would wedge, which is why the
    //     EL1 side below is a poll-only task). All bounded: a dead controller or wedged port is
    //     a few budgeted timeouts and an honest topology dump, then the JM6b chain proceeds
    //     unchanged. On success the keyboard keeps DMA-ing into identity-mapped RAM across the
    //     drop, and a pre-spawned task pumps it at EL1 (`xusb_tegra::kbd_pump_body`) — spawned
    //     onto the boot core's run queue NOW (pure RAM state; `poke_cpu` self-skips, so nothing
    //     is latched at the GIC to greet EL1), dispatched by `run_capstone_boot_core`'s drive
    //     loop cooperatively alongside (and after) the CAPSTONE tasks. No keyboard -> no task ->
    //     the JM6b/CAPSTONE flow is byte-identical to the JB1e verification boot.
    if xusb_alive {
        // JB3 (probe half): dump the NISO1 SMMU stream-match state BEFORE the attach, and the
        // global fault registers AFTER it — the JB2c verdict said the controller drives the
        // ports but cannot land one DMA write in RAM (ENABLE_SLOT watchdogs, 0 events), the
        // predicted SMMU drop. Bases + the XUSB stream id come off the LIVE firmware DTB
        // (verify-don't-assume); if the tree doesn't cooperate, fall back to the researched
        // tegra234 values (dual MMU-500 @0x0800_0000/0x0700_0000, SID 0x0e) and say so.
        // Read-only this boot — the fix writes are boot 2, chosen by what this dump says.
        let (jb3_bases, jb3_n, jb3_sid) = match unaos_kernel::arch::fdt_tegra::xusb_iommu(
            dtb_addr,
            dtb_size,
            mmu.ram_gib_mask,
        ) {
            Some(io) => (io.bases, io.n_bases, io.sid),
            None => {
                serial_println!(
                    ":: tegra: JB3 — DTB iommus unresolved; probing predicted bases ::"
                );
                ([0x0800_0000u64, 0x0700_0000u64], 2, 0x0e)
            }
        };
        // JB9h / JD3: the JB3 "fabric chain" (SMMU re-arm with USFCFG=1, MC SID rewrite, FPCI
        // full-enable, ARU restore, the locked-CSB Falcon restart) belonged to the halted-Falcon
        // revival world — dead on the inherit path (JB9f proved the inherited fabric passes the
        // FW's DMA as-is) and RETIRED in JD3. `jb9h_skip` now gates only the JB9b SID levers below;
        // the post-attach fault/MC-error diagnostics and the SMMUv3 census stay (read-only).
        let jb9h_skip = unaos_kernel::arch::xusb_tegra::JB9H_SKIP_CHAIN;
        if jb9h_skip {
            serial_println!(":: tegra: JB9h — inherit path (JB3 fabric chain retired; fabric untouched) ::");
        }
        // JB3 boot-6 (discrimination): the v2 pair is open + fault-free yet DMA still dies —
        // a second killer sits downstream. Census the DTB's smmu/iommu nodes (find any
        // SMMUv3 without touching unknown addresses), dump the v3's CR0/GBPA state if one
        // exists, and bracket the attach with MC error-log reads.
        let v3 = unaos_kernel::arch::fdt_tegra::smmu_census(dtb_addr, dtb_size, mmu.ram_gib_mask);
        if let Some(v3_base) = v3 {
            unaos_kernel::arch::smmu_tegra::jb3_v3_dump(v3_base);
        }
        unaos_kernel::arch::smmu_tegra::jb3_mc_errs("pre-attach");
        // (JD3: the JB3 MC-SID/FPCI/ARU/Falcon re-arm chain and the JB4 Falcon-revival levers —
        // both dead on the inherit path — were retired here. The two firmware-destroying levers
        // stay guarded by the compile-time asserts in xusb_tegra.rs.)
        let coherent = unaos_kernel::arch::fdt_tegra::xusb_dma_coherent(
            dtb_addr,
            dtb_size,
            mmu.ram_gib_mask,
        );
        // JB9: the SMMU bases + SID + the DTB-resolved padctl AO aperture ride into the attach
        // so the enable-slot-pending forensic captures (t+200ms / t+5s inside the pump window)
        // can dump the stream binding + the FW-side SID view live.
        let jb9_ao = unaos_kernel::arch::fdt_tegra::xusb_padctl_ao(
            dtb_addr,
            dtb_size,
            mmu.ram_gib_mask,
        );
        // (JD4: the JB9b SID levers — the AO IFRDMA_STREAMID retag + the SMMU accept-0x7f
        // fallback — were retired; both were dead behind the JB9h inherit gate, and JB9f proved
        // the inherited fabric passes the FW's DMA as-is. The forensics that found the SID
        // mismatch live in the git record at JB9/JB10.)
        // JB9e: the low-ring discriminator — answered (silent; high-address theory refuted).
        // MUST stay off on the JB9g inherit path: its xhci::init runs the HCRST that kills the
        // inherited firmware before the no-HCRST attach gets its chance.
        if !unaos_kernel::arch::xusb_tegra::JB9G_NO_HCRST {
            unaos_kernel::arch::xusb_tegra::jb9e_low_ring_probe();
        }
        let attached = unaos_kernel::arch::xusb_tegra::jb2b_attach(
            coherent,
            &jb3_bases[..jb3_n],
            jb3_sid,
            jb9_ao,
        )
        .is_some();
        unaos_kernel::arch::xusb_tegra::jb5_witness("post-attach");
        // JB9-A probe point 3: FW liveness after the enumeration attempt (did the enable-slot
        // watchdog rounds leave the firmware's service loop dead or still answering?).
        unaos_kernel::arch::xusb_tegra::jb9_fw_alive("post-enum-attempt");
        // The post-attach witness: after the enumeration window (and any ENABLE_SLOT
        // watchdogs), sGFSR/sGFSYNR say whether THIS block recorded the kills — and name the
        // faulting StreamID.
        unaos_kernel::arch::smmu_tegra::jb3_faults(&jb3_bases[..jb3_n]);
        unaos_kernel::arch::smmu_tegra::jb3_mc_errs("post-attach");
        if let Some(v3_base) = v3 {
            unaos_kernel::arch::smmu_tegra::jb3_v3_dump(v3_base);
        }
        if attached {
            // JD2: the pump grew a console. `jd2_console_pump` polls the xHCI exactly like the
            // JB2b `kbd_pump_body` did, but on the first keystroke it takes over the JD1 panel
            // with a `Screen`-backed `Console` and dispatches lines through the shared shell —
            // the first interactive UnaOS session on the Orin. Headless boots (no JD1 scanout)
            // delegate straight to `kbd_pump_body`, preserving the JB2b serial evidence lines.
            // VUGRAS (RAS localizer, `UNAOS_VUGRAS=1`): dump the candidate-PA table now — heap +
            // xHCI rings/contexts/buffers are live, and the enumerating port is flagged — so a decoded
            // RAS fault ADDR can be matched from the capture alone. No-op with the knob off.
            unaos_kernel::vugras::boot_witness();
            unaos_kernel::video::fbcon::glass_start(0); // GLASSTASK (SR10335): no task draws what it prints
            unaos_kernel::arch::sched::spawn_stack("jd2-console", jd2_console_pump, 0, 0, TEGRA_JD2_STACK_SIZE); #[cfg(feature = "tcuprobe")] unaos_kernel::arch::hsp_tegra::tcuprobe_arm(dtb_addr, dtb_size, mmu.ram_gib_mask); // SR10335: 64 KiB on every knob (this was 16 KiB off the cascade knob, 32 on it). REALDESK-SHELLWIN (A19) — SIZED stack on the cascade knob: phase 2 then mints the shell's own `wm` row and presents it, and `wm::create_at` / `present_outcome_owned` composite from THIS task's stack (orin-render measured `hw=23232` > 16 KiB on the same chain, render4 `[u7stk] orin-render:pass1`), so the knob-on size is 32 KiB (`TEGRA_JD2_STACK_SIZE`, file tail — the `[u7stk] jd2-console:shell-present` line is its measurement); knob-off the statement is the original `spawn` verbatim. ⚠ LINE-NEUTRAL fold.
            serial_println!(":: tegra: JD2 — EL1 console pump task spawned (boot core) ::");
        }
        // XCARVE-2 temporal bracket: after the JB2b xHCI attach + enumeration window (the event-ring/ERST
        // move 425090fd lives here). If the RAS fires between here and post-net, the store is in the xHCI
        // bring-up window. Placed outside the `attached` guard so the bracket lands on every tegra boot.
        unaos_kernel::vugras::phase("post-xhci-attach");
    } else {
        serial_println!(":: tegra: JB2b — SKIPPED (XUSB not ungated/alive this boot) ::");
    }

    // ORIN-INSTALL-2 (`UNAOS_INSTALL_TARGET_SD=1`): the self-clone install runs HERE — AFTER the JB2b
    // pump window above enumerated the USB boot stick as a block device (`drivers::block::info()` is now
    // Some), so the installer can read the RUNNING system's real boot payload off the stick's ESP and
    // clone it onto the freshly-formatted microSD ESP. This is the DEFERRED half of the act INSTALL-1's
    // pre-JB2b census site could not complete (the stick was not yet a block device there → synthetic
    // marker). The read-only census at `sdmmc_census` above (line ~1396) stashed the card identity; this
    // consumes it. Earliest safe position: the stick is readable, the SDMMC MMIO the census mapped is
    // still live, and the core is still at EL2 (the JM6 drop is BELOW), so the SD path's bounded `hlt()`
    // waits still have the JM4 timer as their wake source. Metal + tegra-gated; compiled out knob-off =>
    // byte-identical to baseline. See arch_arm64.md §ORIN-INSTALL-2 and scripts/orin-sdmmc1-bench.md.
    #[cfg(all(feature = "install_target", feature = "tegra"))]
    unaos_kernel::arch::sdmmc_tegra::sdmmc_install_from_usb(); #[cfg(all(feature = "tegra", feature = "selfup"))] unaos_kernel::arch::selfup_tegra::selfup_service(); #[cfg(feature = "ga10bprobe5a")] unaos_kernel::arch::ga10b_ignite::ga10bprobe5_run(dtb_addr, dtb_size, mmu.ram_gib_mask); // ORIN-SELFUP: self-update service — same preconditions as ORIN-INSTALL-2, AFTER it so an install and an update on one boot see the media final; appended to THIS line for knob-off byte-identity (no line moves). See docs/dev/OS/10_INSTALL/orin-selfupdate.md. GA10B-PROBE5A (orin-0912b): rung 5a, the VENDOR IGNITION, appended to THIS line before the comment (knob-off cfg-erased, no panic Location below moves) — HERE and not on the `sdmmc_census` line because the loader reads `/boot/GA10B/` through the VFS and `/boot` binds over the disk this kernel was found on, which is published by the SD census (slot card) OR the JB2b USB window above (reader card); after both, still EL2 (JM6 is below). Phase 0 runs now on every polarity; `=<n>d` arms the ignition for the shutdown path instead.

    // ORIN-UNAFS-ROOT rung 4 (arc M4): probe-mount the microSD's NATIVE unafs volume on its OWN
    // block handle — `unafs::mount_on(BlockHandle::SdMmc)`, the consumer the SDSEAM arms in
    // fs/unafs.rs were written for. Position is load-bearing, three ways:
    //   * AFTER `sdmmc_census` (~line 2188): the census's `publish_block_backend` is what fills
    //     `TEGRA_SD_BLOCK_DEVICE`; before it, `tegra_sd_info()` is None and every read answers
    //     `NotReady` — mounting earlier could only witness its own prematurity.
    //   * AFTER `sdmmc_install_from_usb` (directly above): the installer REWRITES card content
    //     (never capacity). A mount taken between census and install would read the pre-install
    //     bytes and report a stale verdict on the very boot that changed the answer.
    //   * BEFORE the JM6 drop / CAPSTONE (below): still at EL2 with the JM4 timer live, so the
    //     polled CMD17 path's bounded waits behave exactly as they did for the census's own M3
    //     read; and the JD2 console task, though already spawned, is not dispatched until
    //     `run_capstone_boot_core`, so this witness lands on serial before any shell interaction.
    // PROBE, not an installation: `mount_on` returns a fresh `KernelUnaFS`, witnessed and DROPPED.
    // The shared `fs::unafs::MOUNT` cache (what the shell's `with_unafs` verbs use) stays bound to
    // `BlockHandle::Global` — the USB boot stick — untouched: rebinding it is fs-lane work and a
    // negotiation with the pi seat, not this rung. Two live mounts would be the K4 write-coherence
    // hazard unafs.rs names; dropping ours before proceeding, plus the block layer's unconditional
    // `write_block_tegra_sd` refusal (the card has NO writer outside `sdmmc_arm`), keeps this
    // read-only and momentary by construction. `program_source` is likewise undisturbed — its
    // `SdMmc` arm is `None` ("cannot be reached"), so the EL0 program volume stays the stick.
    // Compiled out without `sdmmc` => byte-identical to baseline. See docs/dev/OS/orin-unafs-root.md.
    #[cfg(feature = "sdmmc")]
    {
        use unaos_kernel::drivers::block;
        use unaos_kernel::fs::unafs;
        match block::tegra_sd_info() {
            // Publish absent: the census stopped before M3 (or refused num_blocks=0). This is the
            // expected line while the census SError is being fixed — the probe names the missing
            // precondition instead of a misleading NoStorage.
            None => serial_println!(
                ":: UNAFS: probe SKIPPED — no SdMmc block backend published this boot (census did not reach its publish) ::"
            ),
            Some(dev) => match unafs::view_on(block::BlockHandle::SdMmc) {
                Ok(fs) => {
                    serial_println!(
                        ":: UNAFS: native unafs volume MOUNTED read-only on SdMmc — card {} sectors, {} committed root flip(s) on the volume ::",
                        dev.num_blocks,
                        fs.commit_stats().commits
                    );
                    // Dropped HERE: one mount at a time (K4), and the shared MOUNT stays Global.
                    drop(fs);
                }
                // The expected verdict until the installer has written a unafs partition: the card
                // is readable end to end (the partition scan ran off it), it just carries no volume.
                Err(unafs::MountError::NoVolume) => serial_println!(
                    ":: UNAFS: card readable ({} sectors) but NO partition carries a unafs superblock — installer has not written the native volume yet ::",
                    dev.num_blocks
                ),
                // Partition table unparseable — a raw/blank card reads this way; also expected pre-install.
                Err(unafs::MountError::Part(e)) => serial_println!(
                    ":: UNAFS: partition scan on SdMmc FAILED — {:?} (card {} sectors; raw/blank card reads this way pre-install) ::",
                    e,
                    dev.num_blocks
                ),
                // Everything else (NoStorage race, BadSectorSize, Fs, Busy): a real defect worth a capture.
                Err(e) => serial_println!(
                    ":: UNAFS: mount on SdMmc FAILED — {:?} (card {} sectors; unexpected — capture this boot) ::",
                    e,
                    dev.num_blocks
                ),
            },
        }
    }


    // 3d. JX1 RESULT (probe removed — metal-answered 2026-07-06, capture serial-orin-jx1.log): the
    //     Tegra234 XUSB host block @ 0x0361_0000 is NOT accessible after ExitBootServices. The
    //     probe's first read fired an SError (ESR 0xbe000011, EC=0x2F/ISS=0x11) fatal to EL3 —
    //     "Unhandled Exception in EL3" + BL31 crash dump — i.e. the CBB fabric aborts the access:
    //     UEFI tears its USB stack down at EBS and the XUSB partition is clock-gated/powered off
    //     (the JM5 CPU_ON class of wall; a gated Tegra block is an EL3-fatal touch, not an open-bus
    //     read, so no guarded-read pattern can probe it safely). DO NOT touch 0x0361_0000 (or other
    //     gated Tegra blocks) without first ungating via BPMP — the keyboard/mouse arc must bring up
    //     the tegra-bpmp IVC channel (HSP doorbell + shared memory, MRQ_CLK/MRQ_RESET to enable the
    //     XUSB partition, then the XUSB firmware question) BEFORE any xHCI register is readable.

    // ORIN-SMP-2 (JM5 `CPU_ON` firmware-wall INVESTIGATION): if `UNAOS_SMPPROBE` armed this image
    // (the `smpprobe` feature), run ONE serial-recorded probe experiment HERE — after JM4 (GIC/timer/
    // heap up, so SMC + AFFINITY_INFO + serial all work) and BEFORE the JM6 drop. Probe-only: the
    // query experiments (0/1/2/4) return and the boot proceeds to CAPSTONE unchanged; the CPU_ON
    // experiments (3/5) are the pre-registered power-fault boots (the box may RAS-fault and power off —
    // that is DATA, see the runbook `scripts/orin-smp2-bench.md`). Compiled out entirely when the
    // feature is off, so the default tegra image is byte-identical to baseline. (ORIN-SMP-7: this is
    // ALSO the POST-xHCI-takeover dispatch site — leg 24's control wake fires here, after the JB2b
    // takeover/JB9i eviction above; leg 25's pre-takeover complement fired at the early site. See
    // arch_arm64.md §ORIN-SMP-7.)
    #[cfg(feature = "smpprobe")]
    unaos_kernel::arch::smpprobe::run(&unaos_kernel::arch::smpprobe::ProbeCtx {
        dtb_addr,
        dtb_size,
        ram_gib_mask: mmu.ram_gib_mask,
    });

    // ORIN-SMP-3 (the real 6-core Orin bring-up): with the `tegrasmp` feature armed, kick off the
    // secondaries HERE — after JM4 (GIC/timer/heap/SMC all live) and while the BSP is still at EL2
    // (before the JM6 drop, so the woken cores replay the EL2 regime). Presence is sourced from the
    // DTB `/cpus` node ALONE (RIDER 1); the kick-off STOPs (single-core) if `/cpus` names nothing.
    // §ORIN-SMP-DEFAULT: `tegrasmp` is DEFAULT-ON for every tegra build (arroyo arms it for
    // `UNAOS_TEGRA=1` and `esp-jetson` alike, metal-proven across SMP-1..8) unless `UNAOS_NOTEGRASMP=1`
    // opts out, dropping call + enumerator => pre-flip baseline. Flip record: arch_arm64.md §ORIN-SMP-DEFAULT.
    #[cfg(feature = "apsrun")] unaos_kernel::arch::boot_tegra::publish_el1_root(mmu.ttbr0_el1); /* ORIN-APSRUN (orin 23) — publish the EL1 root BEFORE the first CPU_ON. Every AP that drops needs `mmu_tegra`'s EL1-PRECISE twin (`L1_EL1`), never the live EL2 `L1` (boot_tegra's AP[1]-forces-PXN lesson, five dark boots), and ORIN-EL1AP's ONE claimant waited for `drop_to_el1` to publish it — which is eighty lines below, past the entire PCIe/xHCI/SD probe stretch. With FIVE claimants that wait becomes the boot-12 shape: five Orin cores spinning against shared state starved the boot core's cooperative xHCI HID poll into "keyboard+mouse armed but ZERO deliveries" (timer.rs `this_core_has_local_tick`). Deleting the wait is the fix; tuning it is not. IT IS THE SAME VALUE FROM THE SAME EXPRESSION — `mmu.ttbr0_el1` is the literal argument `drop_to_el1` is handed below — so this is not a second reference that could drift, and `drop_to_el1` still stores it (idempotent, same value). Position: AFTER `mmu_tegra::init` built the twin (`mmu` is in hand) and BEFORE the `tegrasmp` `start_secondaries` issues any CPU_ON. FOLDED ONTO THE LINE THAT CARRIES THE NEXT STATEMENT'S ATTRIBUTE, code-before-attribute, so not one source line is added and no `panic::Location` in this file moves — the knob-off `kernel8.img` keeps its hash. */ #[cfg(feature = "tegrasmp")]
    unaos_kernel::arch::smp_virt::start_secondaries(dtb_addr, dtb_size, mmu.ram_gib_mask);

    // 4. JM6: drop the Orin BOOT CORE EL2 -> EL1 and run the scheduler + full M4 CAPSTONE at EL1 — the
    //    first time the scheduler runs on Orin silicon. This is the tegra analogue of the virt JC3 call
    //    site (`kernel_main`), and it becomes the tegra terminus: `run_capstone_boot_core` never returns.
    //
    //    STALE-COMMENT REPAIR (2026-08-25; this block previously said "Single-core, by design / JM5
    //    PARKED", which §ORIN-SMP-DEFAULT made false): secondaries ARE woken by default on tegra —
    //    the `tegrasmp` `start_secondaries` runs above (`UNAOS_NOTEGRASMP=1` is the opt-out), CPU_ON succeeds on
    //    most boots, and the intermittent ORIN-SMP-3 park (~30%, H1: Device-typed instruction fetches
    //    pre-MMU) is instrumented by SMPMARK, not avoided by staying single-core. The APs stay at EL2;
    //    only the boot core drops. See arch_arm64.md §ORIN-SMP-DEFAULT.
    //
    //    JM4 above brought the timer up and PROVED IRQ delivery at EL2 (`verify_live`); the drop then
    //    disables the EL2 one-shot. The old "no IRQ may hit `__vec_irq` at EL1" rationale died at
    //    0a60e260 (runtime CurrentEL banking): IRQEL-RT proved an IRQ taken AT EL1 through this vector,
    //    and ORIN-BSPTICK (UNAOS_BSPTICK) runs a periodic EL1 tick across the terminus. Default CAPSTONE stays cooperative (`on_tick` only); ORIN-BSPRUN (UNAOS_BSPRUN, Candidate B arc 2 — implies bsptick) swaps the terminus to the preemptive `run_bsp_tegra(0)`: SCHED_ACTIVE + mark_online(0) + `run()`, no CAPSTONE spawn. See sched.rs tail §ORIN-BSPRUN.
    //
    //    JM7 (video): fbcon is deliberately NOT detached here (contrast JC3/virt, whose EL1 map omits
    //    the fb). mmu_tegra mapped the GOP GiBs into BOTH the live EL2 table and the EL1 twin, so the
    //    mirror keeps working across the drop — a connected monitor shows the pre-drop dump, the EL1
    //    landing line, and the CAPSTONE run live. Headless (fb addr=0): fbcon is inert, so keeping it
    //    attached is the same no-op the old detach was.
    serial_println!(
        ":: tegra: JM6 — dropping the Orin boot core EL2 -> EL1 for the scheduler + CAPSTONE ::"
    );
    // The EL1 regime gets mmu_tegra's EL1-PRECISE twin table (`mmu.ttbr0_el1`), NOT the live EL2 L1:
    // EL2 leaves carry AP[1] (RES1 at EL2), which the EL1&0 regime reads as "EL0-writable", and the VMSA
    // forces PXN=1 on any EL0-writable region — reusing the EL2 table made all RAM unexecutable at EL1
    // (the original JM6 dark hang; see boot_tegra.rs). The EL1 arm is dormant (SCTLR_EL1.M set while
    // still at EL2) until the eret, so EL1 never runs an instruction with its MMU off.
    //
    // Verify-don't-assume (the JM6 investigation plan): print the drop's actual inputs at EL2 first —
    // HCR_EL2 as JM4 left it (the drop rewrites it to RW-only), ID_AA64MMFR1_EL1.VH (bits [11:8]; VHE
    // present on A78AE, and E2H=1 handoff would redirect every *_EL1 msr above — must be non-VHE here),
    // the twin table's PA, and its two load-bearing descriptors read back from RAM: L1_EL1[0] (Device
    // window) and L1_EL1[code GiB] (must be AP[2:1]=0b00, PXN=0 — EL1-executable).
    {
        let (hcr, mmfr1, pc): (u64, u64, u64);
        unsafe {
            core::arch::asm!("mrs {}, HCR_EL2", out(reg) hcr, options(nomem, nostack, preserves_flags));
            core::arch::asm!("mrs {}, ID_AA64MMFR1_EL1", out(reg) mmfr1, options(nomem, nostack, preserves_flags));
            core::arch::asm!("adr {}, .", out(reg) pc, options(nomem, nostack, preserves_flags));
        }
        let code_gib = (pc >> 30) as usize;
        let l1 = mmu.ttbr0_el1 as *const u64;
        let (d0, dcode) = unsafe { (l1.read_volatile(), l1.add(code_gib).read_volatile()) };
        serial_println!(
            ":: tegra: JM6b pre-drop — HCR_EL2={:#x} MMFR1.VH={} TTBR0_EL1={:#x} L1_EL1[0]={:#x} L1_EL1[{}]={:#x} ::",
            hcr,
            (mmfr1 >> 8) & 0xf,
            mmu.ttbr0_el1,
            d0,
            code_gib,
            dcode,
        );
    }
    // Arm VBAR_EL1 at mmu_tegra's Part-C EL1 fault vector BEFORE the eret: under the fixed table the
    // vector is fetchable at EL1, so a residual landing fault prints an ESR/FAR/ELR syndrome line
    // instead of hanging dark. exceptions::install replaces it two lines below.
    unsafe { unaos_kernel::arch::mmu_tegra::arm_el1_fault_vector() };
    unsafe { unaos_kernel::arch::boot_tegra::drop_to_el1(mmu.ttbr0_el1) };
    // JD3: the drop just disabled the physical timer (CNTP_CTL=0) and the EL1 core has no interrupt
    // source, so mark the timer NOT-live — `verify_live` set it true at EL2 and that reading is now
    // stale. From here `arch::hlt()` busy-spins instead of a wake-less WFI-park, which is what lets
    // the post-drop panel shell's synchronous USB-MSC reads make progress: `ls`/`cat` ->
    // `block::read_block` -> the BOT pump, whose `crate::hlt()` yields now spin (bounded by the
    // pump's free-running-counter wall-clock deadline) rather than parking this timerless core.
    unaos_kernel::arch::timer::set_not_live();
    // Now at EL1 with the MMU live and DAIF masked. Print the landing proof (CurrentEL + the live
    // SCTLR_EL1) — the first EL1 serial line ever on Orin silicon — then re-seed this core's per-CPU
    // block (now TPIDR_EL1) and install the EL1 exception vectors (VBAR_EL1) — both pick the EL from
    // CurrentEL at runtime (JC3) — then run CAPSTONE cooperatively.
    {
        let (current_el, sctlr): (u64, u64);
        unsafe {
            core::arch::asm!("mrs {}, CurrentEL", out(reg) current_el, options(nomem, nostack, preserves_flags));
            core::arch::asm!("mrs {}, SCTLR_EL1", out(reg) sctlr, options(nomem, nostack, preserves_flags));
        }
        serial_println!(
            ":: tegra: JM6b — EL1 landing: CurrentEL={} SCTLR_EL1={:#x} ::",
            (current_el >> 2) & 0b11,
            sctlr,
        );
    }
    // EL0-EL1CORE — STAMP THE EL1 CORE, and do it here rather than one statement earlier or later.
    // `percpu::init` on the line above is the first instant at which BOTH facts the stamp records are
    // true: this core is at EL1 (the `drop_to_el1` two statements up returns only through its `eret`,
    // so reaching this line IS the drop having completed) and TPIDR_EL1 now resolves to this core's
    // block, so `cpu_index` is the index the SCHEDULER will dispatch under rather than a constant
    // asserted about it. `mark_el1_core` re-measures `CurrentEL` itself and stamps nothing if it is not
    // EL1, so the placement filter fails CLOSED — refusing every EL0 spawn — if this ever moves above
    // the drop. It must stay ABOVE `tegra_el0_start_maybe()` on the next line: that spawns the pinned
    // `el0-hello` task, and an unstamped mask would refuse it (see sched.rs `EL1_CORE_MASK`).
    unaos_kernel::arch::percpu::init(0); unaos_kernel::arch::sched::mark_el1_core();
    unaos_kernel::arch::exceptions::install(); unaos_kernel::arch::stackguard::ensure();
    unaos_kernel::arch::timer::el1_oneshot_proof(); #[cfg(feature = "bsptick")] unaos_kernel::arch::timer::el1_bsptick_start(); tegra_el0_start_maybe(); unaos_kernel::arch::sched::publish_role_split(0, 0); #[cfg(feature = "tegradesk")] tegra_desk_arm(); #[cfg(feature = "orinconwin")] unaos_kernel::arch::display_tegra::orin_conwin(); #[cfg(feature = "orintenant")] unaos_kernel::arch::display_tegra::orin_tenant_arm(); #[cfg(feature = "orinladder")] unaos_kernel::arch::display_tegra::orin_ladder_arm(); #[cfg(feature = "orinfurn")] tegra_desk_furn(); #[cfg(feature = "deskcascade")] tegra_desk_cascade(); #[cfg(feature = "orinrender")] tegra_render_arm(); rast_demo_maybe(); #[cfg(feature = "orinwdt")] unaos_kernel::arch::wdt_tegra::boot_ok_disarm(); #[cfg(not(feature = "bsprun"))] unaos_kernel::arch::sched::run_capstone_boot_core(0); #[cfg(feature = "bsprun")] unaos_kernel::arch::sched::run_bsp_tegra(0); // IRQEL-RT EL1 one-shot proof (first: one interrupt taken AT EL1 through the runtime-banked __vec_irq, then self-disarms — see timer.rs tail) + ORIN-BSPTICK periodic EL1 tick (no-op unless UNAOS_BSPTICK=1; arms right where the one-shot self-disarmed and leaves IRQs unmasked across the terminus — timer.rs tail) + ORINDESK RUNG 2 desktop seam (no-op unless UNAOS_TEGRADESK=1; DESKSEAM tail block) + DESKCASCADE, the NORMAL desktop — `desktop_firmware::activate()`'s whole cascade behind ONE knob (no-op unless UNAOS_DESKCASCADE=1; DESKCASCADE tail block — after every partial seam and AHEAD of `tegra_render_arm`, so the pass presents what it built; bracketed by the `[u7stk] boot-core:pre/post-cascade` probes §5.2 asked for) + ORIN-DESKFURN, the menu bar + SHARD menu (no-op unless UNAOS_ORINFURN=1; DESKFURN tail block — LAST of the rungs on purpose, so every earlier rung's probe still reads a panel with no bar on it and its captures stay comparable to boot7f/7g/7h; and still AHEAD of `boot_ok_disarm`, so the boot watchdog covers the composite it drives) + RAST-TEGRA demo (no-op unless UNAOS_RAST=1), all on the same line as the terminus so the wire-ins add ZERO source lines before any panic Location — the tegra knob-off byte-identity constraint (PI-V3D-1 bisect-proven). The terminus itself is knob-selected (ORIN-BSPRUN, Candidate B arc 2): default = the cooperative `run_capstone_boot_core(0)` drive loop, UNAOS_BSPRUN=1 = `run_bsp_tegra(0)` (sched.rs tail — SCHED_ACTIVE + mark_online(0) + the preemptive `run()` loop; requires/implies bsptick, arroyo folds it in). Helpers defined at file tail / sched.rs tail / timer.rs tail. Helpers defined at file tail / timer.rs tail. LINE-NEUTRAL ARM-SPLIT-ORIN (B1149): the Orin's desktop roles (render=c0 input=c0: every desktop task is pinned to the one EL1 core, jd2_console_pump polls the xHCI there) published for `sched::worker_cpu_apart` ahead of every desktop rung and before the terminus dispatches a task, one `[sched] split` line.
}

/// Handle one keyboard byte against the console: printable ASCII extends the input line, backspace
/// (BS/DEL) erases, and CR/LF dispatches the line as a shell command. Returns `true` iff the command
/// took over the whole screen (e.g. `vug`) — in which case the console is NOT repainted over it, and
/// a drain-loop caller should stop draining this frame so a queued keystroke can't paint the console
/// back over the full-screen output. Shared by the BSP GUI loop (x86 / aarch64-UEFI / the no-AP
/// fallback) and the scheduled render service, so both drive the console identically.
fn handle_key(
    c: u8,
    console: &mut unaos_kernel::console::Console,
    pal: &mut unaos_kernel::pal::TargetPal<'_>,
) -> bool {
    console.line_for_session(); /* SR10298: text typed before a logout is not the next person's line */ console.snap_for_key(c); /* SCROLLBACK (R75) — a typing key snaps a scrolled-up view back to the live bottom */ #[cfg(feature = "login")] match unaos_kernel::fs::users::prompt_key(c, console) { 0 => {} 1 => { key_drew(false); return false; } _ => { console.draw(pal); return false; } } #[cfg(all(feature = "linuxabi", target_arch = "x86_64"))] if unaos_kernel::arch::linuxabi::keys::offer(c) { return false; } /* SR10899: a Linux program running in this shell has the keys no screen or prompt took */ if c == b'\n' || c == b'\r' { console.sel.on_edit(c, console.current_input.len()); // TERMSEL2 — the edit rule now splits: CR/LF drops any selection here (and parks the caret at the end of the empty line it leaves), and the two edit arms below go through `LineSel::type_byte`, which REPLACES a selection on the line instead of dropping it — the rule TERMSEL had to defer for want of a caret. // TERMSEL — THE EDIT RULE, ahead of every edit this function makes: a typed byte, BS/DEL and CR/LF drop a live selection first (`video::termsel::LineSel::on_edit`, which prints `[termsel] none … by=edit` only when one was live and ignores bytes that edit nothing, e.g. the arrow byte a `Shift+←` pushes just ahead of its `SelectLeft`). The editor has no caret, so a selection cannot be REPLACED by what is typed; keeping it across the edit would paint the band over cells that moved. A paste types through this same function, so it drops the selection the same way. Runs on every surface that calls `handle_key`; where no selection can be made (no `Event::Action` consumer) it is a no-op. ⚠ FOLDED onto the existing `if` — `main.rs` embeds `panic::Location` line numbers (PARITY §5.3); CODE FIRST (A10FIX).
        let cmd = console.current_input.clone();
        console.current_input.clear(); unaos_kernel::pwwire::note_line(""); if unaos_kernel::shelltask::submit(&cmd, console) { console.draw(pal); return false; } // SHELLTASK (B458): a routed line runs on the shell task, the render task only repaints. CONSOLEFIX M3: the line is submitted — the next byte is not secret
        // GUI-CLICK-2: mark the screen app-owned across the (possibly long-running, full-screen)
        // command so the Pi USB pump leaves input in EVENT_QUEUE for the command's own pump_and_poll
        // (vug/pulse) instead of forwarding it into a GUI_CHANNEL that render_service — blocked HERE
        // inside dispatch_command — cannot drain. Cleared unconditionally on return (a took_screen
        // command has already restored the console by the time it returns).
        SCREEN_APP_ACTIVE.store(true, core::sync::atomic::Ordering::Relaxed);
        unaos_kernel::gui_watchdog::on_app_enter();
        let took_screen = unaos_kernel::origin::with(unaos_kernel::origin::Origin::Door, || unaos_kernel::shell::dispatch_command(&cmd, console, pal)); // DIALOG2 (B404): a typed line (console window or serial door) — its spawns are the DOOR's
        unaos_kernel::gui_watchdog::on_app_exit();
        SCREEN_APP_ACTIVE.store(false, core::sync::atomic::Ordering::Relaxed); unaos_kernel::pwwire::refresh(); // CONSOLEFIX M3: a verb may have opened a password prompt or the screen
        // TERM_RING (MIDDEN_CONVERGENCE §3, M2): THE DRAIN SITE. `dispatch_command` has returned, so
        // the render task owns the view again — the exclusive-drainer contract `termring::drain`
        // requires — and this is the first moment a record staged by a producer that is NOT this task
        // (an IRQ-masked context, a future second consumer's peer) can be moved into the scrollback.
        // Runs before the repaint below so anything drained is on screen this frame, and
        // unconditionally (a took_screen command has restored the console by the time it returns, and
        // its next repaint would otherwise be the first to show the backlog). `service` announces any
        // transport loss on the wire, on change only; both are no-ops on an empty, lossless ring, which
        // is what keeps the aarch64 path byte-identical.
        console.drain_output();
        unaos_kernel::termring::service();
        if !took_screen {
            console.draw(pal);
        }
        return took_screen;
    } else if unaos_kernel::shellux::wants(c) { let r = unaos_kernel::shellux::console_key(c, console); unaos_kernel::pwwire::note_line(&console.current_input); key_drew(console.repaint(r, pal)); } else if c == 8 || c == 0x7F { // SHELLUX (R75) — Up/Down history, Tab completion, Ctrl-C/L/A/E/U/W reach the line editor; line-neutral fold.
        let r = console.sel.type_byte(c, &mut console.current_input); unaos_kernel::pwwire::note_line(&console.current_input); // TERMSEL2 M3 — the edit happens AT THE CARET (`LineSel::type_byte`): Backspace deletes the byte before it, and with a selection on the line deletes the selection.
        key_drew(console.repaint(r, pal));
    } else if c >= 32 && c <= 126 {
        let r = console.sel.type_byte(c, &mut console.current_input); unaos_kernel::pwwire::note_line(&console.current_input); // CONSOLEFIX M3 (B365): the line editor publishes whether the line has reached its secret. TERMSEL2 M3 — a printable byte is INSERTED at the caret, and REPLACES a selection on the line; a scrollback selection is dropped first (repaint 2).
        key_drew(console.repaint(r, pal));
    } else {
        key_drew(false); // no line editor's key: nothing is drawn for it (SR11066)
    }
    false
}

/// INPUTSTALL (SR10899): a key that paints nothing (a letter of a password, Ctrl-B) owes no frame, so its timing ends at its route.
fn key_drew(drew: bool) {
    #[cfg(all(feature = "wc", target_arch = "x86_64"))]
    if !drew {
        unaos_kernel::video::lag::key_done();
    }
    let _ = drew;
}

/// JD11: the tegra command-output serial sink. `console.set_output_sink(jd2_out_sink)` routes every
/// `Console::println` line here, and it echoes the line on the serial UART framed to pair with the
/// per-keystroke `:: tegra: JD2 — KEY … ::` markers — so a single `awk '/:: tegra: JD2 —/'` over the
/// bench log reconstructs the whole interleaved session (keys typed + output produced). This is why
/// the marker keeps the `JD2` family and the `tegra:` token: it makes the Orin bench self-documenting
/// (the round-9 finding — panel output was uncapturable over serial). A plain `fn(&str)` with no
/// captured state; it only touches the serial UART (no re-entrancy into `Console`, no lock the caller
/// holds). Lives here (tegra-gated), not in the shared `console.rs`, so the marker string compiles
/// into the tegra kernel alone.
#[cfg(all(feature = "tegra", target_arch = "aarch64"))]
fn jd2_out_sink(line: &str) {
    serial_println!(":: tegra: JD2 — OUT | {} ::", line);
}

/// JD2 (tegra): the EL1 console pump — the Orin's interactive session, a cooperative kernel task
/// on the boot core's run queue (spawned pre-drop, dispatched by `run_capstone_boot_core` alongside
/// the CAPSTONE tasks). Supersedes the JB2b `kbd_pump_body` loop on panel-lit boots.
///
/// Phase 1 (boot log stays on the panel): poll the xHCI (`poll_events` ONLY — the `service_*` pumps
/// ride `hlt()`, and post-drop the EL2 timer is off, so a WFI would park this core forever; the
/// JB2b rule) and wait for the first HID keystroke. Phase 2 (the console owns the panel): detach
/// fbcon's serial mirror, build the double-buffered `Screen` over the JD1-inherited scanout
/// (`video::WRITER`, seeded in `tegra_early_stop`; the back buffer comes off the 48 MiB heap), and
/// feed every keystroke through the shared `handle_key` -> `shell::dispatch_command` (TABKEY: <TAB> is offered to the compositor's focus ring first, on `tegra_el0`), presenting
/// the damaged region after each. `Screen::flush` cleans the damage span to the Point of Coherency
/// (`dc cvac`) once per present — the DCE scans the carveout from DRAM and does not snoop.
///
/// Headless boot (no JD1 scanout -> WRITER never seeded): delegates to `kbd_pump_body`, so a
/// serial-only bench keeps the exact JB2b `KEY` evidence lines. Each keystroke is also echoed to
/// serial here — the attended-bench proof rides both channels. Busy-poll + `yield_now`, never
/// `sleep_ticks` (JC3 semantics: the drive loop drains no sleepers). Never returns.
#[cfg(all(feature = "tegra", target_arch = "aarch64"))]
fn jd2_console_pump(_arg: usize) {
    use unaos_kernel::pal::{Event, GneissPal};

    let front_fb = *unaos_kernel::video::WRITER.lock();
    if front_fb.info().width == 0 {
        unaos_kernel::arch::xusb_tegra::kbd_pump_body(0);
        // kbd_pump_body never returns; unreachable, but keep the flow explicit.
        return;
    }
    serial_println!(
        ":: tegra: JD2 — EL1 console pump live (boot log holds the panel; first key or ~8 s enters the shell) ::"
    );
    // XCARVE-2 temporal bracket: shell entry (boot-14/boot-20's crash path — the console pump is live with
    // no vug run). The last named bracket before the idle-sweep cadence takes over below.
    unaos_kernel::vugras::phase("shell-entry");

    // Phase 1 (JD4 screen-on-boot polish): pump the controller with the JD1 boot log visible, but
    // only until the FIRST KEYSTROKE or a ~8 s wall-clock deadline — whichever comes first — so a
    // panel-lit boot always ends at a visible shell prompt instead of waiting for a blind keystroke.
    // The bound rides CNTPCT (free-running, EL-independent — the JD3 timerless mechanism; the
    // post-drop EL1 core has no timer IRQ), and 8 s is past the CAPSTONE stragglers, so taking the
    // panel then cannot race a late fbcon paint. A keystroke keeps the JD2 behaviour byte-alike.
    let deadline_ticks: u64 = {
        let f: u64;
        unsafe {
            core::arch::asm!("mrs {}, CNTFRQ_EL0", out(reg) f, options(nomem, nostack, preserves_flags));
        }
        (if f == 0 { 62_500_000 } else { f }).saturating_mul(8)
    };
    let cntpct = || -> u64 {
        let v: u64;
        unsafe {
            core::arch::asm!("mrs {}, CNTPCT_EL0", out(reg) v, options(nomem, nostack, preserves_flags));
        }
        v
    };
    // VUGRAS (RAS localizer): a ~250 ms writeback-sweep cadence for the shell-idle path (boot-14
    // crashed here with no vug run). `sweep_ticks` = CNTFRQ/4; the counter drives the alternating
    // A/B span sweep. No-op with the knob off. Shared by phase 1 and phase 2 below.
    let sweep_ticks: u64 = {
        let f: u64;
        unsafe {
            core::arch::asm!("mrs {}, CNTFRQ_EL0", out(reg) f, options(nomem, nostack, preserves_flags));
        }
        (if f == 0 { 62_500_000 } else { f }) / 4
    };
    let mut last_sweep = cntpct();
    let mut sweep_tick: u64 = 0;

    let phase1_start = cntpct();
    let first_key: Option<u8> = loop { unaos_kernel::hidstall::pump_here(); unaos_kernel::hidstall::pass_begin(); // F39HIDPUMPORIN (B1152) HID-PUMP-ORIN: the Orin's HID pass is ONE iteration of this jd2-console loop, bracketed by the x86 pump's same three fns, `pass_done` before the yield below (hidstall.rs tail). LINE-NEUTRAL fold, code first
        if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() {
            x.poll_events();
        } #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::drain(); // SERIALRX (ORINRX) — THE UART RX DRAIN, the one statement this console path never had. Every pass polls UARTC (`tegra::read_byte`: LSR.DR + RBR, compiled into every jetson image and reachable through `arch::poll_input`) and pushes each byte as `Event::Key` onto the SAME queue the xHCI HID decoder feeds, so the `next_event` drain below sees a serial byte exactly as it sees a keystroke. Until this arc the only tegra callers of that poll were `pal::pump_and_poll` (vug, the selftest pager) — `next_event` is `pop_event` alone, no MMIO — so bytes typed at the wire never reached the shell. Four sites: this one, the phase-2 twin, `jd2_supstate_phase2` (without it the knob is inert on `supstate` images) and the headless `kbd_pump_body`. Same shape as `pump_and_poll`'s aarch64 arm in pal.rs. Diagnostics (`[serialrx] lsr=` one-shot, `[serialrx] rx=` census) live in the serial.rs tail mod. DEFAULT OFF — `BASE` is unverified on the board and a wrong BASE means phantom bytes into the shell. ⚠ LINE-NEUTRAL append: panic `Location` records embed line numbers and the knob-off jetson image byte-identity is this track's standing proof.
        match unaos_kernel::pal::next_event() {
            Some(Event::Key(c)) => break Some(c),
            _ => {
                if cntpct().wrapping_sub(phase1_start) >= deadline_ticks {
                    break None; // quiescent boot — take the panel and show the prompt
                }
                if cntpct().wrapping_sub(last_sweep) >= sweep_ticks {
                    last_sweep = cntpct();
                    unaos_kernel::vugras::idle_sweep(sweep_tick); #[cfg(feature = "rast")] unaos_kernel::arch::display_tegra::orin_rast_census(sweep_tick); #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::census(sweep_tick); // SERIALRX (ORINRX) — the `[serialrx] rx=` census on this EXISTING sweep cadence (every 4th tick = ~1 s, the `[render] census` rate); no new timer. ⚠ LINE-NEUTRAL append. // ORIN-RASTGLASS: the `late` read-back, and THIS is the site that makes it mean anything — phase 1 is the interval between RAST returning and the console taking the panel, i.e. the only window in which the cube is supposed to be visible, and it is bounded at 8 s / 32 sweeps. The phase-2 twin below keeps sampling afterwards, but a repaint observed THERE is the console doing its job (RAST-SUPERSEDED-BY-CONSOLE), not the defect. ⚠ LINE-NEUTRAL append.
                    sweep_tick += 1;
                }
                unaos_kernel::hidstall::pass_done(); unaos_kernel::arch::sched::yield_now(); // F39HIDPUMPORIN (B1152): the pass ends before the cooperative yield, so the gap split's wait is the yield to the other c0 tasks. LINE-NEUTRAL fold, code first
            }
        }
    }; #[cfg(feature = "supstate")] jd2_supstate_phase2(front_fb, first_key, sweep_ticks, last_sweep, sweep_tick); // ORIN-SUPSTATE (Candidate A arc 1) — knob-on, phase 2 runs with the surface LIFTED into `display_tegra::supstate`'s module-owned handle (never returns; the legacy phase 2 below is then dead code, kept verbatim as the knob-off path). ⚠ LINE-NEUTRAL append — knob-off this statement is `#[cfg]`-erased and the file's line numbering is untouched (panic `Location` byte-identity, the orinclick rule).

    // Phase 2: the console owns the panel. Detach the fbcon serial mirror FIRST so a CAPSTONE
    // straggler line can't paint over the console frame (serial output is unaffected).
    if !tegra_conwin_live() { unaos_kernel::video::fbcon::detach(); } #[cfg(feature = "rast")] unaos_kernel::arch::display_tegra::orin_rast_console_owns(); // ORIN-RASTGLASS: the phase-2 boundary latch — from here the console owns the glass, so a cube repainted away is the design, not a defect, and the census says RAST-SUPERSEDED-BY-CONSOLE instead of RAST-PAINTED-OVERWRITTEN. Placed on the FIRST statement of phase 2 and outside the conwin guard: the console takes the panel on both routes, only the detach differs. ⚠ LINE-NEUTRAL append. // ORIN-CONWIN rung 4 — the detach is GUARDED BY THE ROUTE, exactly as the Pi's GUI handoff guards it (`main.rs`'s CONSWIN-PI line). `tegra_conwin_live()` answers true only when `fbcon::console_is_routed()` does, and a routed console does not write the panel — `FbCon::draw_fb` hands back `win_fb`, kernel RAM no scan-out reads — so the ONE thing this detach exists to guarantee (exactly one writer on the panel while the JD2 Screen console owns it) is already true, and skipping it leaves the console window LIVE instead of freezing it with the boot log. Knob-off it is `#[inline(always)] false`, so this folds to the bare `detach();` it has always been. ⚠ FOLDED IN PLACE, never added lines: panic `Location` records embed line numbers and the knob-off jetson image's byte-identity is this track's standing proof.
    let screen: &'static mut unaos_kernel::video::Screen = alloc::boxed::Box::leak(alloc::boxed::Box::new(unaos_kernel::video::Screen::new(front_fb))); let mut shellwin = shellwin_window_open(screen.width(), screen.height()); if shellwin.is_some() { screen.fill_screen(unaos_kernel::video::wm::DESKTOP_BG); } tegra_boot_focus(&shellwin); // APPPIN — the panel `Screen` is LEAKED (`Box::leak`): this pump never returns, so it lived for the boot already, and a `'static` panel pal is what lets the shell's pal be `'static` too — `TargetPal<'a>` is invariant behind `&mut`, so `shellwin_pick` unifies the two pals' lifetimes, and a shell pal that BORROWED `shellwin` would pin `shellwin` for the loop's life (E0506 on every quit/relaunch assignment). The mint takes `(pw, ph)` (a tile relaunch calls it with the panel `Screen` already borrowed by `pal`), and THE BAND CLEAR is this call site's: the scene's first paint, taken only when a window was minted (a decline leaves the panel to `console.draw`, which clears to the same colour). REALDESK-SHELLWIN (A19) — on the CASCADED scene (bar enabled AND console routed) the shell gets its own `wm` row here and the PANEL Screen is seeded `DESKTOP_BG`; `None` on every other boot (and knob-off, `#[inline(always)] None`), where the shell keeps the backdrop exactly as before. WHY: render4's SCREEN0.PNG carried this console's banner + prompt at the panel's top-left (y 46..89, x 12..495) — `console.draw` below clears the whole back buffer to `Console::BG` (== `wm::DESKTOP_BG`) and draws text, and `pal.render` flushed that through the occluder walk onto the desktop the cascade had just cleared (log order: `[deskcascade] -> CASCADED` THEN `JD2 — EL1 console pump live` THEN `JD4 — console OWNS the panel`). Not residue: a post-cascade repaint, every keystroke. ⚠ LINE-NEUTRAL fold. Helpers at file tail. BOOT-FOCUS (SO14) — ⚠ SAME-LINE fold, line-NEUTRAL, CODE FIRST (SO8). THE SHELL WINDOW IS THE LAST WINDOW THE BOOT MINTS, AND UNTIL THIS CALL NOTHING FOCUSED IT. `create_at` above already gives the row a fresh top-of-stack z, so the shell was FRONT from the instant it existed; what it never got was the KEYBOARD. The last focus call of the whole boot cascade is `quarry::open`'s own raise (`video/quarry/live.rs:1804`, reached from `desktop_firmware.rs:414`, step 6 of `activate()`), which lands ~8 s before this line — so after SO9FIX `63b109f6` gated `quarry::key_route` on `wm::focus_asid() == OWNER`, a boot-opened Quarry HELD Enter, Backspace and the arrows and the shell got none of them until the operator clicked the shell window (ledger SO14). Called UNCONDITIONALLY on the result, not from inside the `Some` arm, so a scene with no shell window says `-> NO-SHELL` on the wire instead of going quiet. `quarry::open()`'s own focus call is deliberately NOT touched: a Quarry the OPERATOR launches still comes to the front. Helper + knob-off twin at the file tail.
    // VUGRAS: the Screen back buffer PA is only known now — add it to the candidate table.
    unaos_kernel::vugras::note_screen(&*screen);
    let mut pal = unaos_kernel::pal::TargetPal::new(screen);
    let mut console = unaos_kernel::console::Console::new(); shellwin_mark(&mut console, &shellwin); let shell_id = shellwin_id(&shellwin); let mut spal = shellwin_pal(&mut shellwin); // REALDESK-SHELLWIN (A19) — the shell's pal: `Some` over the window's `Screen::direct` surface on the scene (the console drops its menu-bar reservation, `mark_in_window`), `None` otherwise; every `console.draw`/`handle_key` below goes through `shellwin_pick(&mut spal, &mut pal)`, which is `pal` itself when `spal` is `None`. `pal` (the panel Screen) stays the cursor's — unchanged. ⚠ LINE-NEUTRAL fold.
    // JD11: mirror every command-output line to serial so an attended Orin bench captures a durable,
    // mbench-able transcript (the panel has no scrollback; before JD11 only keystrokes echoed to
    // serial). Installed before the banner so the shell-entry lines head the transcript too.
    console.set_output_sink(jd2_out_sink);
    console.println("UnaOS — Jetson Orin Nano (Tegra234)");
    console.println("JD2: interactive shell on the inherited scanout. Type 'help'."); #[cfg(feature = "selfup")] if let Some(w) = unaos_kernel::fs::sysdisk::told() { console.println(w); }
    console.draw(shellwin_pick(&mut spal, &mut pal)); // REALDESK-SHELLWIN (A19) — the banner goes to the shell surface (window on the scene, panel otherwise). ⚠ LINE-NEUTRAL fold.
    shellwin_present(&mut spal, shell_id, &mut pal, true); // REALDESK-SHELLWIN (A19) — `pal.render()` verbatim (knob-off identical) + on the scene the window flush and its owner-fenced `wm` present; this first panel flush is the seeded DESKTOP_BG through the occluder walk — the band clear. ⚠ LINE-NEUTRAL fold.
    match first_key {
        Some(c) => {
            serial_println!( // ORINPATH — `path=` names WHICH phase-2 printed this, and until this arc nothing did. `jd2_supstate_phase2` carries a verbatim copy of these two literals; on a `supstate` build both copies pass `#[cfg]`, so neither a serial capture nor a grep of the artifact could attribute the line to a site. See the twin's comment for the MEASURED shape of that ambiguity at 0ed6fee2. Token deliberately longer than 8 bytes — a shorter mark can be LLVM-immediate-encoded and never appear in `.rodata`, defeating the artifact grep. Placed AFTER "console OWNS the panel" so `scripts/specs/jetson-sync1.spec` / `jetson-jd5.spec`'s `REQUIRE JD4.*console OWNS the panel` still matches.
                ":: tegra: JD2 — console OWNS the panel (Screen back buffer live); path=jd2-console-pump; first key {:#04x} ::",
                c
            );
            // The wake-up keystroke is a real keystroke: feed it through, don't swallow it.
            #[cfg(not(feature = "login"))] handle_key(c, &mut console, shellwin_pick(&mut spal, &mut pal)); #[cfg(feature = "login")] if !unaos_kernel::fs::users::screen_key(c) { handle_key(c, &mut console, shellwin_pick(&mut spal, &mut pal)); } // LOGIN M3 — the wake key goes to the screen while it is up (knob-off the original statement, verbatim). ⚠ LINE-NEUTRAL fold. // REALDESK-SHELLWIN (A19). ⚠ LINE-NEUTRAL fold.
            shellwin_present(&mut spal, shell_id, &mut pal, true); // REALDESK-SHELLWIN (A19). ⚠ LINE-NEUTRAL fold.
        }
        None => serial_println!(
            ":: tegra: JD4 — console OWNS the panel (Screen back buffer live); path=jd2-console-pump; screen-on-boot (no key, ~8 s) ::"
        ),
    }

    // JD20 (ORIN-POINTER): the composite pointer behind the HS hub already streams reports — the
    // shared xHCI decoder pushes Mouse/MouseAbsolute/Button onto the PAL queue (built for the x86
    // midden GUI; nothing consumed them on the Orin until now). This loop is the tegra-side pump:
    // it drains those events alongside keys and composites the SHARED `pal::cursor` sprite onto the
    // console's Screen back buffer via the R22 save-under machinery (stash the pixels under the
    // sprite, restore before any repaint), so the arrow never corrupts console text and survives
    // console redraws. The cursor self-gates on `visible()` (starts hidden, auto-hides ~1.5 s after
    // the last report), so a keyboard-only boot is byte-identical — no knob needed.
    use unaos_kernel::pal::cursor;
    let mut announced = false;
    loop { unaos_kernel::hidstall::pump_here(); unaos_kernel::hidstall::pass_begin(); // F39HIDPUMPORIN (B1152) HID-PUMP-ORIN: the Orin's HID pass is ONE iteration of this jd2-console loop, bracketed by the x86 pump's same three fns, `pass_done` before the yield below (hidstall.rs tail). LINE-NEUTRAL fold, code first
        if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() {
            x.poll_events(); unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_POLL); // F39HIDPUMPORIN (B1152) HID-PASS-PHASE: the HID decode ends here (hidstall.rs tail). LINE-NEUTRAL fold, code first
        } if let Some(ev) = unaos_kernel::pal::typematic_tick() { unaos_kernel::pal::push_event(ev); } #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::drain(); #[cfg(feature = "login")] unaos_kernel::fs::users::service(); unaos_kernel::callout::pass(); /* READSIDE12 (SR10256) */ #[cfg(all(feature = "login", feature = "desktop_firmware"))] { unaos_kernel::callout::posts(); } /* ELESSAR (SR10297) */ #[cfg(feature = "uvc")] unaos_kernel::arch::xusb_tegra::orinuvc_service(); // ORINREPEAT (LEDGER SR164) — the host typematic tick, the Pi pump's shape (after `poll_events`, BEFORE the drain, so a held key's repeat rides the drain a press takes; `Key(b)` or a layout `Char`); the feed is drivers/xhci's report-level block, now compiled on tegra. ORINUVC (orin-ledger A107) — the post-drop `service_*` pass (hub descent, enumeration FSM, `service_enum`'s UVC fold), so a camera plugged after the drop enumerates; see `xusb_tegra::orinuvc_service`. ⚠ LINE-NEUTRAL append, code before the first `//`. SERIALRX (ORINRX) — phase-2 twin of the phase-1 drain above (see that line). ⚠ LINE-NEUTRAL append. ARMUSERS (rmbp-ledger B188, orin-ledger A91's own fix) — the users service's per-pass call on the tegra console pump, the one aarch64 main loop that had none; it returns at once until a block device answers and latches after one load. Compile-proven only (R39: no QEMU models Tegra234); its wire is owed to an Orin flight.
        let cursor_was_visible = cursor::visible();
        let mut needs_render = false;
        // A key repaints the console into the back buffer; when that happens the cursor was erased
        // first (restore, below) and must be re-composited on top after the drain.
        let mut key_repainted = false;
        // ORIN-POINTER-FIX (regression: keyboard went dead at the panel whenever a pointer was
        // present). An absolute tablet reports at every poll interval, so it streams MouseAbsolute
        // into the shared 64-deep event queue continuously — not only on motion. The first cut did
        // a full save-under `restore`+`draw_over`+`pal.render()` PER pointer event; under that flood
        // each frame turned into dozens of back-buffer read-backs + a DC-CVAC scanout flush, so the
        // pump drained the queue slower than the tablet filled it. `EventQueue::push` DROPS silently
        // when full (pal.rs), so the interleaved `Event::Key` pushes were the casualty — keys never
        // reached the drain. Pre-JD20 the pump popped-and-ignored the same flood for free and keys
        // got through. Fix: COALESCE all pointer motion in the frame to a single cursor update
        // (relative deltas accumulate; absolute takes the last position), so per-frame cursor work
        // is O(1) regardless of report rate and the drain always keeps pace with the keyboard. Keys
        // are handled inline and unconditionally, so they flow with zero pointer devices too.
        let mut pending_rel: Option<(i32, i32)> = None; if spal.is_some() && shellwin_row() == unaos_kernel::video::wm::WIN_NONE { shellwin = None; spal = shellwin_pal(&mut shellwin); shellwin_quit_note(); } if spal.is_none() && shellwin_launch_owed() { shellwin = shellwin_window_open(pal.width() as usize, pal.height() as usize); spal = shellwin_pal(&mut shellwin); if spal.is_some() { console = unaos_kernel::console::Console::new(); console.set_output_sink(jd2_out_sink); console.mark_in_window(); console.draw(shellwin_pick(&mut spal, &mut pal)); needs_render = true; key_repainted = true; } } // APPPIN (R49) — the shell app's QUIT and LAUNCH on this body, which OWNS the instance (`shellwin` = store + `Screen` + id, `spal` = the `TargetPal` borrowing it, `console` = the typed state). QUIT: the row cell reads `WIN_NONE` (cleared by `wm::close` through the holder registry — the disc, Quit, `wc_close_furniture`) while a window pal is bound: drop the pal, drop the window (its store is freed here and now), report `[dock] quit`. LAUNCH: the dock's post with no instance live: re-mint all three through `shellwin_window_open` — the boot's own mint, so same geometry, fresh store, fresh row, fresh `Console` — and paint the prompt so the first present shows it. `spal` borrows NOTHING of `shellwin` (it holds the instance's leaked `'static` screen — see `ShellWin::screen`), which is what makes these assignments legal; it is rebuilt from the fresh instance right after each one. ⚠ FOLDED, CODE FIRST — see the APPPIN block at this file's tail.
        let mut pending_abs: Option<(i32, i32)> = None;
        while let Some(ev) = unaos_kernel::pal::next_event() {
            match ev {
                Event::Key(c) => {
                    // Erase the cursor BEFORE the console repaints, so the save-under stash never
                    // captures cursor pixels and a later restore can't paint stale glyphs back.
                    cursor::restore(&mut pal); #[cfg(feature = "login")] if unaos_kernel::fs::users::screen_key(c) { needs_render = true; key_repainted = true; continue; } // LOGIN M3 — the screen takes the key BEFORE the serial echo below (a typed password never reaches the wire) and before the shell. ⚠ LINE-NEUTRAL append.
                    // Serial echo: the bench evidence line (panel + serial must agree).
                    if (32..=126).contains(&c) {
                        serial_println!(":: tegra: JD2 — KEY class={} ::", unaos_kernel::pwwire::key_class(c));
                    } else {
                        serial_println!(":: tegra: JD2 — KEY class={} ::", unaos_kernel::pwwire::key_class(c));
                    }
                    needs_render = true;
                    key_repainted = true; #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::strip::key_escape(ev) { continue; } #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::quarry::key_route(ev) { continue; } #[cfg(feature = "tegra_el0")] if unaos_kernel::arch::aarch64::syscall::wc_shell_focus_key(ev) { continue; } if shellwin_absent(&spal) { continue; } // APPPIN (R49) — a key with the shell app QUIT on the cascaded scene is DROPPED: there is nothing to type into and the panel is the desktop's (before this arc it painted the console over the desktop — the render4 SCREEN0 defect). Where the scene is not up this is `false` and the panel shell keeps every key. Ordered after the three doors above so <Esc>, Quarry's keys and <TAB> still work with no shell window; CODE FIRST. // QUARRYDOOR (KEYDOORS F1) — QUARRY'S WHOLE KEYBOARD HAD ONE CALLER AND IT WAS THE EL0 RING DOOR. `quarry::key_route` — <Esc> closes the file manager, `0x1C`..`0x1F` move the selection, <Enter> opens, Backspace goes up, `r` re-reads, and `Event::Wheel` scrolls — was asked ONLY at `arch/aarch64/syscall.rs:13211`, which fires while `USER_INPUT_ACTIVE != 0`. On the Orin that is never: this pump IS the board's key drain and its normal state is focus 0. And Quarry is ON THE GLASS AT BOOT on a `desktop_firmware`+`quarry` Orin image — `video/desktop_firmware.rs:394` runs `quarry::open()` as step 6 of `activate()`, and `main.rs`'s `tegra_quarry_seat` calls `request_open()` — so the file manager shipped with every arrow key falling past it into `handle_key`, and NO WAY TO CLOSE IT FROM THE KEYBOARD. Exactly TABKEY's defect and A10's defect, a third time, in this same statement: one body, two doors, only the ring door wired. Ordered AFTER `strip::key_escape` because a bar/SHARD menu composites ABOVE Quarry's window and the modal surface must win, and BEFORE `wc_shell_focus_key` because an open file manager eats its own arrows before the focus ring sees them; that is x86's order in `wc_route_event` and the aarch64 router's order in `user_input_enqueue`. NO focus guard is needed at the call site and adding one would be wrong: `key_route` gates on `focus_asid() == OWNER && on_glass()` since SO9FIX 63b109f6 (was `on_glass()` alone — SO9) (`video/quarry/live.rs:1651` — a live `WIN` id whose `z` is above `wm::shell_z()`), so with Quarry closed or buried it returns false and the shell keeps every arrow it has today. Gated `desktop_firmware` because `video/mod.rs:685` gates `pub mod quarry;` on it; the `UNAOS_QUARRY` knob is handled INSIDE the seam (`video/quarry.rs:47` is `#[inline(always)] false` knob-off) precisely so a folded call needs no second `cfg`. ⚠ FOLDED, and CODE-BEFORE-COMMENT per F0's rule on this line. // A10FIX (KEYDOORS F0) — THE A10 FOLD COMMENTED TABKEY OUT, AND ONLY A COLUMN-AWARE READ OF THIS LINE CAN SEE IT. `b768331a` folded `strip::key_escape` onto this statement and then wrote its prose at column 139 — AHEAD of the `wc_shell_focus_key` call TABKEY had folded on at column ~1600. A `//` runs to end of line, so from `b768331a` onward the Orin's TAB call was INSIDE the A10 comment: dead text, not a call. Nothing already in the tree could catch it — the line count is unchanged (so the `kernel8.img` byte-identity gate is silent), `./arroyo check` is green (the callee is a `pub fn` in a lib crate, so no dead-code warning exists to fire), and `git grep -n wc_shell_focus_key` STILL PRINTS THIS LINE, which is why the KEYDOORS audit scored the Orin's TAB door WIRED. Only reading the raw line by character offset finds it. This fix is ORDER ONLY — no call added, none removed: both calls now sit ahead of ALL prose and the two comment bodies are concatenated behind them. THE RULE THIS STATEMENT NOW CARRIES FOR EVERY FUTURE FOLD: **code first, all of it, then the comments** — a folded call written after a `//` is not a call. Line-neutral, one line in and one line out. // A10 (MENUBAR2) — <Esc> DISMISSES AN OPEN MENU, AND THE SHELL DOOR HAD NO CALLER. `strip::key_escape` was asked in exactly two places: x86's `wc_route_event` and aarch64's `user_input_enqueue` — and `user_input_enqueue` is the EL0 RING door, reached only while `USER_INPUT_ACTIVE != 0`. On the Orin that is never: this pump IS the board's key drain and its normal state is focus 0, so every <Esc> went straight past the modal surface into `handle_key`. MEASURED, render7 (`~/unaos-bench/scratch/orin16/render7-boot1.log`, awk): `[winmenu] open title=View` at :2414, `:: tegra: JD2 — KEY 0x1b ::` at :2437, `state=open` STILL at :2487 and :2526, and the menu finally closed `reason=outside` at :2569 — the exact shape TABKEY measured for <TAB> one arc earlier, in this same statement, for this same reason (one body, two doors, and only the ring door wired). Asked FIRST and ahead of `wc_shell_focus_key`, which is x86's order in `wc_route_event` and the aarch64 router's order in `user_input_enqueue`: a modal surface must get the key before the focus ring can TAB the desktop out from under an open menu. It consumes ONLY a bare <Esc> while a menu is down, so every other boot is behaviour-alike. Gated `desktop_firmware` because `video/mod.rs:112` gates `pub mod strip;` on it; a knob-off tegra or Pi image compiles this to nothing. ⚠ FOLDED onto the statement, never given a line of its own — panic `Location` records embed line numbers and the knob-off `kernel8.img` byte-identity proof is this track's standing gate. // TABKEY — THE MISSING SHELL HALF OF THE FOCUS RING. `wc_focus_key` has always been reachable on tegra through the IN-RING door (`user_input_enqueue` asks it at syscall.rs's router seam, and `orininput`'s `oi_pump` drives that seam), but the SHELL door — the one that fires while `USER_INPUT_ACTIVE == 0`, which is this board's normal state — had NO CALLER AT ALL, because `main.rs`'s two `wc_shell_focus_key` sites both live inside `pump_usb_into_gui`, `cfg(all(aarch64, baremetal))`, and `baremetal` implies `pi` while `pi` + `tegra` is a hard `compile_error!`. So on the Orin <TAB> fell straight through to `handle_key`, which has no byte-9 arm, and was silently dropped. MEASURED on metal (`~/unaos-bench/capture/line-acm0/`): `orin.log` carries 5x `:: tegra: JD2 — KEY 0x09 ::` at :13071-13080 and ZERO `[wc-c] focus tab-cycle`; the Pi control `pi.log`, same tool and directory, has 249. The serial echo above is deliberately left AHEAD of this call so the pairing stays scoreable from a capture — a fixed board reads `KEY 0x09` immediately followed by `[wc-c] focus tab-cycle`, a regressed one reads `KEY 0x09` alone, which is exactly what the Orin capture reads today. `wc_shell_focus_key` and not `wc_focus_key`, because this pump IS the Orin's shell drain: it returns false the moment an EL0 program holds focus, leaving the in-ring case to the router seam that already owns it — one body, two doors, one witness, which is the Pi's arrangement verbatim. `continue` where the Pi's bare-shell drain `break`s: that loop's destination is fixed at `gui_send`, so a moved focus invalidates the rest of its drain, whereas this loop's destination is `handle_key` on the backdrop console, which this pump feeds REGARDLESS of focus anyway (`xusb_tegra.rs`'s defect-2 note, out of this arc's scope) — so breaking would only re-deliver the same events to the same place one pass later. Gated `tegra_el0` because `arch/aarch64/mod.rs` gates `pub mod syscall;` on `aarch64_el0`, which a bare `tegra` image does not carry; the knob-off tegra media is therefore byte-identical, which is why this is FOLDED onto the statement above and given no line of its own — panic `Location` records embed line numbers and a line added anywhere in this file breaks that proof.
                    if handle_key(c, &mut console, shellwin_pick(&mut spal, &mut pal)) { // REALDESK-SHELLWIN (A19) — the keystroke draws into the shell surface; the cursor bracket above/below stays on `pal`, the panel. ⚠ LINE-NEUTRAL fold.
                        // A command took the whole screen (e.g. `gneiss`): stop draining this frame
                        // so a queued keystroke can't paint the console back over it (the shared
                        // drain-loop rule from the x86 GUI path).
                        break;
                    }
                }
                Event::Mouse { x, y } => {
                    // Coalesce: accumulate the relative delta; the cursor moves once, after drain.
                    let (ax, ay) = pending_rel.unwrap_or((0, 0));
                    pending_rel = Some((ax + x, ay + y));
                    if !announced {
                        serial_println!(
                            ":: tegra: JD20 — pointer live (relative mouse, cursor on scanout) ::"
                        );
                        announced = true;
                    }
                }
                Event::MouseAbsolute { x, y } => {
                    // Coalesce: last absolute position in the frame wins (raw HID 0..=32767).
                    pending_abs = Some((x, y));
                    if !announced {
                        serial_println!(
                            ":: tegra: JD20 — pointer live (absolute tablet, cursor on scanout) ::"
                        );
                        announced = true;
                    }
                }
                Event::Button(mask) => {
                    // JD20's raw line: an event reached the PUMP. ORIN-CLICK (rung 3) then hands the same edge to the window layer — a separate claim, kept on a separate line, so a capture can tell a decoder fault from a routing fault. ⚠ LINE-NEUTRAL: the routing call is APPENDED to the JD20 statement, never given a line of its own — panic `Location` records embed line numbers, so a line added anywhere in this file breaks the knob-off byte-identity proof.
                    serial_println!(":: tegra: JD20 — pointer BUTTON {:#04x} (down) ::", mask); #[cfg(feature = "orinclick")] unaos_kernel::arch::display_tegra::orin_click(mask); // ORIN-CLICK rung 3 — route the edge into `wc_click_route`; witness `[orinclick] edge=...`
                }
                #[cfg(all(feature = "login", feature = "desktop_firmware"))] Event::Char(ch) if unaos_kernel::fs::users::screen_up() && !unaos_kernel::video::dialog::over_screen() => { cursor::restore(&mut pal); let _ = unaos_kernel::video::crystal::login::consume_char(ch); needs_render = true; key_repainted = true; } _ => {} // CHARREPEAT (LEDGER SR156): the login password takes a layout CHARACTER here too (KEYCHARSARM's owed fold): the screen's `consume_char` (UTF-8, a Backspace drops the whole character), cursor erased first like the Key arm; screen down or under the power-row confirm -> `_`, dropped (BP-input-4). ⚠ LINE-NEUTRAL fold, code first.
            }
        }
        // One cursor composite for the whole frame's pointer activity — bounded work no matter how
        // many reports arrived. Any key handled above already erased the cursor and repainted the
        // console; drawing over the fresh back buffer here re-composites the arrow on top.
        if pending_rel.is_some() || pending_abs.is_some() {
            cursor::restore(&mut pal);
            if let Some((dx, dy)) = pending_rel {
                cursor::move_rel(dx, dy, pal.width() as i32, pal.height() as i32);
            }
            if let Some((ax, ay)) = pending_abs {
                // Absolute tablet coords are raw HID 0..=32767; `set_abs` scales to the panel.
                cursor::set_abs(ax, ay, pal.width() as i32, pal.height() as i32);
            }
            #[cfg(feature = "orinclick")] unaos_kernel::arch::display_tegra::orin_drag_steer(pal.width() as i32, pal.height() as i32); #[cfg(all(feature = "orinclick", feature = "desktop_firmware"))] { let (hx, hy) = cursor::pos(pal.width() as i32, pal.height() as i32); unaos_kernel::arch::aarch64::syscall::arm_resize_hover_at(hx, hy); unaos_kernel::arch::aarch64::syscall::layer_pointer_tick(); } cursor::draw_over(&mut pal); // DRAGDEAD (A27) — STEER a live title-bar grab from the ORIN's ONLY pointer drain. `wm` mints the grab (`drag_begin`, via `wc_click_route`'s chrome arm) and ends it (`drag_end`, on the release edge) but nothing on this board ever fed it MOTION, so `[wm-act] drag-end … -> no-move` four times in render6 boot 2 — `DRAG_MOVES` never left zero because `drag_motion` was never called. The x86 drains reach it through `wc_route_tail` (main.rs:1991/6725) and the Pi's through `wm::drag_route_tail` (main.rs:3879/5442/5452, `route_input_to_active_el0` and `render_service`); the Orin runs NEITHER — this pump is its pointer path and it only moved the arrow. PLACED AHEAD OF `draw_over` DELIBERATELY, and both halves matter: after `move_rel`/`set_abs` so `pal::cursor::pos` already carries this frame's travel (the window must not trail the arrow by a frame), and before the arrow goes back on the glass so a compositor pass cannot land under it and make the next `cursor::restore` stamp a stale cursor-sized patch over the moved window. Once per FRAME, not per report — the pump has already coalesced every report of the frame into `pending_rel`/`pending_abs`, and `wm`'s own pacer (`drag_motion_paced`) is the second gate. Idle cost: one relaxed load of `DRAG_WIN`. Geometry comes from the `Screen` this task is already holding, so no `WRITER` lock is taken at this seam (LOCKFIX `7847ceea`) — which is why `wm::drag_route_tail` itself is NOT the call: it reads the panel through a blocking `*WRITER.lock()` one line above the pacer. ⚠ SAME-LINE fold, line-NEUTRAL — knob-off this statement is `#[cfg]`-erased and the line is `cursor::draw_over(&mut pal);` verbatim.
            needs_render = true;
        } else if key_repainted && cursor::visible() {
            // A key repaint erased the cursor and redrew the console; put the arrow back on top.
            cursor::draw_over(&mut pal);
        }
        // Auto-hide swept the cursor off this frame: erase it once so no arrow is left parked.
        if cursor_was_visible && !cursor::visible() {
            cursor::restore(&mut pal);
            needs_render = true;
        }
        #[cfg(feature = "desktop_firmware")] if spal.as_mut().is_some_and(|p| console.font_follow(p)) { needs_render = true; key_repainted = true; } if needs_render {
            shellwin_present(&mut spal, shell_id, &mut pal, key_repainted); if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() { x.poll_events(); } // PRTSCLOST (orin 17) — RE-ARM THE HID READS THE INSTANT THE PRESENT RELEASES THE CORE, instead of waiting for the top of the next iteration. Exactly ONE Normal TRB is outstanding on the keyboard interrupt-IN and it is re-armed only from the completion dispatch (drivers/xhci/mod.rs), and `set_hid_idle` sent SET_IDLE duration 0 = INDEFINITE, so the device reports ONLY on a state change and never resends: every key edge that happens while the endpoint has no TD queued is lost with no line anywhere. That is render8's PRTSCLOST — three fast Print Screen presses, one `armed` line. The present is the longest thing this loop does between two drains (render8's `[wc-h] maxpresent_us=92344`), and a 92 ms hole is wider than a human's whole press-and-release. This is a `poll_events()` on a ring that is usually empty — the same cheap MMIO the loop head already does, and `claim()` failing is a no-op, so a contended pass behaves exactly as it did. It does NOT close the window on its own (the slice below is the other half, and only multiple outstanding TDs would close it for good); it removes the largest term, and `[kbdpoll] armgap_us=` measures what is left. ⚠ LINE-NEUTRAL fold onto the existing present.
        }
        // VUGRAS: the shell-idle writeback sweep on the ~250 ms cadence (boot-14's crash path — the
        // console pump was live at shell entry with no vug run). No-op with the knob off.
        unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_FWD); if cntpct().wrapping_sub(last_sweep) >= sweep_ticks { // F39HIDPUMPORIN (B1152) HID-PASS-PHASE: the drain and the pointer frame end here (`fwd`). LINE-NEUTRAL fold, code first
            last_sweep = cntpct();
            unaos_kernel::vugras::idle_sweep(sweep_tick); #[cfg(feature = "orinclick")] unaos_kernel::arch::display_tegra::orin_click_census(sweep_tick); #[cfg(feature = "orintenant")] unaos_kernel::arch::display_tegra::orin_tenant_census(sweep_tick); #[cfg(feature = "orinladder")] unaos_kernel::arch::display_tegra::orin_ladder_census(sweep_tick); #[cfg(feature = "rast")] unaos_kernel::arch::display_tegra::orin_rast_census(sweep_tick); #[cfg(feature = "holocron")] unaos_kernel::video::prtscr::service(); #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::census(sweep_tick); // ORIN-RASTGLASS: the `late` half of the cube read-back — combined with the latched `post` it separates painted-and-survived from painted-and-overwritten from never-painted, which the RAST path could not say at all. `rast` alone is the gate (it does NOT imply tegra), and this fn is already `cfg(all(tegra, aarch64))`, so the conjunction is exact. ⚠ LINE-NEUTRAL append — see the Button arm above. // ORIN-CLICK rung 3 — the ARM line, then the ~10 s click census. Emitted FROM THIS LOOP on purpose: it is the routing task's own liveness, so `[orinclick] census` stopping is a dead pump and `btn=0` is "nobody clicked", not "routing failed". ⚠ LINE-NEUTRAL append — see the Button arm above. // PRTSCR-ORIN — the Print Screen key's SERVICE half on the Orin. The xHCI decoder this loop drives (`claim` -> `poll_events` -> `handle_event_trb`, drivers/xhci) arms `prtscr::request()` on the HID 0x46 press edge on every arch, but the three `prtscr::service()` sites in this file are x86/virt-only (the `usbdebug` loop, the `kernel_main` tail below `tegra_early_stop`'s divergence, `usb_pump`), so on tegra the flag was armed and never serviced. THIS task is the only pump every jetson image with a keyboard runs (the `orinrender` pass is knob-gated and drains no events), and the sweep is a point where no xHCI claim is held — `capture()` takes the xHCI loan for the FAT write to the boot stick in the global slot. `prtscr` has NO code dependency on `holocron` (`video/mod.rs` declares it unconditionally; `capture` drives `fs::fat` alone): the gate is the repo's arming knob for "this boot may WRITE its boot medium" (`UNAOS_HOLOCRON=1`, deliberately not stripped by `arm_features`), so the knob-off jetson image stays byte-identical. Idle cost: one relaxed load per ~250 ms sweep. ⚠ LINE-NEUTRAL append — see the Button arm above. // SERIALRX (ORINRX) — the `[serialrx] rx=` census, phase-2 twin of the phase-1 sweep site. ⚠ LINE-NEUTRAL append. // ORIN-RASTGLASS: the `late` half of the cube read-back — combined with the latched `post` it separates painted-and-survived from painted-and-overwritten from never-painted, which the RAST path could not say at all. `rast` alone is the gate (it does NOT imply tegra), and this fn is already `cfg(all(tegra, aarch64))`, so the conjunction is exact. ⚠ LINE-NEUTRAL append — see the Button arm above. // ORIN-CLICK rung 3 — the ARM line, then the ~10 s click census. Emitted FROM THIS LOOP on purpose: it is the routing task's own liveness, so `[orinclick] census` stopping is a dead pump and `btn=0` is "nobody clicked", not "routing failed". ⚠ LINE-NEUTRAL append — see the Button arm above.
            sweep_tick += 1; if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() { x.poll_events(); } unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_SVC); if sweep_tick % 240 == 0 { unaos_kernel::hidstall::census_minute_on_pump(); } /* F39HIDPUMPORIN (B1152): the sweep's services are `svc`; every 240th ~250 ms sweep (~60 s) rolls the [hid] census from the pump, its synchronous print moved out of the gap it reports (hidstall.rs tail) */ // PRTSCLOST (orin 17) — the SECOND half of the same repair, and the one that matters while a capture is open. This sweep block runs `prtscr::service()`, which advances a sliced capture by up to `slice_budget()` — ~75 ms on the Orin (its 4.8 s `hw_wait_budget` / 64), and the budget is checked AFTER a unit of work, so a 32 KiB `write_grow` can carry one slice past 110 ms. Without this drain the keyboard interrupt-IN sits with no TD queued for that whole span, every 250 ms, across the ~8 s a 1920x1200 capture takes; and under SET_IDLE 0 (INDEFINITE) a press+release inside it is lost with no line at all, so the `refused — capture in flight` deferral PRTSCR-ASYNC exists to print cannot fire for a press the decoder never receives. The BOT pump inside `write_grow` drains the ring on its own, which is why render8's SCREEN0..SCREEN2 burst DID record its presses and its one refusal; `Phase::Encode` has no such drain, and neither does the census work on either side of the service call. Same shape as the fold on the present above: `poll_events` on a usually-empty ring, and a failing `claim()` is a no-op, so a contended pass behaves exactly as it did. ⚠ LINE-NEUTRAL fold onto the existing `sweep_tick += 1`.
        }
        unaos_kernel::hidstall::pass_done(); unaos_kernel::arch::sched::yield_now(); // F39HIDPUMPORIN (B1152): the pass ends before the cooperative yield, so the gap split's wait is the yield to the other c0 tasks. LINE-NEUTRAL fold, code first
    }
}

/// M5b: the keyboard-event channel from the input service to the render service (bare-metal aarch64).
/// The input thread `send`s Key events; the render thread `recv`s them — a cross-core handoff (the two
/// run on different APs), dogfooding the M4 `Channel`. Capacity 64 matches the old event ring; a full
/// channel applies backpressure to the input thread rather than dropping keystrokes.
///
/// SERIAL-FOCUS — "backpressure to the input thread" is the right policy for a HID producer that can
/// be made to wait, and it was the wrong one for the SERIAL CONSOLE, whose consumer parks for the
/// whole life of a foreground command. Serial no longer rides this channel as payload at all; see
/// `serial_to_shell`. The capacity is unchanged and the HID path is untouched.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static GUI_CHANNEL: unaos_kernel::arch::sched::Channel<unaos_kernel::pal::Event> =
    unaos_kernel::arch::sched::Channel::new(GUI_CHANNEL_CAP as usize);

/// SERIAL-FOCUS — `GUI_CHANNEL`'s capacity, named so the wake-headroom test in `serial_to_shell` is
/// derived from the channel rather than from a repeated literal that a later resize would desync.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const GUI_CHANNEL_CAP: u64 = 64;

/// SCHED-X86: the x86 twin of `GUI_CHANNEL` — the input service `send`s, the render service `recv`s,
/// across two different application processors. Same capacity (64) and the same backpressure
/// contract: a full channel blocks the producer rather than dropping a keystroke. Separate from the
/// aarch64 static (rather than one ungated channel) because the two arches' handoffs are gated on
/// different feature sets and neither build should carry the other's 64-slot `VecDeque`.
#[cfg(target_arch = "x86_64")]
static GUI_CHANNEL_X86: unaos_kernel::arch::sched::Channel<unaos_kernel::pal::Event> =
    unaos_kernel::arch::sched::Channel::new(64);

/// SCHED-X86 (depth witness): events forwarded INTO / taken OUT OF `GUI_CHANNEL_X86`. `sent - recv`
/// is the live queue depth, which is the one number that distinguishes "the render task is keeping
/// up" from "the render task is wedged and the input task is about to block in `send`". Both sites
/// live in this file, so the pair cannot drift.
#[cfg(target_arch = "x86_64")]
static GUI_SENT_X86: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(target_arch = "x86_64")]
static GUI_RECV_X86: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SCHED-X86: ms() of the last `[schedx86] depth` line, rate-limiting it to once every ~5 s. The
/// render task passes at least four times a second (the pulse), so this is a real clock gate and not
/// a pass counter standing in for one.
#[cfg(target_arch = "x86_64")]
static GUI_DEPTH_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SCHED-X86: cadence of the render task's periodic wake, posted as an `Event::Timer` by the input
/// service. The render loop BLOCKS on `recv`, so without a pulse two things that are not driven by
/// input would never happen: the CURSOR-HIDE auto-hide erase (which fires ~1.5 s after the last
/// pointer report) and the `instgui` disk rescan. The Pi solves this with a dedicated `status-tick`
/// task; here it rides the input service's existing nap — a wall-clock compare per pass, no extra
/// task, no extra timer. 250 ms keeps the auto-hide crisp at four channel sends per second.
#[cfg(target_arch = "x86_64")]
const X86_GUI_PULSE_MS: u64 = 250;

/// INPUT-UNGATE: OFFER one event to `GUI_CHANNEL_X86` and bump the sent counter — the single choke
/// point, so `GUI_SENT_X86` can never disagree with the real send count.
///
/// **This replaced a blocking `gui_send_x86`, and the replacement is the arc.** The old choke point
/// called `Channel::send`, which parks the caller while the channel is full. That is correct
/// backpressure against a consumer that is merely SLOW and catastrophic against one that is DEAD,
/// and boot 16 produced the dead one: the render task's core parked inside a non-returning MMIO
/// store, so the channel's only consumer stopped existing, the 64 slots filled, and
/// `input_service` parked in `send` for the remaining 497 seconds. Because that task is also the
/// only drain of `pal::EVENT_QUEUE`, the whole input path died behind the compositor.
///
/// The refusal is handed back rather than swallowed (`Err(ev)`), because WHAT TO DO ABOUT IT IS A
/// QUESTION ABOUT THE EVENT, not about the channel, and only the caller can answer it — see the
/// three-class policy in [`input_service`]. `GUI_SENT_X86` is charged only on the accepted path,
/// so `sent - recv` keeps reading as live occupancy exactly as before.
#[cfg(target_arch = "x86_64")]
fn gui_try_send_x86(ev: unaos_kernel::pal::Event) -> Result<(), unaos_kernel::pal::Event> {
    match GUI_CHANNEL_X86.try_send(ev) {
        Ok(()) => {
            GUI_SENT_X86.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        Err(back) => {
            unaos_kernel::deadman::note_gui_declined();
            Err(back)
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// WCSER-REHOME — A CORE THE STEAL DECLARED DEAD LOSES ITS SINGLETON ROLES; THEY DO NOT DIE WITH IT.
// ─────────────────────────────────────────────────────────────────────────────────────────────
//
// WCSER-STEAL closed half of a defect and named the other half as an accepted trade: *"the parked
// core is not recovered, its window is not recovered."* Boot 16 showed the trade was mispriced,
// because the list of what dies with the core was longer than the window. The render task lives on
// that core, and the render task is the ONLY consumer of `GUI_CHANNEL_X86`. When it died the channel
// acquired no consumer for the remaining 497 seconds, `input_service` filled all 64 slots and
// parked in `Channel::send`, and — because that task is also the sole drain of `pal::EVENT_QUEUE` —
// the machine's entire input path went with it. `[deadman] hq=25`, pinned, unmoving, for seven
// minutes, while the desktop repainted at 66 composite passes a second on a stolen gate.
//
// So the steal is only half a recovery. It re-homes the PANEL. Everything else pinned to the dead
// core is re-homed here, on the principle stated generally because the general statement is the
// fix: **a core declared dead by the steal has its singleton roles reassigned, and any role that is
// NOT reassigned is named explicitly as a known-abandoned trade.** For this kernel that list is:
//
//   RE-HOMED — the render service (`x86_render_service`): the `GUI_CHANNEL_X86` drain, the event
//              dispatch and the panel present. Re-homed because its death is unrecoverable from the
//              producer side at any price — a non-parking producer facing a channel with no consumer
//              coalesces and holds forever, which is a quieter death, not a lesser one.
//   ABANDONED — the dead core itself, and the ring-3 window whose present was in flight when it
//              parked. Peter has accepted both; they are one core and one window, and nothing in
//              software un-parks a core stopped on an instruction. Named here rather than left to be
//              rediscovered.
//   NOT AT RISK — `usb_pump` and `input_service` share the SERVICE core, not the render
//              core, so the steal has never cost them anything. If a future steal names the service
//              core the same census must be run for them, and this comment is the place it is owed.
//
// ── THE CORPSE'S LOCKS — the hazard that could have made this fix worse than the defect ──────────
//
// `arch::x86_64::sched::Mutex` is `{ sem: Semaphore, data: UnsafeCell<T> }`: a bare semaphore permit
// with NO OWNER RECORD, and nothing in task teardown walks a dying task's held locks (`reap_killed`
// handles an explicit `kill`; a core parked on an instruction is never reaped at all). So **a task
// that dies mid-chain holds every lock it held, forever.** A replacement that then takes one of them
// parks forever too — and that is a SECOND freeze, quieter than the first, with nothing on the wire.
// It would convert "input dead, visible" into "input dead and the recovery also dead, invisible".
//
// So the question is not rhetorical and it is answered before the spawn, not after. What can the
// corpse hold at the instruction it stopped on — `stage_window`'s phase-33 row blit?
//
//   * `COMP_GATE` — yes, and that is the whole reason WCSER-STEAL exists. Stolen, and the release
//     side is identity-checked so a revenant cannot double-release it.
//   * `STAGE[stage_pool_index()]` — yes, but `stage_pool_index()` is `meter_current_cpu()`, so the
//     entry is PER-CORE. The replacement runs on a different core and composes into a different
//     entry. Structurally disjoint, not merely usually-free.
//   * `TABLE` (the window table) — NO. `composite_inner` takes it in a scoped block that produces the
//     row snapshot and the `BlitGuard` registration, and the guard is dropped at the end of that
//     block, well before the draw loop the corpse is stuck in. Boot 16 is the independent
//     confirmation: ~66 composite passes per second completed for the 510 s AFTER the steal, and
//     every one of them takes `TABLE`. If the corpse held it, none would have.
//   * `WRITER` — NO. `let fb = *super::WRITER.lock()` copies the handle and drops the guard on the
//     same line; nothing holds it across a blit.
//   * The heap lock — NO. The phase-33 row loop allocates nothing.
//
// That is why the rescue instance is safe to start. It also RE-MINTS the shell window (WCSER-REMINT,
// flight 3's lesson — the corpse shell was the dominant operator-visible cost of five rehomes): the
// mint path allocates and takes the table, both of which the census above clears. It does not CREATE
// a second row — the corpse's row still backs one — it ADOPTS that row in place through
// `wm::shell_remint` (see the WCSER-REMINT ledger in `wm.rs` for why adoption, not close-and-
// recreate: the close path's drain barrier can spin 21 s against the corpse's leaked blit debt).
//
// KNOWN RESIDUAL, named rather than discovered later: the corpse's `BlitGuard` is never dropped, so
// its `BLIT_ACTIVE` registration stands for the rest of the boot. Nothing here waits on that count
// reaching zero — a raised `DRAIN_PENDING` makes a composite pass SKIP, not block — so it costs a
// leaked count and not a hang. It predates this arc (it is a property of the steal, not of the
// re-home) and boot 16 ran 510 s with it standing.

/// WCSER-REHOME — cores the steal has declared dead this boot, one bit each. Consulted when picking
/// a rescue core so a re-home can never land on a corpse (which would silently be a no-op forever).
#[cfg(target_arch = "x86_64")]
static DEAD_CORES_X86: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// WCSER-REHOME — which core currently carries the render service's singleton role.
///
/// Deliberately NOT `smp::render_cpu()`. That is the core the boot-time split PUBLISHED, and the
/// whole point of a re-home is that the role moves off it; reading the published split would make a
/// second death — of the rescue core — look like the death of a core that carried nothing, and the
/// recovery would silently not happen the second time. `usize::MAX` until the handoff spawns.
#[cfg(target_arch = "x86_64")]
static RENDER_ROLE_CPU_X86: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(usize::MAX);

/// WCSER-REHOME — THE RENDER ROLE'S OWNER EPOCH. Bumped once per re-home, before the replacement is
/// spawned. Each render instance captures it at entry and re-checks it every pass; an instance whose
/// epoch no longer matches has been SUPERSEDED and retires itself.
///
/// **This is the revenant check, generalised from a resource to a ROLE.** `comp_gate_release` already
/// refuses to release `COMP_GATE` unless this core is still `COMP_HOLDER_CORE` — a woken corpse
/// declines instead of handing a second compositor the panel. The same hazard exists one level up and
/// is strictly worse there: a corpse that wakes and resumes its render loop becomes a SECOND consumer
/// of `GUI_CHANNEL_X86` and a second owner of the panel present, which is exactly the state
/// `fbcon::detach()` exists to prevent. Every event it then took would be an event the real incumbent
/// never saw — silent, intermittent input loss with nothing on the wire.
///
/// **"The dead core never comes back" is an observation, not an invariant.** Boot 16 shows core 1's
/// `dec=` nibble at 0 across all 494 post-steal samples, which is evidence it never ran again, not a
/// guarantee that a stuck BAR store cannot eventually retire. `COMP_REVENANTS` exists precisely
/// because this tree already declined to build on that assumption once. The check is two relaxed
/// loads per pass; the assumption is a silent double-consumer.
///
/// An EPOCH rather than a core index, so the discipline stays correct even if a role were ever
/// re-homed back onto a core it had previously occupied. Written only by `render_rehome_service`,
/// which runs on one task (the pump) and is fed by a once-per-death mailbox, so the bump and the
/// spawn it precedes cannot interleave with another re-home.
#[cfg(target_arch = "x86_64")]
static RENDER_ROLE_EPOCH_X86: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

/// WCSER-REHOME — set across the spawn of a RESCUE render instance, and consumed by that instance on
/// entry. A rescue instance RE-MINTS the shell window by ADOPTION (WCSER-REMINT): the dead
/// instance's shell row is still registered and its surface memory is still mapped (a parked core
/// frees nothing), so instead of minting a second row — two shell windows on the desktop, and a
/// window count that grows by one per rehome — it repoints THAT row's surface at a fresh store and
/// binds a fresh console to it. Five rehomes (flight 3's count) leave one shell window.
#[cfg(target_arch = "x86_64")]
static RENDER_RESCUE_X86: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// WCSER-REHOME — re-home the singleton roles of any core the steal has just declared dead.
///
/// Called from `usb_pump`'s service pass, and that placement is the same one `DESKTOP-APP` uses
/// for the same three reasons: `spawn` allocates a task and a kernel stack and takes a run-queue
/// lock, so it must run from a scheduled task and never from inside the composite pass where the
/// steal happens; the pump is on the SERVICE core, which the steal has never killed; and only a
/// repeating pass can notice a death that happens at an arbitrary later second. Two relaxed loads
/// per pass when nothing is owed.
#[cfg(target_arch = "x86_64")]
fn render_rehome_service() {
    use core::sync::atomic::Ordering::{Relaxed, SeqCst};
    // `take`, not a read: exactly one caller ever sees a given death, so exactly one replacement is
    // ever spawned for it.
    let Some(dead) = unaos_kernel::video::wm::comp_dead_core_take() else {
        return;
    };
    if dead < 64 {
        DEAD_CORES_X86.fetch_or(1u64 << dead, Relaxed);
    }

    // DEBTCLEAR (flight 3, Q1) — settle the corpse's blit ledger BEFORE the role check: every dead
    // core owes its debt back, whether or not it carried a singleton role. A parked core never runs
    // its `BlitGuard` drop, so without this every later F4 drain that waits for global blit-exit
    // parity spins its full bound against a ledger nothing can ever pay down — flight 3's [wedge1]
    // wedge (1 GiB of spins against blits owed by cores dead for ~250 s). The settle forgives the
    // count, banks per-core credits so a migrated or revenant holder's late drop cannot double-book,
    // and latches a taint that buys one full present against the zombie-store hazard. See the
    // DEBTCLEAR ledger in `video/wm.rs`.
    let _ = unaos_kernel::video::wm::blit_debt_forgive(dead);

    // Did this core carry the one role we re-home? A `no` is still worth a line: the census is the
    // deliverable, and a silent return would make "nothing was owed" and "we forgot" identical.
    if RENDER_ROLE_CPU_X86.load(Relaxed) != dead {
        serial_println!(
            ":: [wcser] REHOME: c{} is dead but carried no singleton role this kernel re-homes \
             (render role is on c{}); the core and any in-flight window are the accepted trade ::",
            dead,
            RENDER_ROLE_CPU_X86.load(Relaxed)
        );
        return;
    }

    // A rescue core must be neither the dead core nor the SERVICE core. `xhci_worker_cpu` already
    // enforces exactly that exclusion, and for the reason that matters here: the render service is a
    // preemptible taker of `XHCI_CONTROLLER` and so is `usb_pump`, and two preemptible takers of
    // a raw spinlock on one core deadlock it. Re-homing the render role onto the service core would
    // trade a dead channel for a dead machine. So we ask the placement authority rather than
    // re-deriving it.
    //
    // **`DEAD_CORES_X86` is NOT belt-and-braces here — without it this loop can hand back the corpse.**
    // `smp::ONLINE_APS` is written exactly once, at `start_aps` time, and NOTHING EVER REMOVES A CORE
    // FROM IT: a core stays a placement candidate forever, however dead it is. The placement helpers
    // exclude the render and service cores by ROLE, and the render core is the very core we are
    // replacing — so on a machine where it is also the only pool candidate, an unguarded
    // `xhci_worker_cpu(0)` would answer with the core that just died and the "recovery" would spawn a
    // task onto a core that never dispatches. Silent, and indistinguishable from success on the wire.
    // So placement is EXPLICIT: ask the authority, then reject any answer we know to be a corpse.
    let rescue = unaos_kernel::hidstall::apart(|skip| { let mut rescue = None; // F39HIDPLACE (B1103) HID-PLACE: the walk below asked first apart from the hid pump's core (`skip`), then with none (`hidstall::apart`, the rule `sessionwedge::pick_live` shares). LINE-NEUTRAL, in place
    for n in 0..unaos_kernel::arch::smp::online_aps().len() {
        match unaos_kernel::arch::smp::xhci_worker_cpu(n) {
            Some(c) if c < 64 && c != skip && DEAD_CORES_X86.load(Relaxed) & (1u64 << c) == 0 => {
                rescue = Some(c);
                break;
            }
            Some(_) => continue,
            None => break, // the pool is exhausted or co-location is forbidden; both mean decline
        }
    } rescue }); // F39HIDPLACE (B1103): the closure's answer
    let Some(rescue) = rescue else {
        // DECLINE, LOUDLY. Co-locating is a documented deadlock and inventing a core is not an
        // option, so the honest answer is that this machine cannot recover — said out loud, on the
        // one transport a wedged boot still has, rather than papered over with a placement that
        // hangs. The input path stays ungated either way: INPUT-UNGATE means the producer is still
        // draining `pal::EVENT_QUEUE` and the pump still has its CPU.
        serial_println!(
            ":: [wcser] REHOME DECLINED: c{} carried the render role and there is no live core that \
             is neither it nor the service core — co-locating on the service core is the \
             XHCI_CONTROLLER deadlock, so the role stays down == tripwire ::",
            dead
        );
        return;
    };

    // Publish the new home BEFORE the spawn, so a second death racing us reads the right role owner.
    //
    // The EPOCH bump is what retires the corpse if it ever wakes: it is published here, ahead of the
    // replacement, so the incumbent-check at the top of every render pass is already armed by the
    // time either instance can run it. `Release` pairs with the `Acquire` the new instance uses to
    // capture its own epoch at entry.
    RENDER_ROLE_EPOCH_X86.fetch_add(1, core::sync::atomic::Ordering::Release);
    RENDER_ROLE_CPU_X86.store(rescue, Relaxed);
    RENDER_RESCUE_X86.store(true, SeqCst);
    unaos_kernel::arch::sched::spawn_stack(
        "render-rehomed",
        x86_render_service,
        rescue,
        rescue,
        unaos_kernel::arch::sched::PRIO_NORMAL, unaos_kernel::arch::sched::RENDER_PATH_STACK_SIZE, // RENDSTACK — the REPLACEMENT takes the same size for the same reason, and it is not defensive symmetry: it runs the IDENTICAL body (`x86_render_service`), so it reaches the identical QUARRYX86-2 chain. Sizing the primary and not the rehome would have left the defect wearing the rehome's name — and the boot where this task exists is by definition the boot where the primary already died, i.e. the worst possible one to discover a 16 KiB floor on. `render-rehomed` reports on the same `:: STACK: <task> high=` witness, which is keyed on the task's own name, so a capture says which of the two was measured. ⚠ FOLDED, call RENAMED in place, line count unchanged. This whole fn is `#[cfg(target_arch = "x86_64")]` (line 3254) — aarch64 untouched.
    );
    unaos_kernel::deadman::note_rehome();
    serial_println!(
        ":: [wcser] REHOMED the render role from DEAD c{} to c{} — GUI_CHANNEL_X86 has a consumer \
         again and the input path is ungated; c{} and its in-flight window stay lost == tripwire ::",
        dead,
        rescue,
        dead
    );
}

/// PTRCH — relative-motion events SUMMED into the event in front of them by the render service's
/// drain rather than dispatched on their own (see the fold in `x86_render_service`).
///
/// Deliberately NOT subtracted from `GUI_RECV_X86`, and for the same conservation reason PTRDEAD
/// keeps `EVQ_COALESCE_PTR` out of `EVQ_PUSH_PTR`: `sent - recv` is read as the channel's LIVE
/// OCCUPANCY, and a folded event HAS left the channel, so it must be counted as received. This is a
/// separate term describing what the consumer then did with it — and a nonzero reading is the
/// operator's answer to "did the render core fall behind the pad": it is the count of reports the
/// arrow was handed all at once instead of walking.
#[cfg(target_arch = "x86_64")]
static GUI_FOLD_X86: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRCH — take one event OFF `GUI_CHANNEL_X86` without parking, charge the depth ledger, and show it
/// to the `usbdebug` witness. The single non-blocking choke point, so `GUI_RECV_X86` can never
/// disagree with the real receive count and no path can pull an event past the instrument.
#[cfg(target_arch = "x86_64")]
fn gui_try_recv_x86() -> Option<unaos_kernel::pal::Event> {
    let ev = GUI_CHANNEL_X86.try_recv()?;
    GUI_RECV_X86.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    #[cfg(all(feature = "usbdebug", feature = "wc"))]
    usbdebug_event_print(ev);
    Some(ev)
}

/// PTRCH — the blocking twin of [`gui_try_recv_x86`]: park until an event arrives, then charge the
/// same ledger and show it to the same witness.
#[cfg(target_arch = "x86_64")]
fn gui_recv_blocking_x86() -> unaos_kernel::pal::Event {
    unaos_kernel::video::lag::render_idle(); let ev = GUI_CHANNEL_X86.recv(); // INPUTSTALL M1 (B375): the render task parks — its handler interval ends here, the park is not a stall (same-line fold).
    GUI_RECV_X86.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    #[cfg(all(feature = "usbdebug", feature = "wc"))]
    usbdebug_event_print(ev);
    ev
}

/// One-shot guard: log "RX interrupt live" exactly once, from the input task (never the ISR).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static RX_LOGGED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// PIUSB-24: ms() timestamp of the last `[usb24]` pointer witness line, to rate-limit it to ~4 Hz
/// (a moving mouse emits reports far faster than serial should mirror). 0 = never logged.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static PIUSB24_LAST_LOG_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PIUSB-26: ms() timestamp of the last `[usb26]` pump idle-cost witness, to rate-limit it to once
/// every ~5 s (the pump runs ~250×/s — no point mirroring every pass). 0 = never logged.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static PIUSB26_LAST_LOG_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// UVUG-5: ms() timestamp of the last `[el0in]` router-delivery witness. The metal `no interactive takeover`
/// question (P47) is un-reproducible in QEMU (no HID), so this line PROVES on the next sitting whether real
/// HID edges actually reached the active user app's input ring — `route_input_to_active_el0` returning >0 is
/// the router delivering keys/mouse the user app's SYS_INPUT_POLL then drains. Rate-limited to ~2 Hz so a
/// held key or a moving mouse never floods serial. 0 = never logged.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static EL0IN_LAST_LOG_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

// UVUG-5 / typematic — host-side key repeat. A USB HID boot keyboard under SET_IDLE(0) (which we arm, so a
// held key sends ONE press report and NO further reports until release — the GAME-MODE held-state contract
// depends on it) never auto-repeats. So a held key produced exactly one `Event::Key` everywhere in the stack:
// the shell line editor advanced one char and stopped, and Peter noticed the dead repeat at the bench. Key
// repeat is therefore the HOST's job. We synthesise it in the USB pump (the one periodic seam that already
// runs ~250×/s and owns `EVENT_QUEUE`): track the most-recently-pressed key from the Key/KeyUp EDGES the HID
// decode already emits, and once it has been held past an initial delay, push a fresh `Event::Key` into
// `pal::EVENT_QUEUE` at the pump's repeat rate. Injecting into EVENT_QUEUE means the repeat rides the SAME
// routing every real key takes — the shell path (GUI_CHANNEL), a kernel full-screen app's own pump_and_poll
// drain, AND a user app's per-process ring — with no per-path code. Newest key wins (standard typematic);
// releasing the repeating key stops it; a different key's release is ignored. QEMU raspi4b delivers no HID, so
// no key is ever held and no repeat is ever synthesised — the deterministic auto paths stay byte-identical.
//
// UVUG-6 moved the tracker STATE and logic into `pal` (the kernel lib) and re-rooted its observation at the
// HID REPORT level: `drivers::xhci` calls `pal::typematic_note_report` before any EVENT_QUEUE push, and this
// pump calls `pal::typematic_tick`. See `pal.rs` for the root-cause writeup (a `KeyUp` dropped by the full
// 64-slot ring used to strand a held key forever) and the three-layer disarm + backpressure guard that fix it.
// The former drain-fed `typematic_observe` is gone — observing the queue drain was the hole.

/// PIUSB-28: latched once the first Pi pump pass has armed the FAT mount trigger, so the
/// `:: usb28: mount-trigger armed (pi pump path) ::` witness prints exactly once per boot. This
/// makes the wiring itself visible on serial — proving the mount edge is now polled from a path that
/// actually runs on Pi baremetal+fb (`usb_pump`/`input_service` poll-fallback), unlike the dead
/// main/GUI loop where PIUSB-27's original call sites live.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static PIUSB28_ARMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// GUI-CLICK-1: previous pointer-button bitmask, so the render task acts on PRESS edges only (a new
/// bit going 0→1) and ignores the matching release. A raw HID button report carries the full set of
/// currently-held buttons, so without edge detection a press+release would dispatch twice (or a held
/// drag would re-fire every report). 0 = no button held.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static CLICK1_PREV_MASK: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// GUI-CLICK-1: ms() timestamp of the last `[click1]` witness line, to rate-limit it to ~10 Hz. A
/// press edge is rare compared to motion, but a chattering switch or a fast double-click should not
/// flood serial; genuine distinct clicks are far enough apart to survive the throttle. 0 = never.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static CLICK1_LAST_LOG_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// GUI-CLICK-2: true while a full-screen app owns the screen — set around `dispatch_command` in
/// `handle_key`. While true, `pump_usb_into_gui` STOPS forwarding pointer/key events into
/// GUI_CHANNEL and leaves them in `pal::EVENT_QUEUE` for the app's own `pump_and_poll` drain (vug,
/// pulse, …). This both delivers input (incl. the exit click) to the app AND stops the pump from
/// saturating the 64-slot GUI_CHANNEL while render_service is blocked inside the app — the P-metal
/// fps-decay-under-vug mechanism. Ungated (shared `handle_key` sets it on every arch); only the Pi
/// pump reads it. `[click1]` stays the no-app fallback dispatch.
static SCREEN_APP_ACTIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// GUI-CLICK-2 (depth witness): running count of events forwarded INTO GUI_CHANNEL and RECEIVED out
/// of it. `sent - recv` is the live channel queue-depth (the coordinator's saturation suspect). Both
/// send and recv sites live in this file's aarch64+baremetal service tasks, so the pair is exact
/// without touching the `Channel` type in sched.rs (another lane). Printed by the `[click2] depth`
/// line every ~5 s, always (so the degradation curve is on serial regardless of app-active state).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static GUI_SENT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static GUI_RECV: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// GUI-CLICK-2: `[click2] depth` is rate-limited by a PASS COUNTER, not wall-clock: the pump runs
/// from the raspi4b poll-nap fallback where `arch::ms()` is stuck at 0 (Group-1 timer not live), so
/// an ms() rate-limit never holds there and floods serial. A pass counter is monotonic regardless of
/// timer state — one line every `CLICK2_DEPTH_EVERY` passes (~5 s at the metal ~250 Hz pump cadence).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static CLICK2_DEPTH_PASSES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const CLICK2_DEPTH_EVERY: u64 = 1250;
/// GUI-CLICK-2: ms() of the last `[click2] input left for app` witness (rate-limit ~5 s so a held/
/// chattering click during an app does not flood serial). Edge-triggered on a real press, which only
/// occurs on metal (QEMU raspi4b has no USB HID) where ms() advances — so ms gating is safe here.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static CLICK2_LEFT_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// GUI-CLICK-2: forward one event into GUI_CHANNEL and bump the sent counter (depth accounting). The
/// single choke point for every producer in this file, so `GUI_SENT` can never drift from real sends.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn gui_send(ev: unaos_kernel::pal::Event) {
    GUI_SENT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    GUI_CHANNEL.send(ev);
}

/// USBDBG-INVERT — the one line that names the regime on the wire, printed at the x86 GUI takeover.
///
/// THE CLAIM IT MAKES. This build carries `usbdebug` AND `wc`, and it did NOT stop in the terminal
/// bring-up loop: it is handing the panel to the ordinary desktop with the debug instruments riding
/// inside it. That is the whole content of the inversion, so it is one literal line, emitted from the
/// same seam that records `gui:handoff` — the last moment before `fbcon::detach` — and therefore
/// visible on the panel of a serial-less metal card as well as in a headless capture. It is the
/// SPIRIT of the retired `USBDBG-CURSOR: ... ARMED` / `USBDBG-ROUTE: ... ARMED` witnesses, which
/// existed to prove from the wire that a debug card had a working pointer and working clicks: those
/// two facts are no longer this build's to prove, because on the inverted path they are the desktop's
/// own (`x86_render_service` moves the sprite and `wc_route_event` routes the click for every x86
/// build alike). What IS this build's to prove is that it reached that desktop at all.
///
/// Latched, so a boot that somehow crossed the seam twice still prints once, and cheap: one relaxed
/// swap on the single takeover pass.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
fn usbdebug_invert_witness() {
    static PRINTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !PRINTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        serial_println!(
            ":: USBDBG-INVERT: debug instruments riding the real desktop == witness ::"
        );
    }
}

/// USBDBG-INVERT — the `USB-DEBUG:` event view, relocated from the terminal loop onto the drains the
/// real desktop actually runs (`x86_render_service`, and the inline BSP GUI loop taken when fewer
/// than two APs came online).
///
/// PRINT **AND** ROUTE, IN THAT ORDER, KEYED ON THE RAW REPORT. The old loop printed instead of
/// routing, which is the defect Peter's ruling names; here the call sits ahead of `wc_route_event` and
/// consumes nothing, so the event goes on to be routed exactly as it is on a build without the knob.
/// Keying on the RAW report rather than the routed outcome is what keeps the instrument HONEST: a
/// report consumed into a focused ring-3 window's ring comes back `Event::Unknown`, so a routed-keyed
/// print would fall silent for precisely the input that is working — the operator would read "no
/// events" off a card whose events are being delivered. Raw is what the hardware sent, which is the
/// question a bring-up card is asked.
///
/// `Event::Button` is printed here and was NOT printed by the loop this replaces — the loop's `match`
/// dropped presses into `_ => {}`, which is the hole USBDBG-ROUTE was chasing on boot 5. A card whose
/// clicks are the thing under investigation should say so on the wire.
///
/// The KEY / MOUSE line formats are carried over verbatim, so every eye and every `awk` that reads a
/// diagnosis capture keeps working across the inversion.
///
/// ### PTRWIT — **the pointer witness had become the biggest thing on the wire, and it was starving
/// the pointer it was watching.**
///
/// Measured, boot 10 of `rmbp2-boot8` (the `UNAOS_USBDEBUG=1` desktop Peter flies): `USB-DEBUG: MOUSE
/// relative …` appeared 2456 times for **121,164 bytes — 20.8 % of the entire boot's serial output,
/// the single largest producer in the capture, ahead of `[wc-h] rollup` at 98 kB.** Mean line length
/// with the `logts` prefix and the newline: **49.33 bytes**, i.e. **4.28 ms of 115200-baud line time
/// per pointer report**. The pad's own cadence in that same slice is 8 ms flat (p50 gap = 8 ms), so
/// **over half of every pointer interval was spent printing the pointer** — and the witness therefore
/// could not keep up with the thing it existed to witness: 6.2 kB/s of pointer text against an 11.5
/// kB/s wire, before a single other subsystem printed anything.
///
/// That is not an instrument observing a system, it is an instrument loading it. The standing ruling
/// is that a diagnosis card runs the REAL desktop, which makes the witness's cost part of the
/// desktop's behaviour — so the cost has to come down without the diagnosis going away.
///
/// ### What replaces it, and what it still answers
///  * **The first [`USBDBG_PTR_VERBATIM`] relative reports of the boot print in the OLD FORMAT, byte
///    for byte.** That is the bring-up question — "did a real report arrive, and what did it say" —
///    and it is asked once per boot, not 125 times a second. Every `awk` written against
///    `USB-DEBUG: MOUSE relative dx=` keeps matching.
///  * **After that, motion FOLDS into a rollup** emitted at most every [`USBDBG_PTR_ROLLUP_MS`], and
///    flushed immediately ahead of any non-motion event so the wire stays chronological: a drag reads
///    `MOUSE rel n=… ` then `BUTTON mask=0x00` in that order, which is what makes a gesture legible.
///    The rollup carries the two facts the steady state is actually read for — **how many reports
///    arrived and over what span** (i.e. the cadence, which is where a dead zone shows up) — plus the
///    summed travel, which is exactly what the queue would have folded anyway (`pal`'s PTRDEAD).
///  * `Event::Timer` — the input service's 250 ms pulse — lands in the `_` arm and flushes, so the
///    LAST rollup of a gesture reaches the wire promptly instead of waiting for the next motion. The
///    pulse rate and the rollup rate are the same 250 ms by construction, not by coincidence.
///
/// KEY, BUTTON and absolute-motion lines are untouched and stay per-event: they are human-rate
/// (a keystroke, a click, a QEMU tablet report), they are never the amplifier, and they are the lines
/// a bring-up card is read for.
///
/// **The arithmetic.** 49.33 bytes/report -> one 64-byte rollup per 250 ms, i.e. 2.05 bytes/report at
/// the pad's 125 Hz: **4.28 ms -> 0.18 ms of line time per report, a 24x reduction**, and the pointer
/// path's steady-state share of the wire drops from 54 % of the report interval to 2.2 %.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
fn usbdebug_event_print(raw: unaos_kernel::pal::Event) {
    use core::sync::atomic::Ordering::Relaxed;
    match raw {
        unaos_kernel::pal::Event::Key(c) => {
            usbdebug_ptr_rollup_flush();
            let ch = c as char;
            let hide = unaos_kernel::pwwire::withhold_fresh(); /* CONSOLEFIX M3 (B365): the login screen, an adduser prompt, or a console line in its secret part (`holocron init `) */ if hide { serial_println!("USB-DEBUG: KEY withheld (LOGIN13: a password prompt or the login screen holds the keyboard; a typed secret is never printed)"); } else { serial_println!("USB-DEBUG: KEY class={}", unaos_kernel::pwwire::key_class(c)); let _ = ch; /* CONSOLEFIX M3: no key value on the wire */ } // LOGIN13 M2/M3 — `usbdebug` (on every flight image) printed every typed byte, the login screen's password included, which broke `video/login.rs`'s "NO TYPED BYTE REACHES THE WIRE". ⚠ LINE-NEUTRAL fold.
        }
        unaos_kernel::pal::Event::Mouse { x, y } => {
            // The bounded verbatim prologue: the old line, unchanged, for the first reports of the
            // boot. `fetch_add` on a saturating compare rather than a swap so the two mutually
            // exclusive drains (the render service and the inline BSP loop) share one budget.
            if PTR_VERBATIM_SEEN.load(Relaxed) < USBDBG_PTR_VERBATIM {
                PTR_VERBATIM_SEEN.fetch_add(1, Relaxed);
                serial_println!("USB-DEBUG: MOUSE relative dx={} dy={}", x, y);
                return;
            }
            let now = unaos_kernel::arch::ms();
            if PTR_ROLL_N.fetch_add(1, Relaxed) == 0 {
                PTR_ROLL_FIRST_MS.store(now, Relaxed);
            }
            PTR_ROLL_DX.fetch_add(x as i64, Relaxed);
            PTR_ROLL_DY.fetch_add(y as i64, Relaxed);
            if now.wrapping_sub(PTR_ROLL_FIRST_MS.load(Relaxed)) >= USBDBG_PTR_ROLLUP_MS {
                usbdebug_ptr_rollup_flush();
            }
        }
        unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
            usbdebug_ptr_rollup_flush();
            serial_println!("USB-DEBUG: MOUSE absolute x={} y={}", x, y);
        }
        unaos_kernel::pal::Event::Button(mask) => {
            usbdebug_ptr_rollup_flush();
            serial_println!("USB-DEBUG: BUTTON mask={:#04x}", mask);
        }
        // `Event::None` is the inline BSP drain's END-OF-QUEUE SENTINEL, not an event — `pal.poll_event()`
        // hands it back once per frame with nothing behind it. It must NOT flush: on that drain a
        // flush-on-None would fire once per FRAME, turning a 250 ms rollup into a 60 Hz one and giving
        // back most of what PTRWIT just saved. It is also the one variant here that is not a report.
        unaos_kernel::pal::Event::None => {}
        // Timer (the 250 ms pulse), KeyUp, Unknown — real reports with nothing of their own to print,
        // and the seam that gets the tail of a gesture onto the wire while the hand is still.
        _ => usbdebug_ptr_rollup_flush(),
    }
}

/// PTRWIT — relative motion reports printed VERBATIM, in the pre-rollup format, before the fold
/// starts. One per report is affordable exactly once per boot; it is the steady state that is not.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
const USBDBG_PTR_VERBATIM: u32 = 16;

/// PTRWIT — the rollup's minimum spacing. 250 ms, which is [`X86_GUI_PULSE_MS`]: the input service
/// already posts an `Event::Timer` at that cadence and that Timer flushes this rollup, so a second,
/// different period here would only ever produce a ragged line rate.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
const USBDBG_PTR_ROLLUP_MS: u64 = X86_GUI_PULSE_MS;

/// PTRWIT — reports the verbatim prologue has spent (see [`USBDBG_PTR_VERBATIM`]).
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
static PTR_VERBATIM_SEEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// PTRWIT — relative reports folded into the pending rollup. 0 = nothing pending, and the flush is
/// a single relaxed load on every event that is not motion.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
static PTR_ROLL_N: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// PTRWIT — summed dx / dy of the pending rollup. `i64` because the sum is unbounded in principle and
/// a wrapped total would read as travel in the wrong direction.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
static PTR_ROLL_DX: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
static PTR_ROLL_DY: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);
/// PTRWIT — `ms()` of the FIRST report folded into the pending rollup, so the line's `span=` is the
/// real interval those reports arrived over and `n/span` is the pad's measured cadence.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
static PTR_ROLL_FIRST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRWIT — emit the pending relative-motion rollup, if there is one, and reset it.
///
/// Idempotent and free when nothing is pending (one relaxed load), which is what lets it be called
/// unconditionally from every non-motion arm — the ordering guarantee ("the rollup is always on the
/// wire AHEAD of the edge that ended it") is worth more than the branch it costs.
#[cfg(all(target_arch = "x86_64", feature = "usbdebug", feature = "wc"))]
fn usbdebug_ptr_rollup_flush() {
    use core::sync::atomic::Ordering::Relaxed;
    let n = PTR_ROLL_N.swap(0, Relaxed);
    if n == 0 {
        return;
    }
    let dx = PTR_ROLL_DX.swap(0, Relaxed);
    let dy = PTR_ROLL_DY.swap(0, Relaxed);
    let span = unaos_kernel::arch::ms().wrapping_sub(PTR_ROLL_FIRST_MS.load(Relaxed));
    serial_println!(
        "USB-DEBUG: MOUSE rel n={} dx={} dy={} span={}ms",
        n, dx, dy, span
    );
}

/// SERIAL-FOCUS — at most ONE wake token from the serial console is outstanding in `GUI_CHANNEL` at
/// any instant. Set when `serial_to_shell` posts one, cleared by the render task's drain.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static SERIAL_WAKE_PENDING: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// SERIAL-FOCUS — how much of the 64-slot `GUI_CHANNEL` must be free before the serial console is
/// allowed to post its wake token. 16 slots of headroom against a producer set of exactly three
/// (`usb_pump`'s forward, `status-tick`'s 1 Hz pulse, and this one token) makes the `send` below
/// non-blocking by measurement rather than by hope — and when the headroom is not there the token is
/// simply not sent, which costs latency and never a wait.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const SERIAL_WAKE_HEADROOM: u64 = 16;

/// SERIAL-FOCUS — **THE PRODUCER SIDE OF THE SOURCE SPLIT.** One byte off the PL011, on its way to
/// the shell and to nowhere else.
///
/// This replaces `gui_send(Event::Key(byte))`, which was the whole blocker (see the module header on
/// `arch::aarch64::serial::shell_inbox` for the two-part failure it produced). The byte goes into
/// the shell's own bounded inbox, which is not focus-routed and has no blocking edge; `GUI_CHANNEL`
/// now carries no serial PAYLOAD at all, only — at most, and only when it provably cannot block — a
/// single coalesced WAKE token to unpark the render task from `recv`.
///
/// THE THREE REASONS A TOKEN IS WITHHELD, and why each one is safe rather than a dropped keystroke:
///
///   * ALREADY PENDING. A token is in flight; the drain it will trigger takes the whole ring, not
///     one byte. This is what makes a storm cost the channel ONE slot no matter how many bytes
///     arrive — the property the brief asks for, and the reason a serial storm cannot jam the GUI
///     channel: the storm never travels on that channel.
///   * `SCREEN_APP_ACTIVE`. The render task is parked inside `dispatch_command` and cannot `recv` at
///     all; a token would sit in the channel unread. The drain in `render_service` is placed AFTER
///     the `match`, so the pass that returns from `dispatch_command` drains the backlog before it
///     parks again — delivery is immediate on the app's exit without any token.
///   * NO HEADROOM. The channel is fuller than `SERIAL_WAKE_HEADROOM` allows. A `send` here is the
///     only blocking call on this path and this is the check that refuses it. The bytes wait; the
///     next event of any kind (a pointer report, a USB key, the ~1 Hz strip `Timer`) runs the drain.
///
/// In every withheld case the bytes are already SAFE in the ring, in order, and the flag is left
/// false so the next byte re-tries the wake. Nothing is lost by withholding; only latency is spent.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn serial_to_shell(byte: u8) {
    use core::sync::atomic::Ordering;
    if !unaos_kernel::arch::serial::shell_inbox::offer(byte) {
        return; // ring full — dropped and counted; the `[serfocus]` census says so on the wire
    }
    if SCREEN_APP_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let depth = GUI_SENT
        .load(Ordering::Relaxed)
        .wrapping_sub(GUI_RECV.load(Ordering::Relaxed));
    if depth + SERIAL_WAKE_HEADROOM >= GUI_CHANNEL_CAP {
        return;
    }
    if !SERIAL_WAKE_PENDING.swap(true, Ordering::AcqRel) {
        // `Event::Timer` deliberately, rather than a new variant: the render task already handles it
        // as "recompose the strip if its content changed", `ui_status::tick` paces that to 1 Hz
        // internally so a burst costs nothing, and the shared `pal::Event` enum — which every arch
        // and both routers read — gains not one line for this arc.
        gui_send(unaos_kernel::pal::Event::Timer);
    }
}

// =================================================================================================
// INWEDGE — the input core must never leave the panel lock held across a dispatch
// =================================================================================================
//
// THE WEDGE THIS CLOSES (dsktp boot 8, `pi4-pi1-b1/ttyACM0.log`). Core 3 — the INPUT core, host to
// `input`, `usb-pump`, `rx-backstop` and `status-tick` — stopped dead with `[spin1] cpu=3
// task=99:input ... sched phase=6 passes=2860` and EVERY counter byte-identical across 21 prints
// spanning 14.8 s to 465.3 s: `passes` frozen, `disp busy/idle` frozen, and `irq total=3081
// last=30` frozen. INTID 30 is the generic-timer PPI: the last thing that core did was take a timer
// interrupt, and it never left it. A frozen IRQ total is the masked-spin signature SPIN-7/SPIN-8
// established, and phase 6 (`SPIN8_TASK`) says the core was inside a task, not inside its own
// scheduler loop. The three already-witnessed masked spins all read CLEAN on that capture
// (`sem_stalls=0`, `futex_stalls=0`, no `[wedge4] preempt-in-section` line), so the spin was on a
// raw `unaos_kernel::sync::Mutex` that none of WEDGE-4/5/6 watches.
//
// THE INTERLEAVING, on ONE core:
//
//   1. `usb-pump` (input core, PRIO_SERVICE) takes a HID pointer report into
//      `route_input_to_active_el0` and runs the FOCUS-VIS cursor keep-alive, which reads panel
//      geometry out of `video::WRITER` and then repaints the sprite through `video::cursor`. Both
//      acquire `WRITER`, and — this is the defect — they acquired it BLOCKING and with interrupts
//      ENABLED, from a preemptible kernel task.
//   2. The quantum tick lands inside that section. `timer_preempt` marks the task READY and switches
//      to the scheduler, which requeues it. The task is now off-CPU **still holding `WRITER`**.
//   3. The core dispatches its band peer, `input`.
//   4. The NEXT timer tick lands with `input` current. `timer_preempt` calls `load_witness_tick`,
//      whose emit is a `serial_println!` — and that print's panel mirror takes `WRITER` with a
//      BLOCKING acquire, from inside the IRQ vector, IRQ-masked.
//      LOCKFIX — NAMING THE ACQUIRE CORRECTLY. The original text credited this to `video::fbcon::_print`.
//      It is not: `fbcon::_print` takes `FBCON.try_lock` (`video/fbcon.rs`) and `serial::_print` takes
//      `SERIAL_PORT.try_lock` — neither can block. The blocking `WRITER.lock()` on the print path is in
//      `wm::composite` (`video/wm.rs`), reached via `route_present_rows` → `wm::present` when the panel
//      console owns the glass, i.e. on `desktop_firmware`/`wc` builds. The mechanism, the interleaving and the fix
//      are unchanged — only the callee's name was wrong, and a wrong name sends the next reader to a
//      file that is already safe. `docs/dev/OS/…/scheduler.md` §INWEDGE carries the same correction.
//   5. The acquire never returns. The core is masked, so the holder it displaced can never be
//      redispatched to release the lock, and `SCHED[3].current` still names the interrupted task —
//      `99:input`. Every task pinned to that core dies with it: `usb-pump` emitted `[usb26]`
//      exactly ONCE in the whole boot (it is rate-limited to 5 s), `rx-backstop` froze at
//      `bs_phase=1 bs_loops=2`, and no `[wheel1]`, `[usb24]`, `[el0in]` or `[cursor] armed` line
//      ever appeared. That is the whole input subsystem, ~15 s into the boot.
//
// THE RULE, stated once: **the input router may not hold a raw panel lock across a dispatch, and may
// not block on one.** Every other raw-spinlock section on this arch already obeys it — `sched::rq`
// masks, `Semaphore`/`FutexBucket` mask, `shell_inbox` masks, the global allocator masks. The input
// router was the exception, and it is the one task set that shares a core with the kernel's only
// IRQ-context printer.
//
// The two hint readers below therefore acquire MASKED (so the section cannot be preempted) and
// NON-BLOCKING (so the router can never itself be the spinner). A refused read yields 0, which is the
// clamp-to-(0,0) degradation the FOCUS-VIS doc already sanctions for an unset framebuffer, and it is
// COUNTED — see `inwedge_note_refused`: a nonzero `[inwedge]` census on the wire is the boot-8 window
// being entered and SURVIVED, which is the recurrence witness this arc owes.

/// INWEDGE — `(read, refused)`.
///
/// LOCKFIX — the counters and the acquisition itself now live in `video` (`panel_census` /
/// `panel_info_nonblocking`), because the router is not the only input-path caller of them:
/// `quarry::live::wheel_route` and `syscall::click_pointer_pos` read the same geometry on the same
/// preemptible band and were still taking `WRITER` blocking. One door, one census, one rule. These
/// two functions stay so the witness and the selftest below read as they always have.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn inwedge_census() -> (u32, u32) {
    unaos_kernel::video::panel_census()
}

/// INWEDGE — the ONE panel-lock acquisition the input path makes: masked, non-blocking, counted.
/// Returns `None` when the lock is held elsewhere (or the framebuffer is unset); the callers clamp.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn inwedge_panel_info() -> Option<unaos_boot_info::FrameBufferInfo> {
    unaos_kernel::video::panel_info_nonblocking()
}

/// FOCUS-VIS — panel dimensions for the router's cursor keep-alive, read straight from the scan-out
/// framebuffer. The router has no `TargetPal` (that lives in the render task), and `pal::cursor` needs
/// bounds to clamp the hot spot against; `video::WRITER` is the same surface the sprite is drawn into,
/// so the two can never disagree. Zero while the framebuffer is unset, which clamps to (0,0) — harmless,
/// and unreachable in practice since a pointer report implies a booted display.
///
/// INWEDGE — and zero, now, also when the lock is CONTENDED. See the block above for why blocking here
/// is the wedge and refusing is not.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn pal_width_hint() -> i32 {
    inwedge_panel_info().map(|i| i.width as i32).unwrap_or(0)
}

/// FOCUS-VIS — see [`pal_width_hint`].
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn pal_height_hint() -> i32 {
    inwedge_panel_info().map(|i| i.height as i32).unwrap_or(0)
}

/// EL0IN-FOCUS: true only while `input_router_selftest` is inside `route_input_to_active_el0`. That test
/// pushes SYNTHETIC pointer events through the real router, and on a QEMU gate with no HID they would
/// otherwise be the first "pointer report" of the boot — arming the system cursor, painting a sprite and
/// printing `[cursor] armed` on a panel that has no pointer. The router's cursor keep-alive skips its work
/// while this is set, which is the narrowest possible form of the guard: every REAL report (there can be
/// none while the BSP is inside the selftest — the HID pump task is not spawned yet) moves the cursor.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static ROUTER_SELFTEST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// INPUT-WIRE (ELF-5 router fold): drain every pending pal event into the ACTIVE user program's per-process
/// input ring via the `user_input_enqueue` seam. The single choke point for router->ring delivery — called by
/// `pump_usb_into_gui` when a user app holds input focus, and exercised directly by `input_router_selftest`.
/// Returns the count actually queued (a deliverable event on a non-full ring); Timer/None/Unknown and a full
/// ring are dropped by the seam (returns `false`). Never forwards into GUI_CHANNEL — that is the whole point.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn route_input_to_active_el0() -> usize {
    let mut routed = 0usize;
    while let Some(ev) = unaos_kernel::pal::next_event() {
        // UVUG-6: no drain-fed typematic observe here — the tracker is fed at the HID report level
        // (drivers::xhci -> pal::typematic_note_report), which a dropped queue event cannot defeat.
        //
        // FOCUS-VIS — the SYSTEM CURSOR IS SYSTEM-WIDE, so it must survive this branch. Everything
        // below routes the event onward to the focused app's ring and returns; the shell loop's
        // `Mouse`/`MouseAbsolute` arms — the ONLY code that moved the shared pointer state and repainted
        // `video::cursor` — are not reached at all while an app holds focus. The sprite therefore froze
        // where it was and auto-hid 1.5 s later, and no amount of mouse movement brought it back: the
        // reports were all going to the app. That is a system cursor disappearing because of who owns
        // the KEYBOARD, which is not a relationship that should exist.
        //
        // Delivery is unchanged — the event still goes to the app, which is what focus means; this only
        // keeps the kernel's own pointer state and its top-most sprite current alongside it.
        //
        // EL0IN-FOCUS — WHY THIS GATE IS NO LONGER `has_reported()`. FOCUS-VIS gated the keep-alive on
        // `pal::cursor::has_reported()` to keep the boot-time `input_router_selftest` — which drives this
        // exact function with a SYNTHETIC `Event::Mouse` against a fake focus — from arming a cursor and
        // printing `[cursor] armed` on a QEMU gate that has no pointer at all. The stated premise was that
        // "a machine with a real pointer has always armed it through the shell loop first (focus is the
        // shell at boot)". That premise is false whenever a user app takes focus BEFORE the first pointer
        // report of the boot — `run`/`bg` a windowed app, then touch the mouse — which is the ordinary
        // desktop bring-up. In that state `has_reported()` is still false, so this block is skipped; the shell arms (`render_service`'s `Mouse` arm, the only OTHER `move_rel` caller on this arch) are unreachable because `pump_usb_into_gui` took the `user_input_active() != 0` branch; and nothing else in the kernel can ever set the latch. So the predicate could only become true through a
        // path the predicate itself had disabled: the pointer stayed dead — no motion, no sprite — until
        // the operator TAB'd focus back to the shell, at which point the shell drain armed it and the
        // cursor came alive for the rest of the boot (P67v2, bench).
        //
        // The gate is therefore scoped to the thing it was actually protecting: the selftest's own call.
        // `ROUTER_SELFTEST` is true only for the few instructions that test spends inside this function,
        // so its synthetic events still arm nothing and the QEMU gate output is unchanged — while a REAL
        // pointer report moves the system cursor from the first report of the boot, whoever holds focus.
        if !ROUTER_SELFTEST.load(core::sync::atomic::Ordering::Relaxed) {
            // INWEDGE — THE SECTION, and the whole of it. `video::cursor::repaint` takes `WRITER`
            // itself (`refresh_locked`'s flush), so making only the two geometry reads safe would
            // leave the wider hold — the sprite restore+draw — still preemptible on the input core,
            // i.e. would leave the wedge exactly where boot 8 found it. Masking the section is what
            // makes the rule true rather than nearly true: the input router now cannot be switched
            // away from while it holds a panel lock, so no later masked acquirer on this core can
            // ever spin on one it cannot get released. This is the same discipline `sched::rq`,
            // `Semaphore`, `shell_inbox` and the global allocator already keep; the router was the
            // exception. The masked span is bounded and small — two `info()` reads and one 16x16
            // sprite restore+draw with its cache clean — and it runs at most once per HID report on a
            // ~250 Hz pump, which is why paying it here is cheaper than any lock-ordering scheme.
            //
            // LOCKFIX — AND THE SPAN NOW HOLDS TO THE RULE IT STATES. Masking the section made the
            // router unpreemptible; it did NOT, on its own, make the section safe to run masked, and
            // two things inside it were still forbidden there. (1) `repaint`'s WRITER takes were
            // BLOCKING acquires — a masked core spinning on a lock a preempted holder owns is the
            // boot-8 death with the roles reversed, i.e. the mask converted a recoverable stall into
            // an unrecoverable wedge, on every `desktop_firmware` boot. Those takes now go through
            // `video::panel_snapshot`, which blocks only when interrupts are enabled. (2) `repaint`
            // printed two witness lines and marked compositor damage from in here; `serial_println!`
            // on a `desktop_firmware` build mirrors to the panel through `wm::present` → `composite`, whose
            // `WRITER.lock()` is blocking, and `repair` takes the window TABLE lock. Both are now
            // handed back as a `RepaintTail` and run BELOW, with interrupts restored. What remains
            // inside the mask is pixels and atomics — no blocking lock, no printing.
            let tail = cursormove_span(|| match ev { // PREEMPTOFFARMCURSORMOVE (zenbook-ledger Z85): the span is preempt-off with PSTATE.I as the caller had it (`cursormove_span`, file tail), was `without_interrupts`. LINE-NEUTRAL
                unaos_kernel::pal::Event::Mouse { x, y } if x != 0 || y != 0 => {
                    unaos_kernel::pal::cursor::move_rel(
                        x,
                        y,
                        pal_width_hint(),
                        pal_height_hint(),
                    );
                    unaos_kernel::video::cursor::repaint_deferred()
                }
                unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                    unaos_kernel::pal::cursor::set_abs(x, y, pal_width_hint(), pal_height_hint());
                    unaos_kernel::video::cursor::repaint_deferred()
                }
                _ => unaos_kernel::video::cursor::RepaintTail::default(),
            });
            tail.finish(); // LOCKFIX — damage + witness lines, UNMASKED. A no-op for the `_` arm.
        }
        #[cfg(feature = "desktop_firmware")] unaos_kernel::video::capture::feed(ev); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::wm::drag_route_tail(ev); // DROPTYPES (B477): the capture (a drag, a slider) is fed first, motion and release. DRAG-PI M3 — STEER a live title-bar grab from the FOCUSED-APP drain, after the cursor keep-alive above has applied this report and before the event is routed onward. This is the path a grab actually takes: the chrome arm focuses the dragged window's own owner, so every subsequent pointer report arrives here and is PACKED into that app's ring — the shell drain never sees it. Keyed on the raw event inside `drag_route_tail`, so a non-pointer event and an idle boot both cost one match and one atomic load. Delivery is unchanged: the app still receives the report, exactly as it does today.
        let queued = unaos_kernel::arch::aarch64::syscall::user_input_enqueue(ev);
        // WHEEL — account the wheel's fate at the ONE seam that knows it. `user_input_enqueue`
        // collapses "no EL0 target", "not deliverable" and "ring full" into a single `false`, and for
        // a `Wheel` the middle case is impossible (`pack_input` always packs it) — so a `false` here
        // means the delta was decoded correctly and had nowhere to land. That is precisely the case
        // the `[wheel1]` census exists to separate from "the byte was never decoded", because on a
        // machine where nothing scrolls the two are indistinguishable from the outside.
        if let unaos_kernel::pal::Event::Wheel(_) = ev {
            if queued {
                unaos_kernel::pal::wheel_note_routed();
            } else {
                unaos_kernel::pal::wheel_note_no_focus();
            }
        }
        if queued {
            routed += 1;
        }
    }
    // UVUG-5: prove router->ring delivery on metal. The `no interactive takeover` P47 symptom left it open
    // whether HID edges reached the user ring at all (QEMU can't test the HID edge). A rate-limited `[el0in]`
    // line here fires the instant the router hands the active user app real input, so the next sitting reads
    // delivery directly instead of inferring it. Silent when nothing routed (the common empty-pass case).
    if routed > 0 {
        use core::sync::atomic::Ordering;
        let now = unaos_kernel::arch::ms();
        let last = EL0IN_LAST_LOG_MS.load(Ordering::Relaxed);
        if now.wrapping_sub(last) >= 500 || last == 0 {
            EL0IN_LAST_LOG_MS.store(now.max(1), Ordering::Relaxed);
            serial_println!("[el0in] routed {} event(s) to active EL0 ring", routed);
        }
    }
    routed
}

/// INPUT-WIRE QEMU witness: prove the ROUTER path (EVENT_QUEUE -> the active-focus user ring) that the ELF-5
/// in-RAM `input_launcher` test cannot — it injects straight into `user_input_enqueue`, bypassing the router.
/// This runs the REAL router drain (`route_input_to_active_el0`, the exact code `pump_usb_into_gui` calls)
/// against a FAKE active focus and asserts: (1) a Key and a Mouse event pushed into EVENT_QUEUE are routed
/// to the focused ring (routed == 2), (2) a non-deliverable Timer is dropped (not routed), and (3) GUI_CHANNEL
/// is BYPASSED (GUI_SENT unchanged — the events did NOT leak into the render channel). The ring -> user drain
/// half is proven by the ELF-5 `:: EL0: input test … ::` witness; together they cover the full HID->user path.
/// HONEST QEMU NOTE: the real HID *edge* (a USB keypress landing in EVENT_QUEUE) is metal-only — QEMU raspi4b
/// delivers no HID — so this drives the router with a synthetically pushed event.
///
/// INROUTE — WHERE THIS RUNS, AND WHY IT MOVED. Called ONCE on the BSP from the `start_aps` block, BEFORE the
/// secondaries are started. That placement is load-bearing, not cosmetic.
///
/// The test borrows the two pieces of GLOBAL input state — `USER_INPUT_ACTIVE` (it fakes focus onto ASID 1)
/// and `pal::EVENT_QUEUE` (it pushes synthetic events and expects to be the one who drains them) — and then
/// COUNTS deliveries. Any concurrent owner of either one makes the count wrong. Its old home was next to the
/// input/render task spawn, under a comment claiming "EVENT_QUEUE is empty and no user slot is live". That was
/// simply untrue by then: the M6b..U7 fixture cascade is spawned far earlier and is running on the APs, and
/// `M6d` alone holds all eight slots — ASIDs 1 through 8. So the fake target ASID 1 was a REAL, LIVE slot
/// belonging to a fixture, and when that fixture exited mid-test its teardown ran
/// `clear_handle_row(1)` -> `USER_INPUT_ACTIVE.compare_exchange(1, 0)`, revoking the focus this test had just
/// set. A router pass that had already enqueued the Key then found no active target for the Mouse and
/// returned `routed=1`: the observed `:: USER: input router — routed=1|0 … :: FAIL ::`, ~1 boot in 7 under
/// contention. Nothing was dropped by the queue (`[uvug10] evq drop` stayed 0) and nothing leaked to
/// GUI_CHANNEL — the events were simply routed to a focus that no longer existed.
///
/// The revocation itself is CORRECT and is deliberately left alone: a torn-down slot must stop receiving
/// input, and the pre-launch discard in `user_input_set_active` is likewise correct for real input (an event
/// queued before an app existed was never meant for it — UVUG-8r2). The bug was the test's precondition, so
/// the fix is to make the precondition TRUE by construction: run before any user slot in this boot exists.
/// Serialising structurally beats the alternatives — giving the test a private sink would stop exercising
/// the real global seam, which is the entire point of the witness, and any "retry on mismatch" would just
/// launder a real race into a slower green.
///
/// The `[inroute]` line below is the standing evidence that the window stayed clean: it reports the focus
/// revocation count across the measurement window (`revokes=0` is the healthy reading) alongside the drained
/// counts, so a future regression that re-introduces a concurrent owner is diagnosable from the log alone
/// rather than by re-deriving the race.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn input_router_selftest() {
    use core::sync::atomic::Ordering;
    use unaos_kernel::arch::aarch64::syscall as sc;
    let sent0 = GUI_SENT.load(Ordering::Relaxed);
    // EL0IN-FOCUS: mark the whole measurement window as the selftest's, so the router's cursor keep-alive
    // ignores the synthetic pointer events below (no `[cursor] armed` on a panel with no pointer). Cleared
    // unconditionally before the verdict is printed; nothing here can early-return between the two.
    ROUTER_SELFTEST.store(true, Ordering::Relaxed);
    // INROUTE: bracket the measurement window with the focus-revocation counter (see `el0_focus_revokes`).
    let revokes0 = sc::el0_focus_revokes();
    // Fake focus: ASID 1 is a valid ring index (the per-ASID rings exist independent of slot liveness), and
    // at THIS call site no user slot has been allocated yet in this boot — the secondaries that run the fixture
    // cascade are not started until the line after this call returns, so nothing else can target ASID 1 or
    // revoke our focus (INROUTE; the `revokes=0` line below is the running proof). Setting focus resets the ring.
    sc::user_input_set_active(1);
    unaos_kernel::pal::push_event(unaos_kernel::pal::Event::Key(b'R'));
    unaos_kernel::pal::push_event(unaos_kernel::pal::Event::Mouse { x: 3, y: -4 });
    unaos_kernel::pal::push_event(unaos_kernel::pal::Event::Timer); // non-deliverable — must be dropped
    let routed = route_input_to_active_el0();
    let sent1 = GUI_SENT.load(Ordering::Relaxed);
    // UVUG-8r2 (a): DELIVERY IS NOT TAKEOVER. Two real events just landed in ASID 1's ring, and the latch must
    // still be 0 — takeover is engaged by the app CONSUMING an event via SYS_INPUT_POLL, not by the router
    // pushing one. Pre-r2 this latched here, which is exactly how the stale launch keystroke handed every
    // keyboard-started run a suspended deadline at t≈0. (The consume edge itself needs a live user task, so it
    // is metal-only; this asserts the half QEMU can see.)
    let push_does_not_engage = sc::el0_takeover_active() == 0;
    // UVUG-8r2 (b): STALE PRE-LAUNCH EVENTS ARE DISCARDED ON FOCUS. This is the metal `run /apps/VUG.ELF`
    // scenario in miniature: an event sits in EVENT_QUEUE from before the app existed (the Enter KeyUp that
    // launched it), then focus is granted. `user_input_set_active` must drain it, so the very next router pass
    // finds nothing to deliver — the app cannot mistake its own launch keystroke for in-app interaction.
    unaos_kernel::pal::push_event(unaos_kernel::pal::Event::Key(b'\n')); // the "launch" keystroke
    sc::user_input_set_active(1); // fresh focus — must discard it
    let stale_dropped = route_input_to_active_el0() == 0;
    // UVUG-8r2 (c): the pure decisions the wait loop uses, over a suspend -> WEDGE -> re-arm cycle. QEMU
    // raspi4b delivers no HID, so the live path cannot be driven here; these prove the logic instead.
    let deadline: u64 = 1_000;
    let stale: u64 = 200; // heartbeat staleness bound, in the same synthetic tick unit
    //   (S) latched on this asid with a FRESH heartbeat -> suspended, so even far past the deadline: no timeout.
    let live_suspends = sc::takeover_suspends(1, 1, 10_000, 9_900, stale);
    let suspend_holds = !sc::run_deadline_timed_out(live_suspends, 10_000, 0, deadline);
    //   (W) THE r2 FIX: same latch, but the app stopped polling — heartbeat older than `stale`. Takeover must
    //       no longer suspend, or a hung app strands the shell forever (the wedge the first cut introduced).
    let hung_releases = !sc::takeover_suspends(1, 1, 10_000, 9_000, stale);
    //   (X) a latch naming a DIFFERENT asid never suspends this run; an empty latch never suspends.
    let other_asid_ignored = !sc::takeover_suspends(2, 1, 10_000, 9_990, stale);
    let unlatched_ignored = !sc::takeover_suspends(0, 1, 10_000, 9_990, stale);
    //   (R) once released, the budget re-arms to `now`: not timed out at that instant, timed out a full
    //       deadline later — the liveness bound is genuinely restored, not merely deferred.
    let rearm_start: u64 = 10_000;
    let rearm_fresh = !sc::run_deadline_timed_out(false, rearm_start, rearm_start, deadline); // 0 elapsed
    let rearm_fires = sc::run_deadline_timed_out(false, rearm_start + deadline + 1, rearm_start, deadline);
    // A focus change clears the latch — a fresh `run` always starts disengaged (deadline fully armed).
    sc::user_input_set_active(0); // restore: no active user focus for the real boot
    // EL0IN-FOCUS: last router call is done — hand the cursor keep-alive back to real input.
    ROUTER_SELFTEST.store(false, Ordering::Relaxed);
    let takeover_cleared = sc::el0_takeover_active() == 0;
    // INROUTE: the race window's own witness, printed BEFORE the verdict so a FAIL is always accompanied by
    // its diagnosis. `revokes` counts slot teardowns that revoked the live focus while this test was
    // measuring — the exact event that produced the historical `routed=1` flake. A healthy boot reads
    // `revokes=0` here, because this runs before any user slot exists; anything else means a concurrent owner
    // of the global focus has been reintroduced ahead of this call site and the count below cannot be trusted.
    serial_println!(
        "[inroute] router window — routed={} stale_dropped={} revokes={} gui_sent_delta={}",
        routed,
        stale_dropped as u8,
        sc::el0_focus_revokes().wrapping_sub(revokes0),
        sent1.wrapping_sub(sent0)
    );
    if routed == 2 && sent1 == sent0 {
        serial_println!(
            ":: USER: input router — routed=2 (key+mouse) to active-focus ring, Timer dropped, GUI_CHANNEL bypassed :: PASS ::"
        );
    } else {
        serial_println!(
            ":: USER: input router — routed={} gui_sent_delta={} :: FAIL ::",
            routed,
            sent1.wrapping_sub(sent0)
        );
    }
    if push_does_not_engage
        && stale_dropped
        && live_suspends
        && suspend_holds
        && hung_releases
        && other_asid_ignored
        && unlatched_ignored
        && rearm_fresh
        && rearm_fires
        && takeover_cleared
    {
        serial_println!(
            "[uvug8] takeover deadline — push-does-not-engage, stale-launch-event-dropped, live-suspends, hung-app-releases (liveness bound restored), foreign/empty-latch-ignored, re-arm-fires, clear-on-focus-change :: PASS ::"
        );
    } else {
        serial_println!(
            "[uvug8] takeover deadline — push_no_engage={} stale_dropped={} live_suspends={} suspend_holds={} hung_releases={} other={} unlatched={} rearm_fresh={} rearm_fires={} cleared={} :: FAIL ::",
            push_does_not_engage, stale_dropped, live_suspends, suspend_holds, hung_releases,
            other_asid_ignored, unlatched_ignored, rearm_fresh, rearm_fires, takeover_cleared
        );
    }
}

/// SERIAL-FOCUS QEMU witness — **prove the source split with a focused EL0 window holding the
/// keyboard**, which is the exact state the blocker names.
///
/// HONEST QEMU NOTE, in the shape `input_router_selftest` established for the same reason: the real
/// edge this arc is about — a byte arriving on the PL011 RX FIFO — cannot be produced under
/// `raspi4b`, whose `-serial file:` chardev is write-only. There is nothing to type with. So this
/// drives the pipeline from the seam `input_service` calls (`shell_inbox::offer`, the first line of
/// `serial_to_shell`) rather than from the wire, exactly as the router selftest drives the router
/// from `push_event` rather than from a USB keypress. Everything downstream of that seam — the
/// routing, the bound, the ordering, the accounting — is the production code, unmodified.
///
/// The four legs, and what each one would have shown before this arc:
///
///   (A) FOCUS DOES NOT DIVERT. With `user_input_active()` set to a live-looking ASID — a focused
///       EL0 window owning the keyboard — offer a run of bytes, then run the REAL router drain
///       (`route_input_to_active_el0`, the same call `pump_usb_into_gui` makes). It must route
///       ZERO: serial bytes are not in `EVENT_QUEUE`, so the focus ruling cannot reach them. Before
///       the arc a serial byte that came through `pump_and_poll` WAS in `EVENT_QUEUE` and this
///       would have routed every one of them into the window's ring.
///
///   (B) ORDER, EXACTLY. Drain the inbox and compare against the sequence that was offered, byte
///       for byte. "Ordering within the serial stream is preserved" is a claim about a ring with a
///       wrapping head, so it is checked across a wrap (the run is offered twice, with a drain
///       between, at an offset that puts the second run across the CAP boundary).
///
///   (C) THE STORM IS BOUNDED AND CANNOT JAM THE GUI CHANNEL. Offer `CAP + OVER` bytes with no
///       consumer running. `offer` must return without ever blocking (it returns at all, which is
///       the assertion — the pre-arc `Channel::send` would have parked this task forever at byte
///       65 with no consumer), it must accept exactly `CAP` and refuse exactly `OVER`, the refusals
///       must be accounted in `dropped`, and — the property the brief names — `GUI_SENT` must be
///       UNCHANGED across the whole storm. Not "bounded"; ZERO. The storm does not travel on
///       `GUI_CHANNEL` at all.
///
///   (D) WHAT SURVIVES A STORM IS A PREFIX. Drain the storm-filled ring and confirm the bytes are
///       the FIRST `CAP` offered, in order — the drop-newest policy stated in the `shell_inbox`
///       header. A drop-oldest ring would pass (C) and fail here, and would submit mangled command
///       lines to the shell on a real overflow.
///
/// Runs once on the BSP from the `start_aps` block, before the secondaries exist — the same
/// placement, and for the same ownership reason, as `input_router_selftest` (see INROUTE there).
/// Restores focus 0 and resets the ring's counters on the way out, so the boot's own `[serfocus]`
/// census starts from zero and never inherits this window.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
fn serial_focus_selftest() {
    use core::sync::atomic::Ordering;
    use unaos_kernel::arch::aarch64::syscall as sc;
    use unaos_kernel::arch::serial::shell_inbox as inbox;

    const RUN: usize = 24;
    const OVER: usize = 37; // deliberately not a divisor of CAP — a wrong bound cannot alias to right
    let sent0 = GUI_SENT.load(Ordering::Relaxed);
    inbox::test_reset();

    // (A) A focused EL0 window owns the keyboard for the whole of this test.
    sc::user_input_set_active(1);
    for i in 0..RUN {
        inbox::offer(b'a'.wrapping_add(i as u8));
    }
    let focus_live = sc::user_input_active() != 0;
    let routed_away = route_input_to_active_el0();
    let held_after_router = inbox::held();

    // (B) Order across a wrap. Drain the first run, then offer a second run positioned so it
    // straddles the CAP boundary, and drain that too.
    let mut order_ok = true;
    for i in 0..RUN {
        order_ok &= inbox::take() == Some(b'a'.wrapping_add(i as u8));
    }
    let drained_clean = inbox::take().is_none();
    // Advance the head to CAP-8 so the next run wraps: offer and drain (CAP - 8 - RUN) bytes.
    let advance = inbox::CAP - 8 - RUN;
    for _ in 0..advance {
        inbox::offer(0);
    }
    for _ in 0..advance {
        inbox::take();
    }
    for i in 0..RUN {
        inbox::offer(b'A'.wrapping_add(i as u8));
    }
    let mut wrap_ok = true;
    for i in 0..RUN {
        wrap_ok &= inbox::take() == Some(b'A'.wrapping_add(i as u8));
    }

    // (C) The storm. No consumer; `offer` must stay total.
    inbox::test_reset();
    let sent_before_storm = GUI_SENT.load(Ordering::Relaxed);
    let mut took = 0usize;
    let mut refused = 0usize;
    for i in 0..(inbox::CAP + OVER) {
        if inbox::offer((i % 251) as u8) {
            took += 1;
        } else {
            refused += 1;
        }
    }
    let storm_gui_delta = GUI_SENT.load(Ordering::Relaxed).wrapping_sub(sent_before_storm);
    let (_, _, dropped, high) = inbox::census();
    let storm_bounded = took == inbox::CAP && refused == OVER && dropped == OVER as u64
        && high == inbox::CAP as u64 && storm_gui_delta == 0;

    // (D) What survived is the FIRST CAP bytes, in order.
    let mut prefix_ok = true;
    for i in 0..inbox::CAP {
        prefix_ok &= inbox::take() == Some((i % 251) as u8);
    }
    let storm_drained_clean = inbox::take().is_none();

    // Restore: no user focus for the real boot, counters zeroed for the live census.
    sc::user_input_set_active(0);
    inbox::test_reset();
    let gui_delta = GUI_SENT.load(Ordering::Relaxed).wrapping_sub(sent0);

    serial_println!(
        "[serfocus] split window — focus_live={} routed_away={} held_after_router={} order={} wrap={} took={} refused={} dropped={} high={} storm_gui_delta={} gui_delta={} cap={}",
        focus_live as u8, routed_away, held_after_router, order_ok as u8, wrap_ok as u8,
        took, refused, dropped, high, storm_gui_delta, gui_delta, inbox::CAP
    );
    if focus_live
        && routed_away == 0
        && held_after_router == RUN
        && order_ok
        && drained_clean
        && wrap_ok
        && storm_bounded
        && prefix_ok
        && storm_drained_clean
        && gui_delta == 0
    {
        serial_println!(
            "[serfocus] split — serial reaches the shell with an EL0 window focused (router routed 0), order preserved across a wrap, storm bounded at cap with GUI_CHANNEL untouched :: PASS ::"
        );
    } else {
        serial_println!(
            "[serfocus] split — focus_live={} routed_away={} held={} order={} clean={} wrap={} storm={} prefix={} storm_clean={} gui_delta={} :: FAIL ::",
            focus_live as u8, routed_away, held_after_router, order_ok as u8, drained_clean as u8,
            wrap_ok as u8, storm_bounded as u8, prefix_ok as u8, storm_drained_clean as u8, gui_delta
        );
    }
}

/// UVUG-6 QEMU witness: prove a held key whose release was DROPPED by a full EVENT_QUEUE can never repeat
/// forever. QEMU raspi4b delivers no HID, so the tracker is driven directly through its public `pal` seams:
///   (A) baseline — a report-level press then a due tick injects the repeat (repeat works at all);
///   (B) backpressure — with EVENT_QUEUE past half full, a due tick REFUSES to inject (the guard that keeps a
///       stuck repeat from saturating the ring and starving real input);
///   (C) dropped-KeyUp — the release NEVER rides the queue; only a report-level release (empty held set) is
///       fed. The tracker disarms, and no repeat is EVER produced across many due ticks — the P51 wedge shut.
/// UVUG-9 adds the fix-DURABILITY legs for the evidence gate that decides which liveness window applies. The
/// gate must latch on a genuine idle re-report and on nothing else, because one false latch re-imposes the 1 s
/// window for the whole boot and brings the ~10-repeat stop straight back:
///   (D) two-key ROLLOVER RELEASE (press a, press b, release a) — no press edge and the armed key still held,
///       which is exactly the shape of an idle re-report except that the held SET shrank. Must NOT latch.
///   (E) NON-ASCII TAP while holding (an F-key maps to ascii 0, so both its press and its release reach the
///       tracker as unchanged-held reports and the byte-identical test alone cannot see them). Must NOT latch,
///       which is what the `IDLE_RUN_TO_LATCH` run threshold buys.
///   (F) genuine idle re-reports — an unchanged held set repeated past the threshold. MUST latch, so the P51
///       wedge guard still arms on the hardware it was written for.
/// PAL-TYPEMATIC adds the CHAIN B legs — the defect KEYSTAT traced and specified but could not fix in its lane
/// (a liveness lapse never re-armed, and the streaming verdict was boot-wide, so a hold could stop dead with
/// the key still down and nothing on the wire):
///   (G) LAPSE THEN STILL-HELD — the lapse disarms, then a report whose held set still contains the key must
///       RE-ARM it and repeat again, with no release and no re-press anywhere in the sequence.
///   (H) LAPSE THEN RELEASED — the same lapse, but the next report's held set is empty. The release outranks
///       the parked key absolutely: nothing re-arms and no repeat is ever produced. This is the leg that
///       proves the re-arm did not reopen the P51 stuck-repeat hole it sits next to.
///   (I) VERDICT SCOPED TO ITS HOLD — latch the streaming verdict legitimately, then end the hold; the verdict
///       must be gone, so the NEXT hold is judged on its own evidence rather than inheriting this one's.
/// Runs once on the BSP before any input/render service task, when EVENT_QUEUE is empty; drains what it pushes.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn typematic_selftest() {
    use unaos_kernel::pal;
    while pal::next_event().is_some() {} // start from an empty ring
    // (A) baseline: press 'x' at the report level, force the repeat due, expect one synthesised 'x'.
    pal::typematic_note_report(b'x', &[b'x']);
    pal::typematic_test_force_due();
    let baseline = pal::typematic_tick() == Some(pal::Event::Key(b'x'));
    while pal::next_event().is_some() {}
    // (B) backpressure: still "held"; fill the ring past half full; a due tick must now suppress the inject.
    pal::typematic_note_report(b'x', &[b'x']); // re-arm (baseline's tick advanced NEXT past due)
    for _ in 0..(unaos_kernel::pal::QUEUE_SIZE_PUB / 2 + 4) {
        pal::push_event(pal::Event::Key(b'z'));
    }
    pal::typematic_test_force_due();
    let suppressed = pal::typematic_tick().is_none();
    while pal::next_event().is_some() {}
    // (C) dropped-KeyUp: feed ONLY a report-level release (empty held set) — no KeyUp ever touched the queue.
    pal::typematic_note_report(0, &[]);
    let mut repeated = false;
    for _ in 0..64 {
        pal::typematic_test_force_due();
        if pal::typematic_tick().is_some() {
            repeated = true;
            break;
        }
    }
    while pal::next_event().is_some() {}

    // --- UVUG-9: evidence-gate durability. Each leg starts from a clean tracker. ---
    // (D) rollover release: 'a' down, 'b' down, 'a' released. The final report has no press edge and the armed
    //     key ('b') is still held — an idle re-report's shape — but the held set changed, so it must not latch.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'a', &[b'a']);
    pal::typematic_note_report(b'b', &[b'a', b'b']);
    pal::typematic_note_report(0, &[b'b']); // 'a' released; no press edge; 'b' still armed + held
    let rollover_clean = !pal::typematic_test_streams_latched();

    // (E) non-ascii tap while holding: an F-key contributes no ascii, so its press and release both arrive as
    //     unchanged-held reports. Two of them must stay under the run threshold and must not latch.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'b', &[b'b']);
    pal::typematic_note_report(0, &[b'b']); // F-key down  — invisible in the ascii projection
    pal::typematic_note_report(0, &[b'b']); // F-key up    — likewise
    let nonascii_clean = !pal::typematic_test_streams_latched();

    // (F) genuine idle re-reports: the same held set, repeated past the threshold, MUST latch — otherwise the
    //     P51 wedge guard would never arm on the streaming hardware it exists for.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'b', &[b'b']);
    for _ in 0..(pal::TYPEMATIC_IDLE_RUN_TO_LATCH + 1) {
        pal::typematic_note_report(0, &[b'b']);
    }
    let idle_latches = pal::typematic_test_streams_latched();
    pal::typematic_test_reset();
    while pal::next_event().is_some() {}

    // --- PAL-TYPEMATIC: chain B. The lapse must RE-ARM on evidence, and the verdict must expire with its hold.
    // (G) LAPSE THEN STILL-HELD: a liveness lapse disarms 'g', but the next report still carries 'g' in its
    //     held set. That report is proof the lapse's inference was wrong, so the repeat must resume — WITHOUT
    //     a release and re-press, which is exactly what KEYSTAT recorded as the missing behaviour.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'g', &[b'g']);
    pal::typematic_test_force_lapse();
    let lapse_disarms = pal::typematic_test_armed().is_none();
    pal::typematic_note_report(0, &[b'g']); // no press edge — only "still held"
    let lapse_rearms = pal::typematic_test_armed() == Some(b'g');
    pal::typematic_test_force_due();
    let rearm_repeats = pal::typematic_tick() == Some(pal::Event::Key(b'g'));
    while pal::next_event().is_some() {}

    // (H) LAPSE THEN RELEASED: the same lapse, but the next report's held set is EMPTY. A release outranks the
    //     parked key absolutely — nothing may re-arm, and no repeat may EVER be produced afterwards. This is
    //     the leg that keeps the re-arm from reopening the P51 stuck-repeat hole.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'h', &[b'h']);
    pal::typematic_test_force_lapse();
    pal::typematic_note_report(0, &[]); // released
    let release_beats_lapse = pal::typematic_test_armed().is_none();
    let mut ghost_repeat = false;
    for _ in 0..64 {
        pal::typematic_test_force_due();
        if pal::typematic_tick().is_some() {
            ghost_repeat = true;
            break;
        }
    }
    while pal::next_event().is_some() {}

    // (I) VERDICT SCOPED TO ITS HOLD: latch the streaming verdict the legitimate way (leg F's shape), then end
    //     the hold. The verdict must be GONE — boot-wide stickiness is the half of chain B that made a later
    //     silent hold stop after ~15 repeats with nothing on the wire.
    pal::typematic_test_reset();
    pal::typematic_note_report(b'i', &[b'i']);
    for _ in 0..(pal::TYPEMATIC_IDLE_RUN_TO_LATCH + 1) {
        pal::typematic_note_report(0, &[b'i']);
    }
    let hold_latches = pal::typematic_test_streams_latched();
    pal::typematic_note_report(0, &[]); // the hold ends
    let verdict_expires = !pal::typematic_test_streams_latched();
    pal::typematic_test_reset();
    while pal::next_event().is_some() {}

    let chain_b = lapse_disarms
        && lapse_rearms
        && rearm_repeats
        && release_beats_lapse
        && !ghost_repeat
        && hold_latches
        && verdict_expires;

    if baseline && suppressed && !repeated && rollover_clean && nonascii_clean && idle_latches && chain_b {
        serial_println!(
            ":: uvug6: typematic — baseline repeat OK, backpressure suppressed inject, report-level release disarmed dropped-KeyUp hold; UVUG-9 evidence gate: rollover-release + non-ascii-tap did NOT latch, genuine idle re-reports DID; PAL-TYPEMATIC chain B: a liveness lapse RE-ARMS on a still-held report and repeats again, a release outranks it with no ghost repeat, and the streaming verdict expires with its hold :: PASS ::"
        );
    } else {
        serial_println!(
            ":: uvug6: typematic — baseline={} suppressed={} repeated={} rollover_clean={} nonascii_clean={} idle_latches={} lapse_disarms={} lapse_rearms={} rearm_repeats={} release_beats_lapse={} ghost_repeat={} hold_latches={} verdict_expires={} :: FAIL ::",
            baseline,
            suppressed,
            repeated,
            rollover_clean,
            nonascii_clean,
            idle_latches,
            lapse_disarms,
            lapse_rearms,
            rearm_repeats,
            release_beats_lapse,
            ghost_repeat,
            hold_latches,
            verdict_expires
        );
    }
}

/// PIUSB-23 (bare-metal aarch64): pump the xHCI controller from the scheduled input service and bridge
/// decoded HID keys into the GUI channel. THE keyboard-goes-silent structural fix.
///
/// On the Pi baremetal+fb path, `kernel_main` spawns input/render then `hlt_loop`s the BSP, so the
/// x86/virt GUI loop's xHCI hooks (poll_events + service_*) are never reached. After `piusb::enumerate`'s
/// bounded pump returns, nothing consumes re-armed interrupt-IN transfer completions — so `xHCI: KEY`
/// lines stop and USB keystrokes never move. This restores the pump on the input core:
///   (1) `poll_events` drains transfer events; its HID decode (drivers/xhci/mod.rs) prints the
///       `xHCI: KEY` serial witness and pushes each decoded key into `pal::EVENT_QUEUE`;
///   (2) the deferred services run (same set the x86/virt loop runs), keeping enum/hub/HID-setproto work
///       alive; then
///   (3) queued keys are forwarded into `GUI_CHANNEL` in the SAME `Event::Key` shape UART bytes take
///       (see `input_service`), so a USB keystroke reaches the shell/panel exactly like a serial byte.
///
/// The xHCI loan (WEDGE-8) is returned before the drain (its scope ends) so a backpressured
/// `GUI_CHANNEL.send` never blocks while holding the controller. Same global handle `enumerate` seeded.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn pump_usb_into_gui() {
    // WITSWEEP (SERWIT-2 reachability, baremetal leg): the aarch64 baremetal builds never reach the
    // shared BSP loop below (the scheduler path owns them), so the mirror-tap announcement + one-shot
    // verdict ride this pass instead — it runs from `usb_pump` (~4 ms cadence, metal) and from the
    // `input_service` poll-nap branch (every cooperative pass, QEMU raspi4b), i.e. on every baremetal
    // variant. Placed BEFORE the XHCI_CONTROLLER lock: `mirror_service` prints, and its contract is
    // IRQs unmasked, no locks held, non-print context — all true at the top of a scheduled-task pass.
    // A few relaxed atomic loads when quiet; prints only on un-announced loss + the one-shot verdict.
    unaos_kernel::serial_ring::mirror_service();
    #[cfg(feature = "desktop_firmware")]
    unaos_kernel::arch::aarch64::syscall::layer_pointer_tick(); // LAYERS (SR10297): from here, the input rings' one producer
    // WEDGE-8 (F3): THE F3 HOLDER SITE. This claim is a LOAN, not a lock hold — the services below
    // (service_storage's bring-up matrices reach `pump_until_bot_done`, budget hw_wait_budget()*3
    // ≈ 8.3 s on a failing transfer) run with NO lock held, so a mid-service preemption of this
    // task parks the CONTROLLER, not a lock every masked FS writer spins on. A Busy claim means a
    // block-layer transaction is in flight; skip the pass — the next one is ~4 ms out.
    if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() {
        x.poll_events(); unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_POLL); // F39SHIMBEAMPAN (B1137) HID-PASS-PHASE: the HID decode ends here (hidstall.rs tail)
        x.service_storage();
        x.service_hubs();
        x.service_hid_setproto();
        x.service_ftdi();
        x.service_slot_disposal();
        x.service_enum(); unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_SVC); // F39SHIMBEAMPAN (B1137) HID-PASS-PHASE: the six services end here; `pass_done` charges the rest to fwd
    }
    // BOT-CENSUS-PI: the one-shot BOT phase-desync census (`:: BOT: phase … result=SUMMARY ::`) plus
    // the USB topology dump. Its other two call sites ride the shared x86/virt BSP loop, which a Pi
    // bare-metal boot NEVER reaches (the scheduler path owns those boots), so on the platform whose
    // VL805 the counters were written to interrogate the counters incremented and the REPORT never
    // fired — tag_mismatch/bad_sig/undrained/cbw_fault with no denominator. This pass is the Pi's
    // equivalent site: it runs from `usb_pump` (~4 ms cadence, metal) and from the `input_service`
    // poll-nap branch (every cooperative pass, QEMU raspi4b), i.e. on every bare-metal variant.
    //
    // PLACEMENT IS THE WHOLE TRICK: this call sits OUTSIDE the `claim()` loan scope above, after the
    // `if let` block's closing brace has dropped the loan. Since WEDGE-8 `log_summary_once` claims its
    // OWN loan internally, so calling it from inside the block would self-deny with `Busy` — and
    // because the one-shot's N counter advances on EVERY call regardless of whether the claim
    // succeeds, that would burn the single firing and suppress the census for the whole boot,
    // permanently. Nothing between here and the loan's drop may re-claim the controller.
    //
    // Threshold unchanged (N == 2000, deliberately not retuned): at this pass's ~4 ms cadence that is
    // ~8 s after the pump comes up, versus the x86 loop's frame cadence — late enough that boot
    // enumeration has finished or visibly stalled, which is what the one-shot wants either way.
    unaos_kernel::drivers::xhci::log_summary_once();
    // UVUG-5 typematic: BEFORE the drain, synthesise a held key's repeat into EVENT_QUEUE so it rides this
    // pass's routing exactly like a real key edge (`poll_events()` above already re-armed the HID rings and
    // pushed any genuine edges). No key held / not yet due -> no-op; QEMU has no HID so this never fires.
    if let Some(ev) = unaos_kernel::pal::typematic_tick() { // CHARREPEAT (SR156): the due repeat is the EVENT its press pushed — `Key(b)`, or `Char(c)` for a held `ü`
        unaos_kernel::pal::push_event(ev);
    }
    // UVUG-10: producer/consumer accounting for EVENT_QUEUE itself. Placed BEFORE the routing branches so it
    // reports on every pass regardless of which sink owns input this instant — the question it answers ("was
    // a pointer event ever produced at all?") is independent of where events are being routed.
    uvug10_evq_witness();
    // PIUSB-24: bridge decoded KEYS **and** POINTER events (Mouse/MouseAbsolute/Button) into the GUI
    // channel — the render task now moves the shared `pal::cursor` sprite from them (mirroring the x86
    // console loop). The MOUSE-1 witness confirmed relative boot-mouse reports arrive on metal; before
    // this arc the drain forwarded Key alone and silently dropped every pointer report. Timer/None/
    // Unknown are still dropped here (Timer is the render task's own status pulse; None/Unknown carry
    // nothing) so EVENT_QUEUE never accretes on the Pi's channel-based path.
    //
    // GUI-CLICK-2: when a full-screen app owns the screen (SCREEN_APP_ACTIVE — set around
    // dispatch_command in handle_key), do NOT drain EVENT_QUEUE into GUI_CHANNEL. render_service is
    // blocked inside that command and cannot recv, so every forward here would (a) steal the app's
    // input (the app polls the SAME EVENT_QUEUE via pump_and_poll — incl. the exit click) and
    // (b) fill the 64-slot GUI_CHANNEL until `send` blocks this pump task, the metal fps-decay
    // mechanism. Leaving the events untouched hands them to the app's own drain and keeps the
    // channel empty. Normal forwarding resumes the instant the command returns (flag cleared).
    // poll_events() above still ran (it re-arms the HID rings + fills EVENT_QUEUE) — only the
    // forward is suppressed, and the app's pump_and_poll is the sole consumer meanwhile.
    // INPUT-WIRE (ELF-5 router fold): when a user program holds input focus (its ASID registered via
    // `user_input_set_active` in `run_user_image`), route the drained pal events into ITS per-process ring
    // through the `user_input_enqueue` seam — keyboard AND mouse — instead of GUI_CHANNEL. The user app is
    // the SOLE consumer of that ring (it polls via SYS_INPUT_POLL); it cannot reach EVENT_QUEUE, so — unlike
    // the SCREEN_APP_ACTIVE kernel-app gate below, which LEAVES events in EVENT_QUEUE for the app's own
    // `pump_and_poll` drain — we DRAIN here (a left event would never be consumed and would just age out of
    // the 64-slot queue). This check takes PRECEDENCE over SCREEN_APP_ACTIVE: the `run` shell command
    // dispatches through `dispatch_command` (which sets SCREEN_APP_ACTIVE), so both flags are live during an
    // user `run`, and the user ring is the real sink. `poll_events()` above already re-armed the HID rings and
    // filled EVENT_QUEUE; only the destination changes.
    //
    // Watchdog / escape hatch (UVUG-5 correction): the `run` command sets SCREEN_APP_ACTIVE and calls
    // `gui_watchdog::on_app_enter`, arming the 5 s wedge watchdog for the user program too. But a user app
    // drains input through SYS_INPUT_POLL, NOT the kernel `pump_and_poll` that feeds `note_progress` — so the
    // watchdog saw no heartbeat and FALSELY reclaimed a healthy, polling UVUG at 5 s (P47's `[gui] watchdog
    // app wedged 5s`). `sys_input_poll` now calls `note_progress` on every poll (the user twin of the kernel
    // app's per-drain heartbeat), so a live user app is never falsely wedged; a genuinely dead one still loses
    // the screen at the timeout. `run_user_image` clears the focus on return, so the router reverts to the
    // GUI_CHANNEL / SCREEN_APP_ACTIVE paths the instant the program exits — the shell regains the keyboard.
    if unaos_kernel::arch::aarch64::syscall::user_input_active() != 0 {
        route_input_to_active_el0();
        click2_depth_witness();
        wheel1_witness(); // WHEEL — edge-triggered; silent unless a wheel delta actually moved.
        inwedge_witness(); // INWEDGE — edge-triggered; silent unless the panel lock was actually contended.
        return;
    }
    if SCREEN_APP_ACTIVE.load(core::sync::atomic::Ordering::Relaxed) {
        // Non-destructively witness a pending press for the `[click2] input left for app` line, then
        // hand every event back to the app untouched. Drain into a fixed buffer (queue is bounded to
        // 64), scan for a Button, re-push in original order. No heap; the queue is empty for only the
        // few instructions between drain and re-push (the app's next pump_and_poll pass re-reads it).
        //
        // UVUG-10: this peek runs through the UNCOUNTED re-circulation seam
        // (`peek_event_uncounted` / `requeue_event`). Nothing is produced or consumed here — the same
        // events go round again every pass, ~250×/s for as long as a kernel app owns the panel — so
        // counting them would inflate `[uvug10] evq`'s push/pop (and, on a deep ring, drop) precisely in
        // the state where a stalled drain is the hypothesis under test.
        // WC-TAB: the TAB interception lives INSIDE this scan, not below the branch. This gate — not the
        // `user_input_active() != 0` one above — is the gate that actually holds while focus sits in the
        // ring's shell slot, and getting that backwards is what made the first cut of this fix a no-op.
        // `handle_key` sets SCREEN_APP_ACTIVE around `dispatch_command` and it stays set for the WHOLE user
        // run: `run_user_image` parks the shell task in its wait loop until the program returns. So with
        // apps live and focus TAB'd out to the shell, BOTH flags were live, this branch returned first,
        // and the TAB was requeued forever — the exit stayed one-way. (The complement, focus 0 with
        // SCREEN_APP_ACTIVE clear, could not hold two ring entries BEFORE BGRUN-1: a live app implied a
        // parked shell. BGRUN-1 falsifies that — `bg` apps live across the prompt, so focus 0 + flag
        // clear + a full ring is now the NORMAL state; it is handled because this drain calls
        // `wc_shell_focus_key` too, not because the state cannot arise.)
        //
        // It has to be done HERE and not by forwarding the remainder onward: `render_service` is blocked
        // inside the same `dispatch_command`, so anything pushed into the 64-slot GUI_CHANNEL would sit
        // there until `send` blocks this pump task. That saturation is precisely what this branch exists
        // to prevent, so the fix stays within its discipline — peek, consume, requeue — and never sends.
        //
        // A consumed TAB DISCARDS the whole buffer rather than requeuing it. That is not a new policy: it
        // is exactly what `user_input_set_active` would have done to these same events itself, since it
        // drains `pal::EVENT_QUEUE` on every real focus change. They are outside the queue for a few
        // instructions only because this uncounted peek is holding them, and a fresh focus starts clean.
        let mut buf: [unaos_kernel::pal::Event; 64] =
            [unaos_kernel::pal::Event::None; 64];
        let mut n = 0usize;
        let mut saw_button = false;
        let mut cycled = false;
        while n < buf.len() {
            match unaos_kernel::pal::peek_event_uncounted() {
                Some(ev) => {
                    // WC-TAB: `true` from `wc_shell_focus_key` means CONSUMED, which is not the same as
                    // FOCUS MOVED. Its swallow arm also returns true for the RELEASE edge of a Tab whose
                    // press was consumed — no `user_input_set_active`, hence no focus change and no
                    // compensating EVENT_QUEUE drain. That edge arrives on a LATER poll than the press
                    // and can be batched behind real input: TAB out of the ring, then a click, and the
                    // queue is [Button, Mouse, KeyUp(9)]. Treating the swallow as a cycle would drop the
                    // held buffer and suppress the click witness — destroying a mouse click on every TAB
                    // out of the ring, since every such TAB produces this release edge.
                    //
                    // So gate on an ACTUAL transition: snapshot the active ASID and compare. This is the
                    // same test the bare-shell drain below makes before it breaks, which is the symmetry
                    // that was the point of having one shared body.
                    #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::strip::key_escape(ev) { unaos_kernel::pal::note_uncounted_discard(1); continue; } let before = unaos_kernel::arch::aarch64::syscall::user_input_active(); // APPESC (KEYDOORS F3) — THIS BRANCH HAD <TAB> BUT NOT <Esc>. A10 folded `strip::key_escape` onto the bare-shell drain below (:4578) and stopped there, so on the Pi with a full-screen KERNEL app on the panel and focus 0, <TAB> still cycled but <Esc> could not dismiss an open bar or SHARD menu: it was re-buffered and requeued to the app, exactly as it reached `gui_send` on the other branch before A10. One key, one branch, one board — the narrowest of the KEYDOORS findings and the last of A10's three doors. Placed AHEAD of the `let before`/`wc_shell_focus_key` pair on the modal-first rule both arch routers follow (a modal surface must get the key before the focus ring can TAB the desktop out from under an open menu). ⚠ THE `note_uncounted_discard(1)` IS NOT DECORATION AND IS WHY THIS FOLD IS NOT A COPY OF :4578's. This loop peeks off the UNCOUNTED seam (`peek_event_uncounted`), so an event that leaves the pipeline and is never requeued must be accounted, or `[uvug10] evq`'s `push - drop - pop` occupancy reads permanently high by one per swallowed <Esc>. The `wc_shell_focus_key` swallow arm three lines below already pays exactly this, for exactly this reason; the COUNTED-`next_event` twin at :4578 owes nothing and correctly says nothing. ⚠ FOLDED onto the `let`, code before comment (F0's rule).
                    if unaos_kernel::arch::aarch64::syscall::wc_shell_focus_key(ev) {
                        if unaos_kernel::arch::aarch64::syscall::user_input_active() != before {
                            cycled = true;
                            break; // focus moved; the next pass routes to the newly-focused app
                        }
                        // Swallow-only: the event is gone (never requeued, so account it), but the
                        // buffer is still the app's and the scan carries on exactly as before.
                        unaos_kernel::pal::note_uncounted_discard(1);
                        continue;
                    }
                    // UVUG-6: typematic is fed at the HID report level, not from this drain.
                    if matches!(ev, unaos_kernel::pal::Event::Button(_)) {
                        saw_button = true;
                    }
                    buf[n] = ev;
                    n += 1;
                }
                None => break,
            }
        }
        if cycled {
            // The buffered events and the consumed TAB leave the pipeline here and are never requeued.
            // They were counted on the way in by `push_event`, so count them out too — otherwise
            // `[uvug10] evq`'s `push - drop - pop` occupancy reads permanently high by `n + 1` per cycle.
            unaos_kernel::pal::note_uncounted_discard(n + 1);
        } else {
            for ev in buf.iter().take(n) {
                unaos_kernel::pal::requeue_event(*ev);
            }
        }
        if saw_button && !cycled {
            click2_left_witness();
        }
        click2_depth_witness();
        return;
    }
    while let Some(ev) = unaos_kernel::pal::next_event() {
        // WC-TAB: the same interception on the bare-shell drain — no user focus AND no screen app. The
        // SCREEN_APP_ACTIVE branch above carries the case that matters for a live ring; this one keeps
        // the two shell paths behaving identically rather than leaving a second, subtly different TAB.
        // `wc_shell_focus_key` shares the in-ring predicate, so TAB is consumed ONLY when there are at
        // least two windows to rotate through; otherwise it falls through untouched and reaches the
        // console exactly as before (`handle_key` ignores byte 9 — there is no completion or other shell
        // binding on TAB to clobber).
        //
        // BREAK, not continue: a consumed TAB has just moved focus, so every remaining event in this
        // drain now belongs to the newly-focused app, not to GUI_CHANNEL. The in-ring path is
        // self-correcting — it re-reads the active ASID per event — but this loop's destination is fixed
        // at `gui_send`, so it would keep posting the new focus's keystrokes to the console. Re-read the
        // active ASID and leave the loop; the next pump pass takes the routing branch.
        // Same transition test as the branch above, written the same way: a consumed TAB may be the
        // swallowed release edge rather than a cycle, and only a real move invalidates this loop's
        // destination. (Events here come off the COUNTED `next_event`, so no discard accounting is owed —
        // unlike the uncounted peek above.)
        #[cfg(feature = "desktop_firmware")] unaos_kernel::video::capture::feed_release(ev); #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::strip::key_escape(ev) { continue; } #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::quarry::key_route(ev) { continue; } let before = unaos_kernel::arch::aarch64::syscall::user_input_active(); // QUARRYDOOR (KEYDOORS F1) — the PI's half of Quarry's missing shell door. `quarry::key_route` (Esc never closes — R24; `0x1C`..`0x1F` navigate, Enter opens, Backspace ascends, `r` re-reads, Wheel scrolls) had exactly ONE caller in the tree — `arch/aarch64/syscall.rs:13211`, the EL0 RING door — so on the path a Pi desktop boot with focus 0 actually takes, every one of those keys fell through to `gui_send` and the file manager could not even be closed from the keyboard. Same statement, same shape, same reason as TABKEY and A10 before it. Ordered AFTER `strip::key_escape` (a bar or SHARD menu composites above Quarry's window, so the modal surface wins) and BEFORE `wc_shell_focus_key` (an open file manager eats its own arrows before the focus ring sees them) — the order both arch routers already follow. No focus test here on purpose: `key_route` gates on `focus_asid() == OWNER && on_glass()` since SO9FIX 63b109f6 (was `on_glass()` alone — SO9) (`video/quarry/live.rs:1651`), returning false unless Quarry's row is live AND above `wm::shell_z()`, so a closed or buried Quarry cannot steal an arrow from the shell. `continue`, not `break`: a consumed key moved no focus, so this loop's `gui_send` destination is still valid — the `break` below is for a real focus MOVE only. Events here come off the COUNTED `next_event`, so no discard accounting is owed (unlike the uncounted peek above). Gated `desktop_firmware` (`video/mod.rs:685`); `UNAOS_QUARRY` is handled inside the seam so this fold needs no second `cfg`. ⚠ FOLDED onto the `let`, code before comment. // A10 (MENUBAR2) — the PI's half of the same missing shell door. `strip::key_escape` was asked only at the EL0 RING door (`user_input_enqueue`) and in x86's `wc_route_event`; this bare-shell drain — the path a Pi desktop boot with focus 0 actually takes — asked nobody, so <Esc> reached `gui_send` and the open menu stayed down. Measured on the Orin's twin of this loop (render7 :2414 open, :2437 KEY 0x1b, :2487/:2526 still open, :2569 closed reason=outside); the Pi is the same code with the same gap, and the two are fixed together because R21's menus are ONE OS. Placed ahead of `wc_shell_focus_key` on the modal-first rule both arch routers already follow. Consumes only a bare <Esc> with a menu down, so every other boot is behaviour-alike. ⚠ FOLDED onto the `let` below, never given a line of its own: `kernel8.img`'s panic-`Location` byte-identity proof names this file.
        if unaos_kernel::arch::aarch64::syscall::wc_shell_focus_key(ev) {
            if unaos_kernel::arch::aarch64::syscall::user_input_active() != before {
                break;
            }
            continue;
        }
        // UVUG-6: typematic is fed at the HID report level (see pal::typematic_note_report), not this drain.
        match ev {
            unaos_kernel::pal::Event::Key(_) => {
                uvug9_shell_input_witness(true);
                gui_send(ev)
            }
            unaos_kernel::pal::Event::Mouse { x, y } => {
                uvug9_shell_input_witness(false);
                piusb24_pointer_witness(x, y, None);
                gui_send(ev);
            }
            unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                uvug9_shell_input_witness(false);
                piusb24_pointer_witness(x, y, None);
                gui_send(ev);
            }
            unaos_kernel::pal::Event::Button(mask) => {
                uvug9_shell_input_witness(false);
                piusb24_pointer_witness(0, 0, Some(mask));
                // CLICK-ROUTE — click-to-focus from the SHELL slot. Focus is 0 here, so today every
                // button goes to `gui_send` -> `click1_dispatch`, whose only hit-test is console vs
                // status strip: a click on a live window (a `bg` app's, say) does nothing at all.
                // `wc_click_route` hit-tests the pointer against the window layer; on a hit it raises
                // that window through the ordinary focus primitive, and the press then belongs to the
                // app, not the console. On a MISS it consumes nothing and the console keeps the click.
                //
                // BREAK on a raise, exactly as the TAB interception above breaks and for the same
                // reason: this loop's destination is fixed at `gui_send`, but focus has just moved, so
                // every remaining event belongs to the newly-focused app. The next pump pass takes the
                // `user_input_active() != 0` routing branch and re-reads the target per event.
                //
                // The press itself is delivered HERE rather than left for that next pass because
                // `user_input_set_active` DRAINS `pal::EVENT_QUEUE` as part of granting focus (a fresh
                // focus starts clean — the UVUG-8r2 contract), so an event left behind would not
                // survive the raise. `user_input_enqueue` funnels back through `wc_click_route`, which
                // sees no edge the second time (the mask tracker already advanced) and delivers.
                //
                // POSITION FRESHNESS, stated: on this path the shared cursor is moved by
                // `render_service`'s Mouse arms, one GUI_CHANNEL hop downstream, so the hit-test reads
                // the position as of the last motion report the render task has already consumed. A
                // click is preceded by the pointer coming to rest, so the lag is nil in practice; the
                // user-focus path has no such gap (the router moves the cursor itself — FOCUS-VIS).
                let before = unaos_kernel::arch::aarch64::syscall::user_input_active();
                if unaos_kernel::arch::aarch64::syscall::wc_click_route(ev) {
                    continue;
                }
                if unaos_kernel::arch::aarch64::syscall::user_input_active() != before {
                    unaos_kernel::arch::aarch64::syscall::user_input_enqueue(ev);
                    break;
                }
                gui_send(ev);
            }
            // WHEEL — a scroll that arrived with the SHELL holding focus. There is no EL0 ring to put
            // it in and the console does not scroll, so the event ends here; what this arm adds is the
            // ACCOUNTING, so the census can say "decoded, but nobody was listening" instead of leaving
            // a working decoder and a silent machine looking identical. Deliberately NOT forwarded to
            // `gui_send`: the render service has no wheel consumer, and inventing one would be the
            // scroll feature this arc is explicitly not landing.
            unaos_kernel::pal::Event::Wheel(_) => {
                if unaos_kernel::arch::aarch64::syscall::wc_click_route(ev) { continue; } // LAYERS (SR10297): the layer under the pointer first
                unaos_kernel::pal::wheel_note_no_focus();
            }
            #[cfg(feature = "login")] unaos_kernel::pal::Event::Char(_) => gui_send(ev), _ => {} // CHARREPEAT (LEDGER SR156): a layout CHARACTER with the shell holding focus goes to the render task, whose `render_pass` offers it to the login screen (the task that already owns `screen_key` here). ⚠ LINE-NEUTRAL fold, code first.
        }
    }
    click2_depth_witness();
    wheel1_witness(); // WHEEL — edge-triggered; silent unless a wheel delta actually moved.
    inwedge_witness(); // INWEDGE — edge-triggered; silent unless the panel lock was actually contended.
    // PIUSB-28: fire the FAT mount from the path that ACTUALLY runs on Pi baremetal+fb. PIUSB-27
    // wired `piusb27_service()` beside `probe_once` in the main/GUI loop — but that loop never runs
    // on Pi metal (kernel_main spawns services and hlt_loops; the PIUSB-22 structural finding, which
    // is why `usb_pump` exists), so the mount never fired on hardware (zero `piusb27` lines, P35).
    // This pump path runs on metal (the `usb_pump` ~4 ms task) and in QEMU raspi4b (the input
    // service's poll-nap fallback), so the storage-ready edge is finally polled where it matters.
    //
    // LOAN DISCIPLINE (was DEADLOCK): the mount re-claims the xHCI loan via `read_block_usb`, so it
    // MUST run outside any scope holding the loan — a claim while we still held it would return
    // Busy and the mount would fail for the pass. The loan above is returned at the end of its
    // `if let` scope (before the event-drain loop), so we are loan-free here. The edge is one-shot
    // per raise (`take_usb_ready`), so calling it every ~4 ms pass is a cheap no-op until a stick's
    // bring-up raises it, then it mounts + witnesses once (and again on every hot-plug re-enum).
    if !PIUSB28_ARMED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        serial_println!(":: usb28: mount-trigger armed (pi pump path) ::");
    }
    unaos_kernel::fs::fat::piusb27_service(); #[cfg(feature = "witness")] stackpool_stk_probe(); // STACKPOOL — the instrument half of `PUMP_PATH_STACK_SIZE`, placed HERE rather than at either spawn site because this function is the shared body BOTH sized tasks execute, and whichever of them is running gets named by the probe's own `task=id:name` field. It is the last statement of the pass, so `hw` already includes whatever the quarry-reopen and BOT chains above reached — a high-water is a lifetime reading, so a probe after the fact still reports a subtree that has long since returned. The early `return` at the `user_input_active()` branch skips it; that costs nothing for the same reason. Rate limit + rationale at the file tail. ⚠ FOLDED, `#[cfg]` on the statement — PARITY §5.3.
}

/// PIUSB-24: rate-limited (~4 Hz) `[usb24]` serial witness of a pointer report reaching the GUI
/// bridge — dx/dy for motion (relative or absolute payload) or the button bitmask for a click edge.
/// A moving mouse emits reports far faster than serial should mirror, so log at most every ~250 ms;
/// button edges are rare and always logged (they bypass the throttle via the `buttons` arm).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn piusb24_pointer_witness(dx: i32, dy: i32, buttons: Option<u8>) {
    use core::sync::atomic::Ordering;
    if let Some(mask) = buttons {
        serial_println!("[usb24] pointer buttons=0b{:08b}", mask);
        return;
    }
    let now = unaos_kernel::arch::ms();
    let last = PIUSB24_LAST_LOG_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 250 || last == 0 {
        PIUSB24_LAST_LOG_MS.store(now.max(1), Ordering::Relaxed);
        serial_println!("[usb24] pointer dx={} dy={}", dx, dy);
    }
}

/// UVUG-9 — the SHELL-PATH input bisect for the dead-mouse-after-timeout symptom (P54b metal fact 2: once a
/// UVUG run timed out, arrow keys still reached the shell but the mouse produced no cursor and no effect, for
/// the rest of the boot).
///
/// The pointer's journey to the shell has four stages: xHCI decodes the interrupt-IN report and pushes a
/// `pal::Event`; the router drains `EVENT_QUEUE`; `gui_send` forwards into `GUI_CHANNEL`; `render_service`
/// moves the cursor sprite. Existing witnesses bracket the ends — `MOUSE-1` counts reports at the xHCI decode,
/// `[click2] depth` counts `GUI_CHANNEL` traffic — but neither separates "the pointer stopped being decoded"
/// from "the pointer is decoded but no longer reaches the shell path", and those two have completely different
/// owners. This line closes that gap by counting keys and pointer events SEPARATELY at the shell-destined
/// drain, which is precisely the branch that resumes when `run_user_image` drops focus.
///
/// Reading it at P55, with the mouse dead at the shell:
///   * `MOUSE-1` still counting while `ptr=` here is frozen -> the loss is between the decode and this drain
///     (the user ring / router / EVENT_QUEUE seam) — this lane.
///   * `MOUSE-1` ALSO frozen while `key=` here keeps advancing -> the pointer interrupt-IN endpoint stopped
///     completing or stopped being re-armed, and the loss is upstream of every input path in this file. Note
///     that `drivers::xhci`'s dup-Success guard (`mouse_expect_phys`) returns from the transfer dispatch
///     WITHOUT calling `queue_mouse_read`, so a single mismatched completion retires the pointer read forever
///     while the keyboard's independently-armed endpoint carries on — the exact asymmetry P54b describes, on
///     the endpoint that generates by far the most traffic. That file is outside this arc's lane, so this arc
///     instruments the question rather than changing the driver; P55's reading of these two counters decides it.
/// Rate-limited to ~2 s and printed only when something actually arrived, so an idle shell stays silent.
///
/// SERIAL-FOCUS — SCOPE NOTE, so a capture is never over-read. This line speaks for the FOCUS-ROUTED
/// carrier and for nothing else: `EVENT_QUEUE -> GUI_CHANNEL` is the USB HID path, and its `key=`
/// counter has never included, and now structurally cannot include, a byte from the serial console.
/// Serial is consumed ahead of the routing decision this drain implements and delivered on its own
/// carrier; `[serfocus]` is its census. A boot where the operator drives the box over the wire will
/// therefore show `[serfocus] delivered=` climbing with this line's `key=` flat, and that pairing is
/// the arc working, not a keyboard that stopped.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn uvug9_shell_input_witness(is_key: bool) {
    use core::sync::atomic::Ordering;
    let n = if is_key {
        UVUG9_SHELL_KEYS.fetch_add(1, Ordering::Relaxed) + 1
    } else {
        UVUG9_SHELL_PTRS.fetch_add(1, Ordering::Relaxed) + 1
    };
    let _ = n;
    let now = unaos_kernel::arch::ms();
    let last = UVUG9_SHELL_LAST_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 2000 || last == 0 {
        UVUG9_SHELL_LAST_MS.store(now.max(1), Ordering::Relaxed);
        serial_println!(
            "[uvug9] shell-path input key={} ptr={} (EVENT_QUEUE -> GUI_CHANNEL)",
            UVUG9_SHELL_KEYS.load(Ordering::Relaxed),
            UVUG9_SHELL_PTRS.load(Ordering::Relaxed)
        );
    }
}

/// SERIAL-FOCUS — ms() of the last `[serfocus]` census line, rate-limiting it to ~2 Hz. 0 = never.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static SERFOCUS_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SERIAL-FOCUS — latched once the FIRST serial byte has been delivered to the shell, so the boot
/// states the fact once, with the focus that was live at that instant, rather than only in a rollup.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static SERFOCUS_FIRST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// SERIAL-FOCUS — **THE CENSUS, and the line the next bench sitting reads.**
///
/// `[uvug9] shell-path input … (EVENT_QUEUE -> GUI_CHANNEL)` above is the witness that NAMED this
/// blocker, and it can only ever speak for the focus-routed carrier. It has no vocabulary for the
/// serial console, because before this arc the serial console had no carrier of its own — its bytes
/// were `Event::Key`s indistinguishable from HID by the time anything counted them. This is that
/// missing half: the same question ("did input reach the shell, and how much") asked of the SOURCE
/// the `[uvug9]` line cannot see.
///
/// `accepted` is what the ring took off the wire, `delivered` is what the shell's key path actually
/// consumed, `dropped` is what a full ring refused, and `high` is the ring's watermark. The
/// invariant a capture can check without any other line: `accepted == delivered + held`, always. A
/// non-zero `dropped` is a capacity reading and not a fault — it says the shell was parked for more
/// than `CAP` bytes of traffic — but it is never silent, which is the entire point of counting it.
/// `focus` is `user_input_active()` AT THE MOMENT OF DELIVERY, and it is the field that proves the
/// arc: a line reading `focus=<non-zero>` with `delivered` climbing IS the claim "a focused EL0
/// window holds the keyboard and the serial wire still drives the shell", stated on the wire.
///
/// DEFAULT-QUIET, and why this family is NOT `witness`-gated when so many are. The law's concern is
/// instruments people learn to ignore, and the test it applies is whether a family speaks on boots
/// that are not asking it anything. This one is silent on every such boot BY CONSTRUCTION: it prints
/// only when a serial byte is actually delivered to the shell, so it emits exactly zero lines on
/// every gate in the battery (QEMU raspi4b's `-serial file:` chardev is write-only — nothing can be
/// typed) and zero lines on any metal boot nobody is typing on. Gating it on `witness` would instead
/// mean the ONE configuration that can never produce it is the only one that carries the strings,
/// and the flashable `./arroyo kernel8` image an attended bench actually boots would be mute for the
/// arc written to unblock that bench. The QEMU verdict for this arc is carried by `[serfocus] split`
/// (the fixture), which IS `witness`-gated in the ordinary way.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn serfocus_witness() {
    use core::sync::atomic::Ordering;
    let (accepted, delivered, dropped, high) =
        unaos_kernel::arch::serial::shell_inbox::census();
    let focus = unaos_kernel::arch::aarch64::syscall::user_input_active();
    if !SERFOCUS_FIRST.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[serfocus] first serial byte delivered to the shell — focus={} app={} (SERIAL -> SHELL INBOX, focus not consulted) == witness ::",
            focus,
            SCREEN_APP_ACTIVE.load(Ordering::Relaxed) as u8
        );
    }
    let now = unaos_kernel::arch::ms();
    let last = SERFOCUS_LAST_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 500 || last == 0 {
        SERFOCUS_LAST_MS.store(now.max(1), Ordering::Relaxed);
        serial_println!(
            "[serfocus] serial-in accepted={} delivered={} dropped={} held={} high={} cap={} focus={} app={}",
            accepted,
            delivered,
            dropped,
            unaos_kernel::arch::serial::shell_inbox::held(),
            high,
            unaos_kernel::arch::serial::shell_inbox::CAP,
            focus,
            SCREEN_APP_ACTIVE.load(Ordering::Relaxed) as u8
        );
    }
}

/// UVUG-10 — the PRODUCER-side half of the pointer bisect, and the line that decides ownership of the P55b
/// dead-mouse symptom in a single boot.
///
/// `[uvug9] shell-path` (below) counts pointer events at the router DRAIN and read `ptr=0` on metal forever,
/// from boot, while the xHCI `MOUSE-1` witness reported a live pointer WITH REAL DELTAS. Those two witnesses
/// bracket `pal::EVENT_QUEUE` without measuring it. The upstream half is now settled: the driver's
/// `push_event(Event::Mouse)` precedes the `MOUSE-1` print in straight-line code with no fork between them,
/// so `last dx=3 dy=5` proves the pointer events were pushed — **the loss is at or after the queue**.
///
/// The leading theory is the one this arc's fixture gate already kills: the boot `input_launcher` orphan
/// held `user_input_active()` for the whole boot, so `route_input_to_active_el0` (above) swallowed the queue
/// into a ring nothing would read, while keys still reached the shell through `input_service`'s direct
/// `gui_send` — a path that bypasses EVENT_QUEUE entirely. This witness is what proves or refutes that on
/// the wire instead of by argument.
///
/// Rate-limited by a PASS COUNTER, not wall-clock, for the same reason `[click2] depth` is: this pump also
/// runs from the raspi4b poll-nap fallback where `arch::ms()` is pinned at 0 and a wall-clock throttle never
/// holds. Printed only when a counter actually MOVED since the last line, so an idle machine (and the QEMU
/// battery, where the only producers are the one-shot selftests) stays quiet after the first report instead
/// of adding a periodic line to every log.
///
/// BASELINE: the boot selftests produce events too — `input_router_selftest` alone pushes a synthetic
/// `Mouse{3,-4}`. "Never produced" therefore reads `push ptr=1`, not `push ptr=0` (QEMU's own line is
/// `push ptr=1 key=38 / drop ptr=0 key=0 / pop=40`). Re-circulated events from the `SCREEN_APP_ACTIVE` peek
/// are excluded at the source (`pal::requeue_event`), so these totals never inflate while an app owns the
/// panel.
///
/// P56 verdict table, read against the `[uvug9]` line (fixture now gated off metal, so no orphan should
/// exist and `user_input_active()` should be 0 all boot):
///   * EXPECTED: `[uvug9] ptr` climbs with a moving mouse, `push ptr` climbs with it -> the orphan theory
///     held and the fixture gate was also the mouse fix.
///   * `[uvug9] ptr=0` STILL, no orphan alive -> orphan theory refuted, hunt resumes at/after the queue:
///       - `push ptr>1`, `drop ptr≈push ptr` -> saturated ring behind a stalled drain (cross-read `depth`
///         and `[click2] depth`).
///       - `push ptr>1`, `drop ptr=0` -> a SECOND consumer takes them before the shell drain; `pop` far
///         above the router's own `[uvug9]` totals names it (a user focus ring, or the focus-change
///         pre-launch discard).
///       - `push ptr=1` (selftest floor, unmoved) -> should be unreachable given the settled xHCI finding;
///         if seen, the pointer endpoint stopped completing and the question returns to the driver lane.
///         Confirm against `MOUSE-1`'s report count before concluding that.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn uvug10_evq_witness() {
    use core::sync::atomic::Ordering;
    let pass = UVUG10_EVQ_PASSES.fetch_add(1, Ordering::Relaxed);
    if pass % UVUG10_EVQ_EVERY != 0 {
        return;
    }
    let (push_ptr, push_key, drop_ptr, drop_key, pop) = unaos_kernel::pal::event_queue_stats();
    // Fold the five totals into one value purely to detect "nothing moved" cheaply; the sum can alias in
    // principle, but only across a window in which the counters changed by exactly offsetting amounts —
    // impossible here, since every counter is monotonically increasing.
    let fold = push_ptr
        .wrapping_add(push_key)
        .wrapping_add(drop_ptr)
        .wrapping_add(drop_key)
        .wrapping_add(pop);
    if fold == UVUG10_EVQ_LAST_FOLD.swap(fold, Ordering::Relaxed) {
        return; // nothing was produced or consumed since the last line — stay silent
    }
    serial_println!(
        "[uvug10] evq push ptr={} key={} / drop ptr={} key={} / pop={} depth={}",
        push_ptr,
        push_key,
        drop_ptr,
        drop_key,
        pop,
        unaos_kernel::pal::event_queue_depth()
    );
}

/// UVUG-10 `[uvug10] evq` pass throttle (~5 s at the metal ~250 Hz pump cadence) + the last-reported fold,
/// so an unchanged snapshot is not reprinted.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static UVUG10_EVQ_PASSES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const UVUG10_EVQ_EVERY: u64 = 1250;
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static UVUG10_EVQ_LAST_FOLD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// UVUG-9 shell-path input counters + throttle (see `uvug9_shell_input_witness`).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static UVUG9_SHELL_KEYS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static UVUG9_SHELL_PTRS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static UVUG9_SHELL_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// GUI-CLICK-2: rate-limited (~5 s) `[click2] input left for app` witness — proves a press edge
/// arrived while a full-screen app owned the screen and was LEFT in EVENT_QUEUE for the app's own
/// pump_and_poll (rather than forwarded into the render task's channel). The click that exits vug
/// rides this path; the throttle keeps a held/chattering button from flooding serial.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn click2_left_witness() {
    use core::sync::atomic::Ordering;
    let now = unaos_kernel::arch::ms();
    let last = CLICK2_LEFT_LAST_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 5000 || last == 0 {
        CLICK2_LEFT_LAST_MS.store(now.max(1), Ordering::Relaxed);
        serial_println!("[click2] input left for app");
    }
}

/// GUI-CLICK-2 (scope addition): rate-limited (~5 s) `[click2] depth` witness — the live GUI_CHANNEL
/// queue depth (`GUI_SENT - GUI_RECV`) plus lifetime forwarded/received totals, so the metal serial
/// carries the channel-saturation curve directly. Printed ALWAYS (both app-active and idle passes),
/// so the fps-decay-under-vug mechanism is proven rather than inferred: depth spiking toward the
/// 64-slot cap while an app runs is the backlog the SCREEN_APP_ACTIVE gate now prevents. (Exact
/// `pal::EVENT_QUEUE` depth and heap-free would need accessors in pal.rs / allocator.rs — outside
/// this arc's lane — so they are omitted here; GUI_CHANNEL depth is the direct suspect.)
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn click2_depth_witness() {
    use core::sync::atomic::Ordering;
    // Fire on pass 0, then once per CLICK2_DEPTH_EVERY passes — timer-independent (see the static's
    // doc: raspi4b's stuck ms() would defeat a wall-clock throttle).
    let pass = CLICK2_DEPTH_PASSES.fetch_add(1, Ordering::Relaxed);
    if pass % CLICK2_DEPTH_EVERY == 0 {
        let sent = GUI_SENT.load(Ordering::Relaxed);
        let recv = GUI_RECV.load(Ordering::Relaxed);
        let app = SCREEN_APP_ACTIVE.load(Ordering::Relaxed);
        serial_println!(
            "[click2] depth gui_chan={} (sent={} recv={}) app_active={}",
            sent.wrapping_sub(recv), sent, recv, app
        );
    }
}

/// WHEEL — the `[wheel1]` census line: `decoded` nonzero wheel deltas, `routed` into a focused EL0
/// app's ring, `nofocus` dropped because nothing was focused, and the sign of the last delta.
///
/// EDGE-TRIGGERED, not periodic, and that is the whole design. `[click2]` fires every N passes because
/// queue depth is a level that is interesting even when it is not moving; a wheel census is not — it
/// is all zeros on every boot that never touched a wheel, which is every automated gate and most
/// sittings. A periodic print would therefore add a line to the knob-off serial log for a subsystem
/// that did nothing, and this track's regression suite counts lines. So the line fires ONLY when the
/// census has actually advanced since the last print, which means: on a boot with no wheel input it is
/// never emitted at all, and on a boot with wheel input it is emitted for every change and no more.
/// Reachability on a gate that cannot deliver a wheel is therefore proved by `strings` on the image,
/// not by the log — stated plainly rather than dressed up as a behavioural pass.
///
/// Called from BOTH pump destinations — the focused-app router branch and the shell drain — because
/// the two answer different halves of the question: the router branch is where a wheel can be routed,
/// and the shell branch is where a wheel arrives when there is nobody to route it to.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn wheel1_witness() {
    use core::sync::atomic::Ordering;
    /// The `decoded + routed + nofocus` sum at the last print. A sum is sufficient as the change
    /// detector: all three counters are monotonic, so the sum advances iff any one of them did.
    static LAST_TOTAL: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let (decoded, routed, nofocus, last) = unaos_kernel::pal::wheel_census();
    let total = decoded.wrapping_add(routed).wrapping_add(nofocus);
    if total != LAST_TOTAL.swap(total, Ordering::Relaxed) {
        serial_println!(
            "[wheel1] decoded={} routed={} nofocus={} last={}",
            decoded, routed, nofocus, last
        );
    }
}

/// INWEDGE — the `[inwedge]` recurrence witness: how many of the input router's panel-geometry reads
/// completed, and how many were REFUSED because `video::WRITER` was held elsewhere at that instant.
///
/// A refusal is the boot-8 window, entered and survived. Before this arc that same instant was a
/// blocking acquire from a preemptible task on the input core, and the capture shows what it cost: the
/// lock left held across a dispatch, then the IRQ-context printer of the very next timer tick spinning
/// on it forever with interrupts masked, taking `input`, `usb-pump`, `rx-backstop` and `status-tick`
/// down together. So a nonzero `refused` is not a fault line — it is the ONE thing that says the race
/// is real on this hardware and that the machine walked away from it. Zero says the window was never
/// even entered on this boot, which is the common case and is why the line is EDGE-TRIGGERED: it is
/// silent on every boot that never contended, including every automated gate, so it adds no line to
/// the knob-off serial log for a subsystem that did nothing.
///
/// Called from the same two pump destinations as `[wheel1]`, for the same reason.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn inwedge_witness() {
    use core::sync::atomic::Ordering;
    /// The refusal count at the last print. Only REFUSALS gate the line: `read` advances on every
    /// pointer report of a live sitting, and a line per report would be a flood.
    static LAST_REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let (read, refused) = inwedge_census();
    if refused != LAST_REFUSED.swap(refused, Ordering::Relaxed) {
        serial_println!(
            "[inwedge] panel-lock read={} refused={} — the input router declined a held WRITER instead of blocking on it (boot-8 wedge window, survived)",
            read, refused
        );
    }
}

/// INWEDGE — the QEMU-reachable proof. Holds `video::WRITER` and then drives the input router's OWN
/// panel-geometry read from the SAME core, asserting it comes back REFUSED (clamped to 0) instead of
/// blocking — and that it comes back with the real geometry once the lock is released.
///
/// WHY THIS IS A REAL GATE AND NOT A TAUTOLOGY. At the base sha this leg does not fail, it HANGS: the
/// old `pal_width_hint` was `WRITER.lock()`, a blocking acquire on a lock this function is holding, on
/// one core. That hang IS the boot-8 wedge, reproduced deterministically on a QEMU that can deliver no
/// HID at all — the metal capture needed a pointer report and a timer tick to line up, this needs
/// neither. Runs once on the BSP, before the input/render tasks are spawned, so nothing else can be
/// touching `WRITER` and the census it reads is its own.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn inwedge_selftest() {
    /// LOCKFIX — released-half attempts. The old assertion was `read2 == read0 + 1` off a SINGLE
    /// released read, which is a race against the live APs rather than a statement about this
    /// kernel: any secondary holding `WRITER` for its own present at that instant makes our
    /// non-blocking read refuse (`free_w == 0`, `read2 == read0`) and the leg prints FAIL on a
    /// correct kernel. The read is idempotent and costs a try_lock, so retry it — a kernel whose
    /// released read genuinely cannot succeed will exhaust all 64 and still convict.
    const RELEASED_TRIES: u32 = 64;
    let (read0, refused0) = inwedge_census();
    let (refused_w, refused_h) = {
        let _held = unaos_kernel::video::WRITER.lock(); // the holder the router must not block on
        (pal_width_hint(), pal_height_hint())
    };
    let (_, refused1) = inwedge_census();
    // Taken BEFORE the released half so the retry below has something to compare against, and with a
    // blocking acquire because this core is unmasked and holds nothing — the one place in this leg
    // where waiting is legal, and the statement of what the released read must reproduce.
    let real = unaos_kernel::video::WRITER.lock().info().width as i32;
    let mut free_w = 0;
    let mut read2 = read0;
    let mut tries = 0;
    while tries < RELEASED_TRIES {
        tries += 1;
        free_w = pal_width_hint();
        read2 = inwedge_census().0;
        if free_w == real && read2 > read0 {
            break;
        }
    }
    // The HELD half keeps its exact go-red: BOTH reads taken against a lock this core holds must
    // come back clamped to 0 AND counted as refusals. `>=` on the refusal delta only tolerates an AP
    // refusing alongside us; it cannot excuse a read of ours that succeeded, because a successful
    // read would have returned the real geometry into `refused_w`/`refused_h` and failed `== 0`.
    let declined = refused_w == 0 && refused_h == 0 && refused1 >= refused0 + 2;
    let recovered = free_w == real && read2 > read0;
    serial_println!(
        ":: INWEDGE: router panel-lock — held: w={} h={} refused+{} | released: w={} real={} read+{} tries={} :: {} ::",
        refused_w, refused_h, refused1 - refused0, free_w, real, read2 - read0, tries,
        if declined && recovered { "PASS" } else { "FAIL" }
    );
}

/// M5 (bare-metal aarch64): keyboard input as a scheduled kernel service. The OS runs its own input
/// on the scheduler: instead of the BSP polling the PL011 inline, this kernel thread on a secondary
/// core drains bytes from the UART RX FIFO and `send`s each as a Key event over GUI_CHANNEL to the
/// render service (M5b). Never returns (a service task).
///
/// M5c: on metal it is INTERRUPT-DRIVEN — the PL011 RX interrupt (routed to this core by the BSP)
/// wakes it via `serial::RX_READY`, so the core WFI-idles until a keystroke instead of tick-polling.
/// In QEMU raspi4b no Group-1 IRQ is delivered (`is_live()` false), so it falls back to a cooperative
/// poll loop (the RX ISR never fires there). The two paths differ only in how the drain is woken.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn input_service(_: usize) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::arch::serial;

    if unaos_kernel::arch::timer::is_live() {
        // Interrupt-driven (metal). The BSP already enabled + routed the GIC SPI to this core; arm
        // the PL011's own RX interrupts, then block until the ISR posts RX_READY.
        serial::enable_rx_interrupt();
        loop {
            assert!(serial::RX_READY.wait(), "input service ran off a scheduled task");
            // Confirm (once, off the ISR) that a real RX interrupt actually fired on this board —
            // distinguishes an interrupt wake from a backstop poll.
            if serial::RX_IRQ_SEEN.load(Ordering::Relaxed) && !RX_LOGGED.swap(true, Ordering::Relaxed)
            {
                serial_println!(":: INPUT: PL011 RX interrupt live — keyboard is interrupt-driven ::");
            }
            // SERIAL-FOCUS — THE SITE. This loop used to be `gui_send(Event::Key(byte))`, which is
            // where the serial wire lost every argument with GUI focus: a blocking `send` into a
            // channel whose consumer parks for the whole life of a foreground command. Now the byte
            // goes to the shell's own inbox and the send, if it happens at all, is one coalesced
            // wake token. Draining the FIFO to completion is unchanged and is now unconditionally
            // safe — `serial_to_shell` has no blocking edge, so this loop can never stall holding a
            // re-arm that the ISR is waiting on.
            while let Some(byte) = unaos_kernel::arch::poll_input() {
                serial_to_shell(byte);
            }
            serial::rearm_rx_interrupt(); // re-enable IMSC (no ICR — keeps a straggler's timeout)
            // Close the drain/re-arm gap: if a byte landed meanwhile, wake ourselves to drain it
            // rather than wait for the next receive-timeout.
            if serial::rx_pending() {
                serial::RX_READY.post();
            }
            // PIUSB-26: the xHCI pump no longer rides this UART wake. PIUSB-23 pumped here, but the
            // metal wake cadence is the RX ISR (keystrokes) or the ~5 Hz rx-backstop poke — so pointer
            // reports batched to ~5 fps ("very very slow", P33). The dedicated `usb_pump` task now
            // drains the controller at ~4 ms, leaving this keyboard/UART interrupt path untouched.
        }
    } else {
        // Poll-nap fallback (QEMU raspi4b: the RX ISR never fires). Cooperative — the AP's run() keeps
        // re-dispatching us; sleep_ticks would park forever with no timer IRQ to wake it.
        //
        // PULSE-STRIP: this branch also carries the strip's 1 Hz refresh pulse. On metal that pulse is
        // the `status-tick` task, which is timer-gated and therefore NOT spawned here — so before this
        // arc the status strip only ever refreshed in QEMU when a key arrived, and an always-running
        // pulse would have been a frozen picture under the gate. Riding the existing poll-nap costs no
        // task (KILLBOUND bounds the table at 8) and no timer: a wall-clock compare per cooperative
        // pass. Gated on SCREEN_APP_ACTIVE for the same reason `status_tick` is — while a full-screen
        // app owns the panel the render task is blocked inside dispatch_command and cannot drain
        // GUI_CHANNEL, so an ungated 1 Hz post would slowly fill the 64-slot channel.
        let mut strip_pulse_ms = unaos_kernel::arch::ms();
        loop {
            // SERIAL-FOCUS — the poll-nap twin of the interrupt branch's site above, same seam and
            // same reasoning. (QEMU raspi4b's `-serial file:` chardev is write-only, so `poll_input`
            // returns `None` on every pass here and this loop is inert for the whole gate battery —
            // which is why the QEMU proof of this arc is the `[serfocus]` fixture, driven through
            // the same `shell_inbox` seam, and not the wire.)
            while let Some(byte) = unaos_kernel::arch::poll_input() {
                serial_to_shell(byte);
            }
            let now = unaos_kernel::arch::ms();
            if now.wrapping_sub(strip_pulse_ms) >= unaos_kernel::ui_status::PSTRIP_PERIOD_MS {
                strip_pulse_ms = now; #[cfg(feature = "witness")] shellup_census_maybe(); // SHELLUP — the poll-nap TWIN of the census call in `status_tick`, and the only one the QEMU gate can reach: `status-tick` is timer-gated at spawn and QEMU raspi4b delivers no Group-1 IRQ, so on the battery that task does not exist. Same ~250 ms strip cadence, same one-shot census. ⚠ FOLDED, `#[cfg]` on the statement — PARITY §5.3.
                if !SCREEN_APP_ACTIVE.load(Ordering::Relaxed) {
                    gui_send(unaos_kernel::pal::Event::Timer);
                }
            }
            // PIUSB-23: pump xHCI + bridge decoded HID keys into GUI_CHANNEL each cooperative pass
            // (QEMU raspi4b delivers no USB HID, so this is a cheap no-op there; on metal it consumes
            // the re-armed interrupt-IN completions the enumerate() pump no longer services).
            unaos_kernel::hidstall::pump_here(); unaos_kernel::hidstall::pass_begin(); pump_usb_into_gui(); hid_census_roll(); unaos_kernel::hidstall::pass_done(); /* F39HIDCENSUSPI (B1159): once a minute the [hid] census rolls mid-pass through hidstall::census_minute_on_pump (main.rs tail) */ // F39HIDPUMPARM (B1124): the QEMU raspi4b HID pass bracketed by the x86 pump's same three fns, so the gap split and the census's pump core read it (hidstall.rs tail). LINE-NEUTRAL fold, code first
            #[cfg(all(feature = "login", feature = "desktop_firmware"))]
            { unaos_kernel::callout::posts(); } // ELESSAR (SR10297): QEMU raspi4b's site (no usb-pump, no desk-start: inline)
            unaos_kernel::arch::sched::yield_now();
        }
    }
}

/// M5c liveness backstop (metal only): periodically wake the input service so keyboard input keeps
/// working — degraded to ~200 ms polling — even if the PL011 RX interrupt never delivers on some
/// board. On a working GIC the RX ISR wakes the input task at interrupt latency and this just
/// redundantly pokes an empty FIFO (cheap). Never returns.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn rx_backstop(_: usize) {
    // SPIN-4: phase markers — every prior theory about WHERE this task stalls (semaphore lock,
    // run-queue lock, LL/SC false sharing) died with clean witnesses while the stall persisted.
    // The task now states its own position: [spin1] prints phase+loops, so the stalled call names
    // itself. 1 = about to sleep, 2 = returned from sleep / entering post.
    use unaos_kernel::arch::sched::{RX_BS_LOOPS, RX_BS_PHASE};
    use core::sync::atomic::Ordering;
    loop {
        RX_BS_PHASE.store(1, Ordering::Relaxed);
        unaos_kernel::arch::sched::sleep_ticks(50); // ~200 ms at the 250 Hz per-core tick
        RX_BS_PHASE.store(2, Ordering::Relaxed);
        unaos_kernel::arch::serial::RX_READY.post();
        RX_BS_LOOPS.fetch_add(1, Ordering::Relaxed);
    }
}

/// M5b (bare-metal aarch64): the GUI/render service — the interactive OS as a scheduled kernel task.
///
/// Runs on a secondary core (NOT the BSP): builds the double-buffered `Screen` + `Console` over the
/// framebuffer the BSP initialised in `WRITER` (and detached fbcon from), paints the first frame, then
/// blocks on GUI_CHANNEL for keyboard events from the input service (a cross-core `recv`) and
/// dispatches each through the shared `handle_key`, presenting the damaged region after each. Never
/// returns. Together with `input_service` this is "the OS runs on its own scheduler": input + render
/// are scheduled kernel threads communicating over a Channel, and the BSP is freed from the GUI loop.
///
/// Blocking on `recv` (vs a poll-nap) means whenever there is no input this task is off the run queue
/// entirely and its core WFI-idles; it wakes only when the input service sends, via the reschedule SGI.
/// GUI-CLICK-1: the view a screen point falls in, in the *shared* GUI model. The Pi/x86 panel is a
/// full-screen text console with the always-on status strip (`ui_status`) pinned to the bottom
/// line-pitch band — there are no windows/buttons/close-boxes in the shared model, so those are the
/// only two hit regions. `None` is impossible for an in-bounds point today (the two regions tile the
/// panel) but is kept so the witness can name a miss if the model later grows insets.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
#[derive(Clone, Copy)]
enum Click1Hit {
    /// The bottom status strip (host / lease IP / wall clock) — `ui_status`'s one-line band.
    Status,
    /// The console / shell text area — the focused interactive view.
    Console,
}

#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
impl Click1Hit {
    fn name(self) -> &'static str {
        match self {
            Click1Hit::Status => "status",
            Click1Hit::Console => "console",
        }
    }
}

/// GUI-CLICK-1: hit-test a cursor position against the shared GUI model. Mirrors `ui_status::draw`'s
/// geometry exactly (`band_y = height - line_h`) so the strip's drawn band and its click target can
/// never disagree. A point on or below `band_y` hits the status strip; everything above it is the
/// console. Read-only — takes the same public `metrics()`/`height()` the strip draw uses.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn click1_hit_test(y: i32, pal: &unaos_kernel::pal::TargetPal<'_>) -> Option<Click1Hit> {
    use unaos_kernel::pal::GneissPal;
    let h = pal.height() as i32;
    let line_h = pal.metrics().line_h as i32;
    let band_y = h.saturating_sub(line_h);
    if y < 0 || y >= h {
        None
    } else if y >= band_y {
        Some(Click1Hit::Status)
    } else {
        Some(Click1Hit::Console)
    }
}

/// GUI-CLICK-1: rate-limited (~10 Hz) `[click1]` serial witness of a click reaching GUI dispatch —
/// the cursor position, the button bitmask that produced the press edge, and the hit target's name
/// (or `none` for a miss). Rare vs motion, but throttled so a chattering switch can't flood serial.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn click1_witness(x: i32, y: i32, mask: u8, hit: Option<Click1Hit>) {
    use core::sync::atomic::Ordering;
    let now = unaos_kernel::arch::ms();
    let last = CLICK1_LAST_LOG_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 100 || last == 0 {
        CLICK1_LAST_LOG_MS.store(now.max(1), Ordering::Relaxed);
        let target = hit.map(Click1Hit::name).unwrap_or("none");
        serial_println!(
            "[click1] x={} y={} btn=0b{:08b} hit={}",
            x, y, mask, target
        );
    }
}

/// GUI-CLICK-1: dispatch a pointer-button report to the shared GUI model. Called from the render
/// task's `Button` arm with the current sprite position (`pal::cursor::pos`). Acts on a PRESS edge
/// only — a bit that went 0→1 since the last report (`CLICK1_PREV_MASK`) — so a press+release fires
/// once and a held drag doesn't re-fire. On a press it hit-tests the cursor and delivers a click to
/// the hit view: the console is the focused interactive view, so a click on it reasserts the shell's
/// input line (focus/redraw — the same non-destructive activation the shared model already exposes,
/// mirroring vug's "a click is a keystroke-equivalent activation of the focused view"); a click on
/// the status strip only witnesses (it draws nothing interactive). Returns whether a repaint of the
/// console is owed. Never touches the key or motion paths.
///
/// SHELLWIN-PI — `backdrop_console` is the caller's answer to "is the shell still the desktop layer?".
/// The console-activation redraw below writes the prompt at PANEL coordinates, so once the shell is a
/// compositor window that redraw would paint shell glyphs straight back onto the scene the arc just
/// took them off — the SHELLNOTDESK regression, re-entered through the pointer instead of the keyboard.
/// On the desktop the hit-test and the `[click1]` witness still run (the wire keeps saying where the
/// click landed); only the backdrop write is withheld, and it is withheld because there is nothing
/// there to activate: a press that lands ON the shell window never reaches this function at all, being
/// consumed upstream by `wc_click_route`'s kernel-furniture arm.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn click1_dispatch(
    mask: u8,
    console: &unaos_kernel::console::Console,
    pal: &mut unaos_kernel::pal::TargetPal<'_>,
    backdrop_console: bool,
) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::pal::GneissPal;
    let prev = CLICK1_PREV_MASK.swap(mask, Ordering::Relaxed);
    // Newly-pressed bits: set now, clear before. No new press → nothing to dispatch (this is the
    // release edge, or an unchanged held state).
    let pressed = mask & !prev;
    if pressed == 0 {
        return;
    }
    let (x, y) = unaos_kernel::pal::cursor::pos(pal.width() as i32, pal.height() as i32);
    let hit = click1_hit_test(y, pal);
    click1_witness(x, y, mask, hit);
    if let (Some(Click1Hit::Console), true) = (hit, backdrop_console) {
        // Focus/activate the console: reassert its prompt + current input at the caret. Non-
        // destructive (submits nothing, mutates no shell state); makes the click visibly land.
        console.draw_input_line(pal);
    }
}

#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn render_pass<W: RenderWait>(w: &mut W) {
    use unaos_kernel::pal::GneissPal; // for pal.render()
    // FrameBuffer is Copy: take a handle and build the back-buffered surface. All drawing goes to
    // cached RAM; render() flushes only the damaged span to the framebuffer, cleaning the cache so
    // the (non-snooping) VideoCore scan-out sees it.
    let front_fb = *unaos_kernel::video::WRITER.lock();
    let mut screen = unaos_kernel::video::Screen::new(front_fb);

    // SHELLWIN-PI — does the Pi desktop own the backdrop on this build? Captured ONCE, exactly as the
    // x86 service captures `desktop_uefi::is_active()`, so every arm below reads one stable answer.
    //
    // When it is true the SCENE owns the glass and the live text shell comes off it. That sentence is
    // a bigger change on this arch than on x86, because on the Pi the shell's whole-panel
    // `clear_screen` was the ONLY writer that ever made a non-window panel pixel read `DESKTOP_BG` —
    // `wcf`'s chrome-truth probe reported exactly that as NOCLEAR ("no aarch64 panel-wide DESKTOP_BG
    // clear; desktop_uefi is x86+wc"), and it read as a desktop only because `console::Console::BG` and
    // `wm::DESKTOP_BG` are the same number by coincidence. The desktop write is deliberate and NAMED
    // on this arch now, which is the arc the NOCLEAR note asked for.
    //
    // NOTE the backdrop is NOT claimed here. `desktop` says this BUILD runs a desktop; the pass that
    // CLAIMS the glass is the mint arm in the drain loop, once `desktop_firmware::armed()` reports the witness
    // cascade done. Claiming it at task start would leave a backdrop going stale across the whole
    // cascade, and the first keystroke arriving before the arming would splash a whole-panel
    // `console.draw` across a scene nothing would repaint.
    #[cfg(feature = "desktop_firmware")]
    let desktop = desktop_owns_backdrop();
    #[cfg(not(feature = "desktop_firmware"))]
    let desktop = false;

    let mut pal = unaos_kernel::pal::TargetPal::new(&mut screen); #[cfg(feature = "login")] unaos_kernel::fs::users::boot_session(desktop); // LOGIN13 M1 (R63, rmbp-ledger B189) — the x86 site's sibling: boot to the ROOT desktop, never to the login screen (see `fs::users::boot_session`). ⚠ LINE-NEUTRAL fold.
    let mut console = unaos_kernel::console::Console::new();

    // SHELLWIN-PI — the live shell's OWN compositor window. Flat locals for the service's life, for
    // the reason the x86 twin gives: a persistent `TargetPal` borrows its `Screen`, and a per-keystroke
    // `TargetPal::new` would also spam the once-per-surface `:: UI1:` line. `_shell_store` is bound and
    // never read again ON PURPOSE — the `wm` row holds a raw pointer into its heap buffer, and this
    // task never returns, so the binding IS the lifetime. Knob-off (`desktop_firmware` off) not one of these
    // bindings exists and the shell keeps painting the panel exactly as it always did.
    // They start EMPTY and cost nothing: the window is minted LATER, by the lazy arm in the drain
    // loop, once `video::desktop_firmware::armed()` says the boot witness cascade has released the panel. See
    // that arm — the ordering is not a nicety, it is 4 of the 108 regression witnesses.
    #[cfg(feature = "desktop_firmware")]
    let (mut _shell_store, mut shell_screen, mut shell_console, mut shell_id) = (
        alloc::vec::Vec::new(),
        unaos_kernel::video::Screen::direct(unaos_kernel::video::FrameBuffer::new()),
        unaos_kernel::console::Console::new(),
        unaos_kernel::video::wm::WIN_NONE,
    );
    #[cfg(feature = "desktop_firmware")]
    let mut shell_pal = unaos_kernel::pal::TargetPal::new(&mut shell_screen);
    #[cfg(feature = "desktop_firmware")]
    let mut shell_dirty = false;
    // One decline is final. `open_shell_window` already named the reason on the wire; retrying it
    // every pass would turn a full heap into a serial flood.
    #[cfg(feature = "desktop_firmware")]
    let mut shell_declined = false;

    // SHELLWIN-PI — UNCHANGED, and deliberately so. At boot the shell still draws the panel on every
    // build: the whole-panel `console.draw` that made the shell the Pi's wallpaper stops being the
    // desktop at the ARMING pass, not here, because until the witness cascade has released the panel
    // there is no desktop for it to be off of. This is the same pre-takeover state x86 shows.
    console.draw(&mut pal);
    // PI-UI-2: the always-on GUI status strip (hostname / lease IP / UTC wall clock). Drawn AFTER the
    // console each frame so it sits on top; refreshed at ~1 Hz by the `status_tick` task, which pings
    // GUI_CHANNEL with an Event::Timer so this loop re-renders even with no keyboard input. Reads only
    // public snapshot accessors (clock::now / net_phy::settled_ipv4) — no net/clock lock in this path.
    unaos_kernel::ui_status::draw(&mut pal);
    pal.render();
    serial_println!(":: UI2: status strip armed (host+ip+time, 1 Hz) ::");

    // PIUSB-24: whether the cursor was drawn last pass, so the auto-hide transition erases the sprite
    // exactly once when the ~1.5 s idle expires (mirrors the x86 console loop's CURSOR-HIDE). The
    // status_tick Timer pulse (~1 Hz) provides the periodic wake this check rides on.
    let mut cursor_was_visible = false;

    // SCHED-6 — dirty-flag frame pacing. The pre-SCHED-6 loop recomposed the status strip
    // (`ui_status::draw`: a heap `format!` of host/ip/clock + a full-width band fill + a glyph run)
    // AND presented (`pal.render`) on EVERY inbound event. A USB mouse re-emits an interrupt-IN
    // report every 8-10 ms whether or not it moved (and some send a null Mouse{0,0} at rest), so at
    // idle the render core recomposed the strip ~100-125×/s for no visible change — c0 pegged at
    // ~96-100% (P33). Now: pointer/button events move only the (cheap) cursor sprite and present;
    // the strip is recomposed ONLY when its content can have changed — the 1 Hz status-tick Timer
    // pulse — or when a Key redrew the console beneath it (so it stays on top). No-op pointer reports
    // (null relative motion / an unchanged absolute position) draw nothing and do not present. A pass
    // presents at most once, and only if something was actually drawn. Cursor latency is preserved:
    // a real pointer report still redraws the sprite and presents in the same pass.
    let mut last_abs: Option<(i32, i32)> = None;
    // RENDCONV — the pass census USED to keep its four accumulators here, as plain locals of this
    // body (`s6_passes` / `s6_composites` / `s6_cyc` / `s6_last_ms`). They are state of the WAITING
    // DISCIPLINE, not of the pass: the three members count the same three quantities against three
    // different clocks and print them on three different wire families (`[sched6]` on `arch::ms`,
    // `[schedx86]` on the same millisecond clock but out of SHARED statics, `[render] census` on
    // CNTPCT). So they moved into the `RenderWait` impl behind `w`, and the pass reports to it once
    // per pass through `w.census(presented, cyc)` at the tail. See `ChannelWait`, this file's end.

    loop {
        // RENDCONV — **THE WAITING AXIS.** The pass no longer names a primitive: it asks the
        let wake = w.wait();
        // discipline what woke it — `ChannelWait` blocks in `GUI_CHANNEL.recv()` and charges the
        let t0 = unaos_kernel::arch::now_cycles(); #[cfg(feature = "livecon")] unaos_kernel::video::fbcon::console_live_service(); // LIVECON — THE PORT. The console window's presents come off print context (`fbcon::present_deferred`) and land HERE, on the one core that drives the compositor, at this pass's cadence — which is the arc `video/pidesk.rs`'s live-console ledger names. `console_live_service` is a readback bracket around the hook x86's `usbdebug` service loop has called since FBCON-PACE (`fbcon::console_service`) — the service call is unchanged and the bracket only counts presents that actually happened, which is what the one-line `[wc-x] livecon census` proof is read off. It is the PACED take, not a forced flush: `console_service` can only move a present earlier within the frame it was already going to happen in, it is free on a clean ledger (`pend_take` -> `Owed::Nothing`, nothing composited), and it is a no-op on every build where the console is not routed into a window. Top of the pass and not the tail, because a pass has many exits and a deferred band must not be able to miss one. ⚠ FOLDED onto an existing line — `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof and panic `Location` records embed line numbers (PARITY §5.3); knob-off the statement does not exist and no line moves.
        #[cfg(feature = "witness")] SHELLUP_RENDER_HB.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // SHELLUP — the render task's LIVENESS beat, read by the `[shellup]` census from the input core. It has to be a shared counter and not a local, because the question the census exists to answer is asked from a DIFFERENT task about a task that may already be dead — boot 10 dropped this one 17 log lines after it started (flight 2) and the census must still be able to say so. ⚠ FOLDED and `#[cfg]`-ON-THE-STATEMENT: `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof, so the beat must add no source line (PARITY §5.3) AND leave no MIR statement behind knob-off (quarry.md's inline-shim measurement — an empty call still moved the image). // RENDCONV — `s6_passes += 1;` stood at the HEAD of this line and is now charged by `ChannelWait::wait`, because a pass IS a wake and the discipline is what knows one happened. The beat below is untouched and must stay a LIVE statement: it is read by the `[shellup]` census from the INPUT core about a task that may already be dead, so commenting it out would silently blind the one instrument that can report this task dying. ⚠ LINE-NEUTRAL: the statement is unchanged, the note is appended.
        // `dirty` — did this pass draw anything that must be presented? `strip_dirty` — must the
        // status strip be (re)composed on top this pass?
        let mut dirty = false;
        // PULSE-STRIP: the strip has two redraw reasons and they are NOT the same reason.
        // `strip_force` — something repainted the band underneath it (a console redraw on Key, a view
        // redraw on Button); the strip owes an unconditional redraw on top, from cached loads.
        // `strip_tick`  — the 1 Hz refresh pulse; sample the meters and redraw ONLY if the composed
        // line or a quantized per-core load changed. This is the dirty-pacing split.
        let mut strip_dirty = false;
        let mut strip_tick = false;
        // SHELLWIN-PI — **is the shell a WINDOW as of this pass?** ONE predicate, read by both input
        // arms below, and it is deliberately NOT `desktop`. `desktop` says this BUILD runs a desktop;
        // this says the hand-off has actually HAPPENED. Between task start and the arming pass the
        // shell still owns the panel — the honest pre-facade state — so until then the keystroke and
        // the click must both go on behaving exactly as they did before this arc. Sampled HERE, ahead
        // of the mint arm further down that can flip `shell_id` within this same pass, so every arm in
        // one pass agrees about which surface it is talking to.
        #[cfg(feature = "desktop_firmware")]
        let windowed = desktop && shell_id != unaos_kernel::video::wm::WIN_NONE;
        #[cfg(not(feature = "desktop_firmware"))]
        let windowed = false;
        match wake { Wake::Tick => strip_tick = true, Wake::Input(ev) => match ev {
            unaos_kernel::pal::Event::Key(c) => { #[cfg(feature = "login")] if unaos_kernel::fs::users::screen_key(c) { continue; } // LOGIN M3 — the screen takes the key before the shell window or the panel. ⚠ LINE-NEUTRAL append.
                // SHELLWIN-PI — route the keystroke to its home. A key reaches this task only when
                // `pump_usb_into_gui` found `user_input_active() == 0`, i.e. the keyboard belongs to
                // the SHELL. On the Pi desktop the shell is a WINDOW, so it is dispatched into that
                // window's own `Console`/`TargetPal` and the backdrop scene is never typed on; the
                // window's surface is flushed and composited once per drained burst at the tail. Off
                // the desktop (`desktop_firmware` off, or the window declined) the shell is still the panel and
                // this is the pre-arc line unchanged, `dirty`/`strip_dirty` and all.
                //
                // Note which flags do NOT get set on the window path: the PANEL was not drawn on, so
                // there is nothing for `pal.render()` to flush and no strip band to repair. Setting
                // `dirty` there would present the whole backdrop on every keystroke — the exact
                // per-key full-panel cost SCHED-6's dirty pacing exists to refuse.
                if windowed {
                    #[cfg(feature = "desktop_firmware")]
                    {
                        handle_key(c, &mut shell_console, &mut shell_pal);
                        shell_dirty = true;
                    }
                } else {
                    handle_key(c, &mut console, &mut pal);
                    // The console may repaint into the strip's bottom band — redraw the strip on top.
                    dirty = true;
                    strip_dirty = true;
                }
            }
            // CURSOR-1: pointer motion moves the SHARED pointer state (`pal::cursor`, which
            // `click1_dispatch` and the compositor both read) and repaints the system cursor into
            // the FRONT framebuffer via `video::cursor` — save-under, one glyph cell, on top of the
            // console and every window. It deliberately does NOT set `dirty`: the sprite bypasses
            // the `Screen` back buffer entirely, so a pointer report costs a save + a few small
            // fills over one cell, not a `Screen::flush` of the sprite's damage box. The pre-CURSOR-1
            // code drew into the back buffer and erased with a hard-coded 0x1E1E1E, which is neither
            // the desktop colour nor on top of a window.
            unaos_kernel::pal::Event::Mouse { x, y } => {
                // Relative motion (boot-mouse proto). A null report (no delta) is the idle-mouse
                // keep-alive — draw nothing, do not present.
                if x != 0 || y != 0 {
                    unaos_kernel::pal::cursor::move_rel(
                        x,
                        y,
                        pal.width() as i32,
                        pal.height() as i32,
                    );
                    unaos_kernel::video::cursor::repaint();
                }
                #[cfg(feature = "desktop_firmware")] unaos_kernel::video::capture::feed(ev); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::wm::drag_route_tail(ev); #[cfg(feature = "desktop_firmware")] unaos_kernel::arch::aarch64::syscall::arm_resize_hover(ev); // DROPTYPES (B477): the capture's motion on the shell path, after the cursor moved. DRAG-PI M3 — STEER a live grab from the SHELL path, and it has to be HERE rather than in the drain that forwarded this event. On this arch the shell's cursor is applied one `GUI_CHANNEL` hop downstream — by this very arm — so a tail call in `pump_usb_into_gui` would read the position as of the PREVIOUS report and the window would trail the arrow by one report for the whole gesture. The render task is where the cursor becomes current, so it is where the window is allowed to follow it. Reached for kernel-band and focus-exempt rows, whose chrome arm hands the keyboard to the shell.
            }
            unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                // Absolute report (0..=32767 HID space), same shared sprite. An unchanged position
                // is an idle keep-alive — skip it (no motion, no repaint).
                if last_abs != Some((x, y)) {
                    last_abs = Some((x, y));
                    unaos_kernel::pal::cursor::set_abs(x, y, pal.width() as i32, pal.height() as i32);
                    unaos_kernel::video::cursor::repaint();
                }
                #[cfg(feature = "desktop_firmware")] unaos_kernel::video::capture::feed(ev); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::wm::drag_route_tail(ev); #[cfg(feature = "desktop_firmware")] unaos_kernel::arch::aarch64::syscall::arm_resize_hover(ev); // DROPTYPES (B477): the capture's motion on the shell path, after the cursor moved. DRAG-PI M3 — the absolute twin of the arm above, same reasoning and same seam.
            }
            // GUI-CLICK-1: a Button report carries no cursor motion — dispatch it against the shared
            // GUI model at the current sprite position (hit-test → deliver to the hit view). Press
            // edges only; the console's activation is a non-destructive focus/redraw of its input
            // line. Emits the rate-limited `[click1]` witness. Key/motion paths are untouched.
            unaos_kernel::pal::Event::Button(mask) => {
                click1_dispatch(mask, &console, &mut pal, !windowed);
                dirty = true;
                // A click may activate/redraw a view under the strip band — keep the strip on top.
                strip_dirty = true;
            }
            // RENDCONV — the `Event::Timer` arm that used to sit here (`strip_tick = true`) is what
            // `Wake::Tick` means, and it is now the outer arm on the line that opens this match. The
            // furniture cadence is a property of the discipline — the strip pulse on this member, the
            // input service's own pulse on the folding one, a CNTPCT compare on a polled terminus — so
            // the pass reads ONE answer and the impl decides what produced it. Other events: nothing.
            #[cfg(all(feature = "login", feature = "desktop_firmware"))] unaos_kernel::pal::Event::Char(ch) => { if unaos_kernel::fs::users::screen_up() && !unaos_kernel::video::dialog::over_screen() { let _ = unaos_kernel::video::crystal::login::consume_char(ch); } } _ => {} // CHARREPEAT (LEDGER SR156): the Pi's login password takes a layout CHARACTER (the Key arm's `screen_key` twin; the screen paints itself, as on a consumed key); otherwise dropped, as before. ⚠ LINE-NEUTRAL fold, code first.
        }}
        // SERIAL-FOCUS — **THE CONSUMER SIDE OF THE SOURCE SPLIT.** The shell's serial inbox is
        // drained here, on every pass, unconditionally, and the bytes are dispatched through the
        // SAME `handle_key` the USB keyboard reaches — into whichever surface `windowed` says the
        // shell is on, so a serial keystroke and a USB keystroke can never disagree about where the
        // shell lives. This is the "always reaches the shell" half of the arc: nothing here consults
        // `user_input_active()`, because a byte that got this far was never in the focus-routed
        // pipeline to begin with.
        //
        // POSITION IS THE DESIGN, and it is AFTER the `match`, not before it. The `Event::Key` arm
        // above can enter `dispatch_command` and stay there for the whole life of a foreground
        // command — the state in which `render_service` cannot `recv` and in which the pre-arc code
        // deadlocked its own input task. Draining HERE means the very pass that returns from that
        // command takes the entire backlog that accumulated during it, before parking again: a
        // command typed over the wire while an app owned the panel executes the instant the app
        // exits, with no wake token needed and no ~1 Hz strip pulse to wait for. Draining before the
        // `match` would have missed exactly that case, which is the case the blocker is about.
        //
        // The flag is cleared BEFORE the drain, never after: a byte arriving mid-drain must be able
        // to arm a fresh wake, or it could be the one that sits in the ring until the next unrelated
        // event. Clearing after would swallow that arming.
        //
        // BOUNDED ON THIS SIDE TOO, at one ring-full per pass. `offer` can keep running on the input
        // core while this drains, so an unbounded `while let` is a loop whose exit condition another
        // task controls — the shape of every freeze this campaign has had to unpick. `CAP` is the
        // most that can be owed at the top of any pass; anything offered after that is this pass's
        // successor's work, and the ring still holds it in order.
        SERIAL_WAKE_PENDING.store(false, core::sync::atomic::Ordering::Release);
        let mut serial_budget = unaos_kernel::arch::serial::shell_inbox::CAP;
        while serial_budget > 0 {
            let Some(b) = unaos_kernel::arch::serial::shell_inbox::take() else { break };
            serial_budget -= 1; #[cfg(feature = "login")] if unaos_kernel::fs::users::screen_key(b) { continue; } // PIDESKQEMULIST (rmbp-ledger B894): the serial inbox asks the login screen first, as every other key route does (:1905, :2965, :5436) — R63/BP-boot-7: a UART byte never reaches the shell while the screen is up. LINE-NEUTRAL append, code first
            if windowed {
                #[cfg(feature = "desktop_firmware")]
                {
                    handle_key(b, &mut shell_console, &mut shell_pal);
                    shell_dirty = true;
                }
            } else {
                handle_key(b, &mut console, &mut pal);
                dirty = true;
                strip_dirty = true;
            }
            serfocus_witness();
        }
        // CURSOR-HIDE: take the sprite off the panel once when the auto-hide delay expires
        // (reappearance is instant — the move_rel/set_abs arms above stamp the activity clock before
        // drawing). CURSOR-1: `undraw` restores exactly the pixels the sprite covered, so the hide
        // needs no present of its own — hence no `dirty`.
        let cursor_vis = unaos_kernel::pal::cursor::visible();
        if cursor_was_visible && !cursor_vis {
            unaos_kernel::video::cursor::undraw();
        }
        cursor_was_visible = cursor_vis;
        // Recompose the strip only when it was overdrawn (Key/Button) — unconditional, cached loads.
        console_launch_drain("render_service"); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::wm::scroll_service(); #[cfg(feature = "desktop_firmware")] unaos_kernel::procslot::tenant_gone_drain(); /* VUGF2 C1: the dead tenants' dialogs leave on the render pass every desktop_firmware build runs (dialog.rs gone_service) */ #[cfg(all(feature = "login", feature = "desktop_firmware"))] unaos_kernel::video::crystal::login::kb_arm_drain(); #[cfg(all(feature = "login", feature = "desktop_firmware"))] unaos_kernel::video::dialog::service(); /* ELESSAR (SR10297): the Pi's dialogs open here, in the render task that also takes their keys (x86: login::notice_service) */ if strip_dirty { // KEYBOOT3 (rmbp-ledger B856, seat grant): `kb_arm_drain` applies the Pi unlock worker's outcome each wake (one load while idle; knob-off erased; LINE-NEUTRAL, code before the comment). PIRENDERSCROLL (LEDGER SR181, BP-video-38): the thumb drag and the bar's hide run HERE, the Pi render pass's drain tail after `console_launch_drain` -- the Pi's ONE caller of `wm::scroll_service` (it ran only from `quarry::service` on a strip press before). Folded, line-neutral, code before the comment; knob-off the cfg erases it (PARITY.md 5.3).
            unaos_kernel::ui_status::draw(&mut pal);
            dirty = true;
        } else if strip_tick {
            // PULSE-STRIP: the paced path. `tick` samples the per-core meters at most once a second
            // and returns whether it actually drew; an unchanged strip on an unchanged panel adds no
            // present at all, which is what keeps the always-running pulse off the render core's back.
            dirty |= unaos_kernel::ui_status::tick(&mut pal); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::pulsewin::service(); // PULSEWIN — the pulse WINDOW is a second VIEW of the numbers `tick` has just published, so it repaints on the same cadence from the same envelope and never takes a second sample. It presents through its own `wm` row, not through `pal`, so it neither reads nor sets `dirty`. ⚠ FOLDED onto this line rather than added below it: `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof and panic `Location` records embed line numbers — PARITY.md §5.3.
        }
        // SHELLWIN-PI — MINT THE SHELL WINDOW, once, on the first pass after the desktop is armed.
        //
        // This lateness is the whole correctness of the arc on this arch, and it was MEASURED, not
        // designed: the first cut minted the window at the head of this task and
        // `UNAOS_PIDESK=1 ./arroyo kernel8-test` answered `MBENCH FAIL — 104/108`. The four misses
        // were the boot WITNESS CASCADE, not the shell — `[wc-j] vacate` and `[wc-j] move-once` read
        // vacated boxes back expecting `DESKTOP_BG` and found window (`overlap_px=30336`), `[wc-f]
        // twin` never cleared its probe strip, and `[clickroute]`'s hit-test lost its topmost row.
        // A half-panel row that exists from line 251 of the boot log sits across all of it.
        //
        // x86 never had to think about this because its latch already encodes the ordering: the
        // Kepler takeover happens after the cascade, so there "is the desktop up?" and "has the
        // cascade released the panel?" are accidentally the same question. On the Pi they are not,
        // and `video::desktop_firmware::armed()` is the second question asked in its own right.
        //
        // The wake is free: the strip pulse posts an `Event::Timer` every `PSTRIP_PERIOD_MS` from a
        // cooperative `yield_now` loop that needs no timer IRQ, so this fires within ~250 ms of the
        // cascade ending on metal and in QEMU raspi4b alike — no polling task, no new event variant.
        #[cfg(feature = "desktop_firmware")]
        if desktop
            && { shellwin_service_rearm(&mut shell_id, &mut shell_declined); shell_id == unaos_kernel::video::wm::WIN_NONE } // APPPIN (R49) — ⚠ SAME-LINE fold, line-NEUTRAL. The shell app's QUIT and LAUNCH on this body, inside the mint arm's own guard: a quit (the row gone under `shell_id`) clears the stale id and parks the arm SHUT (`shell_declined = true`); a launch (the dock's post) opens it (`shell_declined = false`) and the arm below mints on this pass through `open_shell_window`, rebinding the whole tuple. Sited on the `shell_id` term rather than above the `if` so no line is added; `desktop` is evaluated first and short-circuits. See the APPPIN block at this file's tail; the retired `pi_shell_reopen_drain` is deleted.
            && !shell_declined
            && unaos_kernel::video::desktop_firmware::armed()
        {
            let info = front_fb.info(); rast_demo_armed_once(); // RASTWIN-ARMED (PISPEC, PI23) — SAME-LINE fold, line-NEUTRAL: the first pass where `desktop_firmware::armed()` reads true starts the Pi cube ONCE on its own kernel task (never inline: 90 paced frames would stall this pass)
            match open_shell_window(info.width, info.height) {
                Some((store, fb, id)) => {
                    // SHELLWIN-PI — the BACKDROP hand-off, in the SAME PASS as the window. Until this
                    // moment the shell owned the panel exactly as it did before this arc (pre-arm is
                    // the Pi's honest "plumbing, not facade" state, and it is what x86 shows before
                    // its own takeover); from this moment the SCENE owns it. Claiming it HERE rather
                    // than at task start is what keeps the two coherent: a backdrop claimed at start
                    // goes stale across the whole cascade, and the first keystroke to arrive before
                    // the arming splashes a whole-panel `console.draw` over a scene nothing repaints.
                    //
                    // `clear_screen(DESKTOP_BG)` through the pal IS `Screen::paint_desktop_scene`:
                    // that method is `back.fill_screen(DESKTOP_BG)` + `mark_full()`, and
                    // `TargetPal::clear_screen` is `surface.fill_screen`, which is the same pair. The
                    // named method cannot be reached from here because `pal` holds the `&mut Screen`
                    // for this task's life — which is also why `screen.rs` needs no edit on this arc.
                    // When the lake scene replaces the flat fill the seam is one `TargetPal`
                    // passthrough, and this call site changes by one word.
                    pal.clear_screen(unaos_kernel::video::wm::DESKTOP_BG); unaos_kernel::video::retire_desktop_chrome(pal.width() as usize, pal.height() as usize); // REALDESK — the SAME statement retires the legacy backdrop tenants (`ui_status`'s pulse band and status line). It is here and not at task start for the reason the clear is: this is the only instant that is BOTH after the cascade and after `open_shell_window` actually returned a window, so on a panel whose decline leaves the shell owning the backdrop the instrument stays exactly where it is. ⚠ FOLDED — `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof and panic `Location` records embed line numbers; the argument is in PARITY.md §6.1 and at the tail of `video/mod.rs`.
                    dirty = true;
                    // Rebind the whole tuple, the shape the x86 reopen arm established: the store
                    // must outlive the row (which holds a raw pointer into it), the `Screen` is
                    // `direct` — NEVER `Screen::new`, whose infallible second surface-sized buffer is
                    // the allocation that OOM-panicked GR26's metal boot, and which on this arch
                    // would ask a 48 MiB heap for 2.2 MB it does not need — and the `TargetPal`
                    // re-borrows the new `Screen` (one `:: UI1:` line, the once-per-surface rule).
                    _shell_store = store;
                    shell_console = unaos_kernel::console::Console::new();
                    shell_console.mark_in_window();
                    shell_screen = unaos_kernel::video::Screen::direct(fb);
                    shell_pal = unaos_kernel::pal::TargetPal::new(&mut shell_screen);
                    shell_id = id; #[cfg(feature = "witness")] SHELLUP_SHELL.store(id as u64, core::sync::atomic::Ordering::Relaxed); unaos_kernel::video::dock::app_launched(unaos_kernel::video::dock::PinnedApp::Shell, id, "render_service", 1); // APPPIN — the mint arm IS this body's launch (boot and every tile relaunch), reported through the dock's one grammar. ⚠ FOLDED, CODE FIRST. // SHELLUP — publish the shell window's launch outcome for the `[shellup]` census. `shell_id` is a task LOCAL and the census runs on the input core, so without this store the one tenant the arc is named for is the one tenant the census could not name. ⚠ FOLDED, `#[cfg]` on the statement — PARITY §5.3.
                    // First frame: the prompt into the window's own surface, flushed and composited
                    // once through the owner-fenced present, so the operator has a live shell to
                    // click and type into from the moment the desktop appears.
                    shell_console.draw(&mut shell_pal);
                    shell_pal.render();
                    let _ = unaos_kernel::video::wm::present_outcome_owned(
                        id,
                        unaos_kernel::video::wm::KERNEL_OWNER_DESKTOP,
                    );
                    shell_dirty = false;
                    serial_println!(
                        "[shellwin-pi] backdrop=crispy-scene shell=window win={} surf={}x{} panel={}x{} == witness ::",
                        id,
                        shell_pal.width(),
                        shell_pal.height(),
                        pal.width(),
                        pal.height()
                    );
                }
                None => {
                    // The REASON is already on the wire from `open_shell_window`; this is the
                    // CONSEQUENCE, so a capture never has to infer "and therefore the keyboard has
                    // nowhere to land". The scene keeps the glass; nothing is torn down.
                    shell_declined = true; #[cfg(feature = "witness")] SHELLUP_SHELL.store(SHELLUP_SHELL_DECLINED, core::sync::atomic::Ordering::Relaxed); // SHELLUP — the DECLINE is a launch outcome too, and it is a different one from "never tried": `open_shell_window` ran and said no. The census prints them as `shell=none:declined` vs `shell=none:unminted`, which is the difference between a heap that could not seat a window and a render task that never lived to ask. ⚠ FOLDED — PARITY §5.3.
                    serial_println!("[shellwin-pi] backdrop=crispy-scene shell=none (window declined) ::");
                }
            }
        }
        // Present at most once per pass, and only when something was actually drawn — a no-op report
        // costs a bounded match + a couple of cycle reads, not a composite.
        if dirty {
            // CURSOR-1: `Screen::flush` copies back-buffer pixels over the front framebuffer's
            // damaged rects, which would both clobber the sprite and invalidate its save-under. Take
            // it off first, present, put it back on top.
            //
            // CURSOR-13: that bracket now lives INSIDE `Screen::flush`, around the desktop blit
            // alone, and it is deliberately not restated here. `flush` is `present_background` (a raw
            // desktop blit, which still needs the bracket) FOLLOWED BY the window composite (which
            // must NOT be inside one). Wrapping the pair from out here put every flush-reached
            // composite between an `undraw` and a `repaint`, so `cursor::sprite_plan()` returned
            // `None` on 100% of those passes and compose-through could never engage — P74's
            // `[cursor12] -> nosprite`, on both arches, for structural reasons. See `Screen::flush`
            // for the full single-owner argument. The cost is unchanged (one restore/save/draw per
            // present, just scoped to the half that needs it), and every other flush site on this
            // arch — the boot present above, `rast_demo`, the `video::witness` fixtures — now gets
            // the desktop bracket without having to remember it.
            pal.render();
            // RENDCONV — `s6_composites += 1` was here; `w.census(dirty, …)` at the tail counts it.
        }
        // SHELLWIN-PI — flush the shell window's surface and composite it once per pass, AFTER the
        // backdrop present above so the window lands on top of the scene rather than under it. Same
        // drain-then-present-once discipline the backdrop follows.
        //
        // The verb is `present_outcome_owned`, never bare `wm::present`, and the reason is the
        // recycled-slot hazard the x86 review convicted: `shell_id` is a slot alias with no
        // generation, so a fence-free present would composite whatever row later takes the slot. The
        // fence answers `NoRow` when the row was reaped and `Suppressed` when it is parked, and is
        // identical to a plain present while the shell is live. On this arch that fence has a second
        // duty: kernel furniture is NOT closable (`wc_close_click` returns `furniture-refused`), and
        // PA38 is the ruling that a REFUSED close must leave no orphaned state behind it — a present
        // that answers honestly about a row it does not own is the same discipline one layer down.
        //
        // Deliberately NOT counted into `s6_composites`: that witness measures PANEL composites, and
        // folding a window present into it would report the backdrop presenting when it did not.
        #[cfg(feature = "desktop_firmware")]
        if shell_dirty | (shell_id != unaos_kernel::video::wm::WIN_NONE && shell_console.font_follow(&mut shell_pal)) {
            shell_pal.render();
            let _ = unaos_kernel::video::wm::present_outcome_owned(
                shell_id,
                unaos_kernel::video::wm::KERNEL_OWNER_DESKTOP,
            );
            shell_dirty = false;
        }
        w.census(dirty, unaos_kernel::arch::now_cycles().wrapping_sub(t0));
        // RENDCONV — the rate-limited `[sched6]` block that stood here (28 lines: the ~5 s span gate,
        // the three rates, the `prio_witness()` dispatch-share line and the folded `[u7stk]` probe) is
        // `ChannelWait::census` at this file's tail, verbatim and on the same clock. It is the THIRD
        // thing the three members disagree about after the wait and input ownership, and the one that
        // could not be lifted into a constant: `[sched6]` reads four task-local accumulators,
        // `[schedx86]` reads SHARED statics (so a re-homed twin continues the dead instance's numbers),
        // and a polled terminus rate-limits on CNTPCT because a PASS COUNT is not a rate limit on a
        // busy-poll loop. One hook, called once per pass with the two facts the pass owns — whether it
        // presented, and what it cost — and every member keeps its own wire family and its own clock.
        // The call sits exactly where `s6_cyc +=` sat, i.e. after the shell window's present, so what
        // it measures is still the WHOLE pass including both composites.
        //
        // What deliberately did NOT move: the `t0` read stays folded onto the `livecon` line at the head
        // of the pass, because the cost this witness reports is the PASS's, and a discipline that took
        // the reading inside `wait()` would be timing its own park.
        //
        // The format string, the field order, the 5 s span, the `span.max(1)` divisors and the
        // `PSTRIP_PERIOD_MS` term are unchanged — this member's wire is byte-for-byte the wire it was,
        // which is what `./arroyo kernel8-test` reads the no-behaviour-change claim off.
        //
        // NOTE for the members that follow: `census` takes `presented` rather than reading a `dirty` the
        // impl cannot see, and `cyc` rather than a clock the impl would have to choose. Both are facts
        // the PASS owns. Everything a member needs beyond them — a channel depth, a fold count, an
        // epoch, a pass counter — is the impl's own state and never a parameter of this body, which is
        // what keeps the parameter list from growing one entry per board (the shape the GATE-FAMILY
        // ruling calls a parameterised call of one member rather than a convergence).
        // `PSTRIP_PERIOD_MS`, `prio_witness` and `stk_probe` are all public — none is binary-crate-
        // private, which is why the CENSUS could move out while the BODY could not (S7-CONVERGENCE §3.3).
    }
}

/// PI-UI-2 status-strip refresh pulse (metal only): once per `ui_status::PSTRIP_PERIOD_MS` (PULSE-4:
/// 250 ms, was a hard-coded second — see that module's latency-budget note), post an `Event::Timer` to
/// GUI_CHANNEL so the render task re-draws the status strip (lease IP / wall clock advance) even when
/// no keystroke is arriving. Mirrors the `rx_backstop` shape — a tiny periodic wake, off the render
/// core's critical path. Gated on `timer::is_live()` at spawn (a `sleep_ticks` nap needs the timer
/// IRQ to wake); in QEMU raspi4b (no Group-1 IRQ) it is not spawned and the strip refreshes on input.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn status_tick(_: usize) {
    loop {
        // PULSE-4: the wake cadence is DERIVED from the strip's own sample period, not hard-coded
        // beside it. This was `sleep_ticks(250)` — a literal second — and it is the OUTER term of the
        // strip's latency budget: raising `PSTRIP_PERIOD_MS` alone would have left metal sampling at
        // 1 Hz regardless, i.e. PULSE-4 doing nothing on the only machine whose panel Peter watches.
        unaos_kernel::arch::sched::sleep_ticks(unaos_kernel::ui_status::PSTRIP_PERIOD_TICKS); #[cfg(feature = "witness")] shellup_census_maybe(); // SHELLUP — the desktop tenant census, driven from the INPUT core and deliberately not from the render task. The whole point is to survive the render task's death: boot 10 dropped `render` before `[sched6]` ever fired once (zero `[sched6]` lines in either flight), so a census hung off the render pass would have been silent on exactly the boot it was written for. This task naps on the strip period and is on a different core, so it reports whether or not the render core still has a tenant. ⚠ FOLDED, `#[cfg]` on the statement — PARITY §5.3.
        // GUI-CLICK-2: suppress the status-strip pulse while a full-screen app owns the screen.
        // render_service is blocked inside dispatch_command and cannot drain GUI_CHANNEL, so an
        // ungated Timer would fill the 64-slot channel in ~16 s at PULSE-4's 4 Hz — a re-run of the exact
        // saturation the pointer-path gate prevents (and the strip is not visible under the app
        // anyway). The pulse resumes the instant the command returns.
        // GUI-WIRE: the watchdog escape hatch. If the active full-screen app has stopped making
        // drain progress (poll() latches its own wedge witness), return input to the shell so the
        // keyboard is never trapped inside a dead app. No-op when no app owns the screen.
        if unaos_kernel::gui_watchdog::poll() {
            SCREEN_APP_ACTIVE.store(false, core::sync::atomic::Ordering::Relaxed);
        }
        if !SCREEN_APP_ACTIVE.load(core::sync::atomic::Ordering::Relaxed) {
            gui_send(unaos_kernel::pal::Event::Timer);
        }
    }
}

/// PIUSB-26 (metal only): the xHCI event pump on its own cadence. PIUSB-23 wired `pump_usb_into_gui`
/// into the input service's UART wake, so pointer/key events only drained on an RX interrupt or the
/// ~5 Hz rx-backstop poke — batching a moving mouse to ~5 fps ("very very slow" on metal, P33). This
/// dedicated task pumps at ~4 ms (`sleep_ticks(1)` at the 250 Hz per-core tick, matching interrupt-EP
/// intervals of 8-10 ms), so ~60+ pointer reports/s reach the render task while the UART/keyboard
/// interrupt path stays untouched. No busy-spin — it naps between passes. Gated on `timer::is_live()`
/// at spawn like `rx_backstop`/`status_tick`; in QEMU raspi4b the input task's poll-nap fallback still
/// pumps each cooperative pass. A rate-limited `[usb26]` witness proves the idle-controller cost of a
/// pass is micro (a `poll_events` on an empty event ring is cheap MMIO). Never returns.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn usb_pump(_: usize) {
    use core::sync::atomic::Ordering;
    loop {
        unaos_kernel::arch::sched::sleep_ticks(1); // ~4 ms at the 250 Hz per-core tick
        #[cfg(all(feature = "login", feature = "desktop_firmware"))]
        { unaos_kernel::callout::posts(); } // ELESSAR (SR10297): the posts, the desktop program's 50 ms look, Settings' saves
        let t0 = unaos_kernel::arch::now_cycles();
        unaos_kernel::hidstall::pump_here(); unaos_kernel::hidstall::pass_begin(); pump_usb_into_gui(); hid_census_roll(); unaos_kernel::hidstall::pass_done(); /* F39HIDCENSUSPI (B1159): once a minute the [hid] census rolls mid-pass through hidstall::census_minute_on_pump (main.rs tail) */ // F39HIDPUMPARM (B1124): the metal HID pass bracketed by the x86 pump's same three fns, so the gap split, the pump core and B1118's tick sampler read it (hidstall.rs tail). LINE-NEUTRAL fold, code first
        let dt = unaos_kernel::arch::now_cycles().wrapping_sub(t0);
        // Rate-limit the cost line to once every ~5 s (this loop runs ~250×/s).
        let now = unaos_kernel::arch::ms();
        let last = PIUSB26_LAST_LOG_MS.load(Ordering::Relaxed);
        if now.wrapping_sub(last) >= 5000 || last == 0 {
            PIUSB26_LAST_LOG_MS.store(now.max(1), Ordering::Relaxed);
            serial_println!("[usb26] pump pass {} cyc (~4 ms cadence, idle controller)", dt);
        }
    }
}

// ── SCHED-X86 ───────────────────────────────────────────────────────────────────────────────────
// The x86 GUI handoff, mirroring the Pi's M5/M5b/PIUSB-26 split (`usb_pump` / `input_service` /
// `render_service` above). Until this arc the x86 BSP fell into an inline GUI loop at the end of
// `kernel_main` and NEVER entered the scheduler, which had two consequences the metal capture named:
// every `bg`/`run` placed its ring-3 task on the calling core (core 0, `bg_place_cpu` =
// `meter_current_cpu`), where nothing ever popped the run queue — 2 BGRUN spawns, zero
// `wc-x86: SYS_WIN_CREATE`, zero `:: SYSCALL:` witnesses, both kills burning the full
// `KILL_CONFIRM_MS` — and the pulse meter read `c0:0/0` while every other core read `0/263`.
//
// The three tasks below dismantle that loop into scheduled kernel services and the BSP joins the
// scheduler via `sched::run_bsp(0)`. Two placement rules are LOAD-BEARING and are asserted at the
// spawn site rather than left to comments:
//
//  1. `usb_pump` and `x86_render_service` MUST be on DIFFERENT cores. `XHCI_CONTROLLER` is a raw
//     `unaos_kernel::sync::Mutex`, not the scheduler's sleeping `Mutex`, and both tasks take it (the pump directly;
//     the render side transitively, through `fat` block reads, `pal::pump_and_poll` inside a
//     full-screen app, and the `lsusb` verb). Kernel tasks ARE preempted (`timer_preempt` acts on
//     any `current`, not just ring 3), so co-locating two preemptible takers of a raw spinlock on one
//     core is a hard deadlock: preempt the holder and the spinner — which cannot yield — owns the
//     core forever. Cross-core it is bounded spin, which progresses. No future task that touches xHCI
//     may be added to the render core.
//
//     WITCORE: "asserted at the spawn site" held for these three tasks and NOWHERE ELSE, which is how
//     the rule was already being broken by tasks spawned later: `irqstorage`'s `storage-svc` (a
//     preemptible `XHCI_CONTROLLER` taker) placed itself on `online_aps().first()` — i.e. the render
//     core — and the whole cooperative ring-3 fixture ladder did the same. The rule now lives in
//     `arch::smp` (`worker_cpu` / `xhci_worker_cpu`), the split is published to it by
//     `smp::publish_sched_split` below, and the resulting map is printed once as
//     `:: SCHED-X86 PLACE: ... ::`. Ask that module for a core; do not re-derive one from
//     `online_aps()`.
//  2. `input_service` PAINTS NOTHING. On x86 `pal::cursor::SPRITE_OWNS_PAINT` is true, so the
//     cursor verbs drive the compositor sprite straight into the FRONT buffer; running them on the
//     input core would put two cores on the panel. The routers (`wc_click_route`, `user_input_route`)
//     move with the pixels for the same reason — `wc_click_route` mutates window-manager focus and
//     repaints through `wm::focus_changed`, so it belongs on the render side. The input task is a
//     pure forwarder, exactly like the Pi's.

/// KEYREPEAT-X86 (Boot AL) — the x86 twin of the aarch64 pump's typematic call: synthesise a held
/// key's repeat into `EVENT_QUEUE` once per device-service pass.
///
/// WHY IT IS A FUNCTION AND NOT AN INLINE CALL. x86 has THREE mutually-exclusive per-pass service
/// loops that poll `ehci::service_ehci_hid` — the `usbdebug` terminal loop, the inline BSP console
/// loop (taken when fewer than two APs came online, so the render/service split cannot be made), and
/// `usb_pump` (the SCHED-X86 device-service task, the normal desktop path). A repeat that only
/// fired on one of them would be a boot-configuration-dependent keyboard, which is precisely the
/// class of divergence GR21 spent two arcs removing from this driver. One body, three call sites.
///
/// PLACEMENT WITHIN A PASS mirrors aarch64 exactly: AFTER the HID service call that pushes this
/// pass's genuine edges, so the tracker has already seen this pass's reports, and BEFORE any drain,
/// so the injected `Event::Key` rides the identical routing a real press takes — `input_service`
/// forwards it over `GUI_CHANNEL_X86` to the render task, `wc_click_route`/`user_input_route` apply
/// the same asid focus rules, and a focused ring-3 app receives it in its own per-process ring. No
/// per-path code, no second routing policy, and `typematic_tick`'s own backpressure guard refuses to
/// inject at all while `EVENT_QUEUE` is past half full, so a stuck repeat can never starve real HID.
///
/// A no-op without `ehcihid`: the tracker is compiled on x86 only alongside the decoder that feeds
/// it (`pal.rs` §KEYREPEAT-X86), so a build without the EHCI HID path has no keyboard to repeat for.
#[cfg(target_arch = "x86_64")]
fn x86_typematic_pump() {
    #[cfg(feature = "ehcihid")]
    if let Some(ev) = unaos_kernel::pal::typematic_tick() { // CHARREPEAT (SR156): `Key(b)`, or `Char(c)` for a held layout character
        // WITNESS, once per boot. The `[keystat] typematic hold end` rollup already reports per-hold
        // and per-boot repeat counts from shared code, but it only prints when a hold ENDS — so a
        // capture taken mid-hold, or a boot where the operator never lifted the key, would show
        // nothing at all and be indistinguishable from the tracker never having been reached. This
        // line answers "did x86 synthesise a repeat, ever" at the first repeat, which is the single
        // fact this arc must be falsifiable on.
        static FIRST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        if !FIRST.swap(true, core::sync::atomic::Ordering::Relaxed) {
            serial_println!(
                ":: KEYREPEAT-X86: first synthesised repeat — key={}{} (host typematic armed on the EHCI keyboard) == witness ::",
                match ev { unaos_kernel::pal::Event::Key(k) => unaos_kernel::pwwire::key_class(k), _ => "char" },
                "" // CONSOLEFIX M3: a class, never the key
            );
        }
        unaos_kernel::pal::push_event(ev);
    }
}

/// SCHED-X86: the DEVICE-SERVICE task — every per-pass call the dismantled BSP GUI loop made that
/// touches hardware and no pixel. Owns the xHCI service family, the FAT/flight-recorder/boot-ledger
/// pumps, the one-shot witness probes and the NIC drain. Pinned to the service core; never returns.
///
/// Cadence: `sleep_ticks(1)` ≈ 1 ms at the calibrated 1 kHz local-APIC tick. That is deliberately the
/// SAME floor the old loop had — it ended each pass in `hlt()`, which the periodic timer broke once
/// per tick — so this is a faithful translation of the service rate and not a boot-pace regression.
#[cfg(target_arch = "x86_64")]
fn usb_pump(cpu: usize) { // ONEOS5 (R16, LEDGER S7-class row SR21): ONE name, two cfg-EXCLUSIVE definitions — this x86 body and the Pi body above; `usb_pump` is gone.
    unaos_kernel::bootlog_println!(":: SCHED-X86: usb-pump task dispatched on core {} ::", cpu); #[cfg(feature = "ehcihid")] unaos_kernel::drivers::ehci::hid_task_start(cpu); unaos_kernel::drivers::xhci::poll_task_start(cpu); unaos_kernel::arch::sched::singleton_register("usb-pump", usb_pump, unaos_kernel::arch::sched::PRIO_NORMAL); // QUEUESLEEP (B512): the xHCI input poll gets its own task too, so no step of this loop can hold an xHCI key, click or serial-door byte.  INPUTSTALL2 M2 (B388): the EHCI HID pass gets its own task, so no step of this loop can hold the keyboard and the pad (same-line fold)
    loop {
        // Nap first: `spawn` puts us on the run queue immediately, and the framebuffer handoff on the
        // BSP is still finishing. One tick costs nothing and keeps the first pass off that seam.
        unaos_kernel::video::lag::pump_nap(); unaos_kernel::arch::sched::sleep_ticks(1); if unaos_kernel::arch::sched::singleton_superseded() { return; } unaos_kernel::video::lag::pump_top(); #[cfg(feature = "wc")] unaos_kernel::sessionwedge::stamp(); // SESSIONWEDGE (B525): the pump's liveness stamp, every pass — RENDERWEDGE's watch reads it (same-line fold, code first).  QUEUESLEEP (B512): the nap is measured (`pump_what=nap pump_wait=hlt` when the core kept the loop past the tick).  INPUTSTALL2 M1 (B388): each pump step is named by a mark after it (same-line folds), so a stall second says which step held the loop
        // Poll xHCI, then run any deferred storage work (synchronous BOT transactions run here, in a
        // safe non-event context).
        //
        // WEDGE-8: this is a LOAN, not a lock. The controller is taken out of the shared slot under
        // a masked O(1) hold and handed back when `loan` drops at the end of this block, so the
        // multi-second BOT chain that `service_storage` can start runs with NO driver lock held —
        // which is what stops a preempted holder from deadlocking a masked FS waiter (the F3
        // family). A failed `claim()` means another context holds the loan, or the controller is not
        // installed yet; either way this pass skips, exactly as the old `if let Some` did on an
        // empty slot.
        if let Ok(mut loan) = unaos_kernel::drivers::xhci::claim_noted() { // QUEUESLEEP (B512): a Busy refusal is stamped (`pump_wait=claim-busy`); the xhci-poll task retries it next tick
            let xhci = &mut *loan;
            xhci.poll_events(); unaos_kernel::video::lag::xhci_polled(); // QUEUESLEEP (B512): the poll gap is measured
            // BOOTPACE M2 — CONSOLE-FIRST: `service_ftdi` ahead of `service_storage`, so the console
            // is armed before the deferred SCSI bring-up puts its multi-second chain on the wire.
            xhci.service_ftdi();
            xhci.service_storage();
            xhci.service_hubs();
            xhci.service_hid_setproto();
            xhci.service_slot_disposal();
            xhci.service_enum();
        } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_XHCI);
        // EHCI-3 (ehcihid knob): poll the EHCI HID interrupt endpoints (internal rMBP
        // keyboard/trackpad). Same polled-service spot as the xHCI hooks above.
        #[cfg(feature = "ehcihid")]
        unaos_kernel::drivers::ehci::service_ehci_hid_pump(); unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_HID);
        // WEDGEINJ (wedgeinj knob, default OFF) — keep a LIVE core asking for the gate after the
        // injected park, because the steal is a branch inside `composite` and not a timer. On metal
        // this lane supplied that condition for free (`pace_service` / `console_service` above);
        // on an idle QEMU desktop nothing asks and the steal never fires. Compiles to nothing
        // without the knob, and does nothing even with it until the fault has been injected.
        unaos_kernel::video::wm::wedgeinj_drive_maybe();
        // WCSER-REHOME: re-home the singleton roles of any core the compositor's steal has just
        // declared dead. HERE because this is the repeating service pass on the core the steal has
        // never killed, and because `spawn` must not be called from inside the composite pass where
        // the death is detected. Two relaxed loads per pass when nothing is owed.
        render_rehome_service();
        // KEYREPEAT-X86: synthesise a held key's repeat into EVENT_QUEUE, which `input_service`
        // drains and forwards over GUI_CHANNEL_X86 exactly as it does a real press.
        x86_typematic_pump();
        // BATMON-1 — the SMC accumulator, restored to a path a normal GUI boot actually reaches.
        //
        // This call existed at main.rs:972, but that site sits inside `#[cfg(feature = "usbdebug")]`
        // whose loop is TERMINAL (`hlt()`, no break), so on a stock GUI boot it never ran. The only
        // other site is `pci::init` — one shot at boot, never repeated. The in-kernel vug demo had
        // the third, and ee6bfd97 deleted it. Net effect on metal: an idle desktop produced ZERO
        // `:: PWR: ::` lines for its entire uptime, while a boot with a render loop running produced
        // one every ~10 s. The rollup needs `samples > 0` and nothing was accruing them.
        //
        // `refresh_if_due` throttles itself to ~1 s of real SMC port I/O, so calling it from the
        // device-service pass costs a timestamp compare on the other passes. When the igpu lane's
        // `ui_tick_service()` lands this moves there; the call belongs on a per-pass service body
        // either way, and this task is that body.
        #[cfg(all(target_arch = "x86_64", feature = "smc"))]
        unaos_kernel::drivers::smc::battery_post(); unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_TYPEMATIC); unaos_kernel::video::wm::pump_gate_off(unaos_kernel::video::lag::P_STORE); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_STORE) { // PUMPWITNESS (B518): the SMC accountant runs on its own `smc-batt` task (smc.rs tail); the pump only posts it once
        // STOR-1 (irqstorage knob): bring up the interrupt-driven storage service task once a block
        // device is present, then run the `bx-blockreq` self-test once. Both one-shot + gated.
        #[cfg(feature = "irqstorage")]
        {
            unaos_kernel::drivers::xhci::irqstorage::start_service_once();
            unaos_kernel::drivers::xhci::irqstorage::selftest_once();
        }
        // Once storage is up, mount + log the FAT volume geometry (one-shot). Runs with the xHCI lock
        // released; `read_block` re-locks it briefly.
        unaos_kernel::fs::fat::probe_once();
        // BT-BOND M1 (holocron knob): the classed-record store's whole main-loop presence — one call,
        // here, beside `probe_once` and for the same reason that one is here rather than in a driver: the
        // deferred write MUST run with no driver lock held. The Bluetooth chain that produces the record
        // this store exists for runs inside `service_ehci_hid()` holding `EHCI_HID`, and the writable FAT
        // volume rides USB mass storage serviced from that same pass — so a filesystem write issued from
        // in there would contend the xHCI storage loan from inside the EHCI service pass AND hold the
        // internal keyboard and trackpad hostage for its duration. The producer marks RAM dirty under the
        // lock; THIS call site does the I/O. `flush_if_dirty` re-checks that invariant rather than trusting
        // the placement (it DEFERS while `EHCI_HID` is busy — it does not refuse; see HCR1), so a call site that gets it wrong
        // goes loud instead of wedging. One-shot inside: the pure fixtures fire on the first pass, the load
        // latches once storage is up, and the flush costs a relaxed atomic load per iteration thereafter.
        // Like `fatverb_storage_witness`, it sits at ALL THREE storage-ready passes this file carries,
        // because which pass a given build reaches depends on its knobs.
        #[cfg(feature = "holocron")]
        unaos_kernel::fs::holocron::service(); #[cfg(feature = "login")] unaos_kernel::fs::users::service(); #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] unaos_kernel::video::crystal::login::notice_service(); unaos_kernel::pwwire::refresh(); /* CONSOLEFIX M2 (B365): a session notice closes itself on time, a queued one opens without waiting for a key */ /* CONSOLEFIX M3: the raw-key echoes' cached LOGIN13 state */ #[cfg(all(target_arch = "x86_64", feature = "btc"))] unaos_kernel::drivers::ehci::bthid::store_service(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_STORE); if unaos_kernel::arch::sched::singleton_hold_armed() { unaos_kernel::video::wm::composite(); unaos_kernel::arch::sched::singleton_hold_maybe(); } if unaos_kernel::arch::sched::singleton_superseded() { return; } unaos_kernel::video::wm::pump_gate_on(); unaos_kernel::video::wm::pump_gate_off(unaos_kernel::video::lag::P_PRTSCR); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_PRTSCR) { // BTHID (B339): the bond store (attributes on <home>/.config/unaos/bt/<addr12>) loads and flushes HERE, outside the EHCI lock, beside holocron. LOGIN M1 — see the first pass. ⚠ LINE-NEUTRAL append.
        // PRTSCR: perform a pending Print Screen capture (`video::prtscr`). Here, beside
        // `probe_once` and `holocron::service`, and for the SAME reason those are here rather
        // than in a driver: the HID decoders detect the key edge while holding their controller
        // lock, and the writable FAT volume rides USB mass storage serviced from that same pass,
        // so an encode-and-write issued from in there would contend the storage loan from inside
        // the input pass and hold the internal keyboard and trackpad hostage for seconds. The
        // decoder sets a flag; THIS call site does the work. Ungated and arch-neutral, at all
        // THREE storage-ready passes this file carries, because which pass a given build reaches
        // depends on its knobs. Idle cost: one relaxed atomic load per iteration.
        unaos_kernel::video::prtscr::service(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_PRTSCR); if unaos_kernel::arch::sched::singleton_superseded() { return; } unaos_kernel::video::wm::pump_gate_on(); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_SELFHOST) {
        // PRTSCR-ST (prtscrst knob, default OFF): the capture's BOOT-TIME-WRITE witness — one
        // real capture through the same `capture()` the verb and the key call, then a read-back
        // of what landed on the medium. Here for the same reason `service` is here: it writes the
        // FAT volume and must do so with no driver lock held. It latches only on a pass that HAD
        // a volume, so an early pass before storage enumerates does not burn the one attempt.
        #[cfg(feature = "prtscrst")]
        unaos_kernel::video::prtscr::selftest_post(); // PUMPWITNESS (B518): posted to a one-shot worker task (prtscr.rs tail), never run on the pump
        // SELFHOST-2 (x86, selfhost knob): the source-verify + tar walk, one-shot — see the note at
        // the first loop site. This is the pass the GUI/desktop boot reaches, i.e. the metal boot.
        #[cfg(all(target_arch = "x86_64", feature = "selfhost"))]
        unaos_kernel::selfhost::verify_source_post(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_SELFHOST); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_DESKAPP) { // PUMPWITNESS (B518): posted to a one-shot worker task (selfhost/mod.rs), never run on the pump — flight 28 ran it here for 28.4 s
        // DESKTOP-APP (wc knob): the deferred half of kernel-apps eviction move #1. `desktop_uefi::activate`
        // used to open a kernel-drawn demo window at the Kepler takeover seam; it now ARMS a launch
        // there and this pass performs it, putting `STAT.ELF` on the desktop as a real ring-3 process
        // with a real ASID instead of ~110 lines of ring-0 furniture.
        //
        // HERE and nowhere else, for three reasons the function's own doc spells out: the launch
        // reads the FAT volume (an `XHCI_CONTROLLER` taker, which the placement rule above forbids on
        // the render core), it spawns onto `bg_place_cpu()` = the CALLER's core, so the caller must
        // be a core that actually dispatches (the BSP's inline GUI loop is not — that is the whole
        // SCHED-X86 finding), and it must WAIT for xHCI to enumerate storage, which only a repeating
        // service pass can do. One-shot inside; two atomic loads on every pass but one.
        #[cfg(feature = "wc")]
        unaos_kernel::video::desktop_uefi::desktop_app_service(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_DESKAPP); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_ROOT) {
        // SDHC-4b (x86, sdhcblk knob): mount the INTERNAL SD card READ-ONLY once registered (one-shot).
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        unaos_kernel::fs::fat::sdhc_probe_once(); #[cfg(all(feature = "witness", feature = "tests-at-boot"))] unaos_kernel::fs::bootdisk::root_pass_fixture(); #[cfg(target_arch = "x86_64")] unaos_kernel::fs::bootdisk::root_pass_service(); #[cfg(all(feature = "aether", feature = "tests-at-boot", target_arch = "x86_64"))] unaos_kernel::aether::ensure(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_ROOT); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_FATVERB) { // BOOTSLOW (rmbp-ledger B201): THE ROOT PASS — on the first pass that has a block source, bind the root by content (`fs::bootdisk::locate`, the one survey every caller uses) and give the probes that do not serve it (the Bluetooth campaign, the audio tone) their verdict. Beside the storage probes and ahead of every consumer below; at all THREE x86 service loops, because which loop a build reaches depends on its knobs and a loop without it would hold those probes until the settle. The witness-only `root_pass_fixture` rides AHEAD of it on this loop alone (the one the wc QEMU lane and the metal desktop reach): a synthetic held probe that makes the ordering falsifiable on a machine with no radio. ⚠ LINE-NEUTRAL append, statements BEFORE the comment.
        // FATVERB: the shell's storage witness (one-shot) — see the note at the first loop site.
        // This file carries THREE storage-ready passes and which one a given x86 build reaches
        // depends on its knobs, so the call sits at all three and the latch inside makes it speak
        // exactly once. Mutates nothing.
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        unaos_kernel::shell::fatverb_post(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_FATVERB); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_WIFI) { // PUMPWITNESS (B518): posted to a one-shot worker task (shell.rs tail), never run on the pump
        // WIFI-1 (wifi knob): the Broadcom/bcma firmware-load path — see the note at the second loop
        // site. Third of the three storage-ready passes; the forward-only state machine inside makes
        #[cfg(target_arch = "x86_64")] unaos_kernel::drivers::mt7925::service(); // ZENBOOKMT7925 (zenbook-ledger Z5): the MT7925 S1 probe rides this pass beside the Broadcom service call below (same forward-only shape; LINE-NEUTRAL, code before the comment, its own cfg alone on this line for GATE-FC2). it speak exactly once whichever pass a given build reaches. Read-only in arc 1.
        #[cfg(all(target_arch = "x86_64", feature = "wifi"))] unaos_kernel::wifi::service();
        #[cfg(all(target_arch = "x86_64", feature = "wifi", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::note_wifi_census(); #[cfg(all(target_arch = "x86_64", feature = "bar1wedge"))] unaos_kernel::drivers::gpu::pcihealth::sticky_clear_post_enum(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_WIFI); unaos_kernel::video::wm::pump_gate_off(unaos_kernel::video::lag::P_BOOTLOG); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_BOOTLOG) { // WIFISWEEP (rmbp-ledger B113, shut-out register §6 P7): SECSTA2's post-enumeration sticky clear, MOVED here from the tail of `pci::init` — see the note at the second loop site. Third of the three storage-ready passes; both calls latch inside `pcihealth`, so whichever pass a given build reaches, each speaks exactly once. Appended to THIS line, before the comment: knob-off both are cfg-erased and no panic `Location` below moves.
        // GUI-WITNESS M3 (witness knob): re-dump the boot-milestone ring to serial on growth.
        //
        // USBDBG-INVERT — and on `usbdebug` too, which is the ONE service the terminal loop provided
        // that this pass did not. That loop called `service_serial_dump()` UNGATED (a bring-up card's
        // recorder ring is half its value), so gating it on `witness` alone here would have made the
        // inverted card quietly lose the M3 proof path the moment it stopped looping. Same call, same
        // placement, one knob wider.
        #[cfg(any(feature = "witness", feature = "usbdebug"))]
        unaos_kernel::bootlog::service_serial_dump();
        // BPACE: re-emit the boot-phase timing ledger whenever it grows. Deliberately NOT under the
        // witness gate — the media `./arroyo esp-x86` writes carries neither `witness` nor
        // `usbdebug`, and this is the only build that reaches the bench.
        unaos_kernel::bootpace::service_dump(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_BOOTLOG); if unaos_kernel::arch::sched::singleton_superseded() { return; } unaos_kernel::video::wm::pump_gate_on(); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_CONSOLE) {
        // FBCON-PACE: retire held console damage on THIS lane too. The usbdebug loop got this call
        // first, but the bench media carries `wc` without `usbdebug` — the console routes and THIS
        // pump is its only always-running service loop, so without the paced hook here a burst's
        // trailing band waits for the next print. Paced, not forced; free on a clean ledger.
        unaos_kernel::video::fbcon::console_service(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_CONSOLE); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_FLIGHT) {
        // FLIGHT-RECORDER: flush the captured serial boot log to UNAOS.LOG on the FAT volume.
        unaos_kernel::flight_recorder::service(); #[cfg(feature = "selfdiag")] unaos_kernel::bootwit::service(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_FLIGHT); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_UPROBES) { // SELFDIAG M1 (B324): the armed desktop-ready boot-log write (same-line fold)
        // U2/U4x/U5x/U6x/U6bx (witness knob): the ring-3 fixture ladder, each one-shot and gated on
        // storage. These used to run on the BSP; they now run inside a kernel task, which is strictly
        // better for them — `spawn_user`'s target-core choice and the bounded `ticks()` waits are
        // unchanged, and core 0's ms-clock keeps advancing underneath.
        #[cfg(feature = "witness")]
        {
            unaos_kernel::arch::syscall::u2_probe_once();
            unaos_kernel::arch::syscall::u4x_probe_once();
            unaos_kernel::arch::syscall::u5x_probe_once();
            unaos_kernel::arch::syscall::u6x_probe_once();
            unaos_kernel::arch::syscall::u6bx_probe_once();
        } } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_UPROBES); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_SUMMARY) {
        // INSTALL-CORE (installdemo knob): run the installer engine end-to-end once a blank scratch
        // disk is present. INSTGUI supersedes it — there the attended Enter is the only trigger.
        #[cfg(all(feature = "installdemo", not(feature = "instgui")))]
        unaos_kernel::install::install_probe_once();
        // One-shot USB topology dump to serial (enumeration diagnosis; `usbinfo` shows it live).
        unaos_kernel::drivers::xhci::log_summary_once();
        // FBCON-PACE: the console's present census, once, beside the xHCI summary — same placement
        // and reasoning as the usbdebug loop's copy, because THIS is the loop the bench media runs.
        unaos_kernel::video::fbcon::console_pace_census_once(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_SUMMARY); unaos_kernel::video::wm::pump_gate_off(unaos_kernel::video::lag::P_NET); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_NET) {
        // Drain any frames the NIC has received into the network stack (no-op with no NIC).
        unaos_kernel::drivers::e1000::service_net(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_NET); if unaos_kernel::arch::sched::singleton_step_go(unaos_kernel::video::lag::P_HDA) { #[cfg(all(target_arch = "x86_64", feature = "hda"))] unaos_kernel::drivers::hda::probe_after_root(); } unaos_kernel::video::lag::pump_seg(unaos_kernel::video::lag::P_HDA); if unaos_kernel::arch::sched::singleton_superseded() { return; } unaos_kernel::video::wm::pump_gate_on(); // NETSPLIT (B852): `net` and `hda` are two steps, each parked alone, inside one gate bracket. BOOTSLOW (rmbp-ledger B201): the HDA bring-up and its 1.2 s tone, MOVED here from `arch/x86_64/pci.rs` (flight 12: 7116 -> 8325 ms on the boot core, between the SD card registering and the service loop that binds the root). One-shot, late in the pass, and only once the root pass has its verdict (`fs::bootdisk::root_pass_open`); at all THREE x86 service loops for the root pass's reason. ⚠ LINE-NEUTRAL append on its own cfg (GATE-FC2 lexes one cfg per line).
    }
}

/// SCHED-X86: the INPUT service — drain `pal::EVENT_QUEUE` (filled by the HID decode inside
/// `usb_pump`'s `poll_events`) and forward every event over `GUI_CHANNEL_X86` to the render task.
/// Paints nothing and routes nothing; never returns.
///
/// Two behaviours it carries that are not "forward an event":
///
///  * **The `SCREEN_APP_ACTIVE` gate**, taken straight from the Pi's `pump_usb_into_gui`. While a
///    full-screen command owns the panel the render task is blocked inside `dispatch_command` and
///    cannot drain the channel, so forwarding would (a) starve the app, which reads `EVENT_QUEUE`
///    itself through `pal::pump_and_poll`, and (b) fill the 64 slots and block this task in `send`.
///    While the flag is set we leave the queue alone — that IS the delivery path for those apps.
///  * **The `X86_GUI_PULSE_MS` heartbeat.** The render loop blocks on `recv`, so a periodic
///    `Event::Timer` is what lets it run the CURSOR-HIDE auto-hide erase and the `instgui` rescan
///    with no input arriving. `Event::Timer` is inert everywhere else on the path: `wc_click_route`
///    ignores non-`Button` events, and `pack_input` returns `None` for it so `user_input_route` hands
///    it straight back rather than pushing it into a focused app's ring.
///
/// # INPUT-UNGATE — THIS TASK NEVER PARKS ON THE RENDER CHANNEL
///
/// It used to. `gui_send_x86` called `Channel::send`, which blocks while the 64 slots are full, and
/// the channel's only consumer is the render task. Boot 16 (2026-08-22) is what that costs when the
/// consumer dies rather than lags: core 1 parked inside a non-returning MMIO store at 83.8 s, taking
/// the render task with it; by 101 s this task had filled the channel and parked in `send`; and
/// `[deadman] hq=25` then sat unmoving for the remaining **497 seconds** of the boot. Because this
/// task is also the sole drain of `pal::EVENT_QUEUE`, its park killed the entire input path. Input
/// was gated behind the compositor BY CONSTRUCTION, and no amount of compositor repair fixes that.
///
/// So the send is an OFFER ([`gui_try_send_x86`]) and the loop always comes back round. What happens
/// to a refused event is decided per CLASS, because the classes are not equally recoverable and
/// treating them alike is how a keystroke goes missing:
///
///  * **Relative `Event::Mouse` — COALESCED, never dropped.** Deltas are additive (`cursor::move_rel`
///    adds; `wc_drag_motion` reads the resulting ABSOLUTE position), so summing a refused run and
///    delivering the sum later steers the arrow and any live drag to the identical place. This is
///    `GUI_FOLD_X86`'s fold moved to the PRODUCER side, and it inherits that ledger's conservation
///    reasoning verbatim: a coalesced report is not a lost report, so it is counted in its own term
///    (`deadman`'s `in=` first field) and never netted out of `GUI_SENT_X86` — which counts what the
///    channel ACCEPTED and must keep meaning that for `sent - recv` to read as live occupancy.
///  * **`MouseAbsolute` is NOT folded**, for the reason the consumer-side fold gives: absolute
///    positions are not additive, and the QEMU tablet fixtures assert an exact resting coordinate.
///    It takes the must-survive path below.
///  * **`Key` / `KeyUp` / `Button` / `Wheel` / `MouseAbsolute` — MUST SURVIVE.** A refused one is
///    held in a single slot and, crucially, **we stop taking from `pal::EVENT_QUEUE`**. The ring IS
///    the backpressure: it is bounded, its overflow is already counted (`EVQ_DROP_KEY`), and leaving
///    events in it costs nothing but latency — whereas dropping them here would convert a visible
///    hang into invisible loss, which is strictly worse because it looks healthy. We return to the
///    top of the loop rather than parking, so the ring keeps being polled and, above all, **the USB
///    pump sharing this core keeps its CPU**.
///  * **`Event::Timer` — dropped freely.** It is loss-tolerant filler by contract (see the heartbeat
///    note above: every consumer on the path ignores it), so a full channel simply sheds it. Counted
///    anyway — "allowed to lose" and "lost silently" are different claims.
///
/// ORDER IS PRESERVED. Anything owed is retired before anything new is taken from the ring, folded
/// motion ahead of the held event (the fold was taken from in FRONT of it), and a heartbeat is never
/// injected while something is owed. So a `Button` can never overtake motion that preceded it, which
/// is the ordering GHOST-DRAG's cure is built on.
///
/// This is necessary and NOT sufficient on its own. A non-parking producer facing a consumer that
/// will never return just coalesces and holds forever; what actually restores input is the channel
/// getting a live consumer again, which is WCSER-REHOME's job (see `render_rehome_service_once`).
#[cfg(target_arch = "x86_64")]
fn input_service(cpu: usize) { // ONEOS5 (R16, SR21): ONE name, two cfg-EXCLUSIVE definitions — this x86 body and the Pi PL011 body above; `input_service` is gone.
    use core::sync::atomic::Ordering;
    use unaos_kernel::pal::Event;
    unaos_kernel::bootlog_println!(":: SCHED-X86: input task dispatched on core {} ::", cpu); #[cfg(all(feature = "wc", feature = "witness"))] ptrlag_selftest(); // PTRLAG (B134) — the installer's geometry door driven across a HELD `WRITER`, ON THE BAND UNDER TEST: this task is the one that calls `x86_ptr_install`, and the fixture runs on its core before it has taken a single report, so the priming read is the first thing that door ever does. At the pre-PTRLAG code control never returns from it (`*WRITER.lock()` is non-reentrant and this core holds it) — that HANG is the go-red, scored by the wall. The fn is at this file's tail. ⚠ LINE-NEUTRAL fold, `wc`-erased.
    let mut pulse_ms = unaos_kernel::arch::ms();
    // INPUT-UNGATE producer state. `owed_motion` is summed relative travel the channel refused;
    // `owed_event` is the ONE must-survive event it refused. Both are owed to the channel in that
    // order and nothing new is taken from the ring until both are clear.
    let mut owed_motion: Option<(i32, i32)> = None;
    let mut owed_event: Option<Event> = None;
    loop {
        // WCSER-H — the overdue probe runs FIRST, before the event pump: boot 8B proved the pump
        // can block into a wedged GUI (zero input lines within ~100ms of the hold, and the probe's
        // 5s repeats died with it — boot 8C, which survived one repeat, is the control). A probe
        // behind the pump dies with the wedge it exists to report.
        #[cfg(feature = "witness")]
        unaos_kernel::video::wm::wcser_overdue_probe();
        if SCREEN_APP_ACTIVE.load(Ordering::Relaxed) {
            // A full-screen app owns the panel and the queue. Re-base the pulse clock so the first
            // pass after it exits does not fire a stale backlog of one Timer.
            pulse_ms = unaos_kernel::arch::ms();
        } else {
            // (1) RETIRE WHAT WE OWE, oldest first. Motion ahead of the held event: the fold was
            //     taken from in front of it, so sending the event first would reorder the stream.
            if let Some((dx, dy)) = owed_motion {
                if gui_try_send_x86(Event::Mouse { x: dx, y: dy }).is_ok() {
                    owed_motion = None;
                }
            }
            if owed_motion.is_none() {
                if let Some(ev) = owed_event.take() {
                    if let Err(back) = gui_try_send_x86(ev) {
                        owed_event = Some(back);
                    }
                }
            }

            // (2) DRAIN THE RING. This runs whether or not the channel is accepting — draining is
            //     this task's other job and the one the pump's throughput depends on. It stops only
            //     when a must-survive event has nowhere to go, and then the ring holds the rest.
            while owed_event.is_none() {
                let Some(ev) = unaos_kernel::pal::next_event_unless_held() else { break }; // PTRLEAK (B193) — the drain stands down while a boot fixture holds the ring for its synthetic push→pop window (`pal::fixture_ring_hold`; PTRDEAD is the holder), so a fixture's synthetic motion can never reach `x86_ptr_install` and arm the real arrow: the x86 twin of aarch64's `ROUTER_SELFTEST`. The hold test and the pop are one critical section in `pal`. ⚠ LINE-NEUTRAL fold.
                match ev {
                    // Relative motion: fold into anything already owed, else offer it.
                    Event::Mouse { x, y } => { #[cfg(feature = "wc")] ptrinstall_report(); x86_ptr_install(x, y); match owed_motion.as_mut() { // PTRINSTALL (B117) — the REPORT stamp: every relative report the producer takes off the ring is counted here, before the fold/offer decides its fate, and the oldest-pending clock is armed if idle. PTRINSTALL2 — then THE INSTALL: `x86_ptr_install` moves the pointer by this report NOW, on this core, at HID rate, before the channel decides the report's fate; the delta still travels unchanged (a focused app drags by it) and no consumer installs it again. The arm became a block for exactly these statements; the matching `}` is on this arm's last line. ⚠ LINE-NEUTRAL fold, the report stamp `wc`-erased, the install in every x86 image; both fns are at this file's tail.
                        Some(acc) => {
                            // `saturating_add` for the reason `pal`'s fold uses it: the sum is
                            // unbounded in principle and a wrapped delta would throw the arrow
                            // across the panel.
                            acc.0 = acc.0.saturating_add(x);
                            acc.1 = acc.1.saturating_add(y);
                            unaos_kernel::deadman::note_gui_coalesced(); #[cfg(feature = "wc")] ptrinstall_coalesced(); // PTRINSTALL — the CUMULATIVE twin of deadman's per-second `in=` first field, so the conservation identity can be read off one line. ⚠ LINE-NEUTRAL fold, `wc`-erased.
                        }
                        None => {
                            if gui_try_send_x86(ev).is_err() {
                                owed_motion = Some((x, y));
                            }
                        }
                    } }, // PTRINSTALL — closes the block the `Event::Mouse` arm became (see the arm's first line). ⚠ LINE-NEUTRAL fold.
                    // Loss-tolerant filler. The ring does not carry `Timer` today — the heartbeat is
                    // minted below, in this task — so this arm is unreachable in the current tree.
                    // It is written anyway because the POLICY is what is being stated: if a producer
                    // ever does enqueue one, it must be shed rather than allowed to occupy the slot
                    // a keystroke needs. An unreachable arm that states the rule is cheaper than a
                    // future reader inferring the rule from the absence of one.
                    Event::Timer => unaos_kernel::deadman::note_gui_timer_drop(),
                    // Everything else must survive verbatim and in order. With motion still owed it
                    // cannot go out yet even if the channel would take it — that would put it ahead
                    // of travel that preceded it.
                    other => {
                        if owed_motion.is_some() {
                            owed_event = Some(other);
                        } else if let Err(back) = gui_try_send_x86(other) {
                            owed_event = Some(back);
                        }
                    }
                }
            }

            // (3) THE HEARTBEAT. Shed it while anything is owed — it is inert filler and must never
            //     jump the queue ahead of real input — and shed it again if the channel refuses.
            let now = unaos_kernel::arch::ms();
            if now.wrapping_sub(pulse_ms) >= X86_GUI_PULSE_MS {
                pulse_ms = now;
                if owed_motion.is_some()
                    || owed_event.is_some()
                    || gui_try_send_x86(Event::Timer).is_err()
                {
                    unaos_kernel::deadman::note_gui_timer_drop();
                }
            }
        }
        unaos_kernel::video::lag::input_wait(if SCREEN_APP_ACTIVE.load(Ordering::Relaxed) { unaos_kernel::video::lag::W_APPGATE } else if owed_event.is_some() || owed_motion.is_some() { unaos_kernel::video::lag::W_CHANFULL } else { unaos_kernel::video::lag::W_HLT }); unaos_kernel::arch::sched::sleep_ticks(1); // QUEUESLEEP (B512): where a waiting key sits, stamped before the nap. ~1 ms at the calibrated 1 kHz tick
    }
}

/// SHELLNOTDESK — does the crispy desktop compositor own the backdrop on this build/boot?
///
/// True only on x86-`wc` once [`unaos_kernel::video::desktop_uefi::activate`] has taken the panel. When it is
/// true the render service paints the CRISPY SCENE as the desktop layer and keeps the live text shell
/// off the glass — the shell is not the desktop, it is plumbing behind the facade. On a `wc`-off x86
/// build (and, by the caller's own `cfg`, aarch64 never reaches here) it is a compile-time `false`,
/// so the shell keeps painting the desktop exactly as before — the whole change folds away.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn desktop_owns_backdrop() -> bool {
    unaos_kernel::video::desktop_uefi::is_active()
}
#[cfg(all(target_arch = "x86_64", not(feature = "wc")))]
fn desktop_owns_backdrop() -> bool {
    false
}
/// SHELLWIN-PI — the aarch64 twin, and the one place the two arches genuinely differ in KIND.
///
/// x86 has a runtime latch because the crispy desktop arrives with a TAKEOVER: `desktop_uefi::activate` runs
/// off the Kepler display path during PCI enumeration, so "is the desktop up?" is a question with a
/// boot-time answer. The Pi has no takeover. `desktop_firmware` is a compile-time family (Cargo.toml: it
/// "declares no module of its own"), and the furniture composites from `wm::composite_once` the
/// moment the panel is up — which, by the time this task is dispatched, it is. So the honest answer
/// on this arch is the feature itself, and inventing an `AtomicBool` to launder a constant into a
/// latch would be ceremony, not information.
///
/// What x86 gets from `desktop_uefi::is_active` returning `false` — a boot that comes up with the shell still
/// on the backdrop — the Pi gets from [`open_shell_window`]'s FALLIBLE path instead: a declined
/// surface leaves `shell_id == WIN_NONE`, the scene still owns the glass, and the decline is on the
/// wire. That is the GR26 lesson applied to the arch with a 48 MiB heap (x86 has 256 MiB): the
/// window is allowed to not exist, and it is never allowed to panic the machine into existing.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
fn desktop_owns_backdrop() -> bool {
    true
}

/// SHELLWIN — allocate the live SHELL's compositor-window surface and register its `wm` row.
///
/// SHELLNOTDESK took the interactive shell off the desktop backdrop so the crispy scene owns the glass,
/// but that left the operator with no shell to type `bg /apps/VUG.ELF` into — the keystroke path had no
/// backdrop console to reach. This gives the shell a WINDOW of its own: a kernel-owned managed row, the
/// same machinery [`unaos_kernel::video::fbcon::panel_console_window_open`] mints for the frozen
/// boot-log console, over a cached-RAM surface the render service drives a `Screen`/`Console` on.
///
/// The row's owner is [`unaos_kernel::video::wm::KERNEL_OWNER_DESKTOP`] — kernel furniture: hittable so
/// a click reaches it, out of `focus_ring`/`close_owner` so it is not a teardown victim, and routed by
/// the click router's kernel-owner arm (`wc_click_route_at`) to RAISE the row and hand the keyboard
/// back to the shell (`user_input_set_active(0)`). Focus at the shell is exactly the state in which a
/// keystroke reaches the render service's `Event::Key` arm, which is where it is routed into this
/// window's console.
///
/// Returns the surface store — the caller MUST keep it alive for the row's life, since the row holds a
/// raw pointer into it — the `FrameBuffer` over that store, and the window id. `None` when the panel is
/// unusably small or the allocation fails; the desktop then comes up with no shell window and the
/// keystroke path stays inert (the caller logs it).
///
/// SHELLWIN-PI — the gate is now `x86_64 + wc` OR `aarch64 + desktop_firmware`, and NOT ONE LINE OF THE BODY
/// CHANGED to make that true. Every verb it calls (`wm::spawn_geometry`, `wm::create_at`,
/// `ui_status::top_chrome_h`) is ungated and already compiled on aarch64, and the surface it mints is
/// its OWN heap store, so the `Bgr`/4-byte choice is a statement about the word `wm::draw_window`
/// reads (`0x00RRGGBB` little-endian) and not about the Pi panel's own pixel format. The one thing
/// that IS different is the budget: at the bench panel (1920x1200) this asks for 960x580x4 = 2.2 MB
/// of a 48 MiB heap that already carries a ~9.2 MiB panel back buffer, so `try_reserve_exact` is
/// load-bearing here in a way it never was on x86's 256 MiB.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn open_shell_window(
    pw: usize,
    ph: usize,
) -> Option<(
    alloc::vec::Vec<u8>,
    unaos_kernel::video::FrameBuffer,
    unaos_kernel::video::wm::WinId,
)> {
    use unaos_kernel::video::wm;
    // A terminal-sized window: roughly half the panel, floored so a small gate surface still yields a
    // usable box and clamped so the outer box (surface + chrome) fits the work area under the menu bar.
    let wtop = unaos_kernel::ui_status::top_chrome_h(pw, ph);
    let workh = ph.saturating_sub(wtop);
    let cw = (pw / 2).clamp(320, pw.max(320));
    let ch = (workh / 2).clamp(200, workh.max(200));
    let stride = cw * 4;
    let len = ch.checked_mul(stride)?;
    if cw == 0 || ch == 0 || len == 0 {
        return None;
    }
    let mut store: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    if store.try_reserve_exact(len).is_err() {
        unaos_kernel::bootlog_println!("[shellwin] DECLINE reason=alloc len={}", len);
        return None;
    }
    store.resize(len, 0);
    let mut surf_fb = unaos_kernel::video::FrameBuffer::new();
    // `Bgr` + 4 bytes, matching the console window: `put_pixel` stores b,g,r at bytes 0,1,2 and leaves
    // byte 3 zero — the little-endian `0x00RRGGBB` word `wm::draw_window` reads. Same bytes, no convert.
    surf_fb.init(
        store.as_mut_ptr() as usize,
        len,
        unaos_boot_info::FrameBufferInfo {
            width: cw,
            height: ch,
            stride: cw,
            bytes_per_pixel: 4,
            pixel_format: unaos_boot_info::PixelFormat::Bgr,
        },
    );
    surf_fb.fill_screen(wm::DESKTOP_BG);

    // SPAWN-PLACE — size the outer box before any row exists, then pin the row low in the work area so
    // it does not sit exactly over the centred boot-log console. `create_at` composites the row before
    // it returns (no first-frame jump), reading the `DESKTOP_BG` fill above until the caller renders the
    // prompt into it.
    let (_scale, ow, oh) = wm::spawn_geometry(cw, ch)?;
    let ox = pw.saturating_sub(ow) / 2;
    let oy = wtop + workh.saturating_sub(oh) * 3 / 4;
    let id = wm::create_at(
        wm::KERNEL_OWNER_DESKTOP,
        surf_fb.base(),
        len,
        cw as u32,
        ch as u32,
        stride as u32,
        b"Shell",
        ox + wm::BORDER(),
        oy + wm::TITLE_H() + wm::BORDER(),
    );
    if id == wm::WIN_NONE {
        serial_println!("[shellwin] DECLINE reason=create-failed");
        return None;
    }
    Some((store, surf_fb, id))
}

/// SCHED-X86: the RENDER service — the interactive OS as a scheduled kernel task, and the sole owner
/// of every pixel. Builds its own `Screen`/`TargetPal`/`Console` over the framebuffer the BSP left in
/// `WRITER` (and detached fbcon from), paints the first frame, then blocks on `GUI_CHANNEL_X86` and
/// dispatches each event through the same routing and the same shared `handle_key` the dismantled BSP
/// loop used. Never returns.
///
/// It owns the ~28 MiB cached-RAM back buffer, which is why the handoff block in `kernel_main` must
/// diverge into `run_bsp` BEFORE the BSP builds one of its own: a second shadow OOMs the 48 MiB metal
/// heap (the same budget `fbcon::attach_shadow` is kept off the GUI path for).
///
/// Presentation is one `pal.render()` per received event. That is strictly FEWER presents than the
/// loop it replaces, which rendered on every pass — i.e. ~1 kHz, since it ended each idle pass in
/// `hlt()` and the periodic timer broke it every tick. Blocking on `recv` means an idle render core
/// is off the run queue entirely and `hlt`s.
#[cfg(target_arch = "x86_64")]
fn x86_render_service(cpu: usize) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::pal::GneissPal; // for pal.width()/height()/render()

    // FrameBuffer is Copy: take a handle and release the WRITER lock immediately. All GUI drawing
    // goes to a cached-RAM back buffer; render() flushes only the damaged region.
    let front_fb = *unaos_kernel::video::WRITER.lock();
    let mut screen = unaos_kernel::video::Screen::new(front_fb);

    // SHELLNOTDESK — is the crispy desktop up? Captured ONCE: `desktop_uefi::activate` runs during PCI
    // enumeration, long before this task is spawned, and never releases the latch on the success
    // path, so the answer is stable for the life of the render service.
    //
    // On the crispy desktop the SCENE owns the backdrop — painted into the desktop layer here, before
    // the first present — and the live text shell is kept off the glass (it survives in serial and
    // `TERM_RING` for the Console app, per the facade law). Off the crispy desktop (a pre-takeover
    // boot, a `wc`-off x86 build) the shell is still the desktop and draws exactly as it always did.
    let desktop = desktop_owns_backdrop(); #[cfg(feature = "login")] unaos_kernel::fs::users::boot_session(desktop); // LOGIN13 M1 (R63, rmbp-ledger B189) — the machine boots to the ROOT desktop: this site used to OPEN the login screen (LOGIN M3), and flight 12 shows what that did (`[login] screen open window=2` over a live desktop, no keyboard). `boot_session` opens nothing and says so on the wire; the screen opens at the root session's Log Out. ⚠ LINE-NEUTRAL fold.
    if desktop {
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] unaos_kernel::video::retire_desktop_chrome(screen.width(), screen.height()); screen.paint_desktop_scene(); // WINEDGE2 (B668): the desktop layer and the shadow fill lay the SAME base — the scene owns the backdrop on x86 too (flight 36's pale boxes: the margin was the picture, the desktop beside it flat DESKTOP_BG)
    }

    // WCSER-REHOME — is this instance a REPLACEMENT for a render task that died with its core?
    //
    // Consumed (`swap`) rather than read, so the flag cannot leak into some later ordinary spawn.
    // A rescue instance differs from the original in exactly one way, and only one: instead of
    // MINTING a shell window it RE-MINTS the dead instance's one (WCSER-REMINT, in the tuple init
    // below). The dead instance's row is still registered in `wm`'s table and its surface memory is
    // still mapped — a parked core frees nothing — so creating a second row would put two shell
    // windows on the desktop, one per rehome (flight 3 had five). The rescue therefore ADOPTS that
    // row: `wm::shell_remint` repoints its surface at this instance's fresh store, a fresh console
    // binds to it, and the keyboard is handed back — the corpse-shell state ("it composites, and
    // nothing types into it", the trade the first cut of this recovery accepted and flight 3
    // repriced as the operator reading "keyboard gone" for 17 minutes) no longer survives the
    // recovery. Keys additionally still reach ring-3 apps through `user_input_route`, as before.
    let rescue = RENDER_RESCUE_X86.swap(false, Ordering::SeqCst);
    // WCSER-REHOME — this instance's OWNER EPOCH, captured once. Re-checked every pass below; see
    // `RENDER_ROLE_EPOCH_X86` for why a role needs the same revenant discipline `comp_gate_release`
    // gives the gate.
    let my_epoch = RENDER_ROLE_EPOCH_X86.load(Ordering::Acquire);
    if rescue {
        unaos_kernel::bootlog_println!(
            ":: SCHED-X86: render task is a REHOMED instance on core {} — draining GUI_CHANNEL_X86 \
             again; the previous instance's shell window is owed a re-mint (WCSER-REMINT, below) ::",
            cpu
        );
    }

    let mut pal = unaos_kernel::pal::TargetPal::new(&mut screen);
    let mut console = unaos_kernel::console::Console::new();

    // SHELLWIN — the live shell's OWN compositor window (crispy desktop only). Built here so its
    // `Screen`/`TargetPal`/`Console` live for the service's life alongside the panel's `pal`, and for
    // the same reason: a persistent `TargetPal` borrows its `Screen`, so both are flat locals (a per-
    // keystroke `TargetPal::new` would also spam the once-per-surface `:: UI1:` line). Off the crispy
    // desktop (pre-takeover, or `open_shell_window` declining) `shell_id` stays `WIN_NONE` and the
    // dummy surface is never drawn — the keystroke path falls to the backdrop `console` exactly as
    // before. Folded to nothing on `wc`-off x86 and (via the enclosing fn's `cfg`) on aarch64.
    // `_shell_store` is bound but never read ON PURPOSE: the `wm` row holds a raw pointer into
    // its heap buffer, and keeping it as a live local (the render service never returns) keeps that
    // allocation from being freed for the row's life. Underscore-prefixed so it raises no unused
    // warning; the empty `Vec` on the non-window paths costs nothing. Every binding is `mut` since
    // SHELLPIN: the dock's pinned shell tile can ask this service to REOPEN a closed shell window,
    // which rebinds the whole tuple (see the reopen arm below the drain loop).
    #[cfg(feature = "wc")]
    let (mut _shell_store, mut shell_screen, mut shell_console, mut shell_id) = {
        let empty = || {
            (
                alloc::vec::Vec::new(),
                unaos_kernel::video::Screen::direct(unaos_kernel::video::FrameBuffer::new()),
                unaos_kernel::console::Console::new(),
                unaos_kernel::video::wm::WIN_NONE,
            )
        };
        if desktop && !rescue && unaos_kernel::boot::desktop() { // INSTALLBARE (R86): no shell window before the Desktop phase — the desktop is built at login (`video::desktopbuild`, DESKTOPBUILT B387 / R93). SAME-LINE fold.
            let info = front_fb.info();
            match open_shell_window(info.width, info.height) {
                Some((store, fb, id)) => {
                    let mut con = unaos_kernel::console::Console::new();
                    con.mark_in_window();
                    // SHELLWIN-OOM — `direct`, NOT `new`: `Screen::new` double-buffers, and its
                    // infallible `vec![0u8; len]` of a second surface-sized (~5 MB) back buffer is
                    // the exact allocation that OOM-panicked GR26's metal boot at desktop-ready,
                    // 14 ms after this window's first present. The surface store above is the one
                    // buffer this window needs; `direct` adds zero.
                    (store, unaos_kernel::video::Screen::direct(fb), con, id)
                }
                None => empty(),
            }
        } else if rescue {
            // WCSER-REMINT — the rescue instance re-mints the dead instance's shell window, by
            // ADOPTION (see the ledger in `wm.rs`). Three states, three arms:
            //
            //  * the corpse's row is LIVE (the ordinary rehome — a steal kills the render core and
            //    touches no row): repoint that row's surface at a fresh store, bind a fresh console,
            //    hand the keyboard back. Same id, same box — the window count does not grow, however
            //    many rehomes a boot suffers (flight 3: five). This is the state the dock-reopen
            //    route can NEVER reach: `dock::pin_shell` offers the shell tile only when no live
            //    `KERNEL_OWNER_DESKTOP` row exists, and here one does.
            //  * NO row, on the crispy desktop (the wedge-abandon teardown closed it, or the
            //    operator did, before the core died): mint fresh through the SAME fallible path the
            //    dock reopen arm uses — flight 3's `[shellwin] reopen win=2 route=dock` proves that
            //    path works from a rescue instance; this runs it at bring-up instead of waiting for
            //    an operator to find the dock tile.
            //  * NO row, no desktop: nothing to re-mint and nowhere to put one — `empty()`, the
            //    declined-surface shape every path below already handles.
            //
            // NOT gated on `desktop` for the adoption arm, deliberately: a `KERNEL_OWNER_DESKTOP`
            // row exists iff something minted a shell window (the crispy desktop at bring-up, or
            // the wedgeinj fixture on the QEMU gate, where `desktop_uefi::activate` never runs), and
            // adopting whatever exists is precisely what makes the recovery exercisable headlessly.
            //
            // Focus, per flight 3's D-7 finding (focus parked on kernel furniture = keys consumed by
            // nothing): the successful re-mint takes the keyboard for the shell —
            // `user_input_set_active(0)` + `focus_changed(KERNEL_OWNER_DESKTOP)`, the exact pair the
            // dock reopen arm uses — so focus is never left parked on a corpse. One focus steal per
            // rehome, priced against 17 minutes of "keyboard gone".
            use unaos_kernel::video::wm;
            match wm::shell_row_geometry() {
                Some((id, w, h, stride)) => {
                    let len = h.saturating_mul(stride);
                    let mut store: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
                    if len == 0 || stride % 4 != 0 || store.try_reserve_exact(len).is_err() {
                        // The corpse row stays on glass — the pre-REMINT behaviour, now a named
                        // decline instead of a policy.
                        serial_println!(
                            ":: [wcser] shell re-mint DECLINE reason=alloc win={} len={} — the \
                             corpse window stays == tripwire ::",
                            id,
                            len
                        );
                        empty()
                    } else {
                        store.resize(len, 0);
                        let mut fb = unaos_kernel::video::FrameBuffer::new();
                        // Same surface contract as `open_shell_window`: `Bgr` + 4 bytes, the
                        // little-endian `0x00RRGGBB` word `wm::draw_window` reads.
                        fb.init(
                            store.as_mut_ptr() as usize,
                            len,
                            unaos_boot_info::FrameBufferInfo {
                                width: w,
                                height: h,
                                stride: stride / 4,
                                bytes_per_pixel: 4,
                                pixel_format: unaos_boot_info::PixelFormat::Bgr,
                            },
                        );
                        fb.fill_screen(wm::DESKTOP_BG);
                        if wm::shell_remint(id, fb.base(), len, w, h, stride) {
                            let mut con = unaos_kernel::console::Console::new();
                            con.mark_in_window();
                            // On glass now (BG fill; the prompt paint below follows on the crispy
                            // desktop), owner-fenced like every present of this id.
                            let _ = wm::present_outcome_owned(id, wm::KERNEL_OWNER_DESKTOP);
                            unaos_kernel::arch::x86_64::syscall::user_input_set_active(0);
                            wm::focus_changed(wm::KERNEL_OWNER_DESKTOP);
                            serial_println!(
                                ":: [wcser] shell re-minted win={} — corpse row adopted in place \
                                 ({}x{} surface repointed, fresh console bound, keyboard handed to \
                                 the shell) == witness ::",
                                id,
                                w,
                                h
                            );
                            (store, unaos_kernel::video::Screen::direct(fb), con, id)
                        } else {
                            // The row closed or changed between the geometry read and the repoint
                            // (a wedge-abandon teardown racing the rescue). Fail closed: the dock
                            // tile now exists for exactly this state.
                            serial_println!(
                                ":: [wcser] shell re-mint DECLINE reason=row-changed win={} — the \
                                 dock's shell tile is the reopen route == tripwire ::",
                                id
                            );
                            empty()
                        }
                    }
                }
                None if desktop => {
                    let info = front_fb.info();
                    match open_shell_window(info.width, info.height) {
                        Some((store, fb, id)) => {
                            let mut con = unaos_kernel::console::Console::new();
                            con.mark_in_window();
                            unaos_kernel::arch::x86_64::syscall::user_input_set_active(0);
                            serial_println!(
                                ":: [wcser] shell re-minted win={} — fresh row (the corpse was \
                                 already closed before the rehome) == witness ::",
                                id
                            );
                            // SHELLWIN-OOM — `direct`, never `new`, as above.
                            (store, unaos_kernel::video::Screen::direct(fb), con, id)
                        }
                        // `open_shell_window` named its decline on the wire.
                        None => empty(),
                    }
                }
                None => empty(),
            }
        } else {
            empty()
        }
    };
    #[cfg(feature = "wc")]
    let mut shell_pal = unaos_kernel::pal::TargetPal::new(&mut shell_screen);
    #[cfg(feature = "wc")]
    let mut shell_dirty = false; #[cfg(feature = "wc")] let mut shell_gen = unaos_kernel::video::wm::winid_gen(shell_id); // APPPIN — the generation the live tuple was minted on: the quit arm's recycled-slot fence (an id is a slot alias; the (id, gen) pair is the identity). ⚠ FOLDED, `#[cfg]` on the statement — line-neutral.
    // FURNITUREFOCUS — publish where a slot-0 keystroke LANDS as of this binding, so the click
    // router's furniture arms can decline a keyboard hand-off into a dead sink (flight 3 D-7:
    // the corpse shell read as "keyboard gone" because `user_input_set_active(0)` pointed at a
    // tuple this task never bound). One line, computed FROM the tuple rather than alongside it,
    // so every arm above — boot mint, its decline, the WCSER-REMINT adoption and each of its
    // decline arms — is covered by construction and cannot drift from the truth it publishes.
    #[cfg(feature = "wc")]
    unaos_kernel::arch::x86_64::syscall::shell_key_sink_note(
        desktop,
        shell_id != unaos_kernel::video::wm::WIN_NONE,
    );

    if desktop {
        unaos_kernel::bootlog_println!(
            "[shelldesk] backdrop=crispy-scene shell=off-glass bg={:08X} core={}",
            unaos_kernel::video::wm::DESKTOP_BG,
            cpu
        );
        // SHELLWIN — paint the first prompt into the shell window's surface and composite it, so the
        // operator sees a live, focusable shell on the crispy desktop from the first frame.
        #[cfg(feature = "wc")]
        if shell_id != unaos_kernel::video::wm::WIN_NONE {
            shell_console.draw(&mut shell_pal);
            shell_pal.render();
            // SHELLWIN — owner-fenced for consistency with the drain-loop present below (the shell
            // window is a closable `KERNEL_OWNER_DESKTOP` row); harmless here since the row was just
            // created, but it keeps every present of this id on the one recycled-id-safe verb.
            let _ = unaos_kernel::video::wm::present_outcome_owned(
                shell_id,
                unaos_kernel::video::wm::KERNEL_OWNER_DESKTOP,
            );
            unaos_kernel::bootlog_println!(
                "[shellwin] backdrop=crispy-scene shell=window win={} surf={}x{} core={} == witness ::",
                shell_id,
                shell_pal.width(),
                shell_pal.height(),
                cpu
            );
        }
    } else {
        console.draw(&mut pal);
    }
    pal.render();
    // The falsifiable pair to the spawn-site line: this one is printed by the task ITSELF, after it
    // has built the panel surface and presented a frame. Spawned is not dispatched (the WINX-2/WINX-3
    // lesson); a spawn line with no dispatch line means the task is sitting in a run queue nobody
    // pops, which is the exact failure this whole arc exists to remove.
    unaos_kernel::bootlog_println!(
        ":: SCHED-X86: render task dispatched on core {} — panel owned by the scheduler ::",
        cpu
    );
    // WITCORE: the placement VERDICT, and the reason it lives here rather than at the publish site.
    // `cpu` above is what the spawn site ASKED for; this call additionally reads the core the
    // hardware says it is running on and the split read back out of `smp::SPLIT`, and cross-checks
    // both against the pool `worker_cpu`/`xhci_worker_cpu` will hand out. Three producers, so the
    // PASS/FAIL can actually fail — unlike a check made at publish time against the publisher's own
    // arguments, which is a tautology dressed as evidence.
    //
    // WCSER-REHOME — NOT on a rescue instance, and the skip is a correctness fix rather than a
    // convenience. `confirm_render_core` asks "is this task on the core the boot-time split
    // published?", and for a re-homed render task the honest answer is NO BY CONSTRUCTION: the
    // published core is the corpse we were spawned to replace. Running it would print
    // `verdict=FAIL` for a recovery that worked perfectly, which is worse than not printing — a
    // FAIL that fires on the success path teaches every later reader to ignore the instrument.
    // The re-home prints its own witness (`[wcser] REHOMED …`) naming both cores instead.
    if !rescue {
        unaos_kernel::arch::smp::confirm_render_core(cpu);
    }

    // CURSOR-HIDE: whether the last pass drew the cursor, so the auto-hide transition erases the
    // sprite exactly once. Driven by the input service's `Event::Timer` pulse when nothing is typed.
    let mut cursor_was_visible = false;

    // PTRCH — an event this task has taken OFF the channel and has not dispatched yet: the one
    // non-motion report the fold below had to pull in order to discover that a run of motion had
    // ended. It is dispatched next, in its own turn and in its own order; nothing is ever dropped or
    // reordered by carrying it here.
    //
    // **It lives outside BOTH loops, and that placement is the correctness of the whole fold.** The
    // drain has early exits that are not "the channel is empty" — `handle_key` answering `true` means
    // a command took the whole screen, and the drain stops so the rest of the burst is not painted
    // over it before it is presented. An event held here across one of those exits is off the channel
    // and cannot be re-read from it, so a `pending` scoped to the outer loop's BODY would be
    // re-initialised to `None` on the next pass and the event would be gone — one keystroke or one
    // click swallowed, nondeterministically, only on the boots where a full-screen command ran. Held
    // out here it is instead the first thing the next pass dispatches.
    let mut pending: Option<unaos_kernel::pal::Event> = None;

    loop {
        // WCSER-REHOME — AM I STILL THE INCUMBENT? Two relaxed loads, first thing, every pass.
        //
        // On every ordinary boot this is a compare that never fails: the epoch moves only when a
        // steal declares a core dead. It fires in exactly one situation — this task's core was
        // declared dead, its role was re-homed to a live core, and then this core CAME BACK. That
        // core is a revenant, and if it simply resumed its loop the machine would have two consumers
        // of `GUI_CHANNEL_X86` and two owners of the panel present, which is the split-brain
        // `fbcon::detach()` exists to prevent.
        //
        // It RETIRES rather than returns, and that is load-bearing: `wm`'s rows hold RAW POINTERS
        // into this function's locals (`_shell_store`'s heap buffer, the panel `Screen`), and the
        // whole reason those are flat locals in a never-returning task is to keep them alive for the
        // rows' lifetime. Returning would drop them and leave the compositor blitting from freed
        // memory. So the frame stays on the stack forever and the task sleeps out of the way — off
        // the channel, off the panel, holding nothing.
        if RENDER_ROLE_EPOCH_X86.load(Ordering::Relaxed) != my_epoch {
            serial_println!(
                ":: [wcser] REVENANT render instance on core {} RETIRING — epoch {} was superseded \
                 by {}; this core was declared dead and its role re-homed, and a second consumer of \
                 GUI_CHANNEL_X86 is worse than none == tripwire ::",
                cpu,
                my_epoch,
                RENDER_ROLE_EPOCH_X86.load(Ordering::Relaxed)
            );
            loop {
                unaos_kernel::arch::sched::sleep_ticks(1000);
            }
        }
        // WEDGEINJ (wedgeinj knob, default OFF) — the injected phase-33 park, and it is called HERE,
        // at the top of the render loop, for two reasons. It must run on the RENDER task, because
        // the defect under test is "the core carrying a singleton role died" and killing a pool core
        // would prove nothing. And it must run BEFORE the `recv` below, so the task is already gone
        // when the input service next offers an event — which is the ordering that makes the channel
        // fill and the whole INPUT-UNGATE / WCSER-REHOME chain execute. The `Event::Timer` heartbeat
        // wakes this loop every 250 ms, so the fuse is honoured within one pulse of its deadline even
        // on a desktop with no input at all. Compiles to nothing without the knob.
        unaos_kernel::video::wm::wedgeinj_park_maybe();
        // Block until an event arrives — an idle render core burns nothing. PTRCH: unless one is
        // already in hand, in which case parking would be a deadlock against an event we ourselves
        // removed from the channel.
        let mut raw = match pending.take() {
            Some(ev) => ev,
            None => gui_recv_blocking_x86(),
        };

        // SCHED-X86 DRAIN: dispatch EVERY queued event, then present ONCE below — the dismantled
        // BSP loop's semantic, kept deliberately. Presenting per event is the regression this file
        // already documents (see the CURSOR-10 note on the old loop): a native-resolution flush is
        // slow, so one present per event made "the cursor never catch up; typed text appeared
        // seconds late". A keystroke burst or one trackpad sweep queues dozens of events into the
        // 64-slot channel, and each would otherwise cost its own full present.
        loop {
            // PTRCH — **THE CHANNEL'S OWN FOLD, and the reason PTRDEAD's is not enough on its own.**
            //
            // PTRDEAD folds a relative-motion backlog in `pal::EVENT_QUEUE`. That is the right place
            // for the producer's backlog — but on the SCHED-X86 split the backlog does not sit there.
            // `input_service` runs on its own core and drains `pal::next_event()` to exhaustion
            // every ~1 ms, so the ring is essentially always empty and there is nothing there to fold
            // INTO; what the input service does with each event is offer it into this 64-slot
            // channel, one slot per report. So a render core stalled inside a witness burst
            //
            // INPUT-UNGATE amends the first clause, and only the first: the producer now stops
            // taking from the ring while it holds a must-survive event this channel refused, so
            // "essentially always empty" is true while this task is KEEPING UP and false while it is
            // not. That does not weaken the argument for this fold — it strengthens it. The backlog
            // still lands here first (the channel fills before the ring starts holding), and the
            // producer's own fold only ever engages after this one has already been outrun.
            // accumulates the whole gesture HERE, as 64 separate entries, and then walks them one at
            // a time — each costing a `wc_route_event`, a witness line and a `wc_route_tail`. Same
            // defect, one pipe stage downstream, and the ring's fold cannot see it.
            //
            // The fold is PTRDEAD's, in PTRDEAD's shape, for PTRDEAD's reason: relative deltas are
            // ADDITIVE (`cursor::move_rel` adds; `wc_drag_motion` reads the resulting ABSOLUTE
            // position, so a folded run steers a live drag to exactly the same place), so summing a
            // run of them changes neither the cursor's destination nor any window's.
            //
            // Three properties it shares with the ring's, each load-bearing:
            //   * **it never crosses another event.** The run stops at the first non-`Event::Mouse`
            //     the channel hands back, and that event becomes `pending` — dispatched next, in
            //     order. So a `Button` can never end up behind motion that arrived after it, which
            //     is the ordering GHOST-DRAG's cure is built on. In particular the release edge that
            //     DRAGGLIDE hoisted ahead of its own lift arrives here already ahead of it, and this
            //     fold cannot move it back: it stops AT the edge.
            //   * **`MouseAbsolute` is never folded** — absolute positions are not additive, and the
            //     QEMU tablet fixtures that assert an exact resting coordinate drive that variant.
            //   * **the ledger stays exact.** `GUI_RECV_X86` is charged inside the recv helpers, so
            //     every event pulled by the fold is counted the moment it leaves the channel and
            //     `sent - recv` still reads as live occupancy. The fold gets its OWN term.
            if let unaos_kernel::pal::Event::Mouse { x, y } = raw {
                let (mut sx, mut sy) = (x, y);
                loop {
                    let next = match pending.take() {
                        Some(e) => Some(e),
                        None => gui_try_recv_x86(),
                    };
                    match next {
                        Some(unaos_kernel::pal::Event::Mouse { x: nx, y: ny }) => {
                            // `saturating_add` for the reason `pal` uses it: the fold is unbounded in
                            // principle, and a wrapped delta would throw the arrow across the panel.
                            sx = sx.saturating_add(nx);
                            sy = sy.saturating_add(ny);
                            GUI_FOLD_X86.fetch_add(1, Ordering::Relaxed);
                        }
                        other => {
                            pending = other;
                            break;
                        }
                    }
                }
                raw = unaos_kernel::pal::Event::Mouse { x: sx, y: sy };
            }
            // WINX-7 / CLICK-X86 — the router pair, in the dismantled loop's exact order. A pointer
            // BUTTON is ADDRESSED before it is DELIVERED: `user_input_route` routes by FOCUS, which is
            // right for a keystroke and wrong for a click (that belongs to the window under the cursor),
            // so `wc_click_route` hit-tests the press first and answers `true` only when it CONSUMED the
            // event. Both return `Event::Unknown` (never `Event::None`) for a consumed event.
            //
            // WC-TAB/x86 — and TAB is judged ahead of both, for the reason the dismantled loop's copy
            // of this block states: it is addressed to the window system rather than to any app, and
            // intercepting it after `user_input_route` would mean the focused app swallows the only
            // exit from its own window. This is the seam the bench media actually runs, so it is the
            // one Boot AH's trap was sprung on.
            // USBDBG-INVERT — the debug view on the seam the bench media actually runs: PRINT, then
            // ROUTE. Keyed on the RAW report (see `usbdebug_event_print`) so a report consumed into a
            // focused window's ring is still seen by the operator, and placed ahead of the router so
            // nothing about routing changes on a knob build.
            //
            // PTRCH — the call MOVED from here into [`gui_try_recv_x86`]/[`gui_recv_blocking_x86`],
            // i.e. onto the moment an event leaves the CHANNEL rather than the moment this loop
            // dispatches it. That is the honest seam once the fold above exists: printing here would
            // show one line for a run of reports the hardware genuinely sent, and the operator would
            // read a pad that had gone quiet off a capture in which it was streaming. Raw is what the
            // hardware sent — the fold is this loop's business, not the witness's — and the print is
            // still ahead of every router, still consumes nothing, and still keys on the raw report.
            let ev = unaos_kernel::arch::x86_64::syscall::wc_route_event(raw);

            match ev {
                unaos_kernel::pal::Event::Key(c) => {
                    // INSTGUI — while the installer dialog is open it owns the keyboard; the console
                    // resumes the moment it closes.
                    #[cfg(all(feature = "wc", feature = "instgui"))]
                    let consumed = unaos_kernel::video::instgui::consume_key(c);
                    #[cfg(not(all(feature = "wc", feature = "instgui")))]
                    let consumed = false; #[cfg(feature = "login")] let consumed = consumed || unaos_kernel::fs::users::screen_key(c); // LOGIN M3 — after the installer dialog, the login screen; a consumed key never reaches the shell. ⚠ LINE-NEUTRAL append (an unconditional statement beside the cfg'd pair).
                    // SHELLWIN — route the keystroke to its home. A key reaches this arm only when
                    // `wc_route_event` did NOT hand it to a focused ring-3 window (that app has no key
                    // here) and the installer dialog did not consume it — i.e. the keyboard belongs to
                    // the SHELL (`user_input_active() == 0`). On the crispy desktop the shell is now a
                    // compositor WINDOW, so the key is dispatched into that window's own console and
                    // surface; the backdrop scene is never typed on. Off the crispy desktop (pre-
                    // takeover, wc-off, aarch64) the shell is still the desktop layer and `handle_key`
                    // drives the backdrop `console` exactly as before. `handle_key` answers `true` when
                    // the command took the whole screen — the BSP loop used that to stop DRAINING, and
                    // so do we, so the rest of the burst is not painted over it before it is presented.
                    if !consumed {
                        #[cfg(feature = "wc")]
                        {
                            if desktop {
                                // On the crispy desktop the key never falls to the backdrop console
                                // (the shell is off the glass); it goes to the shell WINDOW, or is
                                // dropped if the window failed to open (logged at bring-up).
                                if unaos_kernel::serialdoor::to_window(c, shell_id, shell_gen, &mut shell_console.current_input) { // DOORSPLIT (rmbp-ledger B634) — LINE-NEUTRAL fold: a keyboard key goes to the window if one exists (as before); a DOOR key goes where its line was latched on its first byte — a line held for a window that is gone is adopted into the headless console (`serialdoor::adopt`), and a line begun headless stays headless when a window opens; `false` falls to the door arm below.
                                    let took = handle_key(c, &mut shell_console, &mut shell_pal); unaos_kernel::serialdoor::window_saw(&shell_console.current_input); // DOORSPLIT — LINE-NEUTRAL append: the held window line as it now stands, what an adoption moves.
                                    shell_dirty = true;
                                    if took {
                                        break;
                                    }
                                } else { if unaos_kernel::serialdoor::take_door() { unaos_kernel::serialdoor::key(c); } unaos_kernel::video::lag::key_done(); } // no shell window: nothing is drawn for this key
                            } else if { let took = handle_key(c, &mut console, &mut pal); unaos_kernel::video::lag::layer_owes(); took } { // INPUTSTALL (SR10899): this layer is drawn by `pal.render()` below, which ends the key's timing; no composite pass does
                                break;
                            }
                        }
                        #[cfg(not(feature = "wc"))]
                        {
                            if handle_key(c, &mut console, &mut pal) {
                                break;
                            }
                        }
                    }
                }
                unaos_kernel::pal::Event::Mouse { .. } => {
                    // PTRINSTALL2 (B117): the POSITION was installed by the PRODUCER (`input_service`
                    // -> `x86_ptr_install`, this file's tail) the instant it took this report off the
                    // ring, at HID rate, whatever this core was doing — so this arm no longer calls
                    // `move_rel` (a second install here would double the motion). `draw_over` stays: the
                    // idempotent tail that owes the sprite back if a composite took it down (CURSOR-X86).
                    unaos_kernel::pal::cursor::draw_over(&mut pal);
                }
                unaos_kernel::pal::Event::MouseAbsolute { x, y } => {
                    unaos_kernel::pal::cursor::set_abs(x, y, pal.width() as i32, pal.height() as i32);
                    unaos_kernel::pal::cursor::draw_over(&mut pal);
                }
                // CLICK-X86 — the PRESS arm. Reaching it means the press was NOT consumed by the click
                // router and NOT taken by a user ring, i.e. it is the SHELL's click, and the x86 shell has
                // no click model yet. Deliberately empty of policy (the disposition is already on the wire
                // from the router's `[clickroute]` line); this is where one attaches when it grows one.
                unaos_kernel::pal::Event::Wheel(d) => { let _ = d; #[cfg(feature = "wc")] { if desktop && shell_id != unaos_kernel::video::wm::WIN_NONE { if shell_console.wheel(d, &mut shell_pal) { shell_dirty = true; } } } } /* SCROLLBACK (R75) — a wheel detent no ring-3 window took scrolls the SHELL window's view (plain wheel; Shift is not visible at the event) */ unaos_kernel::pal::Event::Button(_mask) => {} unaos_kernel::pal::Event::Action(a) => { #[cfg(feature = "wc")] { if desktop && shell_id != unaos_kernel::video::wm::WIN_NONE { if shell_console.act(a, &mut shell_pal) { shell_dirty = true; } } else { console.act(a, &mut pal); } } #[cfg(not(feature = "wc"))] { console.act(a, &mut pal); } } // TERMSEL2 — `Console::act` is `terminal_action_in` with the console's SCROLLBACK in hand (a pointer selection can reach it: ⌘C copies it, ⌘X refuses it read-only) and the repaint it owes paid by the console — the input line, or the whole terminal when a scrollback band moved. // TERMSEL — the consumer now takes the console's line and SELECTION by `&mut` (disjoint fields) instead of a clone of the line: `Cut` removes cells from the line and the selection actions move `Console::sel`, and the returned flag says the input line changed, so this arm repaints it with the same `draw_input_line` a keystroke uses (and marks the shell window dirty on the crispy desktop, as the `Event::Key` arm does). A paste still re-enters through the ring AFTER this borrow ends, so the clone APPCLIP took for that reason is not needed. Same console predicate as before. // APPCLIP (R61) — **THE FIRST CONSUMER OF A DESKTOP ACTION, AND IT IS THE TERMINAL.** Until this arc `⌘C`/`⌘V`/`⌘X`/`⌘A` were resolved by the theme’s table at the HID decoder and then dropped (keymap.md §6). This is where they land on the x86 `wc` lane: the same drain, the same `wc_route_event`, the same match as every key and click — an action reaches this arm only when no focused ring-3 window took it, which is exactly the condition under which the keyboard belongs to the SHELL, so no focus test is added here and none may be. `clipboard::terminal_action` copies the SELECTION, or the current input LINE when none is live (TERMSEL, `clipboard.md` §7), and pastes by pushing the clipboard back onto the ring as `Event::Key`, which the `Event::Key` arm at the head of this same match then types and echoes — so a paste and a typed burst are the same code from here down, and `dirty`/`shell_dirty` are set by that arm exactly as they are for hands on the keyboard. `Cut` removes the selection (declined on the wire with none), `SelectAll` selects the line (TERMSEL). It picks its console with the same predicate the `Event::Key` arm above uses (shell WINDOW on the crispy desktop, backdrop console otherwise); duplicating the predicate rather than hoisting it keeps this fold to one line. No `Ctrl-C` case exists here or anywhere on the path — the table never claims it, which is R61’s whole point. ⚠ FOLDED onto the `Button` arm and given no line of its own — `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track’s standing proof and `panic::Location` records embed line numbers (PARITY §5.3); CODE FIRST, then the prose (A10FIX).
                // Timer (the pulse) / KeyUp / Unknown: nothing to dispatch — the tail below still runs.
                _ => {}
            }

            // WMDIRECT — **STEER A LIVE TITLE-BAR DRAG, OFF `raw`, AFTER THE ARMS ABOVE.**
            //
            // The predicate is the RAW report and NOT `ev`, and that distinction is the whole of this
            // line's correctness. `Event::Mouse`/`Event::MouseAbsolute` are PACKABLE, so whenever a
            // ring-3 app holds focus and its ring is not full, `user_input_route` consumes the report
            // and hands back `Event::Unknown` — it never reaches the pointer arms at all. A title-bar
            // grab GUARANTEES exactly that state, because the chrome arm of `wc_click_route_at` calls
            // `user_input_set_active(owner)` with the dragged window's own owner. Keyed on `ev`, the
            // drag would therefore be dead for every app window and alive only for the console and
            // the focus-exempt desktop row (whose arms take `set_active(0)`) — app-dependent,
            // nondeterministic (an app that stops draining fills its ring, the push fails, and the
            // drag springs to life mid-gesture), and with the release edge's unthrottled final
            // reposition TELEPORTING the window to wherever the hand let go.
            //
            // Placed after the `match` rather than beside the routers so that the cursor is FRESH on
            // both branches, which is the other half of it — `wc_drag_motion` reads the shared
            // `pal::cursor` position rather than the report's delta:
            //   * RELATIVE — the PRODUCER installed it (`x86_ptr_install`, PTRINSTALL2) before it was
            //     ever offered to the channel, whoever holds focus; nothing on this core installs it.
            //   * ABSOLUTE — consumed: `track_routed` at the router; declined: the arm above.
            // Exactly ONE tick per pointer report either way, so a relative report is never applied
            // twice and the 16 ms throttle measures real time rather than a doubled rate.
            //
            // Costs one `matches!` on non-pointer events and one atomic load when no drag is live,
            // which is every report on a boot where nobody grabbed a title bar.
            unaos_kernel::arch::x86_64::syscall::wc_route_tail(raw); unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_DRAIN); #[cfg(feature = "wc")] ptrinstall_drained(raw); #[cfg(feature = "wc")] while let Some(p) = unaos_kernel::video::termsel::take_press(shell_id) { let r = shell_console.pointer(&p, &shell_pal); if shell_console.repaint(r, &mut shell_pal) { shell_dirty = true; } } unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_TERMSEL); // TERMSEL2 — THE SHELL'S CLICK MODEL ATTACHES HERE. A press on the shell window's text is consumed by the click router (kernel furniture), which NOTES it for this window (`termsel::pointer_press`/`_motion`/`_release`); the notes are taken after the routed event and its drag tail, in order, and the shell's own `Console` turns each into a cell and a selection change (`Console::pointer`), repainting what the model says moved and marking the window dirty as a keystroke does. `take_press(shell_id)` takes only THIS window's notes, so a fixture's probe row cannot be fed to the shell. The `Event::Button` arm below the router stays empty: a press on the shell never reaches it. ⚠ FOLDED, line-neutral, code first. // PTRINSTALL (B117) — the DRAIN stamp: the moment this dispatch has run its arms and the drag tail. PTRINSTALL2 moved the relative INSTALL to the producer, so a drain no longer installs anything relative; what `lag_max_ms` now reads is how long the channel and this core held the report behind its install — the delivery lag a focused app's drag sees, not the pointer's. Counts post-fold dispatches. ⚠ LINE-NEUTRAL fold, `wc`-erased; the fn is at this file's tail.

            // Take the next queued event if one is already waiting; otherwise the burst is drained
            // and we fall through to the single present. Never parks, so an empty channel costs one
            // failed semaphore try rather than a deschedule.
            //
            // PTRCH — `pending` FIRST: an event the fold above pulled out of the channel to discover
            // the end of a motion run is already off the channel and already counted, so taking it
            // from here is what keeps the drain in arrival order.
            match pending.take().or_else(gui_try_recv_x86) {
                Some(next) => raw = next,
                None => break,
            }
        } console_launch_drain("x86_render_service"); #[cfg(feature = "wc")] unaos_kernel::video::wm::scroll_service(); #[cfg(feature = "wc")] unaos_kernel::procslot::tenant_gone_drain(); /* VUGF2 C1: the dead tenants' dialogs leave on the render pass every wc build runs (dialog.rs gone_service) */ unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_CONSOLE); // SCROLLSERVICEWC (rmbp-ledger B797, BP-video-38): the thumb drag and the bar's hide run HERE, the render pass's own service after the drain, x86's ONE caller of `wm::scroll_service` (no `quarry` cfg, so a `wc` image without Quarry drags a gutter); quarry::service keeps it on aarch64 only. Folded, line-neutral, code before the comment. APPPIN — the DOCK'S CONSOLE launch drains here, beside the shell's and for the identical reason: `dock::press_at` latches rather than opens because the input path may not take a blocking panel lock (LOCKFIX 7847ceea) and `fbcon::panel_console_window_open` takes two, plus the window TABLE. Costs one relaxed swap on a quiet pass. The drain fn has a knob-off `#[inline(always)]` empty twin (this file's tail), so the fold erases to nothing without the desktop and needs no `#[cfg]` here. ⚠ FOLDED onto this line, never added below it — panic `Location`s, PARITY.md §5.3.

        // APPPIN (R49, 2026-09-12) — the SHELL is a pinned app; this is its QUIT and its LAUNCH, at
        // the tail of the same event burst that routed the press (`wc_route_event` ->
        // `wc_click_route_at` -> `dock::press_at`, which POSTS `PinnedApp::Shell`). No reopen route,
        // no latch that remembers an id: the tuple below IS the instance and its life is the row's.
        // Replaces SHELLWIN-REOPEN (the SO1/SO10 mechanisms, retired by design).
        //  * QUIT — the row this tuple was minted for is gone (disc, app-menu Quit or
        //    `wc_close_furniture`, all through `wm::close`; the generation term also catches a slot
        //    re-issued to a stranger): free the store, drop the `Console` and everything typed into
        //    it, rebind an empty `Screen`/`TargetPal`, publish the slot-0 sink UNBOUND. The pin tile
        //    is already on the strip (`dock::pin_shell` sees no `KERNEL_OWNER_DESKTOP` row).
        //  * LAUNCH — a posted press. A live instance (scan-to-press race) is RAISED, never doubled;
        //    otherwise a FRESH one is minted through `open_shell_window` + `Screen::direct`, the exact
        //    path bring-up used (never `Screen::new` — GR26's OOM): new store, new `Console`, new row
        //    (new id and generation), first prompt presented owner-fenced, keyboard handed back.
        //    NOT gated on `desktop`: the tile exists wherever a dock composites, and the QEMU witness
        //    gate drives this arm with no takeover (`dock::apppin_selftest`). A DECLINE mints nothing; `open_shell_window` names it, the tile stays.
        #[cfg(feature = "wc")]
        {
            use unaos_kernel::video::dock::{self, PinnedApp};
            use unaos_kernel::video::wm;
            let row_gone = shell_id != wm::WIN_NONE
                && (wm::owner_of(shell_id) != Some(wm::KERNEL_OWNER_DESKTOP)
                    || wm::winid_gen(shell_id) != shell_gen);
            if row_gone {
                dock::app_quit(PinnedApp::Shell, shell_id, shell_gen, "x86_render_service"); #[cfg(feature = "linuxabi")] unaos_kernel::arch::linuxabi::keys::window_closed(); // SR10898
                _shell_store = alloc::vec::Vec::new();
                shell_console = unaos_kernel::console::Console::new();
                shell_screen =
                    unaos_kernel::video::Screen::direct(unaos_kernel::video::FrameBuffer::new());
                shell_pal = unaos_kernel::pal::TargetPal::new(&mut shell_screen);
                shell_id = wm::WIN_NONE;
                shell_gen = 0;
                shell_dirty = false;
                unaos_kernel::arch::x86_64::syscall::shell_key_sink_note(desktop, false);
            }
            if dock::take_launch(PinnedApp::Shell) {
                if shell_id != wm::WIN_NONE {
                    unaos_kernel::arch::x86_64::syscall::user_input_set_active(0);
                    wm::focus_changed(wm::KERNEL_OWNER_DESKTOP);
                    dock::app_raised(PinnedApp::Shell, shell_id, "x86_render_service");
                } else {
                    let info = front_fb.info();
                    if let Some((store, fb, id)) = open_shell_window(info.width, info.height) {
                        _shell_store = store;
                        shell_console = unaos_kernel::console::Console::new();
                        shell_console.mark_in_window();
                        shell_screen = unaos_kernel::video::Screen::direct(fb);
                        shell_pal = unaos_kernel::pal::TargetPal::new(&mut shell_screen);
                        shell_id = id;
                        shell_gen = wm::winid_gen(id);
                        shell_console.draw(&mut shell_pal);
                        shell_pal.render();
                        let _ = wm::present_outcome_owned(id, wm::KERNEL_OWNER_DESKTOP);
                        unaos_kernel::arch::x86_64::syscall::user_input_set_active(0);
                        wm::focus_changed(wm::KERNEL_OWNER_DESKTOP);
                        unaos_kernel::arch::x86_64::syscall::shell_key_sink_note(desktop, true);
                        shell_dirty = false;
                        dock::app_launched(PinnedApp::Shell, id, "x86_render_service", 1);
                    }
                }
            } unaos_kernel::serialdoor::service(shell_id != wm::WIN_NONE); if shell_id != wm::WIN_NONE && unaos_kernel::shelltask::service(&mut shell_console, &mut shell_pal) { shell_dirty = true; } if shell_id != wm::WIN_NONE && shell_console.font_follow(&mut shell_pal) { shell_dirty = true; } /* TEXTSCALE2 (B814): the face epoch moved -> the shell repaints at the console cell (console.rs tail); LINE-NEUTRAL fold */ if unaos_kernel::video::dock::verb_launch_posted() && shell_id != unaos_kernel::video::wm::WIN_NONE { if let Some(v) = unaos_kernel::video::dock::take_verb_launch() { serial_println!("[dock] dockpin verb {}", v); if unaos_kernel::shelltask::submit_glass(v, &mut shell_console) { shell_dirty = true; } else { let _ = unaos_kernel::origin::with(unaos_kernel::origin::Origin::Glass, || unaos_kernel::shell::dispatch_command(v, &mut shell_console, &mut shell_pal)); shell_console.draw(&mut shell_pal); shell_pal.render(); } } } unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_SHELL); // DOCKPIN — LINE-NEUTRAL fold (main.rs is line-sensitive). A ring-3 table app's tile (activity, settings) latched its VERB; the shell window is the seam that runs it, exactly as if typed. Held until the shell is live (the press also posted the shell launch above). SHELLTASK2 (B474): the line goes through the shell task (`shelltask::submit_glass`); inline only when it declines.
        }

        // CURSOR-HIDE: restore the pixels under the sprite once when the auto-hide delay expires
        // (reappearance is instant — the pointer arms above stamp the activity clock before drawing).
        let cursor_vis = unaos_kernel::pal::cursor::visible();
        if cursor_was_visible && !cursor_vis {
            unaos_kernel::pal::cursor::restore(&mut pal);
        }
        cursor_was_visible = cursor_vis;

        // INSTGUI: pick up disks that enumerate after the dialog opened (repaints only on change).
        // Rides the pulse, which is why the pulse exists.
        #[cfg(all(feature = "wc", feature = "instgui"))]
        unaos_kernel::video::instgui::service(); unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_INSTGUI); #[cfg(all(feature = "wc", feature = "login"))] unaos_kernel::video::crystal::login::submit_drain(); unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_LOGIN); // INPUTSTALL M5 (B375): a login submit computed on the worker is applied here, on the pulse (same-line fold).

        // Present: flush the damaged region of the back buffer to the framebuffer. A no-op when
        // nothing was drawn, so a pure cursor pass (front-buffer sprite) costs almost nothing.
        pal.render(); #[cfg(feature = "wc")] unaos_kernel::video::lag::layer_drawn(); unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_RENDER); // INPUTSTALL2 M1 (B388): each render-loop step is named by a mark after it (same-line folds)

        // SHELLWIN — flush the shell window's surface and composite it ONCE per drained burst, the same
        // drain-then-present-once discipline the backdrop above follows: `handle_key` drew into the
        // shell's cached-RAM back buffer as keys arrived, `render()` copies the damaged rows into the
        // window surface, and `wm::present` composites that surface over the crispy backdrop (the panel
        // flush above already subtracted the window's box from its own damage, so nothing painted over
        // it). After the backdrop present, so the shell window lands on top of the scene.
        #[cfg(feature = "wc")]
        if shell_dirty {
            shell_pal.render();
            // SHELLWIN — the OWNER-FENCED present, not the fence-free `present`. The shell window is
            // `KERNEL_OWNER_DESKTOP`, and `wm::controls`/`ctrls_for` give every non-compat, non-owner-0
            // row a live close/minimise/zoom cluster — so an operator CAN close it (the kernel-furniture
            // close arm reaps the row by id) or minimise it (parked below `SHELL_Z`). `shell_id` is a
            // recycled slot alias with no generation, so a fence-free `present(shell_id)` after a close
            // would composite whatever row later took the slot. `present_outcome_owned` declines a slot
            // whose owner is no longer `KERNEL_OWNER_DESKTOP` (`NoRow`) and suppresses a parked one
            // (`Suppressed`) — the same recycled-id fence `fbcon` uses for the closable console window
            // (NORMALWIN). The close is no longer a one-way trip: the dock PINS a permanent shell
            // tile (SHELLPIN, `video/dock.rs`) whose press latches a reopen request this loop
            // services below — the reopen route the GR27 review note asked for, per the standing
            // rule ("closeable means build the reopen route, not withhold the button").
            let _ = unaos_kernel::video::wm::present_outcome_owned(
                shell_id,
                unaos_kernel::video::wm::KERNEL_OWNER_DESKTOP,
            );
            shell_dirty = false;
        } unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_PRESENT);

        // SCHED-X86 depth witness. `sent - recv` is the LIVE occupancy of the 64-slot channel, and it
        // is the number that separates "the render task is keeping up" from "the render task is
        // wedged and the input task is one burst away from blocking in `send`". Both counters are
        // read HERE, from the consumer side, after the present — so the line is a measurement of the
        // steady state, not of this task's own start-up. Rate-limited to ~5 s.
        let now_ms = unaos_kernel::arch::ms();
        let last = GUI_DEPTH_LAST_MS.load(Ordering::Relaxed);
        if now_ms.wrapping_sub(last) >= 5000 || last == 0 {
            GUI_DEPTH_LAST_MS.store(now_ms.max(1), Ordering::Relaxed);
            let sent = GUI_SENT_X86.load(Ordering::Relaxed);
            let recv = GUI_RECV_X86.load(Ordering::Relaxed);
            // PTRCH — `fold` is APPENDED at the tail (the standing insertion rule), and it is the term
            // that separates the two ways `inflight=0` can be true. A channel that is empty because
            // nothing was queued and a channel that is empty because the consumer summed a whole
            // gesture into one dispatch read identically in `sent`/`recv`/`inflight`; `fold` is how
            // many reports took the second path, i.e. how far behind the pad this core fell.
            if unaos_kernel::census::on(unaos_kernel::census::SCHEDX86) { serial_println!(
                "[schedx86] depth sent={} recv={} inflight={} (render core {}) fold={}",
                sent,
                recv,
                sent.wrapping_sub(recv),
                cpu,
                GUI_FOLD_X86.load(Ordering::Relaxed)
            ); } #[cfg(feature = "wc")] ptrinstall_rollup(); // PTRINSTALL (B117) — rides the depth line's 5 s gate as a SIBLING LINE rather than a term on the depth line: the depth format string is in every x86 image, `wc` on or off, so a term appended there moves the knob-off image (`./arroyo knoboff wc` exit 1); a `wc`-erased statement folded here does not. ⚠ LINE-NEUTRAL fold; the fn is at this file's tail.
            // SCHEDLOAD-X86 load witness, riding the depth line's clock gate — the two are the answer
            // halves of one question and are worth reading as a pair: `depth` says whether the GUI
            // pipe is backed up, `load` says what the other seven cores were doing while it was not.
            // Every boot emits this without an operator launching anything, which is the whole point:
            // until now the only per-core load feed on x86 was `SYS_CPUPULSE`, i.e. a ring-3 app
            // somebody had to start, so no unattended capture has ever contained a load number.
            //
            // Emitted from HERE — after `pal.render()`, inside the existing rate limit — deliberately.
            // The event-routing block above (`wc_click_route` -> `user_input_route` -> `handle_key`)
            // is the seam of the open focus-trap defect and is not to be perturbed by an instrument.
            unaos_kernel::arch::sched::emit_load_witness(""); unaos_kernel::arch::sched::emit_smpload_witness(); #[cfg(feature = "witness")] unaos_kernel::arch::sched::smpload_selftest(); #[cfg(any(all(feature = "smolnet", target_arch = "x86_64"), all(feature = "sntp6", feature = "net6", target_arch = "aarch64")))] unaos_kernel::net_tick::service_tick(); // SNTPDRV M1 (the 5 s clock drives the arch-neutral net seam) — SMPLOAD (B227) — ⚠ SAME-LINE fold, line-NEUTRAL: the VERDICT over the load line's own counters (its 10 s gate is inside) and the one-shot pure-judge fixture, riding the same 5 s clock.
            // R0 / rtwit: the WORST-CASE RULER's rollup, riding the same ~5 s gate. Emits the
            // `[rtwit]` line (input→present max/p99, per-lock max holds, max interrupt-mask span,
            // ruler overhead) and resets every per-span slot. A no-op inline shim when `rtwit` is off.
            unaos_kernel::rtwit::rollup(); unaos_kernel::video::lag::seg(unaos_kernel::video::lag::S_ROLLUPS);
            // R1 / rtpi: the PRIORITY-INHERITANCE witness rollup, riding the same ~5 s gate. Emits
            // `[rtpi] inherits=<n> max_jump=<lvl> chain_max=<d> active=<gauge>` (0 / `--` honestly
            // when no inversion occurred) plus the span's rate-limited `[rtpi] inherit …` traces.
            // `#[cfg]`-gated (not a shim call) so a knob-off kernel carries none of its symbols and
            // stays bit-identical.
            #[cfg(feature = "rtpi")]
            unaos_kernel::rtpi::rollup();
        }
    }
}

// ── SERWIT-1 ────────────────────────────────────────────────────────────────────────────────────
// Drive the serial-transport stress fixture: one kernel worker per online AP, all parked on a gate so
// their bursts overlap instead of trickling one core at a time (a trickle would never contend, and a
// fixture that cannot reproduce the defect it guards is decoration). This runs on the boot path,
// before the BSP joins the scheduler, so it waits the same bounded-on-`ticks()` way `await_verdict`
// does rather than joining, then prints the verdict itself. Bounded on both ends: the wait gives up on
// the ms-clock, and the verdict prints the real numbers either way — a timeout shows up as a short
// `sent` count and reads FAIL, never as silence, which would be an ironic way for this particular
// fixture to fail.
// ── SERWIT-1 ────────────────────────────────────────────────────────────────────────────────────
// Drive the serial-transport stress fixture: one kernel worker per online AP, all parked on a gate so
// their bursts overlap instead of trickling one core at a time (a trickle would never contend, and a
// fixture that cannot reproduce the defect it guards is decoration). The BSP is not scheduled, so it
// waits the same bounded-on-`ticks()` way `await_verdict` does rather than joining, then prints the
// verdict itself. Bounded on both ends: the wait gives up on the ms-clock, and the verdict prints the
// real numbers either way — a timeout shows up as a short `sent` count and reads FAIL, never as
// silence, which would be an ironic way for this particular fixture to fail.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn serwit1_run(online: &[usize]) {
    let workers = unaos_kernel::serial_ring::serwit_worker_count(online.len());
    let (b_sub, b_emit, b_drop) = unaos_kernel::serial_ring::serwit_snapshot();
    for (i, &cpu) in online.iter().take(workers).enumerate() {
        let _ = i;
        unaos_kernel::arch::sched::spawn("serwit-burst", serwit_entry, cpu, cpu, 1);
    }
    unaos_kernel::serial_ring::serwit_release();
    let deadline = unaos_kernel::arch::ticks() + 4000; // ~4 s at the calibrated 1 kHz
    while !unaos_kernel::serial_ring::serwit_all_done(workers)
        && unaos_kernel::arch::ticks() < deadline
    {
        core::hint::spin_loop();
    }
    unaos_kernel::serial_ring::serwit_verdict(workers, b_sub, b_emit, b_drop);
}

/// `spawn` entry thunk: the scheduler hands the task its `arg`, which here is the core index the
/// worker stamps into every line it prints.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn serwit_entry(cpu: usize) {
    unaos_kernel::serial_ring::serwit_worker(cpu);
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // SERWIT-1: switch the serial transport to its raw, lock-free, synchronous mode BEFORE the first
    // print below. From here on `_print` does not touch the UART Mutex at all — which is what makes
    // these two lines reach the wire even when this very core died holding it (the old shape lost the
    // `try_lock` to itself and dropped the whole panic message: red screen, no words). It also flushes
    // anything other cores had staged just before the fault. Takes no lock, so it cannot deadlock.
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] unaos_kernel::video::panicscreen::note_panic(info); unaos_kernel::serial_ring::enter_panic_mode(); // PANICSCREEN (B406): the reason and its file:line, first (only the first entry counts)
    #[cfg(target_arch = "aarch64")]
    unaos_kernel::arch::kstack::stop_machine("panic");
    // The stop screen, with the message and its place on it (visible on hardware with no serial), then the same on serial.
    let what = format_args!("{}", unaos_kernel::video::stopscreen::ERROR);
    match info.location() {
        Some(l) => unaos_kernel::video::fbcon::panic_screen(what, format_args!("{}:{} {}", l.file(), l.line(), info.message())),
        None => unaos_kernel::video::fbcon::panic_screen(what, format_args!("{}", info.message())),
    }
    serial_println!("=== KERNEL PANIC ===");
    serial_println!("{}", info);
    #[cfg(target_arch = "aarch64")]
    unaos_kernel::arch::kstack::halt();
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] unaos_kernel::video::panicscreen::finish(); #[cfg(all(target_arch = "x86_64", not(feature = "wc")))] unaos_kernel::arch::hlt_loop(); // PANICSCREEN (B406): the log, the 10 s countdown, the restart (UNAOS_PANIC_HOLD holds)
}

// ── JETSON-EL0 (M1b): the Orin's first EL0 round trip ───────────────────────────────────────────────
//
// Bring the user address space up, load the `USER_BLOB` hello program into it, seal the code page W^X,
// and enqueue one EL0 task plus its verdict — the `run_capstone_boot_core` terminus dispatches both
// (a spawn only pushes to the run queue).
//
// WHY IT LIVES AT THE FILE TAIL, CALLED ON THE TERMINUS LINE. Exactly the RAST-TEGRA convention above,
// for exactly the RAST-TEGRA reason (PI-V3D-1, bisect-proven): `panic!`/`assert!`/bounds-check sites
// bake a `core::panic::Location` — file AND LINE — into rodata, so inserting even a comment line ahead
// of them shifts every later Location and the knob-off image stops being byte-identical. A tail
// definition plus a same-line call adds ZERO source lines before any Location, which is what keeps the
// disarmed jetson media bit-for-bit equal to baseline. (Found the hard way: the first cut of this arc
// put a 35-line block inline here and moved the media hash with the knob OFF.)
//
// WHY IT SITS AFTER `timer::set_not_live()` — a deviation from the M1b brief, recorded because it is
// load-bearing. The brief put the spawn BEFORE that disarm. It cannot go there: the user window hangs
// off `L1_EL1`, and `L1_EL1` is not the live root until `boot_tegra::drop_to_el1` installs it in
// TTBR0_EL1, so a pre-drop `syscall::setup()` would copy the blob through a user VA that translates to
// NOTHING under the EL2 `L1` and fault into the Part-C vector. `set_not_live()` is on the very next
// line after that drop, so "after the drop" is necessarily "after the disarm". Nothing is lost: the
// disarm retires the timer INTERRUPT (CNTP_CTL=0 at the drop), while the verdict's bound is CNTPCT,
// which free-runs. The site is also after `exceptions::install()` on purpose — that is what puts the
// real `VBAR_EL1` in place for the `SVC` the EL0 task takes; `mmu_tegra::arm_el1_fault_vector()` is a
// syndrome-printing landing vector, not a syscall handler.
#[cfg(all(feature = "tegra_el0", target_arch = "aarch64"))]
fn tegra_el0_start_maybe() {
    if !unaos_kernel::arch::mmu_tegra_el0::install() {
        // `install` already printed WHY it refused; this is the machine-checkable FAIL line, so a
        // capture never has to infer the outcome from the absence of a PASS.
        serial_println!(":: TEGRA-EL0: el0-hello round-trip -> FAIL — user window not installed ::");
        return;
    }
    let demo = unaos_kernel::arch::syscall::setup();
    unaos_kernel::arch::syscall::protect();
    // ORIN-CORE0 (orin 26) — CPU_AUTO, not a pin to core 0. The pin's reason ("the boot core is the one this function has just proven is at EL1 with the real VBAR_EL1") EXPIRED with ORIN-APSRUN: every AP re-runs `exceptions::install` and stamps `EL1_CORE_MASK` before this line runs (render12 A1 wire: `[apsrun] cpu 1..5 joins run() at EL1` at lines 1671-1715, `el0-hello spawned` at 1741), and the boot core is NOT in `ONLINE_MASK` yet (`mark_online(0)` is the terminus's, line 1880). So the pin parked the ONLY EL0 task of an idle boot behind five idle EL1 hosts, and `[el0live] el0cpus=0x1` read as a placement defect it was not: A3's CPU_AUTO `bg-user` landed on cores 1, 3, 4 through this same key chain (`el0cpus=0x3f`). Line-neutral edit: this file's panic-Location rule.
    // FALLBACK keeps the `UNAOS_NOAPSRUN=1` opt-out boot alive: with no EL1 host online yet, CPU_AUTO is REFUSED (task id 0, no first-run, verdict FAIL), so that shape keeps the pin — core 0 is at EL1 and dispatches the queue when it joins run(). `el0_placement_possible` is the loader's own advisory predicate (`spawn_user_image_bg` asks it), so both arms are the scheduler's answer, not this function's guess. The witness prints which arm ran and the core the scheduler chose (`last_user_placement`, read at once from this same task, the contract its doc names); `core=-1` is a refusal.
    let cpu = if unaos_kernel::arch::sched::el0_placement_possible(unaos_kernel::arch::sched::CPU_AUTO) { unaos_kernel::arch::sched::CPU_AUTO } else { 0 };
    let tid = unaos_kernel::arch::sched::spawn_user("el0-hello", demo.hello, demo.sp, cpu);
    unaos_kernel::arch::sched::spawn(
        "tegra-el0-verdict",
        unaos_kernel::arch::syscall::tegra_el0_verdict,
        0,
        0,
    );
    serial_println!(
        ":: TEGRA-EL0: el0-hello spawned at EL0 (placement={} core={} tid={}), verdict armed — entry {:#x} sp {:#x} ::",
        if cpu == unaos_kernel::arch::sched::CPU_AUTO { "auto" } else { "boot-core" }, if tid == 0 { -1 } else { unaos_kernel::arch::sched::last_user_placement() as isize }, tid, demo.hello,
        demo.sp
    );
}

// Knob-off tegra build: the wire-in compiles to nothing. `#[inline(always)]` on an empty body means the
// call on the terminus line emits zero instructions, so the tegra image stays byte-identical.
#[cfg(all(feature = "tegra", not(feature = "tegra_el0"), target_arch = "aarch64"))]
#[inline(always)]
fn tegra_el0_start_maybe() {}

/// DARKWIN-GUARD witness (orin 1, 2026-08-18) — tail-defined per the Location-shift convention
/// (`main.rs` "35-line block" lesson: inserting lines ahead of panic/assert sites shifts their
/// baked `core::panic::Location` and moves the knob-off media hash; tail definitions + same-line
/// calls shift nothing). Called from `tegra_early_stop` right after the `mmu live` line.
///
/// Nonzero N means some caller printed before `mmu_tegra::init` — the exact class (EDID-CARRY's
/// step-0a2 witness line) that stopped the merged base at the NVIDIA logo on every boot of
/// 2026-08-18. The dropped bytes' content is gone by design (the count is the wire-side fact;
/// fbcon/selftest mirrors still carried the text); re-emit the one witness we know the window
/// ate, so the EDID reading still reaches the wire on tegra.
#[cfg(all(feature = "tegra", target_arch = "aarch64"))]
fn tegra_darkwin_witness(boot_info: &BootInfo) {
    serial_println!(
        ":: tegra: dark-window guard — {} byte(s) dropped pre-map ::",
        unaos_kernel::arch::serial::dropped_pre_map()
    );
    unaos_kernel::video::init_edid(
        &boot_info.edid_block,
        boot_info.edid_block_valid,
        boot_info.edid_total_len,
    );
}

// ── RAST-DEMO ────────────────────────────────────────────────────────────────────────────────────
// ONE FUNCTION for the `rast` software-rasterizer panel wire-in on both aarch64 boards (GATE-FAMILY /
// ONEOS, R16). This was two functions with two board names — `tegra_rast_demo_maybe` and
// `pi_rast_demo_maybe` — whose cfgs are already mutually exclusive (`arch/aarch64/serial.rs` makes
// `pi` + `tegra` a hard `compile_error!`), so the twin that a build compiles was never in doubt: only
// the NAME was split. The names are gone; the two boards' fragments sit behind the SAME cfgs they
// already carried, INSIDE this body, and NEITHER BOARD'S BEHAVIOUR CHANGES — same statements, same
// order, same witness strings — 1:1 by census against 27716175 (the orin14 NEUTRAL-TABLE audit named
// this merge and the name `rast_demo_maybe` for it: "the two are cfg-exclusive twins ... can merge
// them under one name with the cfg inside").
//
// WHAT IS SHARED, and it is the whole reason the merge is worth the shift: the panel handle off
// `video::WRITER`, the headless refusal, the `Screen` construction and the paced `rast_demo::run`
// present loop. `Screen` is the shared surface RAST-1 proved on x86 and neither board edits it —
// call-never-edit. Geometry is read LIVE off whatever scanout the firmware already gave us and is
// never hardcoded (the bench Pi is 1920x1200, QEMU raspi4b 640x480, the Orin panel whatever JD1
// inherited); `rast_demo::run` centers its fixed 320x240 render on what it finds and skips honestly
// when the panel is smaller.
//
// WHAT IS PER-BOARD, under its existing cfg:
//   * tegra — the headless test is width-only (JD1 either seeded a scanout or it did not), the
//     ORIN-CONWIN rung-4 guarded `fbcon::detach()`, the `:: RAST: tegra` witnesses, the RAST-MC
//     multi-core rung ahead of the paced pass, and the ORIN-RASTGLASS `post` glass read-back.
//   * pi — the headless test also rejects a zero HEIGHT, the `:: RAST:` witnesses (including the
//     live firmware geometry), and the honest wall-clock fps line over the whole wire-in.
//
// WHERE EACH BOARD CALLS IT, unchanged by this merge. On tegra: the tail of `tegra_early_stop`
// (post-drop, at EL1, right before `run_capstone_boot_core`), so the spinning cube is the last panel
// content of the boot; the panel comes off `video::WRITER` as JD1 seeded it, mapped into BOTH
// translation tables so it is reachable post-drop at EL1, and `crate::arch::ms()` reads CNTVCT on that
// timerless core (the VUGFIX tegra fallback). On pi: the aarch64/baremetal GUI-handoff DETACH LINE on a
// build without `desktop_firmware`; WITH it (RASTWIN-ARMED, PISPEC PI23) the handoff line no longer calls
// this — the witness cascade is compositing there (PIWM cause C: the parked 3D row read back as RW_CLEAR
// under `[wc-iso]`) — and `rast_demo_armed_once` (file tail) runs it ONCE, on its own kernel task, at the
// first render pass where `desktop_firmware::armed()` reads true. The pi arm builds its `Screen` on an
// EMPTY framebuffer: `rast_demo::run` renders into its own `wm` row and never reads the `Screen`, and a
// full-panel back buffer (~9 MiB at 1920x1200) must not coexist with the render task's shadow on the
// 48 MiB metal heap. `rast_demo::run` is bounded (90 paced frames), so boot always reaches the shell.
//
// STILL AT THE FILE TAIL, and still CALLED ON AN EXISTING SOURCE LINE at both sites, for the reason
// both halves of this block used to state separately: panic `Location` records embed file AND LINE,
// so a wire-in that adds source lines ahead of them moves the knob-off image (PI-V3D-1, bisect-proven
// on kernel8.img). The merge itself is a one-time line-count change confined to this tail (+15 lines in
// `main.rs`, `wc -l` 9789 → 9804), so the knob-off image is expected to MOVE by the `Location` lines
// below it and by nothing else. That delta is MEASURED with `./arroyo knoboff`, never asserted.
#[cfg(all(target_arch = "aarch64", any(all(feature = "tegra", feature = "rast"), all(feature = "pi", feature = "pirast"))))]
fn rast_demo_maybe() {
    // `FrameBuffer` is `Copy` — take a handle and release the WRITER lock immediately, the same way
    // `render_service` does a few dozen lines below.
    let front_fb = *unaos_kernel::video::WRITER.lock();
    // Headless: nothing to draw on. Each board keeps ITS OWN test and ITS OWN witness, verbatim — the
    // pi arm rejects a zero HEIGHT as well because the mailbox can hand back a half-formed surface,
    // and neither board ever guesses a size.
    #[cfg(feature = "tegra")]
    let headless = front_fb.info().width == 0;
    #[cfg(feature = "pi")]
    let headless = front_fb.info().width == 0 || front_fb.info().height == 0;
    if headless {
        #[cfg(feature = "tegra")]
        serial_println!(":: RAST: tegra headless (no JD1 scanout) — cube demo skipped ::");
        #[cfg(feature = "pi")]
        serial_println!(":: RAST: no mailbox framebuffer (headless boot) — cube demo skipped ::");
        return;
    }
    // Detach fbcon's serial mirror first so a CAPSTONE straggler line can't paint over the demo
    // frames (serial output is unaffected). Mirrors the x86/virt wire-in and the JD2 phase-2 takeover.
    // TEGRA ONLY: the pi site's caller already guards and rides its own `fbcon::detach()` on the
    // GUI-handoff line (CONSWIN-PI), so a second detach here would be the unguarded twin this same
    // guard was added to remove.
    #[cfg(feature = "tegra")]
    if !tegra_conwin_live() { unaos_kernel::video::fbcon::detach(); } // ORIN-CONWIN rung 4 — THE SAME GUARD ITS TWIN AT `jd2_console_pump`'s phase-2 line already carries, and it was missing here. THE DEFECT IT REMOVES: on the terminus line `orin_conwin` runs BEFORE `rast_demo_maybe`, so every image carrying both (all five orinconwin legs carry `rast`) installed the console-window route, printed `[orinconwin] … live=LIVE`, and then reached THIS statement and detached anyway — `GUI_ACTIVE` set, `fbcon::_print` returning at its first test, and the "LIVE" console window receiving no further glyph for the rest of the boot. The guard is the same one and for the same reason: `tegra_conwin_live()` answers true only when `fbcon::console_is_routed()` does, and a routed console does not write the PANEL — `FbCon::draw_fb` hands back `win_fb`, kernel RAM no scan-out reads — so the single-writer guarantee the detach exists for is already true of the mirror path. ⚠ WHAT THE GUARD COSTS HERE, and it is NOT identical to the phase-2 site's cost, so it is stated rather than inherited: this site's stated purpose is "a straggler can't paint over the DEMO FRAMES", and a routed console still reaches glass through `wm`'s paced, damage-limited composite. So a straggler line printed while the cube spins can now composite over it INSIDE the console window's rect, and because `orin_rast_console_owns()` is not latched until phase 2 the census would score that `RAST-PAINTED-OVERWRITTEN`. That is a true reading of a real second writer, not a false one — the conwin+rast image genuinely has two panel owners — and it is the same trade the phase-2 line already took when it chose a live console over a frozen one. ⚠ FOLDED IN PLACE, never added lines: panic `Location` records embed line numbers and the knob-off jetson image's byte-identity is this track's standing proof. Knob-off `tegra_conwin_live` is `#[inline(always)] false`, so this folds to the bare `detach();` it has always been.
    #[cfg(feature = "tegra")]
    serial_println!(":: RAST: tegra — first 3D pixels on the Orin panel (inherited scanout) ::");
    #[cfg(not(feature = "pi"))] let mut screen = unaos_kernel::video::Screen::new(front_fb); #[cfg(feature = "pi")] let mut screen = unaos_kernel::video::Screen::new(unaos_kernel::video::FrameBuffer::new()); // RASTWIN-ARMED: line-NEUTRAL; the pi `Screen` is empty (see the block above)
    #[cfg(feature = "pi")]
    serial_println!(
        ":: RAST: BCM2711 mailbox panel {}x{} (live firmware geometry, inherited scanout) — software rasterizer cube, the Pi's first 3D pixels ::",
        front_fb.info().width,
        front_fb.info().height
    );
    #[cfg(feature = "pi")]
    let t0 = unaos_kernel::arch::ms();
    #[cfg(feature = "tegra")]
    unaos_kernel::rast_demo::run_mc(&mut screen); // RAST-MC: the multi-core rung runs FIRST (1-core baseline + frame-pipelined pass, both unpaced) so the paced visible spin stays the last panel content of the boot; same-line per the zero-added-lines convention above. ORIN-RASTGLASS: the `post` glass read-back, fired the instant `run` returns — nothing is dispatched on this core in between, so it is the ONE sample that can establish whether the blit reached the scan-out at all (`late`, from the pump sweep, then says whether it survived). `drop(screen)` first so the double buffer's own `flush` has certainly landed before the panel is read back; also releases the back buffer to the heap ahead of ~2048 volatile VRAM reads. Same-line per the convention above.
    unaos_kernel::rast_demo::run(&mut screen);
    #[cfg(feature = "tegra")]
    { drop(screen); } // A67 (RASTWIN, folded from hw-jetson 2026-09-24): the `orin_rast_glass_post()` call that stood here MOVED into `rast_demo::run`, onto the last composited frame — once the demo renders into a `wm` row, `run` closes that row before returning, so a sample taken here reads the repainted desktop and reports NO-RAST-INK on every healthy boot. Line-neutral; `drop(screen)` stays so the double buffer's flush has landed before the run's own read-back.
    #[cfg(feature = "pi")]
    {
        // Honest fps for the WHOLE pi wire-in: measured wall clock across `Screen` construction, the
        // render/present loop and its pacing — a strictly wider span than the `:: RAST:` line the
        // shared demo prints for the loop alone, so the two are expected to differ slightly and both
        // are real. `PI_RAST_FRAMES` mirrors `rast_demo::FRAMES` (see the constant's own note).
        let elapsed = unaos_kernel::arch::ms().saturating_sub(t0).max(1);
        let fps_x1000 = (PI_RAST_FRAMES as u64 * 1000 * 1000) / elapsed;
        serial_println!(
            ":: RAST: {} frames in {} ms — {}.{:03} fps (software rasterizer, BCM2711 mailbox-fb present) ::",
            PI_RAST_FRAMES,
            elapsed,
            fps_x1000 / 1000,
            fps_x1000 % 1000
        );
    }
}

/// Frame count of the shared `rast_demo` loop, mirrored here so the PI-RAST fps line can report a
/// rate rather than a bare duration without making `rast_demo`'s internals public. If the shared
/// demo ever changes `FRAMES`, this constant must move with it — the `:: RAST:` line the shared demo
/// prints one line earlier carries its OWN frame count, so a drift is visible on the wire (the two
/// counts disagreeing in the same log) rather than silent.
#[cfg(all(feature = "pi", feature = "pirast", target_arch = "aarch64"))]
const PI_RAST_FRAMES: u32 = 90;

// Knob-off build on either board (the default, and every `./arroyo kernel8` that does not set
// UNAOS_PIRAST=1 / every jetson image that does not set UNAOS_RAST=1): the wire-in compiles to
// nothing. `#[inline(always)]` on an empty body means the call on the caller's existing line emits
// zero instructions, so both boards' images stay byte-identical to their knob-off baseline. ONE
// declaration for both boards, exactly as the armed body above is one — the arms are cfg-exclusive,
// never duplicate.
#[cfg(all(target_arch = "aarch64", any(all(feature = "tegra", not(feature = "rast")), all(feature = "pi", not(feature = "pirast")))))]
#[inline(always)]
fn rast_demo_maybe() {}

// ── CONSWIN-PI / MENUBAR-PI ─────────────────────────────────────────────────────────────────────
// The Pi's DESKTOP-READY wire-in. Called from the aarch64/baremetal GUI handoff, on the SAME source
// line as the `fbcon::detach()` it guards, so the whole thing adds zero source lines ahead of any
// panic `Location` literal — the knob-off byte-identity constraint PI-RAST and PI-V3D-1 established
// on this track and which this arc keeps unbroken in five files.
//
// It GUARDS the detach rather than merely riding it, and that is the substance of the console half of
// the arc. `fbcon::detach()` sets `GUI_ACTIVE`, after which `fbcon::_print` returns at its first test
// and no kernel line reaches the console again by any path — which is why the PI-DESK M4 assessment
// concluded a Pi console window "would frame a frozen log". The premise was right and the conclusion
// does not follow, because the detach's REASON is discharged by the routing: it exists so that exactly
// one core writes the panel once the GUI owns it, and a routed console writes kernel RAM, not the
// panel (`FbCon::draw_fb` returns the window surface; the pixels reach glass only through `wm`'s
// staged present). So when — and only when — the console was successfully routed, the handoff skips
// the detach and the console window stays LIVE for the rest of the boot.
//
// Worth recording that this makes the Pi's console window BETTER than x86's rather than equal to it:
// on x86's desktop lane the same row is, in `desktop_uefi.rs`'s own words, "a FROZEN BOOT-LOG SNAPSHOT for the
// rest of the boot", because that lane detaches unconditionally. The live routed console exists on
// x86 only on the `usbdebug` bench lane, which never detaches at all. Same code, three lanes, and the
// Pi now runs it on the one that matters to an operator.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", feature = "baremetal"))]
fn desktop_firmware_activate_maybe() -> bool {
    unaos_kernel::video::desktop_firmware::activate()
}

// Knob-off ON THE PATH THAT HAS THE CALLER: the wire-in compiles to nothing. `#[inline(always)]` on a
// constant `false` means the call site emits zero instructions and folds to the bare `detach()` it has
// always been. ⚠ Gate NARROWED from `not(all(desktop_firmware, baremetal))` — see DEAD-STUB in the DESKFURN block.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", not(feature = "desktop_firmware")))]
#[inline(always)]
fn desktop_firmware_activate_maybe() -> bool {
    false
}

// ── SHELLUP — THE RENDER TASK'S STACK, AND THE DESKTOP TENANT CENSUS ────────────────────────────
//
// Everything this arc adds to `main.rs` lives HERE, at the file tail, and is CALLED from existing
// source lines. That is not tidiness: `main.rs` is compiled into the knob-off `kernel8.img` whose
// byte-identity is this track's standing proof, panic `Location` records embed source line numbers,
// and PARITY §5.3 measured eleven added COMMENT lines moving the knob-off hash. Nothing is below
// this block, so nothing moves; every wire-in above is folded onto a line that was already there,
// with its `#[cfg]` on the STATEMENT so that knob-off it leaves no MIR behind either (quarry.md's
// inline-shim measurement: an empty `#[inline(always)]` call, perfectly line-neutral, still moved
// the image by 11997 bytes).
//
// ═══ THE CONVICTION ═══
//
// dsktp boot 10 came up with no usable shell window and with input that nothing consumed. The cause
// is ONE event, and it reproduces in BOTH flights of that capture:
//
//   flight 1   `:: UI2: status strip armed ::` (render task starts)      log line 1018
//              `[spin6] cpu=1 REFUSING corrupt switch-in: task=103:render
//               ctx_sp=0x2089f80 outside its stack [0x208a000,0x208e000)` log line 1115
//   flight 2   `:: UI2: ... ::` 1057 → `[spin6] ... task=98:render` 1074 — dead in 17 lines.
//
// `ctx_sp` 96..128 bytes BELOW the task's own 16 KiB low bound is the U7STK signature: this task's
// frame chain ran off the bottom of the blanket `TASK_STACK_SIZE`. SPIN-6 refuses the switch-in and
// DROPS the task, and the core keeps dispatching — so nothing panics and nothing else says a word.
//
// WHY THAT ONE DEATH IS THE WHOLE DESKTOP. `render_service` is not one tenant among several. It is:
//
//   * the SOLE `GUI_CHANNEL.recv()` in the tree — every keystroke, pointer report and strip pulse
//     is consumed there and nowhere else;
//   * the SOLE drain of `serial::shell_inbox` (the SERIAL-FOCUS seam), i.e. the serial shell's only
//     consumer;
//   * the ONLY site that mints the shell window (the SHELLWIN-PI lazy arm) and the only caller of
//     `pulsewin::service()`, which is what actually OPENS the pulse window.
//
// So the capture's symptoms are not four faults, they are four projections of one:
//
//   `[click2] depth gui_chan=65 (sent=66 recv=1) app_active=false`  — 66 events in, ONE ever taken,
//        and `recv` is frozen at 1 from the drop onward in both flights;
//   no `[shellwin-pi]` line in either flight — the shell window was never minted;
//   no `[pulsewin] open` line in either flight — the pulse window was ARMED by the cascade
//        (`[deskfw] pulse-window ARMED`, which is the cascade ANNOUNCING it, not opening it) and
//        then never opened, because the pass that opens it never ran again;
//   `:: INPUT: PL011 RX interrupt live ::` fires on injected bytes and no shell answer ever comes
//        back on the wire — the bytes reach `shell_inbox` and sit there unconsumed.
//
// AND WHAT THIS FIX DOES NOT REACH — stated because a fix whose limits are not written down gets
// re-litigated on the next capture. In flight 1 `:: DESK: desktop armed ::` lands at log line
// 1496, i.e. 381 lines AFTER the render task was already dead; in flight 2 it never lands at all.
// So flight 2 carries a SECOND, independent defect — the witness cascade never released the panel
// (its `[el0live] verdict=STARVED` run and the core-2 wedge are the visible end of it) — and a
// render task with a bigger stack would still have found no desktop to put furniture on there.
// This arc fixes the render task. It does not fix the cascade, and the census below is written to
// tell those two apart on the next boot instead of guessing: `desktop=UNARMED` with `render=live`
// is the cascade's fault, `desktop=armed` with `render=DEAD` is this one's.
//
// NOT REPRODUCIBLE ON THE GATE, and that is structural rather than bad luck. The overflow needs a
// preemption frame stacked on top of an already-deep pass, and timer delivery on this path is
// metal-only — QEMU raspi4b takes no Group-1 IRQ, so the render task is never preempted there and
// its chain never gains the frame that pushed it over. `kernel8-test` green does not exonerate the
// 16 KiB, which is exactly why the size ships WITH an instrument rather than alone.

/// SHELLUP — the render task's kernel stack: 32 KiB, not the scheduler's blanket 16 KiB
/// (`TASK_STACK_SIZE`). Same size, same cascade and same cure as `u7-launch`, whose own `[u7stk]`
/// probe reports `hw=16496` at `after:pidesk_arm` — the desktop-arming subtree alone carries a
/// high-water 112 bytes past 16 KiB. The render task overflowed its 16 KiB by 96..128, so the next
/// power of two is the measured bound and not a round number. Held to that claim by the
/// `[u7stk] at=render:pass` probe on the `[sched6]` cadence: when a future arc deepens a render pass
/// the headroom shrinks on the wire, on the gate, before it shrinks on metal.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const RENDER_STACK_SIZE: usize = 96 * 1024; // PRINTSTACK (SR10335): runs window passes, and `tests` typed at the shell: 60,720 B by direct calls (tests-at-boot build)

/// SHELLUP — the render task's pass counter, bumped once per `GUI_CHANNEL.recv()` pass. The census
/// reads it from ANOTHER core to decide whether the render task is still a tenant; a local could not
/// answer that question about a task that is already gone.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static SHELLUP_RENDER_HB: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SHELLUP — the shell window's launch outcome, published by the SHELLWIN-PI mint arm.
/// `0` = never attempted, [`SHELLUP_SHELL_DECLINED`] = `open_shell_window` ran and said no, anything
/// else = the live `wm::WinId`. Three states, because "no window" has three different causes and the
/// capture has to name which one it was.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static SHELLUP_SHELL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SHELLUP — the `shell=none:declined` sentinel (see [`SHELLUP_SHELL`]). `WinId` is a `u32`, so no
/// real id can collide with it.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
const SHELLUP_SHELL_DECLINED: u64 = u64::MAX;

/// SHELLUP — ms() at the census's first call, and the heartbeat as of that instant. The pair is the
/// baseline the liveness verdict is measured against.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static SHELLUP_ANCHOR_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static SHELLUP_ANCHOR_HB: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SHELLUP — the census has fired. One line per boot; this is a LAUNCH census, not a monitor.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static SHELLUP_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// SHELLUP — how long after the anchor the tenants have to launch before the census reports.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
const SHELLUP_SETTLE_MS: u64 = 3000;

/// SHELLUP — and the ceiling on waiting for a desktop that never arms. Flight 2 never armed at all,
/// so a census that only fired on `armed()` would have been silent on the worse of the two boots.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
const SHELLUP_FLOOR_MS: u64 = 12000;

/// SHELLUP — **the desktop tenant census.** One `[shellup]` line per boot naming what every desktop
/// tenant's launch actually did, plus the render task's liveness and the GUI channel's books.
///
/// Called from `status_tick` (metal) and from `input_service`'s poll-nap fallback (QEMU raspi4b,
/// where `status-tick` is timer-gated and therefore never spawned) — both on the input core, both on
/// the ~250 ms strip cadence, and neither on the render core. That placement is the point: the boot
/// this witness exists for is the one where the render task is DEAD, and `[sched6]` never fired once
/// in either flight of boot 10, so anything hung off the render pass would have had nothing to say.
///
/// Fires once, at the first pass that is both `SHELLUP_SETTLE_MS` past the anchor and either looking
/// at an armed desktop or `SHELLUP_FLOOR_MS` past the anchor. So an armed desktop is reported after
/// its tenants have had their chance, and a desktop that never arms is still reported — as UNARMED,
/// which is itself the finding.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
fn shellup_census_maybe() {
    use core::sync::atomic::Ordering;
    if SHELLUP_DONE.load(Ordering::Relaxed) {
        return;
    }
    let now = unaos_kernel::arch::ms();
    let anchor = SHELLUP_ANCHOR_MS.load(Ordering::Relaxed);
    if anchor == 0 {
        // First call: take the baseline and let the tenants launch. `max(1)` so a ms() of 0 cannot
        // read back as "never anchored" and re-baseline on every pass.
        SHELLUP_ANCHOR_MS.store(now.max(1), Ordering::Relaxed);
        SHELLUP_ANCHOR_HB.store(SHELLUP_RENDER_HB.load(Ordering::Relaxed), Ordering::Relaxed);
        return;
    }
    #[cfg(feature = "desktop_firmware")]
    let armed = unaos_kernel::video::desktop_firmware::armed();
    #[cfg(not(feature = "desktop_firmware"))]
    let armed = false;
    let elapsed = now.wrapping_sub(anchor);
    if elapsed < SHELLUP_SETTLE_MS || (!armed && elapsed < SHELLUP_FLOOR_MS) {
        return;
    }
    SHELLUP_DONE.store(true, Ordering::Relaxed);

    // Liveness by DELTA, not by absolute count: the render task may have run a few passes and then
    // died (flight 1 managed several), so "did it beat since the baseline" is the only reading that
    // separates a live tenant from a corpse.
    let passes = SHELLUP_RENDER_HB
        .load(Ordering::Relaxed)
        .wrapping_sub(SHELLUP_ANCHOR_HB.load(Ordering::Relaxed));

    let (shell_state, shell_win) = match SHELLUP_SHELL.load(Ordering::Relaxed) {
        0 => ("none:unminted", 0u64),
        SHELLUP_SHELL_DECLINED => ("none:declined", 0u64),
        id => ("window", id),
    };

    #[cfg(feature = "desktop_firmware")]
    let pulse_win = unaos_kernel::video::pulsewin::win() as u64;
    #[cfg(not(feature = "desktop_firmware"))]
    let pulse_win = 0u64;
    #[cfg(feature = "desktop_firmware")]
    let quarry_open = unaos_kernel::video::quarry::is_open();
    #[cfg(not(feature = "desktop_firmware"))]
    let quarry_open = false;

    // The GUI channel's books are printed HERE as well as by `[click2]` on purpose: `[click2]` is
    // rate-limited by a pass counter on the pump path, so on a boot whose pump is starved it can be
    // the one witness that does not appear. This line is driven by the strip nap instead.
    let sent = GUI_SENT.load(Ordering::Relaxed);
    let recv = GUI_RECV.load(Ordering::Relaxed);

    serial_println!(
        "[shellup] census t={}ms desktop={} render={} passes=+{} shell={} win={} pulse={} quarry={} \
         gui=sent{}/recv{} depth={} app_active={} == witness ::",
        now,
        if armed { "armed" } else { "UNARMED" },
        if passes > 0 { "live" } else { "DEAD" },
        passes,
        shell_state,
        shell_win,
        pulse_win,
        if quarry_open { "open" } else { "closed" },
        sent,
        recv,
        sent.wrapping_sub(recv),
        SCREEN_APP_ACTIVE.load(Ordering::Relaxed)
    );
}

// ── STACKPOOL — the THIRD task SPIN-6 has convicted on the blanket 16 KiB ────────────────────────
//
// Tail-appended, and every wire-in for it is FOLDED onto a pre-existing source line, for the reason
// PARITY §5.3 gives and SHELLUP's `RENDER_STACK_SIZE` block above already obeys: `main.rs` is
// compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof, and a
// line inserted anywhere renumbers every panic `Location` below it. Nothing is below this.
//
// THE DEFECT (Pi METAL, dsktp boot 11, `~/unaos-bench/capture/pi3-boot11/boot11.log:7420-7426`).
// Peter's on-glass reproducer is "close the quarry, reopen it -> wedge". The capture's last lines
// are that reproducer, in order:
//
//   7420  [dock] press at (467,1157) tile=0/10 quarry=pin -> open requested
//   7421  [fatperf] op=list path=/ sectors=0 us=15035
//   7422  [fatperf] op=list path=/fat sectors=11 us=4361
//   7423  [wc-a] create win=2 asid=0xffffff03 surf=1152x720 stride=4608 scale=1x at (384,242) z=162
//   7424  [spin6] cpu=3 REFUSING corrupt switch-in: task=98:usb-pump ctx_sp=0x207df00
//         outside its stack [0x207e000,0x2082000) — the parked frame was OVERWRITTEN
//   7425  === AARCH64 EXCEPTION: SYNCHRONOUS ===   ESR=0x2000000 (EC=0x00) ELR=0x1228 FAR=0x0
//
// All of 7420-7423 run ON TASK 98, in ONE frame chain, SYNCHRONOUSLY:
//
//   usb_pump (4908) -> pump_usb_into_gui (3549) -> wc_click_route (3800 -> syscall.rs:13722)
//     -> strip::press_route -> dock::press_route (dock.rs:937) -> quarry::service()
//     -> quarry::open() (video/quarry/live.rs) = panel read + two VFS read_dir + surface alloc
//        + full paint + wm::create_at
//
// THE LATCH DEFERS NOTHING. `dock.rs:929-932` and the quarry's own header both state the design
// intent — "this runs inside a click router, and Quarry's open READS DIRECTORIES", so the open is
// latched to be drained "from the arch's input-drain task, which is where a volume read belongs."
// The intent is right and the implementation honours it; what nobody sized is the STACK that intent
// hands the work to. `syscall.rs:13731` drains the latch on the SAME SOURCE LINE that consumed the
// press — `if strip::press_route(x, y) { quarry::service(); .. }` — so "latched" and "performed"
// are one frame apart, not one task apart.
//
// WHY IT HAD NEVER FIRED BEFORE, and it is not the card. The boot-time quarry open runs the same
// two paths at the same cost (`/` 14030 us vs 15035, `/fat` 3680 us vs 4361) — but it runs from
// `pidesk_activate_maybe()` at line 1316, on the BSP's 512 KiB BOOT stack, ~24 lines before
// `usb-pump` is spawned at all. THE REOPEN IS THE FIRST TIME `quarry::open()` EVER RAN ON A TASK
// STACK. Boot 11 contains exactly ONE `[dock] press` line in 7436 lines: n=1, and it faulted. (The
// tempting story that Peter's card finally mounting deepened the listing is REFUTED on the same
// wire: `/usb` is not in the quarry's namespace — its own census reads `mounts=["/", "/fat"]
// roots=["/"]`.)
//
// WHY IT IS THIS TASK'S OWN CHAIN AND NOT A NEIGHBOUR — the discriminator, which the refusal's own
// message ("neighboring stack overflow?") only guesses at. Two structural arguments, and the full
// version lives beside the refusal in `arch/aarch64/sched.rs`:
//
//   1. `ctx_sp` DOES NOT LIVE ON THE STACK. It is a field of the heap-allocated `Task`
//      (`sched.rs`, `Box::new(Task { .. ctx_sp .. })`), and SPIN-6 tests exactly that field against
//      the task's own bounds. A neighbour overflowing INTO this stack corrupts the parked FRAME —
//      bytes inside [0x207e000,0x2082000) — and leaves `ctx_sp` in range, so it could not produce
//      this line. `ctx_sp < base` is reachable only by this task's own SP.
//   2. THERE IS NO POOL TO CROWD. Every kernel stack is its own heap allocation
//      (`alloc::vec![0u8; stack_bytes].into_boxed_slice()` in `spawn_inner`), so SHELLUP's `render`
//      16K->32K could not have displaced anyone. The wire agrees: `render` grew IN PLACE
//      ([0x2086000,0x208a000) -> [0x2086000,0x208e000)) while `usb-pump`, allocated before it, kept
//      the identical [0x207e000,0x2082000) it had in boot 10. The 16 KiB between them —
//      0x2082000..0x2086000 — is the `input` task, spawned between the two at the blanket size.
//
// So it is the U7STK signature for the third time, on the third task: `u7-launch` (144-928 B below
// its low bound), `render` (96-128 B), `usb-pump` (256 B).
//
// THE ESCALATION — why boot 11 WEDGED where boot 10 only dropped a task. SPIN-6 validates the
// victim's stack POINTER; it cannot see a SMASHED NEIGHBOUR. Task 98's ~176-byte preemption frame
// landed at 0x207df00, inside the slab BELOW it, over that task's parked saved-`x30`. SPIN-6 refused
// task 98 (its `ctx_sp` is out of bounds) and PASSED the neighbour (whose `ctx_sp`, being a heap
// field, is untouched) — then `switch_context` restored the smashed `x30` and `ret`'d to it.
// `ELR=0x1228` is BELOW the kernel's first byte (`pi-baremetal.ld` links at 0x80000), and
// `EC=0x00`/`FAR=0x0` says the fetch SUCCEEDED and decoded as UNDEFINED — an unmapped fetch would be
// `EC=0x21` with `FAR` set. A corrupted return address into mapped low RAM, then `hlt_loop()`: cpu 3
// dead for the rest of the boot, taking the `input` router with it. `[pulse5] c3=816ms
// span_max=816ms window=250ms` and `:: SCHED: load .. c3=100% ::` are the same event from outside.
// That is Peter's wedge. It is why this arc sizes BOTH tasks on the path and not just the convict.
//
// NOT REPRODUCIBLE ON ANY GATE IN THIS TREE, structurally, exactly as for `render`: the overrun is a
// preemption frame stacked on an already-deep pass, and QEMU raspi4b delivers no Group-1 timer IRQ
// on this path, so neither task is ever preempted there. `kernel8-test` green proves non-regression,
// not the cure — which is why the size ships WITH its instrument rather than alone. What the gate
// CAN now do is replay: `pi4-regression.spec` already carries `FORBID REFUSING corrupt switch-in:
// task=` and `FORBID AARCH64 EXCEPTION`, so a metal capture run against the spec convicts both
// halves of boot 11 without a new rule.
//
// SIZING VS ROUTING — the ruling, because the asymmetry is real and someone will ask. `dock.rs:942`
// routes the SHELL pin's reopen to the render service (32 KiB); `dock.rs:934` routes the QUARRY
// pin's to the input band (16 KiB). Two heavyweight reopens, two different stacks. The routing is
// nonetheless CORRECT and is not what this arc changes: the quarry's open reads volumes, the render
// task is the compositor's pass owner and must not block on disk, and `dock.rs:929-932` chose the
// input-drain task deliberately and says so. The defect is that the task the design chose was left
// at the blanket size. Sizing is the fix; routing is not. (It is also out of this arc's lane —
// `video/dock.rs` belongs to the video lane and `syscall.rs:13731` is line-neutral-LOCKED, so a
// restructure of where the latch drains would have to be its own arc with its own byte-identity
// control.)

/// STACKPOOL — the kernel stack for the TWO tasks that can execute `pump_usb_into_gui`, and hence
/// the quarry-reopen chain above: `usb-pump` (the ~4 ms HID pump, metal) and `input` (the router,
/// whose poll-nap branch is the only caller under QEMU). 32 KiB, not the scheduler's blanket 16 KiB
/// (`TASK_STACK_SIZE`). Third application of the U7STK cure, same bound as `u7-launch`'s
/// `U7_LAUNCH_STACK_SIZE` and `render`'s `RENDER_STACK_SIZE`. What the number rests on:
///
///   * FLOOR, this task, from the fault itself. `ctx_sp = 0x207df00` is 256 B below its own low
///     bound, so when it banked its context the chain was **>= 16640 B** deep. A floor, not a peak:
///     the bank point is wherever the preemption landed, not the deepest point of the pass.
///   * STATIC, this exact chain, measured off the ARMED pi ELF (`UNAOS_PIDESK=1 UNAOS_QUARRY=1
///     ./arroyo kernel8`, prologue `sub sp` + `stp x29,x30,[sp,#-N]!` per frame):
///
///       usb_pump 80 · pump_usb_into_gui 992 · wc_click_route 288 (strip/dock `press_route` are
///       INLINED into it) · quarry::live::open 928, and then the deeper of its two subtrees —
///       repaint 992 + text 1232 + wm::create_at 64 + wm::composite 6736 = 9024, versus the listing
///       side's FatBackend::read_dir 1792 + its Map/Filter iterator 1696 + read_dir_chain 736 = 4224.
///
///     Enumerated total **11312 B**, and that is a FLOOR too: it counts only the frames named above,
///     not the leaves below `composite`, not the ~176 B preemption frame that has to land on top,
///     and not `switch_context`'s own.
///   * CEILING, from the two deepest UNSATURATED readings in the tree, both of comparable work.
///     `[u7stk] at=after:pidesk_arm hw=16496` (sched.rs) — the desktop-ARMING subtree alone, with
///     nothing above it. `[u7stk] at=render:pass hw=18064` (boot11:7407) — a full compositor pass,
///     i.e. the same 6736-byte `wm::composite` frame this chain reaches, measured end to end.
///
/// ⚠ AND THE INSTRUMENT SATURATES, so read every `[u7stk]` number above as a LOWER BOUND. `stk_probe`
/// scans up from `base`, so `hw <= len` and `headroom >= 0` by construction — a chain that stopped
/// exactly at its floor and one that ran 256 B past it both print `hw=16384 headroom=0`. That is why
/// the size is NOT set to "the measurement plus a bit": there is no measurement of this chain yet,
/// only bounds — three of them, converging on 11-18 KiB. 32 KiB is 2.8x the enumerated static chain,
/// 1.9x the dynamic floor and 1.8x the deepest comparable pass; it is the same multiple of static
/// worst case (1.84x) that sized `u7-launch`, and the bound has now held twice on this cascade
/// without recurring. The `at=pumppath:pass` probe is what converts it from a precedent into a
/// reading on the next boot. If that reading comes back near `headroom=0`, the answer is a bigger
/// number AND a redzone below every stack — not a re-argued guess off a saturated instrument.
///
/// `TASK_STACK_SIZE` stays untouched — `sched.rs` records why on `spawn_stack`: raising the blanket
/// charges every kernel task in the system for one path's frame. Cost here is 16 KiB of heap each,
/// for two tasks, once.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const PUMP_PATH_STACK_SIZE: usize = unaos_kernel::arch::sched::PASS_STACK_SIZE; // PRINTSTACK (SR10335): these tasks run window passes

/// STACKPOOL — the `[u7stk] at=pumppath:pass` witness, rate-limited to ~5 s. Called from the tail of
/// `pump_usb_into_gui`, i.e. from BOTH tasks `PUMP_PATH_STACK_SIZE` sizes, which is the point: on
/// metal `usb-pump` reaches it at its ~4 ms cadence, and under QEMU raspi4b — where `usb-pump` is
/// never spawned at all, being timer-gated at line 1322 — the `input` router's poll-nap branch
/// (line 4301) is the only caller, so the gate can still see the instrument fire. Same shape as
/// SHELLUP's poll-nap census twin above, and for the same reason: an instrument only one of the two
/// paths can reach is an instrument that is silent on the boot it exists for.
///
/// Neither task had EVER been measured before this arc — boot 11 emitted `[u7stk]` for `u7-launch`
/// and `render` only, which is exactly why the depth of the chain that killed task 98 had to be
/// inferred from a 256-byte overrun instead of read off the wire.
///
/// One shared limiter for both callers is deliberate: they are the same body, the reading is a
/// lifetime high-water either way, and a per-task limiter would only buy duplicate lines. What this
/// cadence CANNOT report is a pass that kills its task before the next tick — the failure the size
/// fix removes, and which `pi4-regression.spec`'s `FORBID REFUSING corrupt switch-in: task=` catches
/// on a replayed capture if it does not.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
fn stackpool_stk_probe() {
    use core::sync::atomic::Ordering;
    let now = unaos_kernel::arch::ms();
    let last = STACKPOOL_LAST_PROBE_MS.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 5000 || last == 0 {
        STACKPOOL_LAST_PROBE_MS.store(now.max(1), Ordering::Relaxed);
        unaos_kernel::arch::sched::stk_probe("pumppath:pass");
    }
}

/// STACKPOOL — the ~5 s limiter behind [`stackpool_stk_probe`]. Shared by both pump-path tasks.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "witness"))]
static STACKPOOL_LAST_PROBE_MS: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);
// =================================================================================================
// ORIN-WM1 (tail block) — why the call site above is ONE APPENDED STATEMENT and where it sits.
// =================================================================================================
//
// THE STATEMENT. `tegra_early_stop`'s step 3c line, `unaos_kernel::bootlog_println!(":: KERNEL HEAP ALLOCATED ::");`,
// carries `#[cfg(feature = "orindesk")] unaos_kernel::arch::display_tegra::orin_wm1();` APPENDED to it
// rather than a new line of its own. That is the `smpmark` / DARKWIN-GUARD idiom in this tree, and the
// reason is measured, not stylistic: inserting a line into `main.rs` shifts the line-number constants
// baked into every panic `Location` below it, which moves the loadable image even when not one
// instruction of logic changed. Appending keeps the file's line count identical, which is what lets the
// DISARMED jetson image be byte-identical to baseline rather than merely argued to be.
//
// WHY HERE AND NOT `kernel_main`. `tegra_early_stop` is declared `-> !` and DIVERGES: `kernel_main`'s
// own `memory::init`, its `video::init_panel` (the tree's only `wm::reserve_stage` caller) and every
// later step are unreachable on this board. A desktop seam hung off `kernel_main` would be dead code on
// the Orin. The two live seams are this function and `jd2_console_pump`.
//
// WHY THIS LINE AND NOT `jd2_console_pump`. Four preconditions have to hold at once, and this is the
// first instruction on the tegra path where they do:
//
//   * PANEL — `video::WRITER` carries real geometry. Seeded in the JD1 block ~170 lines above; before
//     it, `spawn_geometry` declines and a row would be born unplaced.
//   * HEAP — `wm::reserve_stage` grows a `Vec` with `try_reserve`. The heap is carved by the
//     `memory::init` two lines above; this statement rides the line that ANNOUNCES it, so the ordering
//     is not merely correct, it is legible.
//   * IRQs LIVE, NO PASS IN FLIGHT — `reserve_stage`'s own stated contract (it must not be the growth
//     that happens inside a present's IRQ mask). JM4's `enable_irq` is ~15 lines above; the scheduler
//     has not started, and this is the boot core alone.
//   * STACK — `composite_inner`'s aarch64 stack cost is on the ledger (occ62 records stack exhaustion
//     as the reason that function was reshaped), and the Pi hit a 16 KiB kernel-stack overflow in the
//     desktop cascade twice. `tegra_early_stop` runs on the BOOT stack; `jd2_console_pump` is a
//     `sched::spawn`ed task on a `TASK_STACK_SIZE` stack. This rung takes the boot stack.
//
// DARKWIN. Every `serial_println!` `orin_wm1` can emit is downstream of `serial::mark_mmio_ready()` —
// which is armed on the MMU line at the very top of `tegra_early_stop`, some 280 lines above — so no
// byte of it can reach an unmapped UARTC.
//
// SCOPE. One window. `desktop_firmware::activate` is NOT called from here and no furniture is armed; see the
// ORIN-WM1 block in `arch/aarch64/display_tegra.rs` for the cascade hazard that keeps it that way.

// =================================================================================================
// ORINDESK RUNG 2 — DESKSEAM: the Orin's DESKTOP SEAM. `tegradesk`, DEFAULT OFF, and it REFUSES
// even when armed. Ladder: docs/dev/OS/08_VIDEO/orin-desktop.md §3.1, §3.2, §5.2, §6, §6.1.
// =================================================================================================
//
// THE DEFECT THIS CLOSES. `desktop_firmware_activate_maybe` above is gated
// `all(aarch64, feature = "desktop_firmware", feature = "baremetal")`. `Cargo.toml` has `baremetal = ["pi"]`
// and `arch/aarch64/serial.rs` has `#[cfg(all(feature = "pi", feature = "tegra"))] compile_error!`,
// so on a tegra build that gate is not merely unset — it is UNSATISFIABLE, and the wrapper always
// resolves to its constant-`false` twin. The desktop-arming code has existed on this branch since
// the base sync and could never once have run here. `tegra_desk_arm` is the gate that CAN be
// satisfied on this board. The Pi wrapper above is UNTOUCHED: it is live and correct on `hw-pi4`,
// and this is an addition beside it, not a widening of it.
//
// WHY THE CALL SITE IS THE TERMINUS LINE (§3.1). `tegra_early_stop` is declared `-> !` and DIVERGES;
// `kernel_main` — where `desktop_firmware_activate_maybe` is wired, behind the `fbcon::detach()` handoff — is
// never reached on this board. §3.1's conclusion is that the arming point "has to be chosen inside
// `tegra_early_stop`, after the heap and the scheduler are up", and the last instruction before
// `run_capstone_boot_core(0)` (which never returns) is the only point on this path where all of it
// holds at once: panel seeded (JD1, ~570 lines above), heap carved (step 3c), IRQs live (JM4), SMP
// secondaries kicked off (JM5, ~95 lines above — `wm::reserve_stage` sizes one stage entry per LIVE
// core, so §3.3's ordering constraint is inherited), EL2 -> EL1 dropped, `percpu`/`mark_el1_core`
// stamped, and the run queue populated but not yet driven. It is also the tegra counterpart of the
// Pi's `main.rs:1316` GUI-handoff line in every respect that matters.
//
// AND IT RUNS ON THE BOOT STACK, which is a better stack story than the Pi's and is stated here
// because §5's hazard is a stack hazard: both Pi overflows were `TASK_STACK_SIZE` (16 KiB) task
// stacks under a preemption frame. `tegra_early_stop` is the boot core's own entry frame. That is
// NOT a claim that the cascade fits — see the stop-line below and the report's NOT-MEASURED list.
//
// ZERO SOURCE LINES. The call site is a statement APPENDED to the existing terminus line and this
// block is at the FILE TAIL, below every panic `Location` in `main.rs`. Inserting a line anywhere
// above would renumber those `Location`s and move the loadable image even with the knob off — the
// PI-V3D-1 bisect-proven constraint the `smpmark`/ORIN-WM1/JD1-DC wire-ins all obey.

/// DESKSEAM — one-shot latch. `tegra_early_stop` runs once per boot on the boot core, so this cannot
/// fire today; it is here because the two `#[cfg]` mazes above this line have both grown a second
/// reachable path in the past, and `desktop_firmware::activate` has its own latch for exactly that reason.
#[cfg(all(target_arch = "aarch64", feature = "tegradesk"))]
static TEGRADESK_ENTERED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// DESKSEAM STOP-LINE 1 — **has rung 3 (input routing) landed?** `display_tegra::JD1_DC_PROBE`'s
/// idiom: a compile-time precondition held `false` in source, flipped by the rung that discharges it.
///
/// §6.1 of the ladder, which calls this ordering "not negotiable": `desktop_firmware::activate` opens the
/// console window, that window carries a minimise disc, and `video/desktop_firmware.rs:39-44` states the
/// CONSWIN law — the only route back from that park is the dock, and the dock is only a way back
/// once clicks route. **DISCHARGED 2026-08-25 by ORIN-CLICK (rung 3, orin-desktop.md §3.7):** that
/// arm now calls `wc_click_route` (`main.rs:2852`), behind `orinclick`. ⚠ NOT a literal `true`, and
/// the difference IS the safety property: `tegradesk` does NOT imply `orinclick`, so a hard `true`
/// would assert a route back on an image that has none — the one-way trip re-entered through the very
/// constant meant to prevent it. DERIVED FROM THE BUILD. Routing is UNFLOWN; §5.2 still holds.
#[cfg(all(target_arch = "aarch64", feature = "tegradesk"))]
const TEGRADESK_CLICK_ROUTED: bool = cfg!(feature = "orinclick");

/// DESKSEAM STOP-LINE 2 — **§5.2, the inherited stack hazard.** The Pi overflowed a 16 KiB kernel
/// stack in the desktop-arming cascade TWICE on consecutive metal boots (2026-08-22, boots 10 and
/// 11), and both commits state that no gate in this tree can reproduce it: the overflow needs a
/// preemption frame on an already-deep pass, and raspi4b delivers no timer IRQ on that path. A green
/// `test-arm` is therefore not evidence about this, and treating it as evidence is the failure.
///
/// Arming the full cascade is RUNG 5 and is blocked. Rung 2 lands the seam, not the desktop.
///
/// Flipping this alone is not enough and is not the intended route: the flip belongs to the rung that
/// can show the Orin's own `[u7stk]`/`[redzone]` numbers for this cascade on this board. §7 of the
/// ladder is explicit that every stack number quoted for it so far is a **Pi** number.
///
/// ⚠ **AND THAT CLEARING CONDITION CANNOT BE MET WHERE THE CASCADE RUNS** (ORIN-DESKFURN, 2026-08-26,
/// orin-desktop.md §3.12). `sched::stk_probe` loads `SCHED[cpu].current` and RETURNS EARLY when it is
/// null — which is exactly the boot core at this terminus, before `run_capstone_boot_core` drives the
/// queue. So every rung on this line is a place where `[u7stk]` is a no-op. Clearing §5.2 needs an
/// instrument this ladder does not have (a boot-stack high-water probe, or the cascade moved off the
/// boot stack); it does NOT license flipping this constant on the argument that the numbers are
/// unobtainable. Recorded here so the next reader of this stop-line meets the gap, not just the hold.
#[cfg(all(target_arch = "aarch64", feature = "tegradesk"))]
const TEGRADESK_CASCADE_OK: bool = cfg!(feature = "deskcascade"); // DESKCASCADE (2026-09-05): `false` on every image without the knob — the stop-line stands; `deskcascade` is the one rung that crosses it, and it carries the `[u7stk] boot-core:pre/post-cascade` probes this comment asked for (DESKCASCADE tail block).

/// **DESKSEAM — the Orin's desktop seam: evaluate the floors, print them, and refuse.**
///
/// Returns `true` iff `desktop_firmware::activate()` both ran and left the console ROUTED. Every other path
/// returns `false` and names its reason on the wire. Nothing the caller does depends on the value
/// today — the tegra path has no `fbcon::detach()` handoff to guard, which is the one thing the Pi
/// wrapper's return value exists for — so this is a leaf, and a refusal costs the boot nothing.
///
/// **EVERY VERDICT BELOW IS DERIVED FROM A VALUE READ ON THIS BOOT, never asserted.** The floors are
/// the same ones `video/desktop_firmware.rs` evaluates internally, hoisted to the seam so that a refusal names
/// itself BEFORE the cascade is entered rather than from inside it — and two of them (`table` and
/// the stage) are floors `desktop_firmware` does not check at all, because on the Pi they cannot fail.
#[cfg(all(target_arch = "aarch64", feature = "tegradesk"))]
fn tegra_desk_arm() -> bool {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::{dock, fbcon, desktop_firmware, wm};

    if TEGRADESK_ENTERED.swap(true, Ordering::AcqRel) {
        serial_println!("[deskseam] REFUSE reason=already-armed (the seam is one-shot; a second pass would re-enter pidesk's own latch and re-ask for a window it would hand straight back)");
        return false;
    }

    // FLOOR 1 — THE PANEL, live off the surface the compositor composites onto, never assumed.
    // Copy the info out and drop `WRITER` immediately: nothing below may hold it across a `wm` call
    // (the WRITER/TABLE acquisition order, ORIN-WM1's rule). FAILS on a headless Orin — no DTB
    // `simple-framebuffer` handoff means the JD1 block printed `JB1b — geometry unresolved` and
    // never seeded `WRITER`, and every floor after this one is a function of panel geometry.
    let info = {
        let fb = *unaos_kernel::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!("[deskseam] REFUSE reason=no-panel (headless boot — JD1 seeded no scanout; every floor below is a function of panel geometry)");
            return false;
        }
        fb.info()
    };
    // NO SEPARATE ZERO-GEOMETRY FLOOR, and it was removed rather than never written: `desktop_firmware`'s own
    // step 1 tests `pw == 0 || ph == 0` after reading `WRITER`, so the obvious thing was to hoist
    // that test here too. `FrameBuffer::is_ready` (framebuffer.rs) is
    // `base != 0 && len != 0 && info.width != 0 && info.height != 0` — the extent test is already
    // inside the readiness test, so the hoisted arm was unreachable. It was written, and the ARMED
    // artifact convicted it: `LC_ALL=C grep -a -o` found every other `[deskseam]` string in
    // `unaos-kernel` and not that one, because the optimiser had proved it dead. A DECLINE arm that
    // cannot be reached is not a floor, it is a comment that costs image bytes.
    let (pw, ph) = (info.width, info.height);

    // FLOOR 2 — THE STAGING BUFFER (§3.3), and this is the floor the Orin uniquely needs. `wm`'s
    // staged presents run inside `SYS_WIN_PRESENT`'s IRQ mask, so a buffer that GREW on the pass
    // would be a masked acquisition of the global heap `Mutex` — the F1-F5 defect family. The tree's
    // only `reserve_stage` caller is `video::init_panel`, and the tegra path never reaches it (it
    // seeds `WRITER` by hand instead), so without this line every composite the cascade drives would
    // take the lazy-growth path. Grow-only and idempotent, so it is safe beside ORIN-WM1's own call.
    // FAILS when the 48 MiB aarch64 heap cannot spare entry 0 at all.
    let staged = wm::reserve_stage(&info);
    if staged == 0 {
        serial_println!("[deskseam] REFUSE reason=stage-unreserved panel={}x{} stage=0 (wm::reserve_stage got nothing for entry 0 — every composite would grow its buffer under SYS_WIN_PRESENT's IRQ mask, the F1-F5 shape)", pw, ph);
        return false;
    }
    let panel_bytes = pw.saturating_mul(ph).saturating_mul(info.bytes_per_pixel);
    let cover = if panel_bytes == 0 { 0 } else { staged.saturating_mul(100) / panel_bytes };

    // FLOOR 3 — THE WINDOW TABLE MUST BE EMPTY, read from `wm::count()`.
    // `video/desktop_firmware.rs` step 1b writes the WHOLE PANEL to `DESKTOP_BG` through the FRONT buffer, and
    // its own argument for why that direct write is sound is "the window table is empty at this
    // line, so a direct front-buffer write collides with no compositor-owned pixel". On the Pi that
    // is true by construction. On the Orin it is NOT: rung 0 (`orindesk`) mints and composites a row
    // ~400 lines above this one, so `UNAOS_ORINDESK=1 UNAOS_TEGRADESK=1` reaches this seam with a
    // live window on the glass and `desktop_firmware`'s clear would paint over it while asserting it could not.
    // This is a REACHABLE failing verdict from two knobs in `arroyo` today, not a hypothetical.
    let live = wm::count();

    // FLOOR 4 — THE DOCK, i.e. the CONSOLEWIN law's geometry half, evaluated with the SAME call
    // `desktop_firmware` makes (`MAX_WINDOWS`, not the live count — the check must hold for every table state
    // the boot can reach). `for_panel` is pure integer geometry and paints nothing. Two-sided in
    // codegen and derived from the live panel — but the WITHHELD arm's REACH is stated as measured
    // rather than inherited from the Pi: on this build `for_panel` INLINES and const-folds its
    // step-down loop to two compares, `ph >= 76 && pw >= 576` (`cmp x21, #0x4c` /
    // `ccmp x20, #0x240, hs` / `cset w20, lo` in the armed `unaos-kernel`), so no Orin panel this
    // branch has seen withholds it. The Pi's `DECLINE reason=dock-cannot-host-full-strip
    // panel=640x480 rows=12` was measured under that track's cell metrics and does NOT transfer —
    // 640x480 clears the floor above. Reported as the console-window CENSUS term rather than as a
    // refusal because a withheld console window is not fatal to `desktop_firmware` either: the bar follows
    // regardless, which is the one place `desktop_firmware`'s sequence deliberately differs from `desktop_uefi`'s.
    let cwin_ok = dock::Layout::for_panel(unaos_kernel::video::wincap::dock_rows(pw, ph), pw, ph).is_some();
    let routed_now = fbcon::console_is_routed();

    // THE CENSUS. Printed unconditionally, before any refusal below it, so a capture always carries
    // every floor's measured value and not merely the first one that said no.
    serial_println!(
        "[deskseam] floors panel={}x{}x{} stage={} cover={}% table={} console-window={} route={} click-route={} cascade={} rows={}",
        pw, ph, info.bytes_per_pixel,
        staged, cover, live,
        if cwin_ok { "GRANTED" } else { "WITHHELD" },
        if routed_now { "ROUTED" } else { "UNROUTED" },
        if TEGRADESK_CLICK_ROUTED { "LANDED" } else { "UNLANDED" },
        if TEGRADESK_CASCADE_OK { "CLEARED" } else { "HELD" },
        unaos_kernel::video::wincap::dock_rows(pw, ph)
    );

    if live != 0 {
        serial_println!("[deskseam] REFUSE reason=table-not-empty live={} (pidesk's DESKTOP-CLEAR writes the whole panel through the FRONT buffer and its soundness argument is an EMPTY window table — ORIN-WM1's row is already composited on this glass; drop UNAOS_ORINDESK to arm the seam)", live);
        return false;
    }

    // THE STOP-LINES — ONE decision and ONE line, not two sequential gates, and the reason is a
    // MATCH over both terms rather than the first one that said no.
    //
    // That shape is not a style choice; the artifact forced it. Written as two sequential
    // `if !CONST { … return }` blocks, the second one's string is DEAD CODE the moment the first
    // const is `false` — `LC_ALL=C grep -a -o` on the armed `unaos-kernel` found `rung3-unlanded`
    // and did NOT find `stop-line-5.2`, so an operator's capture would have named the ordering
    // obligation and been silent about the STACK HAZARD, which is the more dangerous of the two.
    // The `match` keeps both in the string the build can actually print.
    if !(TEGRADESK_CLICK_ROUTED && TEGRADESK_CASCADE_OK) {
        let held = match (TEGRADESK_CLICK_ROUTED, TEGRADESK_CASCADE_OK) {
            (false, false) => "rung3-unlanded+stop-line-5.2",
            (false, true) => "rung3-unlanded",
            _ => "stop-line-5.2",
        };
        serial_println!("[deskseam] REFUSE reason={} console-window={} panel={}x{} stage={} (§6.1: pidesk::activate opens the console window, whose minimise disc's only route back is the dock, and jd2_console_pump's Event::Button arm still only logs the mask — the disc would be a one-way trip until rung 3 lands. §5.2: arming the full cascade is rung 5 and is BLOCKED — the Pi overflowed a 16 KiB kernel stack in it on two consecutive metal boots and no QEMU gate in this tree can stack the preemption frame that does it, so a green test-arm is not evidence here)", held, if cwin_ok { "GRANTED" } else { "WITHHELD" }, pw, ph, staged);
        return false;
    }

    // THE ARMED PATH. Type-checked by the `arm-tegra-seam` leg; not reached on any boot this branch
    // can produce, because both consts above are `false` in source. The verdict is DERIVED from the
    // call's own return CROSSED with `fbcon::console_is_routed()` read back afterwards — `activate`
    // already reads the route back rather than inferring it, and this line disagreeing with it would
    // itself be the finding.
    let activated = desktop_firmware::activate(); #[cfg(feature = "login")] if activated { unaos_kernel::fs::users::screen_open_once(); } // LOGIN M3 — the desktop boots to the login screen. ⚠ LINE-NEUTRAL append.
    let routed_after = fbcon::console_is_routed();
    let verdict = match (activated, routed_after) {
        (true, true) => "ROUTED",
        (false, false) => "UNROUTED",
        // `activate` returns `fbcon::console_is_routed()`; a disagreement means the route changed
        // between the two reads, which nothing on this path may do.
        _ => "INCOHERENT",
    };
    serial_println!(
        "[deskseam] ARMED panel={}x{} stage={} activate={} route={} -> {}",
        pw, ph, staged, activated, routed_after, verdict
    );
    activated && routed_after
}

// =================================================================================================
// ORIN-CONWIN (tail block) — rung 4's SECOND half: the handoff detach, guarded by the route.
// =================================================================================================
//
// THE TWO EDITS IN THIS FILE, and why neither adds a source line. Rung 4's entry is
// `arch::display_tegra::orin_conwin`, called as a statement APPENDED to `tegra_early_stop`'s terminus
// line beside DESKSEAM's — the `smpmark` / ORIN-WM1 / JD1-DC convention, whose reason is PI-V3D-1 and
// is bisect-proven rather than stylistic: `panic!`/`assert!`/bounds-check sites bake a
// `core::panic::Location` (file AND LINE) into rodata, so inserting even a comment line ahead of them
// shifts every later `Location` and the knob-off image stops being byte-identical. The second edit is
// `jd2_console_pump`'s phase-2 `fbcon::detach()`, folded IN PLACE to `if !tegra_conwin_live() { … }`.
// This block is at the FILE TAIL, below every `Location` in `main.rs`, so nothing moves.
//
// WHY THE GUARD IS THE WHOLE OF RUNG 4'S "LIVE" CLAIM. `detach` sets `GUI_ACTIVE`, after which
// `fbcon::_print` returns at its first test and not one further kernel line reaches the console by any
// path. A console window opened at the terminus and then detached at phase 2 would hold the boot log
// and never change again — the frozen snapshot x86's desktop lane ships (`desktop_uefi.rs` calls its row "a
// FROZEN BOOT-LOG SNAPSHOT for the rest of the boot"). The Orin does not have to inherit that, for the
// Pi's reason, restated for this board: the REASON for the detach is discharged by the route itself.
// The detach exists so that exactly one core writes the PANEL once the JD2 `Screen` console owns it —
// and a routed console does not write the panel. `FbCon::draw_fb` hands back `win_fb`, cached kernel
// RAM no scan-out reads, and the pixels reach glass only through `wm`'s staged present, damage-limited
// and paced. So on a boot where the route was installed, the handoff SKIPS the detach and the window
// stays LIVE; on every other boot the guard is `false` and phase 2 detaches exactly as it always did.
//
// FAIL-CLOSED BY CONSTRUCTION. `console_is_routed()` answers `false` for every decline arm the open
// path has AND for every arm `orin_conwin` itself takes — no panel, the ordering rule, the dock law,
// an open that declined — so a rung that refused anywhere leaves the detach taken, unchanged.

/// ORIN-CONWIN — **is the console routed into a compositor window on THIS boot?** The one fact
/// `jd2_console_pump`'s phase-2 detach is guarded by. Read from `fbcon` rather than from a local, for
/// `desktop_firmware::activate`'s reason: a route declined deep inside the open path must not be reported as
/// installed by a caller that remembers having asked for one.
///
/// ⚠ THE `target_arch` TERM IS FORCED AND ITS REASON IS MEASURED — it is not an arch reflex.
/// `arroyo`'s env map appends `tegra` to ONE shared feature list that BOTH legs of `./arroyo check`
/// are built with, so `feature = "tegra"` alone is TRUE on an x86_64 build; the callee
/// `fbcon::console_is_routed` is gated `all(target_arch = "aarch64", feature = "desktop_firmware")` and does not
/// exist there. That is an E0425 this arc's first check actually produced, not a hypothetical. Every
/// tegra helper at this file's tail carries the same term for the same reason (`jd2_console_pump`,
/// `rast_demo_maybe`, `tegra_desk_arm`, `tegra_el0_start_maybe`). The KNOB still does the
/// gating; the arch term only stops a `tegra`-flavoured x86 leg from compiling an aarch64 call.
#[cfg(all(feature = "tegra", feature = "orinconwin", target_arch = "aarch64"))]
#[inline(always)]
fn tegra_conwin_live() -> bool {
    unaos_kernel::video::fbcon::console_is_routed()
}

/// Knob-off (every tegra build without `orinconwin`, and every x86 leg `arroyo` hands `tegra` to): the
/// guard compiles to nothing. `#[inline(always)]` on a body that is a constant `false` means the call
/// site emits zero instructions and folds to the bare `fbcon::detach()` it has always been, so the
/// jetson image stays byte-identical.
#[cfg(all(feature = "tegra", not(all(feature = "orinconwin", target_arch = "aarch64"))))]
#[inline(always)]
fn tegra_conwin_live() -> bool {
    false
}

// =================================================================================================
// ORIN-SUPSTATE — SMP-redesign Candidate A arc 1 (the console-surface STATE LIFT). `supstate`,
// DEFAULT OFF. Appended at the file tail on purpose: knob-off these items are `#[cfg]`-erased and
// nothing below them exists to be shifted, so the jetson image's panic-`Location` records — and with
// them the knob-off byte-identity proof — are untouched (the orinclick line-neutrality rule).
// =================================================================================================

/// ORIN-SUPSTATE — `jd2_console_pump`'s phase 2 with the console surface LIFTED out of task-local
/// storage. Entered from the pump's phase-1 boundary (the `#[cfg]`-appended hook on the phase-1
/// loop's closing line) and never returns, exactly as the legacy phase 2 never returns.
///
/// WHAT IS DIFFERENT, and it is ownership only: `Screen` and `Console` are built here exactly as
/// the legacy phase 2 builds them — same construction order, same serial lines, same first-key
/// handling — and then INSTALLED into `display_tegra`'s module-owned handle (`sup_install`) instead
/// of living out the boot as this task's stack locals. Every subsequent surface access goes through
/// `sup_with_surface`, so the state outlives its holder: a successor task could adopt the very
/// `Screen`/`Console` this task was driving when it died. `TargetPal` is a VIEW (`&mut Screen`) and
/// is reconstructed per lock scope via its public `surface` field — `TargetPal::new` is called
/// exactly once, below, so the armed boot carries the same single `:: UI1:` line the baseline does.
///
/// WHAT IS DELIBERATELY THE SAME: the drive loop below is the legacy pump's phase-2 loop, clause for clause — a claim that was FALSE from TABKEY until KEYDOORS F2 restored it (this clone predates the key-door folds and carried NONE of them), so it is now load-bearing: a fold added at :2948 is OWED HERE TOO, and this sentence is the drift detector that must catch the next one
/// for clause (the key-door chain `strip::key_escape` -> `quarry::key_route` -> `wc_shell_focus_key` in that order, xHCI poll, coalesced pointer drain, save-under cursor bracket, ~250 ms sweep cadence
/// with the census on the same counter phase 1 advanced, `yield_now` — never `sleep_ticks`, the JC3
/// rule: this core's terminus drains no sleepers). Behavioural falsifier: the `[orinclick]` census
/// and the `:: tegra: JD2 —` transcript, which must read identically knob-on vs knob-off.
///
/// Milestone 1 of the arc: ONE task still holds every role. The role split (input source /
/// presenter / dispatcher, separate task identities, all still pinned to core 0) lands on top of
/// this lift as the arc's second milestone; the supervisor/reap/restart half is arc 2's, gated on
/// Candidate B's clock, and nothing here pretends otherwise.
#[cfg(all(feature = "tegra", target_arch = "aarch64", feature = "supstate"))]
fn jd2_supstate_phase2(
    front_fb: unaos_kernel::video::FrameBuffer,
    first_key: Option<u8>,
    sweep_ticks: u64,
    mut last_sweep: u64,
    mut sweep_tick: u64,
) {
    use unaos_kernel::arch::display_tegra::sup_install;
    use unaos_kernel::pal::{Event, GneissPal};

    // The pump's free-running clock, re-read here rather than passed: CNTPCT is EL-independent and
    // per-core monotonic (the JD3 timerless mechanism), and `last_sweep`/`sweep_tick` carry the
    // phase-1 cadence across the boundary so the sweep counter never restarts.
    let cntpct = || -> u64 {
        let v: u64;
        unsafe {
            core::arch::asm!("mrs {}, CNTPCT_EL0", out(reg) v, options(nomem, nostack, preserves_flags));
        }
        v
    };

    // ——— the JD2/JD4 panel takeover: legacy phase 2, verbatim semantics ———————————————————————————
    // Detach the fbcon serial mirror FIRST (guarded by the ORIN-CONWIN route exactly as the legacy
    // line is), so a CAPSTONE straggler can't paint over the console frame.
    if !tegra_conwin_live() {
        unaos_kernel::video::fbcon::detach();
    } #[cfg(feature = "rast")] unaos_kernel::arch::display_tegra::orin_rast_console_owns(); // ORIN-RASTGLASS: the phase-2 boundary latch, MISSING FROM THIS COPY until this arc and that omission produced a WRONG VERDICT ON A HEALTHY BOOT. `jd2_supstate_phase2` never returns (the drive loop at this function's tail is non-breaking), so on a `supstate` image the legacy phase 2 — the only site that latched `RG_CONSOLE_OWNS` — is unreachable and the latch was never set. Read off `display_tegra::orin_rast_census`: with `owns` false, a console that has taken the panel and repainted the cube away scores `RAST-PAINTED-OVERWRITTEN`, which that census calls "the only arm that indicts a repainter", instead of `RAST-SUPERSEDED-BY-CONSOLE`. A correct boot was being reported as a defect. Placed exactly as the legacy twin places it: on the FIRST statement of phase 2 and OUTSIDE the conwin guard, because the console takes the panel on both routes and only the detach differs. ⚠ LINE-NEUTRAL append.
    let mut screen = unaos_kernel::video::Screen::new(front_fb);
    // VUGRAS: the Screen back buffer PA is only known now — add it to the candidate table.
    unaos_kernel::vugras::note_screen(&screen);
    // The single `TargetPal::new` of the armed boot — prints the one `:: UI1:` line.
    let mut pal = unaos_kernel::pal::TargetPal::new(&mut screen);
    let mut console = unaos_kernel::console::Console::new();
    // JD11: mirror every command-output line to serial (durable, mbench-able transcript).
    console.set_output_sink(jd2_out_sink);
    console.println("UnaOS — Jetson Orin Nano (Tegra234)");
    console.println("JD2: interactive shell on the inherited scanout. Type 'help'."); #[cfg(feature = "selfup")] if let Some(w) = unaos_kernel::fs::sysdisk::told() { console.println(w); }
    console.draw(&mut pal);
    pal.render();
    match first_key {
        Some(c) => {
            serial_println!( // ORINPATH — `path=` DISCRIMINATES THIS COPY FROM THE LEGACY ONE, and until this arc it did not: `jd2_console_pump`'s two takeover literals and these two were BYTE-IDENTICAL, so neither a serial capture nor a grep of the artifact could say which site a boot had printed — the one question the state-lift's own falsifier turns on. ⚠ MEASURED, not argued (arm-tegra-supstate kernel.elf at 0ed6fee2): `LC_ALL=C grep -a -o` found exactly ONE `.rodata` run for each of the two literals, not two — both copies pass `#[cfg]`, but `jd2_supstate_phase2` never returns, so LLVM drops the legacy phase 2 as unreachable. That is WORSE than the two-run case it looked like, because a single unattributable run reads as confirmation: the one surviving copy was the one this function prints, and nothing in the image said so. With the token in place the same grep answers it — `path=jd2-supstate-phase2` present, `path=jd2-console-pump` absent. The token is deliberately longer than 8 bytes: a witness mark of 8 or fewer can be LLVM-immediate-encoded and never reach `.rodata` at all, which would defeat the artifact-grep law this tree runs on. Placed AFTER "console OWNS the panel" on purpose: `scripts/specs/jetson-sync1.spec` and `jetson-jd5.spec` both `REQUIRE JD4.*console OWNS the panel`, and that regex still matches. ⚠ This deliberately BREAKS the "must read identically knob-on vs knob-off" property this function's doc comment names as its behavioural falsifier — being unable to tell the two transcripts apart was never evidence that they were equivalent, it was the absence of evidence either way.
                ":: tegra: JD2 — console OWNS the panel (Screen back buffer live); path=jd2-supstate-phase2; first key {:#04x} ::",
                c
            );
            // The wake-up keystroke is a real keystroke: feed it through, don't swallow it.
            #[cfg(not(feature = "login"))] handle_key(c, &mut console, &mut pal); #[cfg(feature = "login")] if !unaos_kernel::fs::users::screen_key(c) { handle_key(c, &mut console, &mut pal); } // LOGIN M3 — the wake key goes to the screen while it is up (knob-off the original statement, verbatim). ⚠ LINE-NEUTRAL fold.
            pal.render();
        }
        None => serial_println!(
            ":: tegra: JD4 — console OWNS the panel (Screen back buffer live); path=jd2-supstate-phase2; screen-on-boot (no key, ~8 s) ::"
        ),
    }

    // ——— THE LIFT: the surface leaves this task's stack and becomes module-owned ————————————————
    drop(pal); // end the view's borrow; the Screen it viewed moves into the handle next
    sup_install(screen, console);

    // ——— THE SPLIT (milestone 2): the roles get separate task identities ————————————————————————
    // Both new roles are PINNED TO CORE 0 exactly as this task is — this arc changes ownership,
    // never placement. Spawned only now, after `sup_install`, so neither role can ever observe an
    // uninstalled surface. This task carries on as the INPUT SOURCE below.
    unaos_kernel::arch::sched::spawn("jd2-present", jd2_supstate_presenter, 0, 0);
    unaos_kernel::arch::sched::spawn("jd2-dispatch", jd2_supstate_dispatcher, 0, 0);
    serial_println!(
        "[supstate] roles input=jd2-console presenter=jd2-present dispatcher=jd2-dispatch core=0 (pinned; ownership split, placement unchanged) -> SPLIT"
    ); serial_println!("[supstate] sweep services=prtscr:{} tenant:{} ladder:{} rast:{} serialrx:{} click:{} poll=present,sweep -> MIRRORED", cfg!(feature = "holocron"), cfg!(feature = "orintenant"), cfg!(feature = "orinladder"), cfg!(feature = "rast"), cfg!(feature = "orinrx"), cfg!(feature = "orinclick")); // SUPPRTSCR (orin 17) — printed ONCE, beside the `[supstate] roles ... -> SPLIT` line, because the thing it witnesses is a STATIC PROPERTY of the build: which of `jd2_console_pump`'s sweep services this copy of the sweep actually compiles. `cfg!` is a runtime bool, not a `#[cfg]`, so every flight prints the WHOLE set with each term's true/false — an armed knob that reads `prtscr:false` convicts the mapping, and a mirror deleted by a later edit convicts itself without needing a Print Screen press to notice. The one line the next `supstate` flight needs to prove this fix flew; `poll=present,sweep` names the two re-arm folds. ⚠ LINE-NEUTRAL fold.

    // ——— the INPUT SOURCE loop: xHCI poll + PAL drain + click routing + the sweep cadence ————————
    // What stays here is exactly the legacy loop's input half: the controller poll, the event
    // drain with per-frame pointer coalescing, the JD20 announce/Button lines, `orin_click`, and
    // the ~250 ms sweep (VUGRAS + the `[orinclick]` census — the census stays AUTHORED BY THE
    // ROUTING TASK, which is the property that makes it trustworthy; see display_tegra.rs).
    // What left: keys go over the key seam to the dispatcher; presentation goes to the board.
    let mut announced = false;
    loop { unaos_kernel::hidstall::pump_here(); unaos_kernel::hidstall::pass_begin(); // F39HIDPUMPORIN (B1152) HID-PUMP-ORIN: the Orin's HID pass is ONE iteration of this jd2-console loop, bracketed by the x86 pump's same three fns, `pass_done` before the yield below (hidstall.rs tail). LINE-NEUTRAL fold, code first
        if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() {
            x.poll_events(); unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_POLL); // F39HIDPUMPORIN (B1152) HID-PASS-PHASE: the HID decode ends here (hidstall.rs tail). LINE-NEUTRAL fold, code first
        } #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::drain(); // SERIALRX (ORINRX) — the `supstate` twin of `jd2_console_pump`'s drain: this function never returns, so on a `supstate` image the legacy phase 2 is dead code and WITHOUT this site the knob would be inert there (the ORIN-RASTGLASS omission shape). ⚠ LINE-NEUTRAL append.
        // ORIN-POINTER-FIX: coalesce all pointer motion in the frame to a single cursor update —
        // per-frame cursor work is O(1) regardless of report rate (see the legacy loop's account).
        let mut pending_rel: Option<(i32, i32)> = None;
        let mut pending_abs: Option<(i32, i32)> = None;
        // GUI-CLICK-2's contract, honoured across the split: while a foreground command owns the
        // screen, its own pump_and_poll is the PAL queue's consumer — this drain stands down and
        // only the xHCI poll above keeps feeding the ring (claim() is try-based on both sides).
        // And the key seam's bound is checked BEFORE each pop, so a key is never popped-then-lost:
        // when the dispatcher is 64 keys behind, events wait in the PAL ring exactly as they do
        // today while the monolithic pump is busy inside `handle_key`.
        if !SCREEN_APP_ACTIVE.load(core::sync::atomic::Ordering::Relaxed) {
            while !unaos_kernel::arch::display_tegra::sup_key_full() {
                let Some(ev) = unaos_kernel::pal::next_event() else { break };
                match ev {
                    Event::Key(c) => {
                        // Cannot fail: the seam's bound was checked before the pop above.
                        #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::strip::key_escape(ev) { continue; } #[cfg(feature = "desktop_firmware")] if unaos_kernel::video::quarry::key_route(ev) { continue; } #[cfg(feature = "tegra_el0")] if unaos_kernel::arch::aarch64::syscall::wc_shell_focus_key(ev) { continue; } #[cfg(feature = "login")] if unaos_kernel::fs::users::screen_key(c) { continue; } let _ = unaos_kernel::arch::display_tegra::sup_key_push(c); // SUPDOOR (KEYDOORS F2) — THIS WAS A WHOLE SHELL DOOR WITH NO INTERCEPTION AT ALL. `jd2_supstate_phase2` is `jd2_console_pump`'s phase 2 with the surface lifted out of task-local storage, and it was cloned from the legacy pump BEFORE TABKEY and BEFORE A10. Neither `strip::key_escape` nor `wc_shell_focus_key` appeared anywhere in it or in `jd2_supstate_dispatcher`: `git grep -n` for either name in main.rs returned only :2948, :4524 and :4578/:4579. So on a `feature = "supstate"` Orin image A10, TABKEY and F1 were all three undone — <Esc> could not dismiss a menu, <TAB> could not cycle focus, and Quarry ate nothing — while the legacy pump three thousand lines up had all three. Latent rather than live only because the knob is default-off; the day supstate becomes the boot path it re-opens every one of them at once. THE CALL GOES HERE AND NOT IN THE DISPATCHER, and that is forced, not chosen: these three seams take a whole `pal::Event`, and `jd2_supstate_dispatcher` (:7681) is handed a bare `u8` through `sup_key_push`/`sup_key_pop` — by the time the dispatcher sees a keystroke the event is gone. This drain is the last place `ev` still exists. Ordered strip -> quarry -> focus ring, the same order :2948 carries and the same order both arch routers use. `continue` continues THIS `while`, dropping a consumed key before it reaches the seam's ring, which is what the legacy pump's `continue` does with the same events. No discard accounting is owed: these come off the COUNTED `next_event`, as at :4578 and unlike the uncounted peek at :4524. ⚠ FOLDED onto the `let`, CODE BEFORE COMMENT per F0's rule.
                    }
                    Event::Mouse { x, y } => {
                        let (ax, ay) = pending_rel.unwrap_or((0, 0));
                        pending_rel = Some((ax + x, ay + y));
                        if !announced {
                            serial_println!(
                                ":: tegra: JD20 — pointer live (relative mouse, cursor on scanout) ::"
                            );
                            announced = true;
                        }
                    }
                    Event::MouseAbsolute { x, y } => {
                        pending_abs = Some((x, y));
                        if !announced {
                            serial_println!(
                                ":: tegra: JD20 — pointer live (absolute tablet, cursor on scanout) ::"
                            );
                            announced = true;
                        }
                    }
                    Event::Button(mask) => {
                        // JD20's raw line first (an event reached the PUMP), then the ORIN-CLICK
                        // route — the same two separable claims the legacy arm keeps separable.
                        serial_println!(":: tegra: JD20 — pointer BUTTON {:#04x} (down) ::", mask);
                        #[cfg(feature = "orinclick")]
                        unaos_kernel::arch::display_tegra::orin_click(mask);
                    }
                    #[cfg(all(feature = "login", feature = "desktop_firmware"))] Event::Char(ch) => { if unaos_kernel::fs::users::screen_up() && !unaos_kernel::video::dialog::over_screen() { let _ = unaos_kernel::video::crystal::login::consume_char(ch); } } _ => {} // ORINSUPCHAR (LEDGER SR162): the `supstate` twin of CHARREPEAT's Char arm in `jd2_console_pump` (:3006) — this function never returns, so on a `supstate` image that arm is dead code and a typed `ü` never reached the login password. Offered while `users::screen_up` and no dialog is over the screen; otherwise dropped, as `_` did (BP-input-4). No cursor erase and no repaint flags here: the pointer and the present are the board's (`sup_frame_pointer`, the presenter), and the screen paints itself on a consumed character exactly as it does on the Key arm's `screen_key` above. The Char is not put on the key seam (`sup_key_push` carries a bare u8). ⚠ LINE-NEUTRAL fold, code first.
                }
            }
        }
        if pending_rel.is_some() || pending_abs.is_some() {
            unaos_kernel::arch::display_tegra::sup_frame_pointer(pending_rel, pending_abs);
        }
        // VUGRAS writeback sweep + the ORIN-CLICK census, on the cadence phase 1 advanced.
        unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_FWD); if cntpct().wrapping_sub(last_sweep) >= sweep_ticks { // F39HIDPUMPORIN (B1152) HID-PASS-PHASE: the drain and the pointer frame end here (`fwd`). LINE-NEUTRAL fold, code first
            last_sweep = cntpct();
            unaos_kernel::vugras::idle_sweep(sweep_tick); unaos_kernel::arch::display_tegra::sup_present_census(sweep_tick); #[cfg(feature = "rast")] unaos_kernel::arch::display_tegra::orin_rast_census(sweep_tick); #[cfg(feature = "orinrx")] unaos_kernel::arch::serial::serialrx::census(sweep_tick); #[cfg(feature = "orintenant")] unaos_kernel::arch::display_tegra::orin_tenant_census(sweep_tick); #[cfg(feature = "orinladder")] unaos_kernel::arch::display_tegra::orin_ladder_census(sweep_tick); #[cfg(feature = "holocron")] unaos_kernel::video::prtscr::service(); // SERIALRX (ORINRX) — the `[serialrx] rx=` census on the `supstate` sweep. ⚠ LINE-NEUTRAL append. // ORIN-SUPSOUND — the ~10 s presenter census, authored by the INPUT SOURCE on purpose: this board's UART is shared with the SPE's TCU and drops bytes, so a dead presenter must produce a REPEATING LINE (`pass=+0 -> DEAD`), never a silence. Appended to an existing statement, and un-`#[cfg]`ed because this whole block is already `supstate`-gated. ORIN-RASTGLASS: the rast census is the phase-2 twin of the sweep-site call in `jd2_console_pump`'s phase-1 loop and it was MISSING from this copy, so on a `supstate` image the census stopped dead at the phase-1 boundary and the rung's verdict was whatever the last phase-1 sweep had said — with `RG_CONSOLE_OWNS` never latched (see the phase-2 boundary line above), permanently pre-takeover. The census self-terminates on `RG_DONE`, so restoring it here costs one relaxed load per sweep once the question is answered. ⚠ LINE-NEUTRAL append. // SUPPRTSCR (orin 17) — THE THREE SERVICE CALLS THIS COPY OF THE SWEEP NEVER CARRIED, and the first of them is a live operator defect, not a witness hole. `jd2_console_pump`'s sweep (main.rs:3014) runs `prtscr::service()`; this one did not, and `jd2_supstate_phase2` NEVER RETURNS, so on a `supstate` image the legacy phase 2 is dead code and there is no other service site on the board — the xHCI decoder arms `prtscr::request()` on the HID 0x46 press edge exactly as it does on every other image, and the flag then sat armed forever. That is the pre-PRTSCR-ORIN defect restored in the clone, and it is invisible on a `path=jd2-console-pump` boot (render8's), which is why four Print Screen captures came back green. `orin_tenant_census` and `orin_ladder_census` have EXACTLY ONE caller each in this tree (main.rs:3014), so `UNAOS_ORINTENANT=1` / `UNAOS_ORINLADDER=1` were INERT on a `supstate` image — the ORIN-RASTGLASS omission shape this function's own header (main.rs:7513) names as the drift it must detect. Gates unchanged: `prtscr` rides `holocron` for the same reason it does at :3014 (the repo's "this boot may WRITE its boot medium" arming knob, no code dependency), and all three are `#[cfg]`-gated so the knob-off kernel8.img is byte-identical. ⚠ LINE-NEUTRAL fold, and SO8: the three statements go BEFORE the first `//` on this line — appended after it they would have been comment text and every gate would still be green.
            #[cfg(feature = "orinclick")]
            unaos_kernel::arch::display_tegra::orin_click_census(sweep_tick);
            sweep_tick += 1; if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() { x.poll_events(); } unaos_kernel::hidstall::phase_mark(unaos_kernel::hidstall::PH_SVC); if sweep_tick % 240 == 0 { unaos_kernel::hidstall::census_minute_on_pump(); } /* F39HIDPUMPORIN (B1152): the sweep's services are `svc`; every 240th ~250 ms sweep (~60 s) rolls the [hid] census from the pump, its synchronous print moved out of the gap it reports (hidstall.rs tail) */ // SUPPRTSCR (orin 17) — the `supstate` mirror of PRTSCLOST's sweep-tail re-arm (jd2_console_pump, same statement). ONE Normal TRB is outstanding on the keyboard interrupt-IN and it is re-armed only from the completion dispatch, while SET_IDLE duration 0 means a report that is not collected is never resent — so every state change between the TD retiring and the re-arm is gone with no trace. The block above now runs `prtscr::service()`, whose slice budget is ~75 ms on this board and can carry past 110 ms on a 32 KiB `write_grow`; that hole is wider than a fast press-and-release. `claim()` is try-based, so a contended pass is a no-op and the pass behaves exactly as before. ⚠ LINE-NEUTRAL fold.
        }
        unaos_kernel::hidstall::pass_done(); unaos_kernel::arch::sched::yield_now(); // F39HIDPUMPORIN (B1152): the pass ends before the cooperative yield, so the gap split's wait is the yield to the other c0 tasks. LINE-NEUTRAL fold, code first
    }
}

/// ORIN-SUPSTATE — the DISPATCHER role (`jd2-dispatch`, pinned core 0): pop keys off the seam,
/// echo them (the bench evidence line — panel + serial must agree, and the echo lives with the
/// task that makes the panel agree), and run `handle_key` -> `shell::dispatch_command` under the
/// surface lock. Sequential by construction, so the per-key ordering echo -> command output that
/// the `awk '/:: tegra: JD2 —/'` transcript reconstruction relies on is preserved exactly.
///
/// The one deliberate lock-discipline exception lives here: this task HOLDS the surface across
/// `handle_key`, whose full-screen commands (`vug`, `gneiss`) yield from their own drain loops.
/// Safe under the module's rule — every other waiter is `try_lock` + `yield_now`, so the holder's
/// command keeps running — and identical to today's semantics, where the monolithic pump was
/// blocked inside `handle_key` and presented nothing until the command returned.
#[cfg(all(feature = "tegra", target_arch = "aarch64", feature = "supstate"))]
fn jd2_supstate_dispatcher(_arg: usize) {
    use unaos_kernel::arch::display_tegra::{sup_frame_key_repaint, sup_key_pop, sup_with_surface};
    use unaos_kernel::pal::cursor;
    loop {
        let mut handled = false;
        while let Some(c) = sup_key_pop() {
            handled = true;
            let took = sup_with_surface(|screen, console| {
                let mut pal = unaos_kernel::pal::TargetPal { surface: screen };
                // Erase the cursor BEFORE the console repaints, so the save-under stash never
                // captures cursor pixels (the legacy bracket, unchanged).
                cursor::restore(&mut pal);
                if (32..=126).contains(&c) {
                    serial_println!(":: tegra: JD2 — KEY class={} ::", unaos_kernel::pwwire::key_class(c));
                } else {
                    serial_println!(":: tegra: JD2 — KEY class={} ::", unaos_kernel::pwwire::key_class(c));
                }
                handle_key(c, console, &mut pal)
            })
            .unwrap_or(false);
            if took {
                // A command took the whole screen: stop draining this pass, exactly as the legacy
                // frame stopped, so a queued keystroke can't paint the console back over it.
                break;
            }
        }
        if handled {
            // The console repainted into the back buffer; the presenter re-composites the cursor
            // on top and presents (the legacy frame's key_repainted/needs_render pair, as a mark).
            sup_frame_key_repaint();
        }
        unaos_kernel::arch::display_tegra::sup_dispatch_pass(); unaos_kernel::arch::sched::yield_now(); // ORIN-SUPSOUND — the dispatcher's own liveness numerator: `disp=+0` beside a live `pass=+N` says the keys stopped being drained while the panel kept presenting, which is a different defect from a dead presenter and reads identically on the wire without this.
    }
}

/// ORIN-SUPSTATE — the PRESENTER role (`jd2-present`, pinned core 0): drain the frame board and
/// own every flush to glass — the coalesced cursor composite (R22 save-under bracket), the
/// re-composite over a key repaint, the ~1.5 s auto-hide erase, and `pal.render()`. Nothing else
/// presents: the dispatcher's `handle_key` draws only into the back buffer (the `pal.render`
/// calls inside full-screen commands own the panel by definition and are unchanged).
#[cfg(all(feature = "tegra", target_arch = "aarch64", feature = "supstate"))]
fn jd2_supstate_presenter(_arg: usize) {
    use unaos_kernel::arch::display_tegra::{sup_frame_take, sup_with_surface};
    use unaos_kernel::pal::{cursor, GneissPal};
    let mut last_visible = cursor::visible();
    // ORIN-SUPSOUND — the presenter's FIRST wire line, and the only one it prints itself: it means
    // "this task was DISPATCHED", which `spawn`'s own `:: SCHED: task` witness cannot say on this
    // board (that line is `#[cfg(feature = "pi")]`, a deliberate wire-cost re-gate). Everything
    // after this is carried by the ~10 s `[suppresent] census`, which the INPUT SOURCE prints —
    // see the ORIN-SUPSOUND header in display_tegra.rs for why a lossy UART forbids a witness
    // whose death signal is silence.
    unaos_kernel::arch::display_tegra::sup_present_up();
    loop {
        let board = sup_frame_take();
        // The auto-hide transition is edge-detected across passes, exactly as the legacy frame
        // edge-detected it across one drain (`cursor_was_visible` at frame start vs after).
        let vis_now = cursor::visible();
        let auto_hide_erase = last_visible && !vis_now;
        last_visible = vis_now;
        // ORIN-SUPSOUND — `work` (the board had something to present) and `flushed` (pixels
        // actually reached glass) are separated deliberately: work-without-flush is the STALLED
        // verdict, the frozen-glass failure that a happy-path-only witness cannot distinguish
        // from health. The closure now RETURNS `needs_render` so the flush is observed rather
        // than assumed; `unwrap_or(false)` folds the no-surface case into "did not present".
        let work = board.rel.is_some() || board.abs.is_some() || board.key_repaint || auto_hide_erase;
        let mut flushed = false;
        if work {
            flushed = sup_with_surface(|screen, _console| {
                let mut pal = unaos_kernel::pal::TargetPal { surface: screen };
                let mut needs_render = board.key_repaint;
                if board.rel.is_some() || board.abs.is_some() {
                    // One cursor composite for the board's whole pointer activity (legacy bracket).
                    cursor::restore(&mut pal);
                    if let Some((dx, dy)) = board.rel {
                        cursor::move_rel(dx, dy, pal.width() as i32, pal.height() as i32);
                    }
                    if let Some((ax, ay)) = board.abs {
                        cursor::set_abs(ax, ay, pal.width() as i32, pal.height() as i32);
                    }
                    cursor::draw_over(&mut pal);
                    needs_render = true;
                } else if board.key_repaint && cursor::visible() {
                    // A key repaint erased the cursor and redrew the console; put the arrow back.
                    cursor::draw_over(&mut pal);
                }
                if auto_hide_erase {
                    // Auto-hide swept the cursor off: erase it once so no arrow is left parked.
                    cursor::restore(&mut pal);
                    needs_render = true;
                }
                if needs_render {
                    pal.render();
                }
                needs_render
            })
            .unwrap_or(false);
        }
        #[cfg(feature = "orinclick")] unaos_kernel::arch::display_tegra::orin_drag_steer(0, 0); unaos_kernel::arch::display_tegra::sup_present_pass(work, flushed); if let Ok(mut x) = unaos_kernel::drivers::xhci::claim() { x.poll_events(); } unaos_kernel::arch::sched::yield_now(); // DRAGDEAD (A27) — the `supstate` twin of the steer folded onto `jd2_console_pump`'s `cursor::draw_over` line, and it is OUTSIDE `sup_with_surface`'s closure on purpose rather than beside its cursor block. That closure runs with `SUP_SURFACE` HELD, and the supstate design states its seams as LEAF locks "never held across a yield"; `wm::move_to_inner` composites and can yield, so steering from inside it would break the rule the whole state-lift rests on. Here the closure has returned, the frame's travel is already in `pal::cursor` (applied inside it), and no supstate lock is held. `0, 0` asks the callee for its own geometry — there is no `Screen` in scope out here — which it takes from `video::panel_info_nonblocking()`, still no `WRITER` lock. Without this site the knob would be INERT on a `supstate` image (the ORIN-RASTGLASS omission shape this file records twice). ⚠ SAME-LINE fold, line-NEUTRAL. // ORIN-SUPSOUND — two relaxed atomic adds on the per-frame path, no lock and no print; the ~10 s census turns them into the liveness verdict. // SUPPRTSCR (orin 17) — the `supstate` home of PRTSCLOST's after-present re-arm. On the monolithic pump that fold sits on the `shellwin_present` line; under the split the present left the input source entirely and lives HERE, and both tasks are pinned to core 0 under a cooperative scheduler, so the render8-measured 92 ms present (`maxpresent_us=92344`) stalls the INPUT SOURCE too — mirroring the fold into `jd2_supstate_phase2`'s loop alone would have closed the sweep hole and left the larger one open. Placed AFTER `sup_present_pass` and OUTSIDE `sup_with_surface`'s closure, for the same reason `orin_drag_steer` is: that closure runs with `SUP_SURFACE` held, and nothing on this line takes the surface — `poll_events` pushes onto the PAL ring, which only the input source consumes. Before the `yield_now`, so the doorbell is rung with the core still ours. ⚠ LINE-NEUTRAL fold, and SO8: the code precedes the first `//`.
    }
}

// =================================================================================================
// ORIN-DESKFURN — THE FURNITURE. `orinfurn`, DEFAULT OFF. The Orin's menu bar is ENABLED and PAINTED
// and the SHARD menu becomes pressable. Ladder: docs/dev/OS/08_VIDEO/orin-desktop.md §3.12.
// =================================================================================================
//
// THE DEFECT THIS CLOSES. `menubar::ENABLED` starts `false` and there are exactly TWO
// `menubar::set_enabled(true)` calls in this tree: `video/desktop_uefi.rs:552` (x86) and
// `video/desktop_firmware.rs:292`. Neither is reachable on this board — `desktop_uefi` is x86_64-only, and `desktop_firmware`'s
// is inside `activate()`, which the tegra path never calls (see the DESKSEAM block above: that seam
// exists, IS wired to the terminus, and REFUSES at `TEGRADESK_CASCADE_OK`). So the Orin composites
// windows with no bar above them, and a press where the crystal should be lands on empty desktop.
// `strip`, `dock`, `menubar` and `crystal` are all COMPILED into any image carrying `desktop_firmware`, and
// `wc_click_route`'s furniture arm already calls `strip::press_route` -> `crystal::press_at` ahead of
// every window arm (display_tegra.rs's rung-4 block records exactly this). Everything is present;
// nothing turns it on. This turns it on.
//
// ⚠ WHAT THIS IS NOT, AND THE STOP-LINE IS NOT CROSSED. `desktop_firmware::activate()` is NOT called and
// `TEGRADESK_CASCADE_OK` is NOT touched — §5.2 stands and rung 5 is still blocked. `activate`'s
// sequence is nine steps; this takes TWO, `menubar::set_enabled(true)` and `wm::composite()`, because
// those two ARE the bar and nothing else in `activate` is. What is deliberately NOT taken, each for
// its own reason rather than as a blanket: the step-1b DESKTOP-CLEAR (a whole-panel write through the
// FRONT buffer whose soundness argument is an EMPTY window table — false here the moment rung 0 or
// rung 4 has minted a row); the console window (rung 4's, `orinconwin`, and it stands alone);
// `crystal::routed_selftest` (a `witness` fixture that drives presses through the live router — the
// deep arm, and the one closest in shape to Pi boot 11's overflow); `pulsewin::open`; the window
// population; the tegra `render_service` (§3.6, unbuilt); and the closing filesystem walk.
//
// WHY THE STACK ARGUMENT HOLDS HERE WHERE §5.2's DOES NOT. §5.2's hazard is the CASCADE's DEPTH and
// its named overflow is `quarry::open()` at click-router depth (Pi boot 11). `orinfurn` does not
// imply `quarry`, so that call is the `not(feature = "quarry")` `false` stub in this build — the same
// fact rung 4 leaned on. What this adds to the terminus is ONE more `wm::composite()`: the same call
// ORIN-WM1 (rung 0), `orin_conwin`'s `create_at` (rung 4) and `orin_tenant_arm` (rung 6) already make
// from this same line on the boot core's own entry frame, all three FLOWN on Orin metal (boot7f,
// boot7g, boot7h). A fourth instance of a shape this board has run three times is not a new shape.
//
// ⚠ AND THAT IS AN ARGUMENT FROM THE LEDGER, NOT A MEASUREMENT — said plainly because §7 of the
// ladder exists to stop exactly this sentence from being read as a number. No `[u7stk]` reading for
// this line exists on this board, and `sched::stk_probe` CANNOT take one here: it loads
// `SCHED[cpu].current` and returns early when that is null, which is precisely the boot core before
// `run_capstone_boot_core` drives the queue. So the terminus is a place where §5.2's own evidence
// requirement is structurally unsatisfiable. That is a finding ABOUT the stop-line, not a licence to
// step over it, and it is why this block narrows the work instead of flipping the constant.
//
// DEAD-STUB (the second edit in this file, and the whole of it is one `#[cfg]`). The knob-off
// `desktop_firmware_activate_maybe` above read `all(aarch64, not(all(desktop_firmware, baremetal)))`, which compiled the
// constant-`false` stub on every NON-baremetal aarch64 build — including every tegra one, where its
// only call site does not exist: that site is `kernel_main`'s GUI-handoff line, itself
// `all(aarch64, baremetal)`, and on this board `kernel_main` is unreachable anyway because
// `tegra_early_stop` is `-> !` and diverges. Hence `desktop_firmware_activate_maybe is never used` in every
// tegra gate log for weeks, and the warning was right. Narrowed to
// `all(aarch64, baremetal, not(desktop_firmware))` so the pair exists exactly where its caller does.
// BEHAVIOURALLY INERT: under `baremetal` both arms resolve exactly as before, so the Pi is
// unaffected; elsewhere it deletes a function that emitted no instructions. LINE-NEUTRAL: one
// attribute and its comment rewritten in place, no line added or removed in `main.rs`, so no panic
// `Location` moves and the knob-off byte-identity proof is intact.
//
// ZERO SOURCE LINES. The call site is a statement APPENDED to the existing terminus line and this
// block is at the FILE TAIL — the `smpmark`/ORIN-WM1/DESKSEAM/ORIN-CONWIN convention, whose reason is
// PI-V3D-1 and is bisect-proven: panic `Location` records embed line numbers, so a line inserted
// ahead of them moves the loadable image even with every knob off.
//
// WHERE ON THE LINE. LAST of the rungs — after `orin_ladder_arm`, before `rast_demo_maybe` —
// for two reasons. (1) Every earlier rung's probe (`[orinwm1]`, `[orinchrome]`, `[orinconwin]`,
// `[orintenant]`, `[oringlass]`, `[orindock]`) then still reads a panel with no bar on it, so an
// armed capture stays directly comparable to boot7f/7g/7h. (2) It is still AHEAD of
// `boot_ok_disarm`, so the `orinwdt` boot watchdog covers the composite this drives — if the bar's
// composite is where the board dies, the watchdog is still armed to say so.

/// DESKFURN — one-shot latch, for DESKSEAM's stated reason: `tegra_early_stop` runs once per boot on
/// the boot core so this cannot fire today, but the `#[cfg]` maze above has grown a second reachable
/// path before, and `menubar::set_enabled` is not idempotent in its WITNESS (it bumps `TOGGLES` and
/// latches `DEFAULT_LATCH`), so a second pass would make the bar's own instrument read a history that
/// did not happen.
#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]
static ORINFURN_ENTERED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// **ORIN-DESKFURN — enable the menu bar, composite it, and READ THE PAINT BACK.**
///
/// Returns `true` iff the bar is enabled AND owns pixels when this returns. Nothing the caller does
/// depends on the value: like DESKSEAM this is a leaf, because the tegra path has no
/// `fbcon::detach()` handoff for a return value to guard — rung 4's `tegra_conwin_live` guards that
/// one, off the ROUTE, and the bar has no bearing on it.
///
/// **EVERY VERDICT IS DERIVED FROM A VALUE READ ON THIS BOOT.** The floors are read live; the paint is
/// read back through `menubar::owns_pixels()` rather than inferred from having called `composite` —
/// `video/menubar.rs` documents that load as the one thing distinguishing "enabled" from "on the
/// glass", and `desktop_firmware` reads it for the same reason at the same seam.
#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]
fn tegra_desk_furn() -> bool {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::{menubar, wm};

    // THE ENTRY LINE, printed before anything can decline. A silent `false` must never be
    // indistinguishable from "the seam was never called" — that ambiguity is exactly what made the
    // missing bar read as a mystery rather than as a refusal, and one unconditional line closes it.
    // The sibling knobs are named because this rung's usefulness is a function of them: without
    // `orinconwin` the bar has no window caption to show, and `orinclick` is IMPLIED by `orinfurn`
    // (Cargo.toml) so `click=1` here is a structural fact, printed to be falsifiable rather than
    // trusted.
    serial_println!(
        "[deskfurn] arm click={} conwin={} desk={} tenant={} deskseam={} (DESKFURN entered on the tegra terminus; §5.2 UNCROSSED — pidesk::activate is NOT called)",
        cfg!(feature = "orinclick") as u8,
        cfg!(feature = "orinconwin") as u8,
        cfg!(feature = "orindesk") as u8,
        cfg!(feature = "orintenant") as u8,
        cfg!(feature = "tegradesk") as u8
    );

    // ORIN-STKDEPTH — THE SECOND SP READ, beside the arm line and unconditional with it. Subtracted
    // from the anchor latched on `kernel_main`'s first statement, it is the exact number of bytes of
    // boot-core stack the chain `kernel_main -> tegra_early_stop -> tegra_desk_furn` has CONSUMED at
    // this instant. §5.2 asks for the headroom too: since STACKGUARDPAGE (SR10306) `_start` runs the boot
    // core on `stackguard::BOOT_STACK`, whose bounds are known, so `left=` is SP less its lowest byte.
    let stk_here: u64;
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) stk_here, options(nomem, nostack, preserves_flags));
    }
    let stk_anchor = ORINSTK_ANCHOR_SP.load(Ordering::Relaxed);
    if stk_anchor != 0 && stk_anchor >= stk_here {
        serial_println!(
            "[stkdepth] depth-consumed={} bytes anchor-sp={:#x} seam-sp={:#x} at=orinfurn-arm chain=kernel_main->tegra_early_stop->tegra_desk_furn -> DEPTH-CONSUMED (between the two reads) left={}",
            stk_anchor - stk_here, stk_anchor, stk_here, stk_here - (unaos_kernel::arch::stackguard::core_stack(0).2 + 4096)
        );
    } else {
        serial_println!(
            "[stkdepth] DEPTH-UNAVAILABLE anchor-sp={:#x} seam-sp={:#x} at=orinfurn-arm reason={} (no number is printed rather than a number derived from an unset or non-monotonic anchor — an instrument that cannot fire in the state it exists for must say so, not guess)",
            stk_anchor, stk_here,
            if stk_anchor == 0 { "anchor-never-ran" } else { "anchor-below-seam (the two reads are not on one descending frame chain — the stack was switched between them)" }
        );
    }

    if ORINFURN_ENTERED.swap(true, Ordering::AcqRel) {
        serial_println!("[deskfurn] REFUSE reason=already-armed (the seam is one-shot; a second pass would re-toggle ENABLED, bump menubar's TOGGLES counter and make its DEFAULT_LATCH witness read a history that did not happen)");
        return false;
    }

    // FLOOR 1 — THE PANEL, off the surface the compositor composites onto, never assumed. Copy the
    // info out and drop `WRITER` immediately: nothing below may hold it across a `wm` call, which is
    // ORIN-WM1's WRITER/TABLE acquisition-order rule. FAILS on a headless Orin — no DTB
    // `simple-framebuffer` handoff means JD1 printed `JB1b — geometry unresolved` and seeded no
    // scanout, and every floor below is a function of panel geometry.
    let info = {
        let fb = *unaos_kernel::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!("[deskfurn] REFUSE reason=no-panel (headless boot — JD1 seeded no scanout; the bar's geometry, its floors and the composite that paints it are all functions of panel geometry)");
            return false;
        }
        fb.info()
    };
    let (pw, ph) = (info.width, info.height);

    // FLOOR 2 — THE STAGING BUFFER, here for DESKSEAM's reason restated: `wm`'s staged presents run
    // inside `SYS_WIN_PRESENT`'s IRQ mask, so a stage that GREW on the pass would be a masked
    // acquisition of the global heap `Mutex` — the F1-F5 defect family. The tree's only
    // `reserve_stage` caller on a normal boot is `video::init_panel`, which the tegra path never
    // reaches (it seeds `WRITER` by hand instead). Grow-only and idempotent, so it is safe beside the
    // identical calls rungs 0/2/4/6 make from this same line. FAILS when the 48 MiB aarch64 heap
    // cannot spare entry 0 at all.
    let staged = wm::reserve_stage(&info);
    if staged == 0 {
        serial_println!("[deskfurn] REFUSE reason=stage-unreserved panel={}x{} stage=0 (wm::reserve_stage got nothing for entry 0 — the bar's composite would grow its buffer under SYS_WIN_PRESENT's IRQ mask, the F1-F5 shape)", pw, ph);
        return false;
    }

    // FLOOR 3 — THE BAR'S OWN GEOMETRY FLOOR, read through THE ONE accessor (`menubar::strip_rect`,
    // which is also what `strip::TENANTS` and `wm::erase_clip` read — there is no second copy of the
    // bar's rectangle anywhere). `None` on a panel shorter than `FLOOR_H` or narrower than `FLOOR_W`.
    // REACHABLE rather than hypothetical: the floor admits 640x480 and refuses below it, so a boot
    // that came up on a fallback mode instead of the bench's 1920x1200 can land here.
    let rect = menubar::strip_rect(pw, ph);
    let live = wm::count();
    let was_enabled = menubar::enabled();
    let owned_before = menubar::owns_pixels();

    // THE CENSUS. Unconditional, and ahead of the refusal below it, so a capture always carries every
    // measured floor and not merely the first one that said no.
    serial_println!(
        "[deskfurn] floors panel={}x{}x{} stage={} rect={:?} table={} bar-was={} owned-was={} rows={}",
        pw, ph, info.bytes_per_pixel, staged, rect, live, was_enabled, owned_before, wm::slots()
    );

    if rect.is_none() {
        serial_println!("[deskfurn] REFUSE reason=panel-below-bar-floor panel={}x{} (menubar::strip_rect declined this panel — shorter than FLOOR_H or narrower than FLOOR_W; enabling the bar anyway would subtract rows from every present that no composite could then fill)", pw, ph);
        return false;
    }

    // THE ARM — the tenancy is CLAIMED. Two statements, and the second is load-bearing rather than a
    // flourish: from the instant the bar is enabled `Screen::present_background` subtracts its rect,
    // so those rows stop being desktop pixels and ONLY a composite can fill them, and
    // `wm::service_damage` returns without compositing while no row is dirty. On the quiet boot this
    // board actually has, nothing would ever paint them. One pass at the seam closes that by
    // construction — `desktop_firmware`'s step 5, and SHELLDESK's exact symptom, reached on a third seam.
    let bar_was = menubar::set_enabled(true);
    wm::composite();

    // READ THE PAINT BACK; do not infer it from having called `composite`. `strip::paint` declines a
    // pass without touching a pixel on a contended `SCRATCH` (the dock is tenant #1 and takes the
    // same scratch in the same pass) or a surface not yet `word4`, and `menubar::compose` then
    // returns `false` with its slot untouched. One re-run discharges it — `owns_pixels` is the same
    // packed load `compose` acts on, so the retry runs iff the first pass did not land.
    let retried = if menubar::enabled() && !menubar::owns_pixels() {
        wm::composite();
        true
    } else {
        false
    };
    let painted = menubar::owns_pixels();

    if !painted {
        // ROLLBACK, and this is where this seam deliberately DIFFERS from `desktop_firmware::activate`, which
        // reports the miss and leaves the bar ENABLED. On the Orin that outcome is worse than no bar:
        // `jd2_console_pump` owns the panel through a `Screen` whose `present_background` subtracts
        // the bar's rect on every present, so an enabled-but-unpainted bar is a permanent dead band
        // across the top of the console for the rest of the boot, with no damage condition able to
        // notice it. Putting `ENABLED` back makes those rows desktop pixels again and the next
        // present fills them. The disagreement with `desktop_firmware` is stated rather than hidden: it is a
        // behaviour difference between two seams, and only a bench boot can say which is right here.
        menubar::set_enabled(bar_was);
        serial_println!(
            "[deskfurn] REFUSE reason=composite-declined panel={}x{} stage={} retried={} rolled-back-to={} passes={} (menubar::compose left its slot untouched — strip::paint declines on a contended SCRATCH or a surface not yet word4. ENABLED restored: an enabled bar with no pixels is a dead band Screen::present_background subtracts forever)",
            pw, ph, staged, retried, bar_was, if retried { 2 } else { 1 }
        );
        return false;
    }

    serial_println!(
        "[deskfurn] ARMED panel={}x{} stage={} rect={:?} bar-was={} retried={} owns_pixels={} table={} -> BAR-ON-GLASS",
        pw, ph, staged, rect, bar_was, retried, painted, live
    );
    // The SHARD menu is reachable from this instant, and that is a SECOND claim, not a restatement:
    // "the bar is painted" and "the bar is live" are two sentences and a capture should not have to
    // infer the second. `crystal::press_at` hit-tests `menubar::crystal_corner_abs` (FITTS-CORNER —
    // the bar's whole upper-left corner cell, not just the glyph), and `wc_click_route`'s furniture
    // arm calls `strip::press_route` ahead of every window arm on an image carrying `desktop_firmware`, which
    // `orinfurn` implies. ⚠ UNFLOWN: no Orin has pressed it. The falsifier is an
    // `[orinclick] edge=press … at (x,y)` INSIDE the corner rect printed here that still ends
    // `-> RAISED` or `MISS-SHELL` — the press reaching a window or the desktop means the menu band
    // did not consume it, which is the bar not being live however painted it looks.
    serial_println!(
        "[deskfurn] crystal LIVE corner={:?} — press the crystal for the SHARD menu (About real; Sleep the ONE honest stub, no S3 suspend path; Restart and Shut Down psci_wired={} — where a secure monitor answers the smc they ACT, crystal::fire -> power::crystal_restart / power::crystal_shutdown = PSCI SYSTEM_RESET / SYSTEM_OFF, and where none does they print their honest unimplemented lines). UNFLOWN on Orin metal",
        menubar::crystal_corner_abs(pw, ph), !cfg!(feature = "pi")
    );
    true
}

// ── ORIN-STKDEPTH ───────────────────────────────────────────────────────────────────────────────
// ⚠ APPEND-ONLY FILE TAIL, and it is the LAST block in the file. Every item below is `#[cfg]`-erased
// in any build without `orinfurn` (and on every arch but aarch64), and nothing exists beneath it to
// be renumbered, so the knob-off jetson image's panic `Location` records are untouched — the
// orinclick line-neutrality rule. The one call site outside this block is a `#[cfg]`-erased append to
// an existing line in `kernel_main`.
//
// **WHAT THIS PUBLISHES: A BOOT-CORE STACK DEPTH, IN BYTES. NOT HEADROOM.** Say it that way on the
// wire and in review, because the two are not the same claim and only one of them is available on
// this board.
//
// THE MEASUREMENT. Two reads of SP, taken in the same frame chain, subtracted:
//   * the ANCHOR, `tegra_stk_anchor()`, on `kernel_main`'s `bootpace::record("entry")` line — the
//     earliest stable point on the terminus path, before any subsystem exists;
//   * the SEAM read, beside `tegra_desk_furn`'s unconditional `[deskfurn] arm` line, i.e. inside the
//     deepest frame the desktop-furniture rung reaches on the boot core's own stack.
// The chain between them is `kernel_main -> tegra_early_stop -> tegra_desk_furn`, and the difference
// is exactly the stack those frames plus their spilled locals have CONSUMED at that instant. It needs
// no linker symbol, no `Task`, no poison fill and no memory map — three instructions and a
// subtraction. `#[inline(always)]` puts the anchor's read in `kernel_main`'s own frame; were it ever
// out-of-lined the anchor would sit one leaf frame lower and the printed depth would be SMALLER, so
// the number is a floor with respect to its anchor and can never overstate.
//
// WHY THIS EXISTS AT ALL. `docs/dev/OS/08_VIDEO/orin-desktop.md` §3.12 records that §5.2's stop-line
// asks for `[u7stk]` evidence that is "structurally unsatisfiable at the terminus". That is exactly
// right about `sched::stk_probe` — it loads `SCHED[cpu].current` and returns early when it is null
// (`arch/aarch64/sched.rs`, the guard right after its own `mov {}, sp`), which is every rung on the
// terminus line, because the boot core has not yet entered `run_capstone_boot_core` and owns no
// `Task`. It is OVERSTATED about the machine: `stk_probe` needs a `Task` only for the BOUNDS it
// prints (`low`/`top`/`hw`/`headroom`), not for the SP read, and this file already contains that same
// three-instruction read twice — `arch/aarch64/mmu_tegra.rs`'s pre-switch PC/SP GiB check and
// `stk_probe`'s own first statement. A DEPTH does not need bounds. So the depth number is takeable
// here and is taken; the stop-line's other half is not, and this block does not pretend otherwise.
//
// ⚠ WHY THERE IS NO HEADROOM NUMBER, and why inventing one would be worse than the silence it
// SUPERSEDED (STACKGUARDPAGE, SR10306): `_start` now switches to a 512 KiB stack of the kernel's own and the line prints
// `left=`. What follows is why it could not, until then.
// replaces. Headroom is `depth` measured against the stack's far end, and on the Orin's UEFI path
// nothing in this kernel knows where that end is:
//   * the boot stack is the FIRMWARE'S and is never switched. `crates/bootloader` calls the kernel
//     entry as an ordinary function on the UEFI stack; `arch/aarch64/mmu_tegra.rs` states in its own
//     EL1-twin argument that "the boot stack is never switched on this path"; and the JM6 drop in
//     `arch/aarch64/boot_tegra.rs` does `mov x0, sp; msr sp_el1, x0` precisely so SP is CONTINUOUS
//     across EL2 -> EL1 (which is also what makes the two reads above subtractable at all).
//   * there is no `__stack_top` on this link. The symbol DOES exist in this tree — `pi-baremetal.ld`
//     defines it and the `baremetal` `_start` in this file sets SP from it — but that is the Pi's
//     bare-metal image. The Orin builds through `aarch64-unaos.json`, which names no linker script,
//     so no such symbol is present in the jetson image and no `extern` could resolve to one.
//   * the one runtime description of the region is gone by the time anything could ask. The UEFI
//     `MemoryRegion` slice that would say how far the firmware stack extends is consumed with
//     `boot_info` by `arch::memory::init` on `tegra_early_stop`'s heap line, long before the terminus.
// So: a depth is a measurement, a headroom would be a guess wearing a measurement's clothes. The gap
// is stated on the wire as well as here, so a capture cannot be read as clearing §5.2 by itself.
#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]
static ORINSTK_ANCHOR_SP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// ORIN-STKDEPTH — latch SP at the caller's frame. `#[inline(always)]` is load-bearing, not cosmetic:
/// the read must land in `kernel_main`'s frame, not in a callee's. Zero is the "never ran" value and
/// the seam treats it as such, so a build that somehow reached the seam without the anchor prints
/// `DEPTH-UNAVAILABLE` rather than a number derived from a null.
#[cfg(all(target_arch = "aarch64", feature = "orinfurn"))]
#[inline(always)]
fn tegra_stk_anchor() {
    let sp: u64;
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    ORINSTK_ANCHOR_SP.store(sp, core::sync::atomic::Ordering::Relaxed);
}

// ============================== ORINRENDER — the Orin's render pass ==============================
// Rung 5's owed core (orin-desktop.md §3.6). DEFAULT OFF. The full argument for why the Pi's
// `render_service` is not portable, and why this grows the existing pump's other half instead of
// adding a second event loop, is on the `orinrender` feature in Cargo.toml. Short form: both of the
// Pi service's transports are `baremetal`-gated and `baremetal` + `tegra` is a hard `compile_error!`;
// its blocking `recv()` would park forever because `run_capstone_boot_core` has no sleeper drain;
// and `jd2_console_pump` already owns the input half, so a second drainer would steal its events.

/// One-shot latch — the seam must never run twice. A second pass would spawn a second `orin-render`
/// task presenting into the same stage (the shell-window mint it once guarded is gone — PAINTPULSE).
#[cfg(all(target_arch = "aarch64", feature = "orinrender"))]
static ORINRENDER_ARMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// DESKSCENE — **is the cascaded desktop SCENE on the panel?** The render pass's one predicate for
/// retiring the legacy backdrop tenants (`ui_status`'s LED band + status line) and for servicing the
/// pulse window; read at arm (printed) and once more at the head of the pass (acted on).
///
/// It is the cascade's own CASCADED readback restated — `bar=1` (`menubar::enabled()`, the one step
/// of `activate` with no decline arm) AND `route=ROUTED` (`fbcon::console_is_routed()`: the console
/// lives in its own `wm` row and is no longer the wallpaper) — behind the `deskcascade` cfg, so a
/// board that reached the same two facts through the partial seams (`orinfurn` + `orinconwin`) keeps
/// its strip: the Pi's rule (main.rs SHELLWIN-PI fold) is that the instrument stays wherever the
/// shell still owns the backdrop, and the brief's scope is the CASCADE path. Runtime reads, never
/// `cfg!()` proxies — an image can carry the knob and still have `activate` decline at its floors.
#[cfg(all(target_arch = "aarch64", feature = "orinrender"))]
fn orin_desk_scene_up() -> bool {
    cfg!(feature = "deskcascade")
        && unaos_kernel::video::menubar::enabled()
        && unaos_kernel::video::fbcon::console_is_routed()
}

/// ORINRENDER — evaluate the floors on the tegra terminus and spawn the render pass.
///
/// Returns whether the service was spawned. Every decline is NAMED on the wire: a silent `false`
/// must never be indistinguishable from "the seam was never called", which is the ambiguity that
/// made `orinfurn`'s missing bar read as a mystery rather than as a refusal.
#[cfg(all(target_arch = "aarch64", feature = "orinrender"))]
fn tegra_render_arm() -> bool {
    use core::sync::atomic::Ordering;

    // THE ENTRY LINE, before anything can decline. The sibling knobs are printed because this rung's
    // usefulness is a function of them — without `orinconwin` there is no console window beside the
    // shell window this mints — and printed as `cfg!()` reads rather than as literals, so the line is
    // falsifiable rather than trusted. That distinction is not pedantry here: `orinconwin` shipped a
    // `live=LIVE` that was a compile-time literal and would have printed LIVE whatever the route did.
    serial_println!(
        "[render] arm conwin={} furn={} tenant={} click={} desk={} cascade={} scene={} (RENDER entered on the tegra terminus; this seam does NOT call desktop_firmware::activate — §5.2 is crossed only by the deskcascade seam ahead of it, when cascade=1; scene=1 is the cascade's readback bar=1 + route=ROUTED, and on it the pass RETIRES the strip and SERVICES the pulse window — DESKSCENE)",
        cfg!(feature = "orinconwin") as u8,
        cfg!(feature = "orinfurn") as u8,
        cfg!(feature = "orintenant") as u8,
        cfg!(feature = "orinclick") as u8,
        cfg!(feature = "orindesk") as u8,
        cfg!(feature = "deskcascade") as u8,
        orin_desk_scene_up() as u8
    );

    if ORINRENDER_ARMED.swap(true, Ordering::AcqRel) {
        serial_println!("[render] REFUSE reason=already-armed (the seam is one-shot; a second spawn would mint a second shell window and orphan the first row's heap store)");
        return false;
    }

    // FLOOR 1 — THE PANEL, read off the surface the compositor composites onto rather than assumed.
    // Copy the info out and drop `WRITER` immediately: nothing below may hold it across a `wm` call,
    // which is ORIN-WM1's WRITER/TABLE acquisition-order rule. A headless Orin (no DTB
    // `simple-framebuffer` handoff, so JD1 seeded no scanout) has no geometry to mint against.
    let info = {
        let fb = *unaos_kernel::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!("[render] REFUSE reason=no-panel (headless boot — JD1 seeded no scanout; the shell window's geometry and the present that paints it are both functions of panel geometry)");
            return false;
        }
        fb.info()
    };
    let (pw, ph) = (info.width, info.height);

    // FLOOR 2 — THE STAGING BUFFER, DESKSEAM's reason restated: `wm`'s staged presents run inside
    // `SYS_WIN_PRESENT`'s IRQ mask, so a stage that GREW on the pass would be a masked acquisition of
    // the global heap `Mutex` — the F1-F5 defect family. The tree's only `reserve_stage` caller on a
    // normal boot is `video::init_panel`, which the tegra path never reaches (it seeds `WRITER` by
    // hand instead), so a knob-solo `orinrender` image — no `orindesk`/`orinfurn`/`orintenant` seam
    // ahead of it to have made this call — would grow the STAGE `Vec` lazily inside the mask on its
    // first present. Grow-only and idempotent, so it is safe beside the identical calls the sibling
    // seams make. FAILS when the 48 MiB aarch64 heap cannot spare entry 0 at all.
    let staged = unaos_kernel::video::wm::reserve_stage(&info);
    if staged == 0 {
        serial_println!("[render] REFUSE reason=stage-unreserved panel={}x{} stage=0 (wm::reserve_stage got nothing for entry 0 — every present this pass drives would grow its buffer under SYS_WIN_PRESENT's IRQ mask, the F1-F5 shape)", pw, ph);
        return false;
    }

    // THE GAP THIS RUNG EXISTS TO CLOSE. `desktop_firmware::armed()` is false for the entire Orin
    // boot: its only setter is `arm()`, whose one call site is inside `u7_launcher`, spawned from the
    // `kernel_main` body that tegra never reaches (`tegra_early_stop` is `-> !`). So on the Orin
    // `open_shell_window`'s guard has never once been true, and the minting code has sat compiled and
    // unreachable. `arm()` is a latch store plus one serial line — it is NOT `activate()`, and the
    // cascade §5.2 stops is not driven here. Armed BEFORE the spawn so the service's first pass can
    // mint rather than idling a full pass waiting for a latch nothing else on this board will set.
    unaos_kernel::video::desktop_firmware::arm();
    // DESKSCENE (Peter, 2026-09-05, R17) — the WINDOWED pulse is the one that belongs. PAINTPULSE
    // read the ruling backwards and retired `pulsewin` while leaving the EMBEDDED pulse (the strip's
    // per-core lamps) and the status line on the cascaded panel. This seam still does not call
    // `pulsewin::arm()`: `desktop_firmware::activate()` arms it on the `deskcascade` path (its own
    // step 6) and the PASS below services it, so the armed window OPENS on the pass's first sample.
    // On an un-cascaded board the latch is never set and `service()` is one accessor call per pass.

    // PLACEMENT IS CHOSEN, NOT CONVENIENT — §5.2's rule, from two seats on the same day (rmbp's steal
    // handed composite work to the busiest core; pi co-pinned `usb-pump` with `input` and destroyed
    // the only redundancy in its service set). cpu 0 is not a convenience here, it is the only legal
    // choice: cores 1-5 are online and dispatching but are still at EL2 (only the boot core drops to
    // EL1), and `run_capstone_boot_core`'s loop is the only dispatcher that will ever run this task.
    // Explicit pin, never CPU_AUTO — `ONLINE_MASK[0]` is false on the Orin, so an auto placement would
    // be decided by a filter that does not know this core exists.
    //
    // STACKSEED — SIZED, NOT BLANKET. The render1 flight traversed the blanket 16 KiB task stack's
    // redzone on pass ~1: this task's pass calls into `wm` (`pulsewin::service`, `ui_status::tick`,
    // the `Screen` flush with its WC-I occluder walk), and `composite_inner`'s aarch64 stack
    // exhaustion is already on the ledger (occ62). Same size and same shape as the Pi's
    // `U7_LAUNCH_STACK_SIZE` (and its `RENDER_STACK_SIZE` / `PUMP_PATH_STACK_SIZE` siblings on
    // `hw-pi4`): one task pays 16 KiB of heap, `TASK_STACK_SIZE` stays what it is for every other
    // task. `spawn_stack` is ungated; `spawn_prio_stack` is `baremetal`-gated and not usable on
    // tegra. The `[u7stk]` gauge SATURATES (`hw=len headroom=0` is a lower bound, never a depth), so
    // the flight's reading says "at least 16 KiB", not "16 KiB" — 32 KiB is the next power of two,
    // and the next `[u7stk]` line is what says whether it fits.
    const RENDER_STACK_SIZE: usize = unaos_kernel::arch::sched::PASS_STACK_SIZE; // PRINTSTACK (SR10335): this task runs window passes
    let tid = unaos_kernel::arch::sched::spawn_stack(
        "orin-render",
        orin_render_service,
        0,
        0,
        RENDER_STACK_SIZE,
    );
    serial_println!(
        "[render] spawned tid={} cpu=0 pinned=1 discipline=cooperative -> RENDER-ARMED (the terminus dispatches it; a spawn only pushes to the run queue)",
        tid
    );
    true
}

/// The Orin's render pass. Cooperative, pinned to cpu 0, and it NEVER SLEEPS.
///
/// `run_capstone_boot_core` has no `drain_due_sleepers` and never sets `SCHED_ACTIVE`, so a task on
/// this core that sleeps parks in `SLEEPERS[0]` and is never woken. `yield_now` is the only legal
/// blocking discipline here, which is the same reason `jd2_console_pump` busy-polls.
///
/// IT DOES NOT DRAIN EVENTS. `jd2_console_pump` owns `pal::EVENT_QUEUE` and feeds `handle_key`; a
/// second drainer would steal keystrokes from the shell. This task owns the PAINT half only.
#[cfg(all(target_arch = "aarch64", feature = "orinrender"))]
fn orin_render_service(_: usize) {
    // `render`/`width`/`height`/`clear_screen` are trait methods on `GneissPal`, not inherent ones.
    use unaos_kernel::pal::GneissPal;
    use unaos_kernel::video::wm;

    let front_fb = *unaos_kernel::video::WRITER.lock();
    let info = front_fb.info();
    let (pw, ph) = (info.width, info.height);
    let mut screen = unaos_kernel::video::Screen::new(front_fb);
    // STACKSEED — THE BACK BUFFER IS SEEDED THE DESKTOP COLOUR BEFORE ANYTHING CAN PRESENT IT.
    // `Screen::new` allocates its back store `vec![0u8; len]` and arms FULL-PANEL damage, so the
    // first `pal.render` below would publish a whole panel of black that nothing ever painted. Until
    // a1cf4900 the mint arm's `clear_screen` was seeding it by accident — on a routed board that arm
    // never fires, so its deletion was right and this is the seed's proper home: once, before the
    // loop. It is the same fill `screen::adopt_desktop_bg` would have `Screen::new` perform, done on
    // THIS screen only rather than through that latch, because the latch is global and this board
    // has a second reader: `video::witness::run` (the shell's `tste` leg `video.present`, compiled
    // unconditionally) builds a `Screen` over a HEAP buffer and asserts its baseline flush left the
    // front all-zero — the same reason the Pi's desktop path (`desktop_firmware` step 1b) declines to
    // arm it on aarch64. A cached-RAM fill, never a panel read-back; `mark_full` re-arms the damage
    // `Screen::new` already set, so no extra present. The flush's WC-I occluder walk keeps the fill
    // off every `wm` window's box, so the routed console window survives the first present, and the
    // colour is the one `wm::erase` already paints into vacated boxes on this arch.
    screen.fill_screen(wm::DESKTOP_BG);
    let mut pal = unaos_kernel::pal::TargetPal::new(&mut screen);
    // DESKSCENE — THE BACKDROP HAND-OFF, the Pi's SHELLWIN-PI fold on this board's terms. The Pi
    // retires the legacy tenants in the SAME statement that claims the backdrop, after
    // `open_shell_window` returned a window; here the cascade ran on the boot core BEFORE this task
    // was spawned (`tegra_desk_cascade` is ahead of `tegra_render_arm` on the terminus line), so
    // "after the cascade, with the console in a window" is task start, and the claim is the seed
    // above. `retire_desktop_chrome` (video/mod.rs tail) is the ONE writer of
    // `desktop_scene_owns_backdrop()`, and until this line nothing on the Orin ever set it — which is
    // why render3b showed the strip (`[pstrip] … reserved=104`, 29 presents of it): `ui_status::draw`,
    // `chrome_h` and `tick`'s present all read the latch and all took the legacy arm. After it
    // `draw` is a no-op, `chrome_h` shrinks to the dock's floor (`bottom_reserved=104->64` on the
    // bench panel, the `[realdesk]` witness), and `tick` never asks for a present again. The
    // sampler and the `loads()` envelope are untouched — `pulsewin` reads them (ui_status.rs:1285).
    // Declined, named, on any board where the scene is not up: the instrument stays where the
    // shell still owns the glass.
    let scene = orin_desk_scene_up();
    if scene {
        unaos_kernel::video::retire_desktop_chrome(pw, ph);
    } else {
        serial_println!("[render] strip=kept reason=no-scene cascade={} bar={} routed={} (the strip retires only on the cascaded scene — bar enabled AND console routed; here the shell still owns the backdrop, the Pi's rule)", cfg!(feature = "deskcascade") as u8, unaos_kernel::video::menubar::enabled() as u8, unaos_kernel::video::fbcon::console_is_routed() as u8);
    }

    // PAINTPULSE — no shell window is minted on this board any more (both arms below decline), so
    // there is no heap store to keep alive and no row id to learn; `shell_id` stays `WIN_NONE` and the
    // census prints it as `win=0`, which is the truth rather than a row nothing paints.
    let shell_id = wm::WIN_NONE;
    // One decline is final. The arms below name their reason on the wire; repeating it every pass
    // would be a serial flood.
    let mut shell_declined = false;
    let mut passes: u64 = 0;
    let mut presents: u64 = 0;
    // The census cadence rides CNTPCT (free-running, EL-independent — the JD3 timerless mechanism;
    // this post-drop EL1 core has no timer IRQ), the same shape as `jd2_console_pump`'s sweep.
    // A PASS COUNT is not a rate limit on a busy-poll loop: `passes % 20000` printed one line per
    // ~4 ms and was 82.2% of the post-terminus capture. ~1 s of wall time per line; seeded one
    // period in the past so the first pass still prints immediately.
    let census_ticks: u64 = {
        let f = unaos_kernel::arch::timer::cntfrq();
        if f == 0 { 62_500_000 } else { f }
    };
    let mut last_census = unaos_kernel::arch::timer::cntpct().wrapping_sub(census_ticks);

    loop {
        passes += 1;
        let mut dirty = false;

        // THE DECLINE, once. Still guarded on `armed()` rather than on having called `arm()` above,
        // because the guard is what `open_shell_window` itself reads and a rung that checks a different
        // fact than the one that gates it is the defect class this branch keeps paying for.
        if shell_id == wm::WIN_NONE
            && !shell_declined
            && unaos_kernel::video::desktop_firmware::armed()
        {
            // FLIGHT-CORRECTED 2026-09-01 (render1 boot, `win=3 att=0 dout=0 dkpx=0`). The first
            // flight minted the window and it was an EMPTY RECTANGLE for 71.5M passes. The reason is
            // not a missing paint — it is that ON THIS BOARD THE WINDOW IS REDUNDANT. `orinconwin`
            // already routes the live console into its own `wm` row (`win=2 … route=true`), so the
            // Orin's shell is ALREADY in a window. The Pi needs `open_shell_window` because the Pi
            // has no `orinconwin`; porting the mint here minted a second, contentless row above the
            // real one. Ask the same fact `orinconwin` sets, not a `cfg!()` proxy for it: an image
            // can carry the feature and still have the route decline at its ordering rule.
            if unaos_kernel::video::fbcon::console_is_routed() {
                shell_declined = true;
                serial_println!("[render] DECLINE reason=console-already-windowed (fbcon::console_is_routed()=true — orinconwin owns the live console in its own wm row, so a shell window here is a second contentless row stacked above the real one; the render PASS below is what this rung contributes on a routed board)");
            } else {
                // PAINTPULSE — the knob-solo arm used to mint here, and the window it minted was EMPTY
                // BY CONSTRUCTION: `open_shell_window`'s surface came back as `_surf_fb` and was
                // dropped on the floor, nothing ever drew into the store, and the row composited a
                // `DESKTOP_BG` fill for the life of the boot (`att=0 comp>0`). The Pi's painter is
                // seven lines, and every symbol in it compiles here — but its window is LIVE only
                // because the Pi's render task also drains `EVENT_QUEUE` into that console. On this
                // board `jd2_console_pump` owns the drain and its own `Console`, and this task's
                // contract (see its doc) forbids a second drainer; a port of the paint alone would
                // mint one frame of a prompt no keystroke can reach. That is a picture of a shell,
                // not a shell, and a worse lie than the empty box. So: no painter, no mint, said so.
                shell_declined = true;
                serial_println!(
                    "[render] DECLINE reason=no-painter panel={}x{} (fbcon::console_is_routed()=false — the shell on this image is jd2_console_pump's console on the panel; this task owns no drainer for a windowed shell, so it mints no window it cannot paint; the strip pass below is what this rung contributes)",
                    pw, ph
                );
            }
        }

        // DESKSCENE — the SAMPLER, then the pulse WINDOW, the Pi's order (main.rs SHELLWIN-PI pass).
        // `tick` is the one sampler on this machine: it publishes the per-core envelope at ~1 Hz and
        // returns whether the PANEL band changed — which, once `retire_desktop_chrome` ran above, is
        // `false` forever (ui_status.rs:1285 masks it; `draw` is already a no-op). `pulsewin::service`
        // is a second VIEW of the numbers `tick` just published: it OPENS the armed window on the
        // first pass `loads()` reports a live instrument (that is THIS pass — `tick`'s arming pass
        // sets `st.armed`, so `loads()` answers `ncpu` before `service` asks), and thereafter repaints
        // only when the frame signature moves. It presents through its own `wm` row, not through
        // `pal`, and returns `()` — it neither reads nor sets `dirty`.
        dirty |= unaos_kernel::ui_status::tick(&mut pal); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::pulsewin::service(); #[cfg(all(feature = "login", feature = "desktop_firmware"))] unaos_kernel::video::dialog::service(); /* ELESSAR (SR10297): the Orin's dialogs, as the Pi's */ #[cfg(feature = "desktop_firmware")] unaos_kernel::video::quarry::service(); #[cfg(feature = "desktop_firmware")] unaos_kernel::video::wm::scroll_service(); console_launch_drain("orin_render_service"); #[cfg(feature = "desktop_firmware")] unaos_kernel::procslot::tenant_gone_drain(); /* VUGF2 C1: the dead tenants' dialogs leave on the render pass every desktop_firmware build runs (dialog.rs gone_service) */ #[cfg(feature = "holocron")] unaos_kernel::video::prtscr::service(); // APPPIN (R49) — the DOCK'S CONSOLE launch drains here (`dock::console_launch_service`, arch-neutral: raise-if-live, else `fbcon::panel_console_window_open`, retrying a transient decline and naming the count when it gives up — render13's `route=declined` had no reason line, so a decline now costs 32 quiet passes before it is reported). The SHELL's launch is NOT drained here: the console pump owns the shell instance and drains it on its own pass (the APPPIN block at this file's tail). The retired `orin_shell_reopen_drain` (SO10's re-mint, and one of SR6's two board-named drains) is deleted, not cfg'd off. ⚠ FOLDED onto this line, never added below it — panic `Location`s. // PULSEWIN — the Pi's fold, restored (DESKSCENE): same cadence, same envelope, never a second sample. QUARRY-ORIN (A8) — and the file manager's latch drains beside it. `quarry::service()` is `reap_jobs()` + one `AcqRel` swap on a quiet pass, so this costs a relaxed load per pass and nothing else; when the latch IS set it calls `open()`, which reads directories — legal HERE and not in the click router (the reason `dock::press_at` latches instead of opening). The Pi drains it from ONE place, `arch/aarch64/syscall.rs`'s strip-press arm, which this board also compiles (`desktop_firmware`, and render6-boot2's `[dock] press … raised=true` proves that arm runs here) — but that arm fires only on a dock press, so `open()`'s own `reason=panel-busy` re-latch and `tegra_quarry_seat`'s would both sit unread until an operator happened to click the strip. This is the pass-driven drain that closes them. ⚠ FOLDED onto this line rather than added below it, for the reason PULSEWIN names. PIRENDERSCROLL (LEDGER SR181, BP-video-38): `wm::scroll_service` (the thumb drag, the bar's hide) is called HERE, once per Orin render pass right after `quarry::service`, the Orin's ONE caller; `quarry::service` no longer runs it on aarch64.

        // AT MOST ONE PRESENT PER PASS, and only when something changed. The Pi service measured a
        // 96-100% core peg before it took this rule; on this board the cost lands on cpu 0, which is
        // also the only core that can dispatch `jd2_console_pump`.
        //
        // WHAT "CHANGED" MEANS ON THE CASCADED SCENE (DESKSCENE): this pass's own product is the
        // BACKDROP — the `DESKTOP_BG` seed above, presented once so the `Screen`'s full-panel damage
        // reaches glass through the occluder walk (the console row, the bar's and the dock's rows are
        // withheld) — and nothing else: the strip no longer paints, and the pulse window is `wm`'s to
        // present. So pass 1 presents by construction (it also carries the `[u7stk]` gauge below, and
        // it is now the pass that OPENED the window — the deepest chain this task has), and after it
        // `tick` is the only source of `dirty`, which on the cascaded scene is never. An un-cascaded
        // board is unchanged: `tick`'s arming pass returns dirty on pass 1 anyway.
        dirty |= passes == 1 || unaos_kernel::video::screen::present_owed(); // CURSORBG — the THIRD source of `dirty`, and the one the two above cannot cover: a present another task OWES this layer. `Screen::flush` is the only consumer in this subsystem of both deferred queues (`present_background` drains `PRESENT_RECTS` and swaps `FULL_PRESENT`) and the only caller of `wm::service_damage`, so a request enqueued by `wm::drain_deferred`, `crystal`/`winmenu::repaint_vacated`, `cursor::repair` or `strip::restore_vacated` reaches the glass only through a pass this predicate lets run. Without it this task's `dirty` is `passes == 1` plus `ui_status::tick`, and on the cascaded scene `tick` is masked out forever (ui_status.rs:1285) — render11 measured the consequence, `[render] census passes=13998251 presents=1`. A peek, never a drain (see `screen::present_owed`), so the pass that follows still finds the queue to publish; and it is a pure function of two already-live statics, so an image whose queues nobody fills presents exactly as often as it did before. ⚠ FOLDED onto this line, never added below it — panic `Location`s.
        if dirty {
            pal.render();
            presents += 1;
            // STACKSEED — the ONE real stack reading this task gets. `stk_probe` reads the CURRENT
            // task's bounds and its poison high-water, so calling it here yields orin-render's own
            // numbers, and it is placed AFTER the first present because the present (flush + the
            // WC-I occluder walk) is this pass's deepest call chain — a probe before it would read a
            // shallower stack. Passes 1 and 2: `ui_status::tick`'s arming call always returns dirty
            // ("first frame must paint the bars"), so pass 1 is the first present by construction;
            // pass 2 is kept as the second sample (it was the pulse window's `wm::create_at` pass
            // before PAINTPULSE was retired; now it is the first pass after the shell mint has
            // settled, so it bounds the steady-state present — DESKSCENE: on the cascaded scene the
            // window opens on pass 1 again and pass 2 is never dirty, so only the pass-1 line prints,
            // and it is the reading that includes the open). Two lines are what the
            // wire's lossy polled UART can be asked to carry (REVIEW finding, orin 13). Every other
            // `[u7stk]` site in the tree sits in `u7_launcher`, below the `-> !` terminus this board
            // never returns from, so without this line the jetson image has NO stack gauge at all.
            // ⚠ The reading SATURATES: `hw=len headroom=0` is a lower bound, never a depth. Witness-
            // gated as the probe itself is; knob-off the image is unchanged.
            #[cfg(feature = "witness")]
            if passes == 1 || passes == 2 {
                unaos_kernel::arch::sched::stk_probe(if passes == 1 { "orin-render:pass1" } else { "orin-render:pass2" });
            }
        }

        // Rate-limited liveness. This task is a SINGLETON ROLE and this tree has no re-home path —
        // §5.2: `steal_ok` is false for every explicitly-pinned task, so if this dies nothing inherits
        // the paint. Pi boot 11 printed `verdict=LIVE` one line after the exception that killed cpu 3,
        // so the counter is printed rather than a bare "alive".
        if unaos_kernel::arch::timer::cntpct().wrapping_sub(last_census) >= census_ticks {
            last_census = unaos_kernel::arch::timer::cntpct();
            serial_println!(
                "[render] census passes={} presents={} win={} declined={} strip={} pulsewin={} -> RENDER-LIVE",
                passes, presents, shell_id, shell_declined as u8,
                if unaos_kernel::video::desktop_scene_owns_backdrop() { "retired" } else { "live" },
                unaos_kernel::video::pulsewin::win()
            );
        }

        // Cooperative yield — never `sleep_ticks`. See this function's doc.
        unaos_kernel::arch::sched::yield_now();
    }
}

// =================================================================================================
// DESKCASCADE (tail block) — the NORMAL desktop on the Orin behind ONE knob, and §5.2's measurement.
// =================================================================================================
//
// Peter, 2026-09-05: the Orin gets the desktop the Pi has — `desktop_firmware::activate()`'s cascade
// (desktop-clear, the console in its own window, menu bar + crystal, the pulse-window latch, quarry
// when armed) — behind one knob, DEFAULT OFF, flown once. `UNAOS_DESKCASCADE=1` is that knob.
//
// WHAT THIS IS NOT. It is not a second seam re-deriving `activate`'s steps: `tegra_desk_arm`
// (DESKSEAM) already evaluates every floor and calls the same function behind two consts, and
// `orinconwin`/`orinfurn` took its steps 2-3 and 4 apart. This block calls the WHOLE function, once,
// and its only floors are the three `activate` itself cannot check on this board (DESKSEAM's reasons,
// restated in one line each): the panel exists, the stage is reserved, the window table is empty.
//
// THE STOP-LINE. `TEGRADESK_CASCADE_OK` now reads `cfg!(feature = "deskcascade")` — `false` on every
// image without the knob, so `tegra_desk_arm`'s `stop-line-5.2` refusal is unchanged there; on this
// image the const and this seam agree. Nothing about §5.2's ARGUMENT is answered by that flip. What
// answers it is the measurement below, which is the reason the stop-line gave for existing.
//
// THE MEASUREMENT (§5.2, asked for since 2026-08-22). `sched::stk_probe` is a no-op here: the
// terminus runs on the BOOT CORE before `run_capstone_boot_core` drives the queue, `SCHED[0].current`
// is null, and the probe returns before its first print (ORIN-STKDEPTH block above, which took the
// depth half of the number and stated why the headroom half was unobtainable). And the stack the
// terminus ran on was the FIRMWARE'S (until STACKGUARDPAGE, SR10306: now `stackguard::BOOT_STACK`, 512 KiB with a guard
// page): `crates/bootloader` calls the kernel entry as an ordinary
// function on the UEFI stack, the JM6 drop copies SP into `SP_EL1`, and nothing in this link names
// its base or its size — there is no `__stack_top` in the jetson image and the `MemoryRegion` that
// described the firmware's allocation is consumed by `memory::init`. So there are NO bounds to hand
// a bounded probe, and the instruction to "use the boot stack's known constants" has no constant to
// use on this board (they exist for the Pi's `pi-baremetal.ld` link and for secondary cores' 64 KiB
// stacks, neither of which is this stack).
//
// So the bounds are MADE, not found: `tegra_cascade_stk_pre` reads SP in this function's own frame
// and paints the `CASCADE_STK_WINDOW` bytes BELOW it with `sched::STACK_POISON`; `activate()` then
// runs with every frame it pushes landing inside that window; `tegra_cascade_stk_post` scans the
// window from its low end for the first non-poison byte, exactly as `stk_probe` scans a task stack.
// The result is the cascade's HIGH-WATER on this board, in bytes below this frame — the number the
// stop-line asks for — printed in `stk_probe`'s own `[u7stk]` shape by `sched::stk_probe_bounds`,
// with `task=0:boot-core` where a task's `id:name` would be. Two things to read it by:
//   * it SATURATES like every `[u7stk]`: `hw=len headroom=0` means "at least the window", never
//     "the window", and the honest follow-up is a wider window on the next flight;
//   * the PRE line is not `hw=0`: the probe and its `serial_println!` run inside the freshly-painted
//     window, so the pre reading is the instrument's own frame depth, and the post reading is
//     `max(cascade, instrument)`. The cascade's number is the POST line; the PRE line is its floor
//     and the proof the paint happened.
//
// WHY WRITING BELOW SP IS SOUND HERE, stated so it can be refuted rather than trusted. AAPCS64 has
// no red zone: nothing the compiler emits lives below SP, so the window holds no live data of this
// kernel's. The region is `stackguard::BOOT_STACK` continuing downward. (Before SR10306 it was the firmware's stack, and the UEFI
// specification (§2.3.6, AArch64 platforms) requires the stack handed to an application to be at
// least 128 KiB; this kernel has consumed the bootloader's frames plus `kernel_main ->
// tegra_early_stop -> here` of it, a few KiB (ORIN-STKDEPTH's own estimate). 32 KiB below SP is
// therefore inside the allocation by a wide margin; 512 KiB now) and is memory the cascade's own frames would write
// anyway — the paint touches nothing the stack would not. After `ExitBootServices` no firmware code
// runs on this stack, and EL1 IRQs (the "preemption frame on an already-deep pass" §5.2 names) push
// onto this same continuous stack, so they land in the window and are COUNTED, which is the point.
//
// AN OVERFLOW ON THIS STACK HAS NO `[redzone]` LINE. The redzone absorber and SPIN-6 belong to
// `sched`'s task slabs; this stack has neither. The shapes to score are: `hw=32768 headroom=0` on
// the post line (the window saturated — deeper than 32 KiB, bound unknown); or `arming cascade`
// printed and no `post-cascade` line at all (the cascade wedged or faulted below the window — a
// synchronous exception panic if the descent hits an unmapped page, silence if it hit mapped memory
// that mattered). Both are findings; neither is a number.
//
// LINE-NEUTRAL: this block is appended at the file's tail, every item in it is `#[cfg]`-erased
// without `deskcascade`, and the two call sites outside it are appends to existing lines — the
// terminus statement and the `TEGRADESK_CASCADE_OK` line — so the knob-off image is untouched.

#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static DESKCASCADE_ENTERED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// The poison window below this frame's SP, in bytes: twice the 16 KiB the Pi overflowed, so a
/// cascade that merely does not fit 16 KiB reads as a number rather than as saturation.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade", feature = "witness"))]
const CASCADE_STK_WINDOW: usize = 32 * 1024;

/// Paint the window below the CALLER's SP and take the pre reading. `#[inline(always)]` so the SP
/// read is `tegra_desk_cascade`'s own frame — the frame `activate()` is called from — and not one
/// leaf lower. Returns the window's low address for the post reading.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade", feature = "witness"))]
#[inline(always)]
fn tegra_cascade_stk_pre() -> u64 {
    let sp: u64;
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    let low = sp - CASCADE_STK_WINDOW as u64;
    // SAFETY: AAPCS64 has no red zone, so nothing lives below SP; the bytes are inside the firmware
    // stack allocation (>= 128 KiB by UEFI §2.3.6, of which a few KiB are consumed above this frame)
    // and are exactly the bytes the cascade's own frames are about to write. SP is 16-byte aligned,
    // the window is a whole number of words, so the word scan in `stk_probe_bounds` stays aligned.
    unsafe {
        core::ptr::write_bytes(
            low as *mut u8,
            unaos_kernel::arch::sched::STACK_POISON,
            CASCADE_STK_WINDOW,
        );
    }
    unaos_kernel::arch::sched::stk_probe_bounds(
        "boot-core:pre-cascade",
        "boot-core",
        low,
        CASCADE_STK_WINDOW as u64,
    );
    low
}

/// The post reading: the cascade's high-water in the window painted by [`tegra_cascade_stk_pre`].
#[cfg(all(target_arch = "aarch64", feature = "deskcascade", feature = "witness"))]
fn tegra_cascade_stk_post(low: u64) {
    unaos_kernel::arch::sched::stk_probe_bounds(
        "boot-core:post-cascade",
        "boot-core",
        low,
        CASCADE_STK_WINDOW as u64,
    );
}

/// **DESKCASCADE — the whole desktop cascade, once, on the tegra terminus.**
///
/// Returns `true` iff `desktop_firmware::activate()` ran and the menu bar READS enabled afterwards —
/// the bar is the one step of the cascade that has no decline arm, so it is the readback that says
/// the cascade went through. Every refusal names itself on the wire; a silent `false` must never be
/// indistinguishable from "the seam was never called" (the `orinfurn` lesson).
///
/// Preconditions `activate` has on this board, and who supplies them: a live panel in `WRITER`
/// (JD1's `simple-framebuffer` handoff — checked here, `activate` would only DECLINE `no-panel`); a
/// reserved stage (`wm::reserve_stage`, which the tegra path never calls on a normal boot — supplied
/// here, `activate` does not check it); an EMPTY window table (its step 1b clears the whole panel
/// through the FRONT buffer on that argument — checked here, `activate` does not); and
/// `ACTIVATED` unset (its own one-shot latch — a `tegradesk` + `orinclick` image runs the DESKSEAM
/// seam first and this call reads `SKIP reason=already-active`; the verdict below is a READBACK so
/// it stays true). Its return value is `fbcon::console_is_routed()` under `livecon` and `false`
/// otherwise, so `activate=false` is NOT a decline and is printed as a value, never as a verdict.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn tegra_desk_cascade() -> bool {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::{desktop_firmware, fbcon, menubar, wm};

    if DESKCASCADE_ENTERED.swap(true, Ordering::AcqRel) {
        serial_println!("[deskcascade] REFUSE reason=already-armed (the seam is one-shot; activate's own latch would SKIP a second pass anyway)");
        return false;
    }

    // FLOOR 1 — THE PANEL, live off the surface the compositor composites onto. Copy the info out
    // and drop `WRITER` before any `wm` call (ORIN-WM1's WRITER/TABLE acquisition order).
    let info = {
        let fb = *unaos_kernel::video::WRITER.lock();
        if !fb.is_ready() {
            serial_println!("[deskcascade] REFUSE reason=no-panel (headless boot — JD1 seeded no scanout; the cascade's every step is a function of panel geometry)");
            return false;
        }
        fb.info()
    };
    let (pw, ph) = (info.width, info.height);

    // FLOOR 2 — THE STAGE (§3.3): grow-only and idempotent beside the sibling seams' identical calls;
    // without it every composite the cascade drives would grow the stage under `SYS_WIN_PRESENT`'s
    // IRQ mask (the F1-F5 shape).
    let staged = wm::reserve_stage(&info);
    if staged == 0 {
        serial_println!("[deskcascade] REFUSE reason=stage-unreserved panel={}x{} stage=0 (wm::reserve_stage got nothing for entry 0)", pw, ph);
        return false;
    }

    // FLOOR 3 — THE TABLE MUST BE EMPTY: `activate`'s desktop-clear writes the whole panel through
    // the front buffer on the argument that no compositor-owned pixel exists yet. `orindesk`'s row,
    // `orinconwin`'s console window and `orintenant`'s windows all make that false, and each of those
    // knobs is a PART of what this one does — combining them is a misconfiguration, refused here.
    let live = wm::count();
    if live != 0 {
        serial_println!("[deskcascade] REFUSE reason=table-not-empty live={} panel={}x{} (drop UNAOS_ORINDESK/ORINCONWIN/ORINTENANT — the cascade opens its own console window and clears the panel first)", live, pw, ph);
        return false;
    }

    unaos_kernel::bootlog_println!(
        "[deskcascade] arming cascade panel={}x{}x{} stage={} table={} route={} conwin={} furn={} render={} witness={} (desktop_firmware::activate on the boot core, §5.2 CROSSED by this knob alone; the u7stk-tagged boot-core:pre/post-cascade pair around it is the stack number the stop-line asked for — A38: named, not reproduced)",
        pw, ph, info.bytes_per_pixel, staged, live,
        if fbcon::console_is_routed() { "ROUTED" } else { "UNROUTED" },
        cfg!(feature = "orinconwin") as u8,
        cfg!(feature = "orinfurn") as u8,
        cfg!(feature = "orinrender") as u8,
        cfg!(feature = "witness") as u8
    );

    #[cfg(feature = "witness")]
    let window_low = tegra_cascade_stk_pre();
    let activated = desktop_firmware::activate(); #[cfg(feature = "login")] unaos_kernel::fs::users::screen_open_at_ignition(menubar::enabled(), activated); // SO43 — THE LOGIN SCREEN NEVER OPENED AT BOOT, AND THIS IS THE ONE SEAM ON THIS BOARD THAT COULD HAVE OPENED IT. LOGIN M3 wrote the gate `if activated`, and `activated` is `desktop_firmware::activate()`'s return, which is `fbcon::console_is_routed()` — a fact about where the CONSOLE's glyphs land, not about whether a desktop came up. Five render14 flights printed `[deskcascade] -> CASCADED windows=2 bar=1 owns_pixels=1 route=ROUTED activate=false`: the desktop up, the bar on, and the gate saying no. THE PREDICATE IS NOW THE DESKTOP EXISTING — `menubar::enabled()`, READ BACK off the bar `activate` has just claimed at its step 4 (the same discipline `activate` applies to `console_is_routed`, and the same value this function reads three lines below into `bar`, whose `!bar` arm REFUSES the cascade as `activate-declined`). `activated` is still handed to the seam and still printed there, so a capture says which of the two facts decided; see `fs::users::screen_open_at_ignition` for why both are arguments. AND THIS IS THE ONLY LIVE SITE ON A JETSON IMAGE: main.rs:6380 is inside `x86_render_service` (`#[cfg(target_arch = "x86_64")]`, main.rs:6362) and its aarch64 twin main.rs:5342 is inside `render_service` (`#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]`, main.rs:5312) whose gate is UNSATISFIABLE here — `baremetal = ["pi", "aarch64_el0"]` (Cargo.toml:236) and `pi` + `tegra` is a hard `compile_error!` (`arch/aarch64/serial.rs:23`) — so neither is compiled, let alone run; the wire proves it too, the Shell row on this board is minted `by=console-pump` and no `[shellwin-pi]` line exists in either render14 capture. main.rs:7944 is the same defect in `tegra_desk_arm` (`tegradesk`) and is left untouched by this brief's file list — its stop-lines refuse before the line, and the exact one-word change is in the report. ⚠ LINE-NEUTRAL fold, CODE BEFORE COMMENT (LEDGER P7).
    #[cfg(feature = "witness")]
    tegra_cascade_stk_post(window_low);

    let routed = fbcon::console_is_routed();
    let windows = wm::count();
    let bar = menubar::enabled();
    if !bar {
        serial_println!(
            "[deskcascade] REFUSE reason=activate-declined windows={} activate={} route={} bar=0 (the bar is the cascade's one unconditional step and it reads disabled — activate's own pidesk-tagged lines above name the decline — A38: named, not reproduced)",
            windows, activated, if routed { "ROUTED" } else { "UNROUTED" }
        );
        return false;
    }
    unaos_kernel::bootlog_println!(
        "[deskcascade] -> CASCADED windows={} bar=1 owns_pixels={} route={} activate={} (the console is windowed when route=ROUTED; the render pass ahead presents the scene and mints the shell window on its first pass)",
        windows,
        menubar::owns_pixels() as u8,
        if routed { "ROUTED" } else { "UNROUTED" },
        activated
    );
    tegra_quarry_seat(); true // QUARRY-ORIN (A8) — the cascade's READBACK of its own last step: `activate()` opened Quarry above (step 6, `#[cfg(feature = "quarry")]`), and this says whether it is on the glass, re-latching `request_open()` when it is not so the render pass reopens it with no operator action. ⚠ FOLDED onto the existing `true`, never added below it: `main.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof and panic `Location` records embed line numbers — PARITY.md §5.3. Helper at the file tail (a pure append, which renumbers nothing).
}

// =================================================================================================
// REALDESK-SHELLWIN (tail block) — A19: the shell's own window on the cascaded scene.
// =================================================================================================
//
// THE FINDING (orin-ledger A19, render4 SCREEN0.PNG): four lines of `jd2_console_pump`'s console —
// banner, JD2 line, prompt — at the panel's top-left under the menu bar, x 12..495, y 46..89 (four
// 8-px glyph rows on a 12-px pitch; `Console::top_y` = `top_chrome_h` 34 + margin 12 = 46). Ruled a
// pre-cascade residue the desktop-clear missed; it is not. The wire's order is
// `[deskcascade] -> CASCADED` (render4-boot1.log:479) → `JD2 — EL1 console pump live` (:497) →
// `JD4 — console OWNS the panel` (:591): the pump is spawned pre-terminus (main.rs, `spawn` in the
// JB2b attach block) but first DISPATCHED by `run_capstone_boot_core`, which the terminus line runs
// AFTER `tegra_desk_cascade`; its phase 2 then starts ~8 s later, builds a `Screen` over the PANEL
// (`*WRITER.lock()`), and `Console::draw` (console.rs:243) clears that back buffer to `Console::BG`
// (console.rs:162, 0x2D2B55 == `wm::DESKTOP_BG`, wm.rs:2400 — screen.rs:847 names the coincidence)
// and draws text; `Screen::flush` walks `wm::occluders` (screen.rs:1583) so every window, the bar
// and the dock survive — which is exactly why only the TEXT showed (controls 0% non-bg). Every
// keystroke repaints it (`handle_key` → `draw_input_line`). `desktop_firmware::activate`'s
// desktop-clear (log:417) and `orin_render_service`'s seeded pass-1 present (log:522) both ran
// BEFORE the paint; neither could have cleared it. The fbcon route (`fbcon::console_is_routed`)
// covers the boot-log MIRROR only (`FbCon::draw_fb` hands back the window surface); the shell
// `Console` is a separate painter with no route at all. Case (b) of the A19 brief.
//
// THE FIX: on the cascaded scene the shell paints its OWN `wm` row — the Pi's SHELLWIN-PI shape
// (main.rs `open_shell_window` + `Screen::direct` + `present_outcome_owned`), minted from the task
// that owns the drain, which is the painter `orin_render_service`'s `no-painter` DECLINE arm says it
// does not have. The panel `Screen` is seeded `DESKTOP_BG` so its first (full-damage) flush repaints
// the backdrop the colour it already wears, through the occluder walk: `[realdesk] band-cleared`.
// Not cascaded → `None`, and the shell keeps the panel verbatim (the Pi's rule: the shell stays
// wherever the scene is not up). Every symbol is existing `pub` API; `video/` is untouched.
//
// PLACEMENT: half-panel wide, 2/5 of the work area tall, centred +40/+40 — the classic cascade over
// the centred boot-log console window (bench: (307,158) 1305x780), clear of the pulse window
// (bench: (10,914) 1290x212) and of the top-left band the render5 scorer reads (x 0..700, y 34..120
// must be 0% non-bg — `docs/dev/evidence/orin14/A19-BAND.md`).
//
// ⚠ The `target_arch` term is forced (E0425 on the x86 check leg otherwise — see `tegra_conwin_live`).
// Knob-off (`tegra` without `deskcascade`) every helper is an `#[inline(always)]` no-op twin, so the
// pump's phase 2 folds back to the pre-A19 statements byte for byte.

/// REALDESK-SHELLWIN — the jd2 pump's stack on the cascade knob: `wm::create_at` and
/// `present_outcome_owned` composite from this task, and orin-render measured `hw=23232` on that
/// chain (render4 `[u7stk] orin-render:pass1`), which does not fit the blanket 16 KiB.
/// `[u7stk] jd2-console:shell-present` is this number's measurement.
///
/// SR10335: 64 KiB, with or without the knob. By direct calls the pump reaches 37,184 B: a click on the login form that unlocks
/// the volume (argon2), 48 B above the floor in 48 KiB, and the reading is a lower bound.
#[cfg(all(target_arch = "aarch64", feature = "tegra"))]
const TEGRA_JD2_STACK_SIZE: usize = 64 * 1024;

/// REALDESK-SHELLWIN — the shell window: its surface store (the `wm` row holds a raw pointer into it,
/// so it lives for the pump's life — the pump never returns), the single-buffer `Screen` over it, and
/// the row id the presents are fenced on.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
struct ShellWin {
    _store: alloc::vec::Vec<u8>,
    screen: Option<&'static mut unaos_kernel::video::Screen>, // APPPIN — the window `Screen` HEADER is leaked at the mint (`Box::leak`; `direct` allocates no buffer, so this is two `FrameBuffer`s, an info and a damage set) and TAKEN by `shellwin_pal` into a `'static` pal that borrows nothing of this struct; on a quit the pal is dropped and the store below is freed with the struct, and the header stays leaked, unreachable. The price of a quit is that header; the alternative is a raw-pointer reclaim, which is worse.
    id: unaos_kernel::video::wm::WinId,
}

/// REALDESK-SHELLWIN — mint the shell's `wm` row on the cascaded scene and seed the panel `Screen`.
///
/// `Some` only when the bar is enabled AND the console is routed — the cascade's own CASCADED
/// readback, read at runtime (an image can carry the knob and still have `activate` decline). Every
/// decline is named on the wire; a decline AFTER the seed still leaves the band clear (the shell's
/// `Console::draw` clears to the same colour anyway) and the shell on the panel as before.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_window_open(pw: usize, ph: usize) -> Option<ShellWin> {
    use unaos_kernel::video::{fbcon, menubar, wm, FrameBuffer, Screen};
    // APPPIN — `(pw, ph)` come from the caller: the boot mint reads them off the panel `Screen`, a relaunch off the pump's `pal` (which holds that `Screen` borrowed for the pump's life).
    let bar = menubar::enabled();
    let routed = fbcon::console_is_routed();
    if !(bar && routed) {
        serial_println!(
            "[realdesk] shell=panel reason=no-scene bar={} routed={} panel={}x{} (the shell keeps the backdrop wherever the cascaded scene is not up — the Pi's rule; no window, no seed, the pre-A19 path verbatim)",
            bar as u8, routed as u8, pw, ph
        );
        return None;
    }
    // THE BAND CLEAR. `Screen::new` zero-filled this back buffer and armed full-panel damage; left
    // alone, the pump's first `pal.render` would publish a panel of black (the console no longer
    // paints into it). `DESKTOP_BG` is the colour the scene already wears, and the flush walks the
    // occluders, so no window, bar or dock pixel is touched — the backdrop is repainted clean once.
    // APPPIN — the band clear that stood here now belongs to the BOOT call site (`jd2` phase 2): it is the scene's first paint, and a tile RELAUNCH of the shell app must not repaint the panel.
    let wtop = unaos_kernel::ui_status::top_chrome_h(pw, ph);
    let workh = ph.saturating_sub(wtop);
    let cw = (pw / 2).clamp(320, pw.max(320));
    let ch = (workh * 2 / 5).clamp(200, workh.max(200));
    let stride = cw * 4;
    let len = ch.checked_mul(stride)?;
    let mut store: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    if store.try_reserve_exact(len).is_err() {
        serial_println!(
            "[realdesk] shell=panel reason=alloc len={} (the window is allowed not to exist — GR26's rule; the seed above still clears the band and the shell paints the panel as before)",
            len
        );
        return None;
    }
    store.resize(len, 0);
    let mut fb = FrameBuffer::new();
    // `Bgr` + 4 bytes, the console window's own shape: the little-endian `0x00RRGGBB` word
    // `wm::draw_window` reads — a statement about the surface, not the panel's pixel format.
    fb.init(
        store.as_mut_ptr() as usize,
        len,
        unaos_boot_info::FrameBufferInfo {
            width: cw,
            height: ch,
            stride: cw,
            bytes_per_pixel: 4,
            pixel_format: unaos_boot_info::PixelFormat::Bgr,
        },
    );
    fb.fill_screen(wm::DESKTOP_BG);
    let Some((_scale, ow, oh)) = wm::spawn_geometry(cw, ch) else {
        serial_println!("[realdesk] shell=panel reason=geometry surf={}x{} (wm::spawn_geometry declined)", cw, ch);
        return None;
    };
    // Centred + the classic cascade offset, clamped into the work area.
    let ox = (pw.saturating_sub(ow) / 2 + 40).min(pw.saturating_sub(ow));
    let oy = (wtop + workh.saturating_sub(oh) / 2 + 40).min(wtop + workh.saturating_sub(oh));
    let id = wm::create_at(
        wm::KERNEL_OWNER_DESKTOP,
        fb.base(),
        len,
        cw as u32,
        ch as u32,
        stride as u32,
        b"Shell",
        ox + wm::BORDER(),
        oy + wm::TITLE_H() + wm::BORDER(),
    );
    if id == wm::WIN_NONE {
        serial_println!("[realdesk] shell=panel reason=create_at-declined surf={}x{} at ({},{})", cw, ch, ox, oy);
        return None;
    }
    serial_println!(
        "[realdesk] band-cleared x=0 y={} w={} h={} bg={:06x} shell=win={} surf={}x{} box={}x{} at ({},{}) (A19: the band under the bar was jd2's own banner + prompt painted through the panel Screen AFTER the cascade, not residue; from here the shell draws into its own wm row and the panel Screen is seeded the desktop colour, so its full-damage flush walks the occluders and leaves the backdrop clean)",
        wtop, pw, ph.saturating_sub(wtop), wm::DESKTOP_BG, id, cw, ch, ow, oh, ox, oy
    );
    shellwin_note_mint(id); Some(ShellWin { _store: store, screen: Some(alloc::boxed::Box::leak(alloc::boxed::Box::new(Screen::direct(fb)))), id }) // APPPIN — ⚠ SAME-LINE fold, line-NEUTRAL, CODE FIRST. RECORD THE ROW (`SHELLWIN_ROW`, registered so `wm::close` clears it) and REPORT THE LAUNCH through the dock's accounting — the boot mint and a tile relaunch both come through this function, so both print the same `[dock] launch app=shell by=console-pump … -> LAUNCHED` line. Nothing about the surface is recorded: there is no re-mint over these pixels any more (SO10's recipe cells are deleted); a relaunch allocates a fresh store, and a quit drops this one.
}

/// REALDESK-SHELLWIN — a windowed shell reserves no menu-bar chrome (`Console::top_y`).
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_mark(console: &mut unaos_kernel::console::Console, win: &Option<ShellWin>) {
    if win.is_some() {
        console.mark_in_window();
    }
}

/// REALDESK-SHELLWIN — the row id, read BEFORE the pal borrows the window (`WIN_NONE` without one).
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_id(win: &Option<ShellWin>) -> unaos_kernel::video::wm::WinId {
    win.as_ref().map_or(unaos_kernel::video::wm::WIN_NONE, |w| w.id)
}

/// REALDESK-SHELLWIN — the shell's pal over the window surface; `None` leaves the shell on the panel.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_pal(win: &mut Option<ShellWin>) -> Option<unaos_kernel::pal::TargetPal<'static>> { // APPPIN — `'static`, and TAKES the leaked screen: the pal borrows nothing of `win`, so the pump can drop and re-mint `shellwin` while a pal variable is live. A second call on the same instance answers `None` (its screen is already in the pal).
    win.as_mut().and_then(|w| w.screen.take()).map(unaos_kernel::pal::TargetPal::new)
}

/// REALDESK-SHELLWIN — one-shot: the first shell-window present prints its outcome and the stack gauge.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static SHELLWIN_PRESENTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// REALDESK-SHELLWIN — the pump's present: the panel flush VERBATIM (`pal.render()` — the cursor's
/// damage, and on the first call the seeded full-panel band clear), then, only when the shell
/// repainted, the window's flush and its owner-fenced `wm` present. `present_outcome_owned`, never
/// bare `present`: the Pi's recycled-slot fence (a slot alias with no generation).
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_present(
    spal: &mut Option<unaos_kernel::pal::TargetPal<'_>>,
    _id: unaos_kernel::video::wm::WinId,
    pal: &mut unaos_kernel::pal::TargetPal<'_>,
    shell_dirty: bool,
) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::pal::GneissPal;
    use unaos_kernel::video::wm;
    pal.render();
    if !shell_dirty {
        return;
    }
    let Some(sp) = spal.as_mut() else {
        return;
    };
    sp.render();
    let id = shellwin_row(); if id == wm::WIN_NONE { return; } let outcome = wm::present_outcome_owned(id, wm::KERNEL_OWNER_DESKTOP); // APPPIN — ⚠ SAME-LINE fold, line-NEUTRAL, CODE FIRST. THE ID IS THE ROW CELL, never the pump's captured `shell_id`: `SHELLWIN_ROW` is written by the mint (boot and every tile relaunch) and cleared by `wm::close` through the holder registry, so `WIN_NONE` means the shell app is quit right now — paint the surface (`sp.render()` above) and present nothing; a relaunch writes the fresh row's id and the next present lands on it. Presenting a captured id would aim an owner-fenced blit at whatever `KERNEL_OWNER_DESKTOP` row the table has since re-issued that slot to.
    if !SHELLWIN_PRESENTED.swap(true, Ordering::AcqRel) {
        serial_println!(
            "[realdesk] shell-present win={} outcome={:?} (first owner-fenced present of the shell window from the jd2 pump; every later key repaint presents the same way, pointer frames never do)",
            id, outcome
        );
        #[cfg(feature = "witness")]
        unaos_kernel::arch::sched::stk_probe("jd2-console:shell-present");
    }
}

/// REALDESK-SHELLWIN — the shell's drawing surface: the window pal when there is one, the panel
/// pal otherwise. Shared by both knob states (knob-off `spal` is always `None`, so this is `pal`).
#[cfg(all(target_arch = "aarch64", feature = "tegra"))]
fn shellwin_pick<'r, 'a>(
    spal: &'r mut Option<unaos_kernel::pal::TargetPal<'a>>,
    pal: &'r mut unaos_kernel::pal::TargetPal<'a>,
) -> &'r mut unaos_kernel::pal::TargetPal<'a> {
    match spal.as_mut() {
        Some(p) => p,
        None => pal,
    }
}

// Knob-off twins: `tegra` without `deskcascade` — no-ops, so phase 2 folds to its pre-A19 shape.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
enum ShellWin {}
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn shellwin_window_open(_pw: usize, _ph: usize) -> Option<ShellWin> {
    None
} #[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))] #[inline(always)] fn shellwin_row() -> unaos_kernel::video::wm::WinId { unaos_kernel::video::wm::WIN_NONE } // APPPIN — knob-off twin: no scene, no shell row.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn shellwin_mark(_console: &mut unaos_kernel::console::Console, _win: &Option<ShellWin>) {} #[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))] #[inline(always)] fn shellwin_launch_owed() -> bool { false } // APPPIN — knob-off twin: no dock, no post.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn shellwin_id(_win: &Option<ShellWin>) -> unaos_kernel::video::wm::WinId {
    unaos_kernel::video::wm::WIN_NONE
} #[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))] #[inline(always)] fn shellwin_absent(_spal: &Option<unaos_kernel::pal::TargetPal<'_>>) -> bool { false } // APPPIN — knob-off twin: the shell is the panel, no key is ever dropped.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn shellwin_pal(_win: &mut Option<ShellWin>) -> Option<unaos_kernel::pal::TargetPal<'static>> {
    None
} #[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))] #[inline(always)] fn shellwin_quit_note() {} // APPPIN — knob-off twin (no scene, nothing to quit).
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn shellwin_present(
    _spal: &mut Option<unaos_kernel::pal::TargetPal<'_>>,
    _id: unaos_kernel::video::wm::WinId,
    pal: &mut unaos_kernel::pal::TargetPal<'_>,
    _shell_dirty: bool,
) {
    use unaos_kernel::pal::GneissPal;
    pal.render();
}

// =================================================================================================
// QUARRY-ORIN (tail block) — A8: the file manager on the cascaded desktop.
// =================================================================================================
//
// THE FINDING (Peter, 2026-09-06: *"what about quarry?"*). render6 flew the cascade twice and neither
// log contains a single line matching `quarry`; the dock read `console · pulse · shell`
// (`[dock] press … tile=2/3`). The opener was never missing and the cascade never skipped it:
// `video/desktop_firmware.rs:394` `super::quarry::open()` is step 6 of `activate()`, `tegra_desk_cascade`
// calls `activate()` unconditionally, and render6-boot2.log:421..485 shows that call running every
// other step it has (`[deskfw] desktop-clear`, `activate console_win=1 routed=true`, `faces=`,
// `menubar ENABLED`, `menubar PAINTED`, `crystal LIVE`, `pulse-window ARMED`). What was missing is the
// FEATURE: step 6 sits behind `#[cfg(feature = "quarry")]`, render6's banner reads
// `…,orinrender,desktop_firmware,orinrx,tcuprobe,deskcascade` with no `quarry` term, and with the knob
// off `video/quarry.rs` resolves `open` to `#[inline(always)] pub fn open() {}`. The cascade therefore
// executed its last step as a no-op and had nothing to print.
//
// ⚠ THE MISREADING THIS BLOCK EXISTS TO RETIRE. `[deskcascade] -> CASCADED … activate=false` does NOT
// mean "activate was not called". `activate=` prints `activated`, the RETURN VALUE, and that function's
// tail returns `routed` only under `#[cfg(feature = "livecon")]` and a literal `false` otherwise
// (`video/desktop_firmware.rs`, the LIVE-CONSOLE DECISION). render6 carried no `livecon`, so `false` was
// the only answer it could give — on a boot whose console demonstrably WAS windowed and routed
// (`route=ROUTED windows=1 owns_pixels=1` on the same line). Read `bar=1` / `route=ROUTED` / `windows=`
// for what the cascade DID; `activate=` is a `livecon` readout wearing a misleading name.
//
// THE FIX IS THE ARMING, AND IT IS ONE LINE OF Cargo.toml. `deskcascade = ["desktop_firmware",
// "tegra_el0", "quarry"]` makes `UNAOS_DESKCASCADE=1` build the armed file manager — no new knob, and
// nothing for an operator to remember (the pre-existing `UNAOS_QUARRY` knob would have worked on the
// render6 line, and was forgotten; that is the failure mode the implication removes). It moves no
// type-check leg — `arm-tegra-render` is the only leg naming `deskcascade` and it already named
// `quarry` explicitly — and it does not touch the Pi, because `kernel8` never enables `deskcascade`.
//
// ⚠ arroyo's `UNAOS_DESKCASCADE` mapping is deliberately NOT given a `quarry,` term, though the banner
// would then name it. That mapping makes the knob->builder wiring gate demand `builder/src/main.rs`
// read `UNAOS_DESKCASCADE` (because `quarry` is named by the literal `x86-all` leg — the rastmc rule),
// and the media builder has no business knowing a Jetson desktop knob. The arming proof is instead the
// `compiled=` field of this block's own seat line, read out of the built image rather than out of the
// script that invoked the build.
//
// WHAT THIS SEAT ADDS ON TOP OF THE ARMING. `open()` is allowed to DECLINE — `panel-busy` (bounded
// `panel_info_nonblocking` retries), `panel-below-floor`, `dock-cannot-host-full-strip`, `alloc`,
// `geometry-unavailable`, `create-failed` — and the first of those RE-LATCHES `REOPEN` on the way out,
// on the standing promise that "the next `service()` pass reopens with no further operator action".
// That promise has to be kept by somebody. On the Pi the only drain is `arch/aarch64/syscall.rs`'s
// strip-press arm, i.e. an operator click; the fold in `tegra_render_arm`'s pass above is this board's
// pass-driven drain, and this seat is what puts a request in front of it when the boot-core open did
// not land. It is deliberately NOT a second `open()` call at cascade depth: that is the §5.2 stack the
// `[u7stk] boot-core:pre/post-cascade` pair is measuring (render6: `len=32768 used=240 hw=15552
// headroom=17216`, and `activate()` now carries `quarry::open()` inside that bracket — READ THAT PAIR
// FIRST on the next flight, it is the one number this change can move).
//
// Nothing here is `quarry`-gated: `is_open` and `request_open` exist in BOTH polarities by the seam's
// design (`video/quarry.rs`), so the seat prints an honest `compiled=0` on a `deskcascade` build that
// somehow reached this line without the feature rather than vanishing and leaving no line at all.

/// QUARRY-ORIN — the cascade's readback of `activate()`'s last step, and the re-latch when it declined.
///
/// One line, always: `[deskquarry] seat compiled=… open=… windows=… relatched=…`. Called from
/// `tegra_desk_cascade`'s `true` (folded, line-neutral), so it runs on exactly the boots that reached
/// `-> CASCADED` and on no others.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn tegra_quarry_seat() {
    use unaos_kernel::video::{quarry, wm};
    let compiled = cfg!(feature = "quarry");
    let open = quarry::is_open();
    // Re-latch only when the module EXISTS and the window does not. With `quarry` off `request_open`
    // is the `#[inline(always)]` no-op and latching would be a lie in the line below; with the window
    // already up, `open()`'s own `SKIP reason=already-open` would be the whole effect, so we do not
    // spend a render pass on it.
    let relatched = compiled && !open;
    if relatched {
        quarry::request_open();
    }
    serial_println!(
        "[deskquarry] seat compiled={} open={} windows={} relatched={} (QUARRY-ORIN A8 — desktop_firmware::activate() step 6 opens the file manager behind `feature = \"quarry\"`; compiled=0 is the whole of why render6 printed no quarry-tagged line at all and its dock read tile=2/3. compiled=1 open=1 => the quarry module's own open witness above — its tag, then win/volumes/tree-rows/cwd — IS the window, and the dock gains a pinned quarry tile at slot 0. compiled=1 open=0 => open() DECLINED and named its reason above; the request is re-latched and tegra_render_arm's pass drains it. A38: this prose NAMES other witnesses, it never reproduces their tokens — a witness line that quotes another witness verbatim inflates every count taken over it)",
        compiled as u8,
        open as u8,
        wm::count(),
        relatched as u8
    );
}

// =================================================================================================
// APPPIN (R49 / R50, orin 27, 2026-09-12) — **the shell is a pinned APP on every render body.**
// =================================================================================================
//
// Peter, on the render13 glass (RULINGS.md R49): *"console should be an app that is pinned to the
// taskbar not this mystery thing that appears"* · *"same with shell"*. R50: *"quarry is our finder."*
//
// ## The model (one model, three bodies)
//
// A pinned app's tile is ALWAYS on the dock (`video/dock.rs`, APPPIN). While the app has a live
// window the tile is that window's row; while it has none the tile is a pin, and pressing it POSTS
// a launch (`dock::take_launch(PinnedApp::Shell)`). Closing the window — the red disc, the app
// menu's Quit, `wc_close_furniture` — is a QUIT: `wm::close` frees the row, and the body that owns
// the instance's state tears that state down on its next pass when it sees the row gone. A relaunch
// mints a NEW window (new id, new generation) through the SAME function the boot used for the first
// one. Nothing remembers a dead id; nothing re-mints over old pixels; there is no reopen route.
//
// The three render bodies differ in exactly ONE axis — WHO OWNS THE INSTANCE — and that is the whole
// of what differs below (SR6 named this axis when it counted the three reopen drains):
//
//  * `x86_render_service` — the tuple `(_shell_store, shell_screen, shell_console, shell_id)` is a
//    set of task locals in the drain loop, so its quit and launch arm is INLINE there (the APPPIN
//    block at the tail of the event drain; `open_shell_window` is the mint seam).
//  * the Pi `render_service` — the same tuple, with a MINT ARM that already knows how to rebind it
//    (`shell_id == WIN_NONE && !shell_declined && armed()`). [`shellwin_service_rearm`] folds into
//    that arm's guard: a quit parks the arm SHUT (`shell_id = WIN_NONE`, `shell_declined = true`),
//    a launch opens it (`shell_declined = false`) and the arm mints on the same pass.
//  * the cascaded scene's console pump — the instance is a `ShellWin` (store + `Screen` + id)
//    plus the `TargetPal` borrowing it and the pump's own `Console`. The pump's fold (on the drain's
//    `pending_rel` line) drops all three on a quit and re-mints all three on a launch through
//    [`shellwin_window_open`], which now takes `(pw, ph)` so it can be called with the panel
//    `Screen` already borrowed by `pal` (the boot mint's band clear moved to its call site — it is
//    the scene's first paint, not the window's). The id lives in [`SHELLWIN_ROW`], REGISTERED so
//    `wm::close` clears it on every close path (SO1(b)'s registry), and the present reads that cell.
//
// ## What "quit" tears down, and where
//
// x86 and the pump free the surface store and drop the `Console` the pass they notice the row gone.
// The Pi's tuple is rebound by its mint arm, so its old store is freed at the NEXT launch rather than
// at the quit — the same instant the previous arc freed it, and the operator cannot tell the two
// apart (the window is gone either way); a teardown at the quit itself needs the mint arm's locals,
// which is a fold on the Pi's own line and pi's to take. The console's document (its glyph cells,
// CONSOLETEXT) survives a quit by design: the app's DATA outlives its window, its window does not.
//
// ## Keys with no shell instance on the cascaded scene
//
// [`shellwin_absent`] drops a keystroke when the scene is up and no shell window is live. Before
// this arc a key in that state painted the pump's `Console` onto the PANEL back buffer — the
// render4 SCREEN0.PNG defect (banner + prompt splashed over the desktop) that A19 fixed only while
// the window existed. With the shell an app, "no window" means "nothing to type into"; the tile
// launches one. A scene that is NOT up (no cascade) keeps the pre-A19 panel shell exactly as before.
//
// ## The wire (one grammar, every body, both apps — `video/dock.rs` prints it)
//
// ```text
// [dock] press at (1077,1165) tile=3/5 app=shell -> launch
// [dock] launch app=shell by=console-pump win=4 gen=3 tries=1 -> LAUNCHED
// [wm-act] close-furniture win=4 owner=0xffffff02 closed=true route-dropped=false (…)
// [dock] quit app=shell by=console-pump win=4 gen=3 -> TORN-DOWN
// [dock] press at (1077,1165) tile=3/5 app=shell -> launch
// [dock] launch app=shell by=console-pump win=4 gen=4 tries=1 -> LAUNCHED
// ```
//
// and for the console, from any body, `by=x86_render_service` / `render_service` /
// `orin_render_service` (the pass that drains it, unchanged names):
//
// ```text
// [dock] press at (974,1157) tile=2/5 app=console -> launch
// [dock] launch app=console by=orin_render_service win=1 gen=5 tries=1 -> LAUNCHED
// ```
//
// ## HISTORY — what stood in these lines, and why every piece of it is gone (not `cfg`'d off)
//
// SHELLREOPEN-ORIN (S4/A7, orin 16): `orin_shell_reopen_drain` — drained `dock::take_shell_reopen`
// from `orin_render_service` and reinstalled the CONSOLE route, because *"on the Orin the shell IS
// the routed console"*. render8 falsified the premise (SO10): the cascaded scene gives the shell its
// own row. SO10's fix kept the drain and re-pointed it at a RE-MINT: `tegra_shell_note` recorded the
// surface's base/len/extent/stride/origin at the mint, and `tegra_shell_remint` re-created a `wm`
// row over the SAME pixels the pump still owned (`[realdesk] shell-remint … -> MINTED`). render13
// boot 1 (evidence `docs/dev/evidence/orin27/render13-boot1-comp.log:604`) is what that looked like
// on the glass: the re-minted row composited, and every `[comp2] rollup` after it read `sprite_us=1`
// with `[cursor12] offer … -> nohit` — the pointer was lost over the re-minted window. Peter's
// ruling on that boot is R49. SHELLREOPEN-PI (orin 16 for pi 7): `pi_shell_reopen_drain` re-armed
// the Pi's mint arm off the same latch. CONSOLEPIN (orin 17): `console_reopen_drain` wrapped
// `dock::console_reopen_service`, which minted through `panel_console_window_open` and, on this
// boot, answered `route=declined -> DECLINE` twice with no reason in the capture — the "mystery
// thing" of R49's first sentence. The mechanisms are deleted here: the latches (`SHELL_REOPEN`,
// `CONSOLE_REOPEN`, `CONSOLE_WINDOWED`), the drains, the recipe cells (`TEGRA_SHELL_BASE/LEN/W/H/
// STRIDE/X/Y`), `tegra_shell_note`, `tegra_shell_live_id`, both `tegra_shell_remint` copies and
// the two board-named drains SR6 counted. What survives is the one cell the app model needs — the
// live row's id, registered — and the console's launch, which now RETRIES a transient decline
// (`dock::console_launch_service`, 32 passes) and names its count when it gives up.
//
// The x86 `wm::shell_remint` (WCSER-REMINT, `video/wm.rs`) is NOT a dock route and is NOT retired
// here: it is the wedge-rescue's ADOPTION of a corpse row after a render-core death, taken instead of
// close-and-recreate because `wm::close` on a corpse spins the F4 drain barrier against blit debt
// dead cores can never settle (flight 3: 21 s, then ABANDONED). Reported to the seat as a STOP.
//
// LINE-NEUTRAL: this block occupies exactly the lines the retired code did, so every
// `panic::Location` below it (JV1, and everything the knob-off x86 and virt images compile) is
// unmoved — measured by `./arroyo knoboff wc`.

/// APPPIN — the shell row's id, or `WIN_NONE` while no shell instance is live on the cascaded scene.
/// Registered with `wm::winid_register_holder` at the mint, so `wm::close` clears it on EVERY close
/// path (the disc, Quit, `wc_close_furniture`, a fixture) and it can never hand back a dead id
/// (SO1(b)'s registry). The pump's present reads it; the pump's quit arm keys on it.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static SHELLWIN_ROW: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(unaos_kernel::video::wm::WIN_NONE);

/// APPPIN — the id and generation the LAST launch minted, kept ONLY for the quit line: by the time
/// the pump notices the row gone the table has freed it (and may have re-issued the slot), so the
/// `[dock] quit … win= gen=` witness names what was minted rather than re-reading the table.
/// `WIN_NONE` here means "no instance to quit" (never minted, or already reported).
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static SHELLWIN_MINTED: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(unaos_kernel::video::wm::WIN_NONE);
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static SHELLWIN_GEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// APPPIN — the live shell row, or `WIN_NONE`. One relaxed load.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_row() -> unaos_kernel::video::wm::WinId {
    SHELLWIN_ROW.load(core::sync::atomic::Ordering::Relaxed)
}

/// APPPIN — record a freshly minted shell row (from [`shellwin_window_open`]'s tail, the one
/// place a shell row is minted on this scene, boot and relaunch alike) and report the launch through
/// the dock's accounting, so the boot mint and a tile relaunch print the identical line.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_note_mint(id: unaos_kernel::video::wm::WinId) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::{dock, wm};
    SHELLWIN_ROW.store(id, Ordering::Relaxed);
    wm::winid_register_holder(&SHELLWIN_ROW, "shellwin");
    SHELLWIN_MINTED.store(id, Ordering::Relaxed);
    SHELLWIN_GEN.store(wm::winid_gen(id), Ordering::Release);
    dock::app_launched(dock::PinnedApp::Shell, id, "console-pump", 1);
}

/// APPPIN — the pump found its row gone and has dropped the instance: report the quit ONCE, naming
/// the id and generation that were minted. Idempotent: a second call with nothing minted is silent.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_quit_note() {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::{dock, wm};
    let id = SHELLWIN_MINTED.swap(wm::WIN_NONE, Ordering::AcqRel);
    if id == wm::WIN_NONE {
        return;
    }
    dock::app_quit(dock::PinnedApp::Shell, id, SHELLWIN_GEN.load(Ordering::Acquire), "console-pump");
}

/// APPPIN — is a shell launch posted? The pump drains the dock's post itself, because it is the body
/// that owns the instance; `orin_render_service` drains only the CONSOLE's post now. One RMW.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_launch_owed() -> bool {
    unaos_kernel::video::dock::take_launch(unaos_kernel::video::dock::PinnedApp::Shell)
}

/// APPPIN — is the cascaded scene up? The same readback [`shellwin_window_open`] mints under
/// (bar enabled AND console routed): where it is not, the shell is the panel and keys go to it.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_scene_live() -> bool {
    unaos_kernel::video::menubar::enabled() && unaos_kernel::video::fbcon::console_is_routed()
}

/// APPPIN — should this keystroke be DROPPED? True when the scene is up and no shell instance is
/// live (`spal` is the window pal, `None` between a quit and the next launch): there is nothing to
/// type into, and the panel is the desktop's. See the block header.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn shellwin_absent(spal: &Option<unaos_kernel::pal::TargetPal<'_>>) -> bool {
    spal.is_none() && shellwin_scene_live()
}

/// APPPIN — the Pi render body's shell QUIT and LAUNCH, folded into its mint arm's guard.
///
/// Called on every pass ahead of the `shell_id == WIN_NONE` term, on the SAME line (a fold, so the
/// knob-off `kernel8.img` line numbers are untouched). Two arms:
///
///  * **quit** — `shell_id` names a row that no longer carries `KERNEL_OWNER_DESKTOP` (the disc,
///    Quit or `wc_close_furniture` freed it through `wm::close`): report it, clear the stale id and
///    park the mint arm SHUT (`shell_declined = true`). Before this arc a closed shell left the dead
///    id in `shell_id` and the arm closed by accident; now it is closed on purpose, and the arm's
///    guard reads as "no instance, and none asked for".
///  * **launch** — a posted press. A live instance is raised (`focus_changed`, which also un-parks
///    a minimised shell), never doubled; otherwise the arm is OPENED (`shell_declined = false`) and
///    mints on this pass through `open_shell_window`, rebinding the whole tuple (the old store is
///    freed by that assignment). A genuine decline sets `shell_declined` again — final until the
///    operator's next press, which is the ask.
///
/// `winid_gen(*shell_id)` on the quit line is the slot's CURRENT generation: the row is already
/// freed, so if the slot was re-issued between the close and this pass the line names the new
/// tenant's generation. It is a witness field, not a fence; the fence is the owner test.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "desktop_firmware"))]
fn shellwin_service_rearm(
    shell_id: &mut unaos_kernel::video::wm::WinId,
    shell_declined: &mut bool,
) {
    use unaos_kernel::video::{dock, wm};
    if *shell_id != wm::WIN_NONE && wm::owner_of(*shell_id) != Some(wm::KERNEL_OWNER_DESKTOP) {
        dock::app_quit(
            dock::PinnedApp::Shell,
            *shell_id,
            wm::winid_gen(*shell_id),
            "render_service",
        );
        *shell_id = wm::WIN_NONE;
        *shell_declined = true;
    }
    if dock::take_launch(dock::PinnedApp::Shell) {
        if *shell_id != wm::WIN_NONE {
            wm::focus_changed(wm::KERNEL_OWNER_DESKTOP);
            dock::app_raised(dock::PinnedApp::Shell, *shell_id, "render_service");
        } else {
            *shell_declined = false;
        }
    }
}

/// APPPIN — the knob-off twin, so the fold at the call site costs the knob-off `kernel8.img`
/// nothing.
#[cfg(all(
    target_arch = "aarch64",
    feature = "baremetal",
    not(feature = "desktop_firmware")
))]
#[inline(always)]
fn shellwin_service_rearm(
    _shell_id: &mut unaos_kernel::video::wm::WinId,
    _shell_declined: &mut bool,
) {
}

/// APPPIN — drain the dock's CONSOLE launch. One relaxed RMW on a quiet pass. The whole launch — the
/// already-live raise, the mint through `fbcon::panel_console_window_open`, the retry of a
/// transient decline, the witness — is `dock::console_launch_service`, ARCH-NEUTRAL; this file needs
/// only a cfg wrapper, because the three call sites (`render_service`, `x86_render_service`,
/// `orin_render_service`) are each compiled in configurations where that module does not exist.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
fn console_launch_drain(who: &'static str) {
    { let _w = unaos_kernel::video::loginrender::stamp(unaos_kernel::video::loginrender::W_DOCK_CONSOLE); let _ = unaos_kernel::video::dock::console_launch_service(who); } #[cfg(all(target_arch = "x86_64", feature = "quarry"))] { let _w = unaos_kernel::video::loginrender::stamp(unaos_kernel::video::loginrender::W_QUARRY); unaos_kernel::video::quarry::service(); } // LOGINRENDER (B514): each drain stamps its name for the stall line's `handler_what=` (same-line fold, inside this fn's wc cfg). FILEVIEW2 (boot 18: `open TEXT path=/hello.txt -> fileview (latched…)` and nothing) — the x86 render pass NEVER drained Quarry's latches: `quarry::service()` ran only from the dock-press arm (arch/x86_64/syscall.rs:7511) and the Orin pass, so a double-click latched fileview/textedit/facet and they waited for the next DOCK press (the PNG latched at 398 s opened at 416 s). Drained here, from the pass both x86 loops already run; folded on this line, line count unchanged.
}

/// APPPIN — the knob-off twin, so the folds at the three call sites cost the knob-off
/// `kernel8.img` nothing (`desktop_firmware` is not in `K8_FEATS`).
#[cfg(not(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
)))]
#[inline(always)]
fn console_launch_drain(_who: &'static str) {}
// ── JV1 (orin 17): EL0 on the QEMU `virt` target ────────────────────────────────────────────────────
//
// The `virt_el0` twin of `tegra_el0_start_maybe` above, and deliberately the SAME five steps in the same
// order — install the user window in the live EL1 regime, copy the demo in, flip the code page to its
// final EL0-RX/EL1-RO shape, spawn the EL0 task pinned to the boot core, arm the verdict.
//
// WHY THIS NEEDED NO NEW MMU BACKEND, which is the finding this arc turns on. `mmu_tegra_el0.rs` reads
// as Tegra234 code and is named for it, but it is coupled to Tegra in exactly ONE predicate
// (`carveout_overlaps`, now cfg-split) — it never touches `mmu_tegra`'s `L1_EL1` static. `install()`
// latches the LIVE `TTBR0_EL1` (`live_ttbr0_root`) and hangs the user window off whatever EL1 root the
// boot path installed, so it is regime-generic by construction. `boot_virt::drop_to_el1` installs an L1
// of exactly the shape `mmu_tegra` builds (`L1[0]` = the low-1-GiB Device window, every RAM GiB a
// Normal-WB block, the rest invalid), so `USER_GIB` (480) is unmapped on `virt` for the same reason it
// is unmapped on the Orin, and `install()`'s "verify the entry is invalid before claiming it" check
// passes on its own terms rather than on a promise made here.
//
// COOPERATIVE, exactly as the JC3 drop leaves things and as the parked JV1 brief specified: the drop
// disables the physical timer, `SCHED_ACTIVE` stays false, and the shared `__vec_irq` stub still banks
// EL2 state (`irq_el!()` == "2") — so there is no IRQ source and the EL0 task runs to its next `svc`.
// EL1 timer preemption on virt needs an EL1-non-banking `__vec_irq` and is a SEPARATE arc; nothing here
// touches `irq_el!()`.
//
// FILE-TAIL + a same-line call, per this file's standing `panic::Location` convention (see
// `tegra_el0_start_maybe`'s header): zero source lines are added ahead of any existing Location, so the
// knob-off images do not move.
#[cfg(all(feature = "virt_el0", target_arch = "aarch64"))]
fn virt_el0_start_maybe() {
    if !unaos_kernel::arch::mmu_tegra_el0::install() {
        // `install` already printed WHY it refused; this is the machine-checkable FAIL line, so a
        // capture never has to infer the outcome from the absence of a PASS.
        serial_println!(":: VIRT-EL0: el0-hello round-trip -> FAIL — user window not installed ::");
        return;
    }
    let demo = unaos_kernel::arch::syscall::setup();
    unaos_kernel::arch::syscall::protect();
    // Pinned to the boot core (cpu 0, not CPU_AUTO): `pick_cpu_slot` short-circuits a non-AUTO request,
    // so the EL0 task cannot be placed on a secondary. Load-bearing here for the same reason as on the
    // Orin AND for one more: the JC2 `virt` secondaries are still parked at EL2: an EL0 task placed on
    // one would hit `user_task_trampoline`'s `CurrentEL` guard and be refused (EL0-EL1CORE).
    unaos_kernel::arch::sched::spawn_user("el0-hello", demo.hello, demo.sp, 0); #[cfg(feature = "virt_tick")] unaos_kernel::arch::sched::spawn_user("el0-spin", demo.spin, demo.sp, 0); // VIRTPREEMPT (orin 17) — the EL0 HALF of the preemption proof, appended on this line (zero source lines added). `demo.spin` is the M6e spinner `__user_prog_spin`: a long register-only EL0 loop that makes NO syscall until its final `sys_exit`, so nothing but a timer IRQ can take it off the CPU, and it writes no memory, which is why the Pi already shares `demo.sp` between it and `el0-hello` (this file's M6e block). Its preemption is read from `PRIO_EL0_DISPATCH` by the verdict at sched.rs's tail, NOT from the M6e `EL0_IRQS_AT_EL0` counter — the reason is at `aarch64_irq_handler`. Pinned to the boot core for the JV1 reason: the virt secondaries are parked at EL2 and `spawn_user` filters placement through `EL1_CORE_MASK`.
    unaos_kernel::arch::sched::spawn(
        "virt-el0-verdict",
        unaos_kernel::arch::syscall::virt_el0_verdict,
        0,
        0,
    );
    serial_println!(
        ":: VIRT-EL0: el0-hello spawned at EL0 (boot core), verdict armed — entry {:#x} sp {:#x} ::",
        demo.hello,
        demo.sp
    );
}

// Knob-off aarch64 build (plain virt, Pi, Orin): the wire-in compiles to nothing. `#[inline(always)]` on
// an empty body means the folded call on the drop line emits zero instructions, so every existing image
// stays byte-identical.
#[cfg(all(not(feature = "virt_el0"), target_arch = "aarch64"))]
#[inline(always)]
fn virt_el0_start_maybe() {}

// ── BOOTCLOCK — the pre-kernel phase, measured (rmbp-ledger A12) ──────────────────────────────────
//
// THE QUESTION. Peter, after flights 8 and 9 (2026-09-16): *"both boots took much longer than they
// have in the past"*. The kernel's own clock says the opposite for every interval it can see —
// `BPACE: total gui=` 25533 ms (flight 7) / 23286 (8) / 21387 (9), first `[dock] live` 25281 /
// 23005 / 20611 — so the growth he felt is entirely BEFORE `kernel_main`'s first instruction. That
// phase is firmware POST, the ⌥ boot picker, and the loader reading a 3.8 MB `kernel.elf` off the
// SD slot, and until this arc nothing timed any of it. A12 bounded it only from the card-written
// squawk marks: ≤ 47.7 s and ≤ 49.8 s, INCLUSIVE of Peter's hand at the picker. Upper bounds are
// not a measurement, and a settle constant cannot be trimmed against one.
//
// THE MECHANISM. The x86 UEFI loader takes three `rdtsc` stamps — at its own entry, after the
// kernel file is read, and at the last instruction before the jump — and carries them raw in
// `BootInfo` (`crates/boot-info`, ABI-LOCK offsets 256/264/272, `target_arch = "x86_64"` only).
// This function converts them ONCE, here, with the rate `apic::calibrate` just measured.
//
// WHAT EACH TERM IS, AND — this is the part a reader gets wrong — WHAT IT IS NOT:
//
//   * `firmware->loader` is the ABSOLUTE stamp at the loader's entry, not a delta. rdtsc counts
//     from the last processor RESET, so it is firmware POST + the ⌥ picker + the firmware's own
//     load of `bootloader.efi`, summed. It is NOT a firmware timing: a warm boot's TSC zero need
//     not be the moment power was applied, and on the bench it contains an unknown amount of
//     Peter's hand. Read it the way `kernel_main`'s header tells you to read the same counter — an
//     UPPER BOUND on pre-loader time. What makes it useful anyway is that it is the first
//     REPEATABLE number for that phase: two flights of the same media are now comparable.
//   * `loader-read` is open + read of the whole ELF. This is the term A12 nominates, and the one
//     that grows on its own every arc as the image does.
//   * `loader-jump` is everything after the read: ELF load, relocation, I-cache maintenance,
//     ACPI/EDID/boot-volume discovery, the memory-map walk, `exit_boot_services`.
//   * `kernel-entry` is the RAW counter at `bootpace`'s `entry` stamp — the same origin every
//     `BPACE t=` is measured from. Printing it raw is what lets a reader join this line to the
//     BPACE block arithmetically instead of by eyeball: `kernel-entry - tsc_loader_jump` is the
//     hand-off gap, and `kernel-entry` itself is the whole pre-kernel phase in cycles.
//
// THE INSTRUMENT BASELINE (bootpace.md's law: say what it reads when the mechanism did NOT run).
//   * HEALTHY — three numbers with `ms` suffixes, monotonic stamps, `tsc_hz=<n>(measured)`. In QEMU
//     the firmware phase is SHORT (tens to hundreds of ms); on the bench rMBP it is tens of
//     seconds. Those two readings differing by two orders of magnitude is the instrument working,
//     not a fault.
//   * DID NOT RUN (a) — boot media carrying a `bootloader.efi` built before this field existed.
//     `BootInfo` is reached through a `transmute`d pointer and nothing checks versions, so the
//     bytes are whatever was there: the three fields read 0 (or garbage). The sanity chain below
//     (`entry != 0`, nondecreasing, and not later than the kernel's own entry stamp — all four
//     values come off ONE counter, so the ordering is a fact and not a convention) prints
//     `absent` for all three rather than a fabricated duration. `kernel-entry=` still prints, and
//     it is still the honest upper bound.
//   * DID NOT RUN (b) — calibration absent or rejected (no ACPI PM timer). `origin_hz()` is 0, the
//     three terms print raw `cy` and the line says `tsc_hz=0(uncalibrated)`. Never a guessed Hz:
//     that is `bootpace`'s rule, and the reason is that a fabricated millisecond is a number a
//     later arc would trim a real constant against.
//   The three readings differ, so the instrument can be falsified.
//
// FILE-TAIL + a same-line call at the `calib` stamp, per this file's standing `panic::Location`
// convention: zero source lines are added ahead of any existing Location, and everything here is
// `#[cfg]`-erased on aarch64, so no aarch64 image moves.
#[cfg(target_arch = "x86_64")]
struct BootclockDur {
    /// `None` = the phase was not measured at all (see DID NOT RUN (a)).
    raw: Option<u64>,
    /// The counter's rate; 0 = unknown, and then the value prints as raw ticks.
    hz: u64,
}

#[cfg(target_arch = "x86_64")]
impl core::fmt::Display for BootclockDur {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.raw {
            None => write!(f, "absent"),
            Some(v) if self.hz >= 1000 => write!(f, "{}ms", v / (self.hz / 1000)),
            Some(v) => write!(f, "{}cy", v),
        }
    }
}

/// Emit the one BOOTCLOCK line. `stamps` is the loader's `(entry, read, jump)` triple, lifted out of
/// `BootInfo` before `memory::init` consumed it.
#[cfg(target_arch = "x86_64")]
fn bootclock_report(stamps: (u64, u64, u64)) {
    let (entry, read, jump) = stamps;
    // The ledger's clock, not an arch-private one — `bootpace::origin_hz()` is the same rate every
    // `BPACE t=`/`d=` is divided by, so this line and that block are comparable by construction.
    let hz = unaos_kernel::bootpace::origin_hz();
    let kernel_entry = unaos_kernel::bootpace::origin_cycles();
    let sane = entry != 0 && read >= entry && jump >= read && kernel_entry >= jump; if sane { unaos_kernel::bootpace::note_loader_entry(entry); } // QUIETBOOT M4: the BOOT line reuses this stamp.
    let (fw, rd, jp) = if sane {
        (Some(entry), Some(read - entry), Some(jump - read))
    } else {
        (None, None, None)
    };
    let src = if hz >= 1000 { "measured" } else { "uncalibrated" };
    serial_println!(
        ":: BOOTCLOCK: firmware->loader={} loader-read={} loader-jump={} kernel-entry={} tsc_hz={}({}) ::",
        BootclockDur { raw: fw, hz },
        BootclockDur { raw: rd, hz },
        BootclockDur { raw: jp, hz },
        kernel_entry,
        hz,
        src
    );
}

// ── PTRINSTALL (rmbp-ledger B117) — the pointer-install ledger, x86 + `wc` ───────────────────────
//
// WHAT IT MEASURES. CHOP (exec-rmbp-chop, engine.md "CHOP — residual (1) MEASURED") read flight 8's
// chop off the channel fold: `[schedx86] depth … fold=` +284 against `sent` +350 in the worst window
// (5.3 : 1) while `[deadman] hid=` kept delivering, because `x86_render_service` is the only place a
// relative report is INSTALLED into `pal::cursor` on the SCHED-X86 split — and when it stalls in a
// span-flush blit wait, nothing installs. That reading is an inference from two counters that were
// never meant to measure the pointer. These are the counters that are:
//
//   * `reports`    relative `Event::Mouse` reports the PRODUCER (`input_service`) took off
//                  `pal::EVENT_QUEUE` — the HID side's delivery, counted at the ring, before the
//                  offer/fold decides what happens to each one.
//   * `installs`   installs made ON THE PRODUCER SIDE, i.e. `pal::cursor::move_rel` called from
//                  `input_service` at HID rate (`x86_ptr_install`, below). PTRINSTALL left this
//                  structurally 0 — the second install site, the router's consumed branch
//                  (`arch/x86_64/syscall.rs::user_input_route` → `pal::cursor::track_routed`), would
//                  have doubled every report while a ring-3 app held focus. PTRINSTALL2 narrowed
//                  `track_routed` to ABSOLUTE reports and took `move_rel` out of the render service's
//                  `Mouse` arm, so on the SCHED-X86 split a relative report is installed exactly once,
//                  here, and `installs == reports` is the identity every sample must show; the
//                  `MouseAbsolute` path is untouched on both branches.
//   * `coalesced`  reports the producer summed into `owed_motion` because the channel refused the
//                  offer (INPUT-UNGATE's fold) — the CUMULATIVE twin of deadman's per-second `in=`
//                  first field, so the identity below can be read off one line.
//   * `drains`     relative dispatches the render service completed, counted at the `wc_route_tail`
//                  line: each is exactly one consumer-side DELIVERY (arms + drag tail), post-fold (a
//                  folded run is one drain). Since PTRINSTALL2 a drain installs nothing relative.
//   * `folds`      `GUI_FOLD_X86`, the channel-side fold, unchanged.
//   * `lag_max_ms` the longest time a relative report waited between the producer taking it off
//                  the ring and the dispatch that delivered it (or the run it was folded into):
//                  `PTRI_OLDEST_MS` is armed by the first report after an idle drain and cashed by
//                  the next drain. On flight 8 this is the number CHOP could only infer — the
//                  seconds-long `span-flush` holds read here directly, as milliseconds. With the
//                  install on the producer it is the lag a focused app's drag sees, not the arrow's.
//
// THE IDENTITY, at any instant the pipe is quiet (`inflight=0`, nothing owed, nothing in hand):
//     reports == drains + folds + coalesced
// because every report the producer took is either dispatched on its own (`drains`), summed into
// the dispatch in front of it by the consumer (`folds`), or summed into the producer's owed run
// (`coalesced`, which then reaches the channel as ONE event and is counted there as a drain or a
// fold once). With the pipe busy the right-hand side lags by the live occupancy (`inflight` +
// the owed run + the consumer's `pending`), never by more. PTRCH's own identity `sent == recv +
// inflight` is untouched — none of these counters is netted out of `GUI_SENT_X86`/`GUI_RECV_X86`.
//
// TWO LINES, both `wc`-only:
//   `[ptrinstall] installs=… reports=… lag_max_ms=… coalesced=… drains=… folds=… fold_age_max_ms=…
//       drain_gap_max_ms=… panel_busy=…` (the last three are PTRLAG's, B134 — see their statics) — rides the
//       `[schedx86] depth` 5 s gate (folded onto that call's closing line) and prints only once a
//       relative report or a drain has happened, so a pointerless QEMU boot carries none of them.
//   `:: PTRINSTALL: installs=… reports=… folds=… lag_max_ms=… coalesced=… drains=… ::` — ONE late
//       line, on the first depth tick at or after `PTRI_LATE_MS` of uptime. It prints on every
//       `wc` boot including a pointerless one, so the gate certifies the path ran; a fast-mode
//       QEMU run that ends before that uptime does not carry it (LAWS §5: soaks and accumulators
//       are read under `UNAOS_QEMU_FULL=1`).
//
// KNOB-OFF. Every call site is a LINE-NEUTRAL fold under `#[cfg(feature = "wc")]` and this block
// sits below every panic site in the file, so the `wc`-off x86 image and both aarch64 images are
// byte-identical to the baseline (`./arroyo knoboff wc`, measured in the B117 row).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_REPORTS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_INSTALLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_COALESCED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_DRAINS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_LAG_MAX_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The uptime (ms, `.max(1)` so 0 stays "nothing pending") at which the oldest still-uninstalled
/// relative report was taken off the ring. Armed by `compare_exchange(0, now)` on the producer,
/// cashed by `swap(0)` on the consumer, so a report that lands between the consumer's read and its
/// reset is never lost — it simply arms the next window.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_OLDEST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_LATE_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Uptime at or after which the one late line prints (on the next depth tick, so up to 5 s later).
/// 60 s: past every QEMU ladder on the `x86-wc.spec` gate and inside a 150 s full wall; on metal it
/// is an early summary and the periodic line is the flight's instrument.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
const PTRI_LATE_MS: u64 = 60_000;

/// PTRLAG (rmbp-ledger B134) — the high-water age, in ms, of the OLDEST report in a FOLDED run, read
/// at the dispatch that finally delivered it.
///
/// `lag_max_ms` is this number over ALL drains and is therefore dominated by the quiet ones: flight 11
/// read `lag_max_ms=678` with `folds=2917` on `installs=4775`, and nothing on that line said whether
/// the 678 ms belonged to a report that was folded or to one that travelled alone. This term is
/// restricted to the folded population — the one Peter feels, because a folded run is delivered as ONE
/// dispatch carrying the SUM, so the focused app's drag sits still for the whole age below and then
/// moves the whole distance at once. That is "jumping around" stated as a number, and `folds` alone
/// could not state it: 61% of installs being folds is a RATE, and a rate says nothing about how long
/// any of them waited.
///
/// The oldest member of a folded run IS what [`PTRI_OLDEST_MS`] holds. The consumer-side fold sums a
/// run of `Event::Mouse` starting at the report the drain took first, and every report older than that
/// one has already been drained (which is what cleared the clock), so the armed stamp belongs to the
/// head of the run being folded. No per-report timestamp is needed and none is added — the channel
/// still carries `Event::Mouse { x, y }` and nothing else.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_FOLD_AGE_MAX_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRLAG — `GUI_FOLD_X86` as the previous drain left it, so a drain can tell whether the dispatch it
/// has just completed FOLDED anything.
///
/// A `swap` rather than a load-then-store: folds are charged only inside the fold loop that assembles
/// the dispatch currently being drained, i.e. strictly between the previous drain stamp and this one,
/// so "the counter moved" is exactly "this dispatch folded". The render service is the channel's only
/// consumer (the split-brain rule `WCSER-REHOME` enforces), so there is no second drainer to race.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_FOLD_SEEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRLAG — the longest the render core went between two relative dispatches WHILE A REPORT WAS
/// WAITING, in ms. The compositor's stall, measured from the pointer's side.
///
/// THE POINT OF A SECOND NUMBER. `lag_max_ms` starts at the producer's stamp, so it mixes "the report
/// arrived just before the drain" with "the drain never came"; this one starts at the previous
/// DISPATCH, so it is the gap the render loop itself left. The two together separate the two readings
/// flight 11 could not: a drain that is merely late (gap small, lag large — the report arrived early in
/// a long window) from a render core that stopped dispatching altogether (gap large), which is what
/// `PRESENT-BANDED SPIN … GAVE-UP` × 1138 and `amp=4.44x -> WIDENED` predict and what the drain and the
/// present being ONE TASK ON ONE CORE makes structural: `x86_render_service` drains a burst, then
/// presents, and nothing is dispatched until the present returns.
///
/// GATED ON A REPORT ACTUALLY WAITING (`PTRI_OLDEST_MS != 0`), and that gate is the whole honesty of
/// the number. An idle pad produces a gap of whole seconds between the last drain and the next one, and
/// counting it would make the high-water read "the operator went to lunch" on every capture. What is
/// wanted is the gap a report SAT IN, so the gap is charged only where the drain found one pending.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_DRAIN_GAP_MAX_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRLAG — uptime of the last relative dispatch (`.max(1)`, so 0 stays "no drain yet").
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_LAST_DRAIN_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRINSTALL — one relative report taken off the ring by the producer.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
#[inline]
fn ptrinstall_report() {
    use core::sync::atomic::Ordering::Relaxed;
    PTRI_REPORTS.fetch_add(1, Relaxed);
    let now = unaos_kernel::arch::ms().max(1);
    let _ = PTRI_OLDEST_MS.compare_exchange(0, now, Relaxed, Relaxed);
}

/// PTRINSTALL — one report summed into the producer's owed run.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
#[inline]
fn ptrinstall_coalesced() {
    PTRI_COALESCED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// PTRINSTALL — one relative dispatch completed by the render service (both install branches behind
/// it). Non-pointer and absolute events are not counted: only relative reports are what the producer
/// counted, so only they close the identity.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
#[inline]
fn ptrinstall_drained(raw: unaos_kernel::pal::Event) {
    use core::sync::atomic::Ordering::Relaxed;
    if !matches!(raw, unaos_kernel::pal::Event::Mouse { .. }) {
        return;
    }
    PTRI_DRAINS.fetch_add(1, Relaxed);
    let now = unaos_kernel::arch::ms();
    // PTRLAG — did the dispatch just completed FOLD anything? Read BEFORE the oldest-stamp is cashed,
    // so the two answers describe the same dispatch. See `PTRI_FOLD_SEEN`.
    let folds_now = GUI_FOLD_X86.load(Relaxed);
    let folded_here = folds_now != PTRI_FOLD_SEEN.swap(folds_now, Relaxed);
    let oldest = PTRI_OLDEST_MS.swap(0, Relaxed);
    if oldest != 0 {
        let lag = now.saturating_sub(oldest);
        PTRI_LAG_MAX_MS.fetch_max(lag, Relaxed);
        // PTRLAG — the same age, restricted to the population Peter feels as a jump.
        if folded_here {
            PTRI_FOLD_AGE_MAX_MS.fetch_max(lag, Relaxed);
        }
        // PTRLAG — and the render core's own dispatch gap, charged only because a report was waiting
        // in it (see `PTRI_DRAIN_GAP_MAX_MS`: an idle pad's gap is not a stall).
        let prev = PTRI_LAST_DRAIN_MS.load(Relaxed);
        if prev != 0 {
            PTRI_DRAIN_GAP_MAX_MS.fetch_max(now.saturating_sub(prev), Relaxed);
        }
    }
    PTRI_LAST_DRAIN_MS.store(now.max(1), Relaxed);
}

/// PTRINSTALL — the periodic line (only once something relative has moved) and the one late line.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn ptrinstall_rollup() {
    use core::sync::atomic::Ordering::Relaxed;
    let installs = PTRI_INSTALLS.load(Relaxed);
    let reports = PTRI_REPORTS.load(Relaxed);
    let lag = PTRI_LAG_MAX_MS.load(Relaxed);
    let coalesced = PTRI_COALESCED.load(Relaxed);
    let drains = PTRI_DRAINS.load(Relaxed);
    let folds = GUI_FOLD_X86.load(Relaxed);
    // PTRLAG (B134) — the three fluidity terms, TAIL-APPENDED. x86-ptr.spec cites this line
    // positionally and its own CONTRACT names tail-append as the safe form, so the pinned prefix
    // `… drains=\d+ folds=\d+` still matches and no spec is re-pinned by this commit. The late
    // `:: PTRINSTALL:` line below is NOT extended for the opposite reason: its pin ends at a literal
    // ` ::`, so a term appended there would red the lane.
    let fold_age = PTRI_FOLD_AGE_MAX_MS.load(Relaxed);
    let drain_gap = PTRI_DRAIN_GAP_MAX_MS.load(Relaxed);
    let panel_busy = PTRI_PANEL_BUSY.load(Relaxed);
    if (reports != 0 || drains != 0) && unaos_kernel::census::on(unaos_kernel::census::PTRINSTALL) {
        serial_println!(
            "[ptrinstall] installs={} reports={} lag_max_ms={} coalesced={} drains={} folds={} fold_age_max_ms={} drain_gap_max_ms={} panel_busy={}",
            installs, reports, lag, coalesced, drains, folds, fold_age, drain_gap, panel_busy
        );
    }
    if unaos_kernel::arch::ms() >= PTRI_LATE_MS && unaos_kernel::census::on(unaos_kernel::census::PTRINSTALL) && !PTRI_LATE_DONE.swap(true, Relaxed) { // QUIETBOOT3 (B352, R80): the late rollup is the `ptrinstall` census too.
        serial_println!(
            ":: PTRINSTALL: installs={} reports={} folds={} lag_max_ms={} coalesced={} drains={} ::",
            installs, reports, folds, lag, coalesced, drains
        );
    }
}

/// PTRINSTALL2 (rmbp-ledger B117) — the PRODUCER-side install of one relative report, x86 only.
///
/// Called by `input_service` for every `Event::Mouse` it takes off `pal::EVENT_QUEUE`, BEFORE the
/// offer/fold decides the report's fate on the channel, so the pointer's POSITION advances at HID rate
/// whatever the render core is doing — the span-flush stall CHOP measured (flight 8, 5.3 : 1) left it
/// frozen for seconds and then folded the backlog into one jump. The delta still travels the channel
/// unchanged: a focused ring-3 app drags by it (`INPUT_EV_MOUSE_REL`, `pack_input`) and
/// `wc_drag_motion` reads the resulting absolute position. Neither the render service's `Mouse` arm
/// nor the router's consumed branch (`pal::cursor::track_routed`, now absolute-only) installs it
/// again, so on the SCHED-X86 split every relative report installs exactly once, here.
///
/// Panel geometry comes from `video::WRITER` with the `is_ready()` guard `track_routed` carried for the
/// same reason: this task has no `pal` in hand, and a framebuffer that is not up yet, or a degenerate
/// panel, is a no-op. `move_rel` is safe from this core while the render core composites — measured by
/// PTRINSTALL (engine.md §PTRINSTALL): `POS` is a masked constant-time spinlock, the sprite claim is
/// `claim_bounded(2 ms)` → `owe_repaint`, `WRITER` is copied, `TABLE` may not block by rule. Charges
/// `PTRI_INSTALLS` under `wc` so the wire reads `installs == reports`.
///
/// ### PTRLAG (rmbp-ledger B134) — "`WRITER` is copied" was true of the HOLD and false of the ACQUIRE
/// The paragraph above accounts for every lock on this path except the one it opens with. `*WRITER.lock()`
/// is a BLOCKING acquire of a raw `unaos_kernel::sync::Mutex` on the PREEMPTIBLE INPUT BAND — the boot-8 shape LOCKFIX
/// removed from `click_pointer_pos` one function over (`arch/x86_64/syscall.rs`, the `WAS
/// WRITER.lock().info()` note) while `video/mod.rs`'s door comment already named the input path as the
/// place that must not make it. PTRINSTALL2 moved the install onto the input core and carried the
/// acquire with it, so from B117 on EVERY relative report began its life waiting on whichever core held
/// the panel — the render core, once per composite and once per flush. That is the pointer waiting on
/// the compositor, at HID rate, in the first statement of the function written to stop it waiting.
///
/// So the read goes through [`ptrlag_panel_wh`]: `video::panel_info_nonblocking`, the counted
/// `try_lock` door, with the last good geometry cached so a refusal DEGRADES rather than waits and the
/// install still happens. Panel geometry changes only on a mode set, so the cached answer is the same
/// answer; what the door removes is the wait, not the number.
#[cfg(target_arch = "x86_64")]
#[inline]
fn x86_ptr_install(dx: i32, dy: i32) {
    // PTRLAG — ⚠ the `not(wc)` arm is the pre-PTRLAG statements VERBATIM, so the knob-off image cannot
    // move (`./arroyo knoboff wc b9edcfa1`, exit 0, quoted in the B134 row). The contention this fix
    // removes is contention with the COMPOSITOR, and without `wc` there is no compositor on x86.
    #[cfg(feature = "wc")]
    let Some((w, h)) = ptrlag_panel_wh() else { return };
    #[cfg(not(feature = "wc"))]
    let (w, h) = {
        let fb = *unaos_kernel::video::WRITER.lock();
        if !fb.is_ready() {
            return;
        }
        let i = fb.info();
        (i.width as i32, i.height as i32)
    };
    if w <= 0 || h <= 0 {
        return;
    }
    unaos_kernel::pal::cursor::move_rel(dx, dy, w, h);
    #[cfg(feature = "wc")]
    PTRI_INSTALLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

// PANEL-HELD-ONE (rmbp-ledger B1110) — `PTRI_PANEL_WH`, this installer's own last-good cell, is retired: the
// held read is `video::panel_wh_held`'s, one cell for every reader; [`ptrlag_panel_wh`] reads that door.

/// PTRLAG — panel reads the installer took as a REFUSAL and absorbed from the door's hold (`video::panel_wh_held`, B1110).
///
/// Reported as `panel_busy=` on the `[ptrinstall]` line, and it is this fix's own witness: every one
/// of these is a report that, before B134, blocked the input band on the core holding the panel.
/// `panel_busy=0` across a whole flight does not mean the fix is wrong — it means that flight never
/// met the contention — so the number is read together with `drain_gap_max_ms`, which says whether
/// the render core was busy enough for a contended read to have been possible at all.
///
/// Not the same population as `[inwedge]`'s `refused`: that census counts every input-path refusal
/// (this one included, since B134 — the installer IS on the input band and `video::panel_census` is
/// where input-path refusals are counted by rule), so `[inwedge] refused` now carries pointer installs
/// beside the router's hints and `wheel_route`'s declines. Subtract `panel_busy` to recover the
/// pre-B134 population.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static PTRI_PANEL_BUSY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// PTRLAG — the installer's panel geometry, through the input path's counted non-blocking door.
///
/// `video::panel_info_nonblocking` is documented there as "the ONE panel acquisition the input path
/// makes: masked, non-blocking, counted", and every other caller degrades rather than waits. So does
/// this one, and it degrades to the strongest answer available: the last geometry this door returned.
/// A cold cache (no successful read yet, i.e. before the panel is attached) is the `None` the
/// pre-PTRLAG `is_ready()` guard returned, and the caller no-ops exactly as it did then.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
#[inline]
fn ptrlag_panel_wh() -> Option<(i32, i32)> {
    // PANEL-HELD-ONE (B1110): the door holds the last good read; this installer keeps its own census of
    // the refusals it absorbed (`panel_busy=`), charged from the door's `refused` field.
    let (w, h, refused) = unaos_kernel::video::panel_wh_held();
    if refused {
        PTRI_PANEL_BUSY.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    // The `is_ready()` half that survives the door: no geometry ever read (or a degenerate panel) is a no-op.
    if w == 0 || h == 0 {
        return None;
    }
    Some((w as i32, h as i32))
}

/// PTRLAG — the installer's geometry door driven across a HELD `WRITER`, on the input task's own core.
///
/// `lockfix_b1_selftest`'s design verbatim (`arch/x86_64/syscall.rs`), one function over and for the
/// defect it was built to catch, because B117 reintroduced that defect in `x86_ptr_install` two weeks
/// after B1 removed it from `click_pointer_pos`. A fixture that only watched `click_pointer_pos` could
/// not see it: the new blocking acquire was in `main.rs`, in the binary crate, where that ladder cannot
/// reach.
///
/// WHY IT IS A GATE AND NOT A TAUTOLOGY. At the pre-PTRLAG code this leg does not FAIL, it HANGS:
/// `*WRITER.lock()` is a non-reentrant `unaos_kernel::sync::Mutex` this very block is holding, on one core. That hang
/// is the boot-8 wedge reproduced with no HID at all, the wall is the bound, and a truncated run is not
/// a pass (QUEUE §5) — so re-introducing the dependency scores RED by construction rather than by a
/// threshold somebody has to choose. This is the go-red the B134 row cites.
///
/// THREE ASSERTIONS. (1) DECLINED — the held read went through the counted door and came back a
/// refusal (`panel_census` refusals moved, and `panel_busy` moved by exactly one, so the refusal was
/// OURS and not a live AP's). (2) ABSORBED — and it still answered, with the primed geometry: a
/// refusal that returned `None` would be a LOST install, which is the failure mode this cache exists
/// to prevent, and it is the half `lockfix_b1_selftest` has no equivalent of. (3) RECOVERED — with
/// nothing held the same call completes a read, the control without which a door hard-wired to refuse
/// would pass (1) and (2) while measuring nothing. `RELEASED_TRIES` is B1's bound for B1's reason: a
/// secondary core holding `WRITER` for its own present makes one non-blocking read refuse, which is a
/// race against the live APs rather than a statement about this kernel.
///
/// Called once, from the input task's dispatch line — the band under test, before any report has been
/// taken, so the priming read is the first thing the installer's door ever did.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "witness"))]
fn ptrlag_selftest() { if unaos_kernel::tests::defer("ptrlag", ptrlag_selftest) { return; } // QUIETBOOT2 (B325, R80): a boot fixture — `tests ptrlag` fires it.
    use core::sync::atomic::Ordering::Relaxed;
    /// PTRLAG — released-half attempts; `lockfix_b1_selftest`'s `RELEASED_TRIES` and its reasoning.
    const RELEASED_TRIES: u32 = 64;
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, Relaxed) {
        return;
    }
    // PRIME. Also the statement of what the held half must be able to answer with.
    let Some((rw, rh)) = ptrlag_panel_wh() else {
        serial_println!(
            ":: PTRLAG: no panel at input dispatch — the installer's door has nothing to cache :: SKIP ::"
        );
        return;
    };
    let (read0, refused0) = unaos_kernel::video::panel_census();
    let busy0 = PTRI_PANEL_BUSY.load(Relaxed);
    // THE HELD HALF. At the pre-PTRLAG code control does not return from this block.
    let held = {
        let _held = unaos_kernel::video::WRITER.lock();
        ptrlag_panel_wh()
    };
    let (_read1, refused1) = unaos_kernel::video::panel_census();
    let busy1 = PTRI_PANEL_BUSY.load(Relaxed);
    // THE RELEASED HALF — the control.
    let mut read2 = read0;
    let mut tries = 0u32;
    while tries < RELEASED_TRIES {
        tries += 1;
        let _ = ptrlag_panel_wh();
        read2 = unaos_kernel::video::panel_census().0;
        if read2 > read0 {
            break;
        }
    }
    let declined = refused1 >= refused0 + 1 && busy1 == busy0 + 1;
    let absorbed = held == Some((rw, rh));
    let recovered = read2 > read0;
    serial_println!(
        ":: PTRLAG: x86_ptr_install geometry across a HELD WRITER — held: refused+{} busy+{} answered={:?} | primed={}x{} | released: read+{} tries={} :: {} ::",
        refused1 - refused0,
        busy1 - busy0,
        held,
        rw,
        rh,
        read2 - read0,
        tries,
        if declined && absorbed && recovered { "PASS" } else { "FAIL" }
    );
}
// =================================================================================================
// BOOT-FOCUS (tail block) — SO14: the SHELL window is front and FOCUSED at the end of the boot cascade.
// =================================================================================================
//
// ## The finding (orin-ledger SO14, out of SO9FIX `63b109f6`)
//
// Peter's expectation of a rendered boot is that he sits down and types at the shell ("i cannot
// launch apps from cmd line"). On render8 he could not: every keystroke went to Quarry.
//
// The cascade's focus order, end to end, is a single call. `desktop_firmware::activate()` mints the
// console window (`desktop_firmware.rs:257`, `KERNEL_OWNER_CONSOLE`), enables the bar (`:312`), arms
// the pulse window (`:393`) and opens Quarry (`:414`) — and of those four steps exactly ONE touches
// focus: `quarry::open()` raises itself through `wm::focus_changed(OWNER)`
// (`video/quarry/live.rs:1804`, and `:1675` on its already-open arm). So `tegra_desk_cascade` returns
// with `FOCUS_ASID` naming Quarry, 0xffffff03. Roughly 8 s later the jd2 pump's phase 2 mints the
// SHELL window (`shellwin_window_open`, `wm::create_at(KERNEL_OWNER_DESKTOP, …)`) and does not
// call `focus_changed` at all.
//
// Before SO9FIX that was invisible: `quarry::key_route` gated on `on_glass()` alone, so it took
// Enter/Backspace/arrows whether or not it held focus, and the defect was scored as Quarry's. SO9FIX
// made the gate `wm::focus_asid() == OWNER && on_glass()` — correct, and it moved the whole question
// here, because the answer to "who holds focus at boot?" was never written down: it fell out of the
// open ORDER. Quarry opens last of the cascade's windows and raises; the shell is minted later and
// does not. The boot therefore ended with the shell window FRONT (its `create_at` z is a fresh
// top-of-stack allocation, `wm.rs:22134`) and NOT focused — front and deaf, which is the exact state
// the operator reads as "the desktop ignores my keyboard".
//
// ## The rule this installs
//
// *At the end of the boot cascade the SHELL window is front and focused.* Quarry stays open and
// stays on the glass (its dock tile lit); it simply does not hold the keyboard it was never given by
// a person. A later click on Quarry focuses it exactly as today — `press_route`'s own
// `wm::focus_changed(OWNER)` (`live.rs:2135`) is untouched, and so is `open()`'s, so an
// operator-LAUNCHED Quarry still comes to the front. Only the BOOT-time order is decided here.
//
// ## Why this call site and not the tail of `tegra_desk_cascade`
//
// Because the witness has to name a window. At the end of `tegra_desk_cascade` the shell row does not
// exist yet — the pump mints it ~8 s later — so a `focus_changed` there could only move `FOCUS_ASID`
// to an ASID that owns nothing (`focus_changed` raises nothing in that case, by its own doc), and the
// line would read `win=0` on every boot that works. Sited on the SHELL MINT, the call is the last
// step of the boot's window sequence by construction: it runs after the last window is minted,
// whatever order the earlier steps ran in, and it reports the id it focused.
//
// ## x86 — ONE OS, and nothing to change there
//
// The rule already holds on x86, and it holds for a reason rather than by luck. `desktop_uefi`'s
// activation opens no file manager (`quarry::open()` has exactly one boot caller tree-wide,
// `desktop_firmware.rs:414`, and `video/mod.rs:657` gates `pub mod desktop_firmware` on aarch64 only), and
// the one thing x86 DOES launch at desktop-ready — `DESKTOP_APP` / STAT.ELF — is spawned into a slot
// marked `SLOT_NO_AUTOFOCUS` (`arch/x86_64/syscall.rs:16315`/`:16347`) precisely so it cannot take
// the focus the operator has not given it. So on x86 `FOCUS_ASID` is still 0 — the SHELL slot — when
// `x86_render_service` mints its `KERNEL_OWNER_DESKTOP` shell window, and the shell has the keyboard.
// No `video/` file is touched by this arc; the divergence was aarch64's alone.
//
// LINE-NEUTRAL: tail append (nothing is below it, so no panic `Location` moves), one same-line fold
// at the call site.

/// BOOT-FOCUS (SO14) — has the boot focus already been placed? One-shot: [`tegra_boot_focus`] is
/// called from a `let` binding in a pump that never returns, so a second entry is a future
/// call site rather than a boot event — and it must not be able to yank focus back to the shell out
/// from under an operator who has since clicked somewhere else.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
static TEGRA_BOOT_FOCUS_DONE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// BOOT-FOCUS (SO14) — **give the SHELL window the front of the stack and the keyboard, once, at the
/// end of the boot cascade.**
///
/// `wm::focus_changed(KERNEL_OWNER_DESKTOP)` and nothing else: the same single call the click path
/// makes for this row (`orin_shell_reopen_drain`'s already-live arm, and the router's kernel-furniture
/// arm `arch/aarch64/syscall.rs:14401`). It raises every row that owner holds above `SHELL_Z`,
/// re-damages the loser so the focus highlight moves, and composites before it returns — so the
/// change is on the glass at the seam rather than at the next event.
///
/// Not `focus_changed(0)`: that is the SHELL ARM, which parks every window below `SHELL_Z` — it would
/// take the console window, the pulse window and Quarry off the glass at boot. The Orin's shell is a
/// WINDOW (`KERNEL_OWNER_DESKTOP`), and focusing a window is what this needs to say.
///
/// `None` — the scene minted no shell window (`no-scene`, `alloc`, `geometry`: `shellwin_window_open`
/// has already named which on the line above) — is `-> NO-SHELL` and NO focus change. There is no row
/// to focus, and the alternatives are both wrong: `focus_changed(0)` would park the scene, and leaving
/// Quarry focused is at least the state the operator can fix with one click.
#[cfg(all(target_arch = "aarch64", feature = "deskcascade"))]
fn tegra_boot_focus(win: &Option<ShellWin>) {
    use core::sync::atomic::Ordering;
    use unaos_kernel::video::wm;
    if TEGRA_BOOT_FOCUS_DONE.swap(true, Ordering::AcqRel) {
        serial_println!(
            "[deskcascade] boot-focus REFUSE reason=already-placed held={:#x} (one-shot: the boot focus is placed once, and a second pass would pull focus back from wherever the operator has since put it)",
            wm::focus_asid()
        );
        return;
    }
    let held = wm::focus_asid();
    let Some(w) = win.as_ref() else {
        unaos_kernel::bootlog_println!(
            "[deskcascade] boot-focus target=shell asid={:#x} win={} held={:#x} -> NO-SHELL (this scene minted no shell window — the decline and its reason are on the line above — so there is no row to focus and focus is left exactly where the cascade put it)",
            wm::KERNEL_OWNER_DESKTOP,
            wm::WIN_NONE,
            held
        );
        return;
    };
    wm::focus_changed(wm::KERNEL_OWNER_DESKTOP);
    unaos_kernel::bootlog_println!(
        "[deskcascade] boot-focus target=shell asid={:#x} win={} held={:#x} now={:#x} -> FOCUSED (SO14: the cascade's last focus call is quarry::open's own raise, ~8 s before this line, so the shell was minted front and DEAF — every Enter and Backspace bound by quarry::key_route. Quarry stays open and on the glass, unfocused; clicking it focuses it as before)",
        wm::KERNEL_OWNER_DESKTOP,
        w.id,
        held,
        wm::focus_asid()
    );
}

/// BOOT-FOCUS (SO14) — the knob-off twin. Without `deskcascade` there is no scene and no shell row
/// (`shellwin_window_open` is the `#[inline(always)] None` twin), so the folded call at the mint
/// site emits zero instructions and the image is byte-identical.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "deskcascade")))]
#[inline(always)]
fn tegra_boot_focus(_win: &Option<ShellWin>) {}

// ============================================================================================
// RENDCONV — THE CONVERGED RENDER PASS (LEDGER S7, design `docs/dev/evidence/orin14/S7-CONVERGENCE.md`)
// ============================================================================================
//
// The GATE-FAMILY ruling this answers: `render_service`, `x86_render_service` and
// `orin_render_service` are ONE function written three times; the shared part is the pass loop; the
// axes that differ are HOW THE PASS WAITS and WHO OWNS INPUT. `render_pass` above IS that loop — it
// is the Pi member converted IN PLACE, which is why nothing in it moved a line (PARITY §5.3: the
// knob-off `kernel8.img` is this track's standing byte-identity proof and panic `Location` records
// embed source lines, so the conversion had to be line-for-line or it would have had to be
// re-baselined for a reason that has nothing to do with the arc).
//
// EVERYTHING NEW LIVES HERE, AT THE FILE TAIL, FOR THE SAME REASON: an item appended below the last
// existing line shifts no `Location` in the file, so the two images `./arroyo knoboff` measures (the
// x86_64 and aarch64-virt kernels) cannot move on account of this block existing. Measured, not
// argued — see the RENDCONV section of `docs/dev/OS/08_VIDEO/engine.md` for the verdicts.
//
// WHY THE BODY STAYS IN `main.rs` AND NOT IN `video/`. The pass calls items private to this binary
// crate that the `unaos_kernel` library cannot see: `handle_key`, `open_shell_window`,
// `click1_dispatch`, `serfocus_witness`, `shellwin_service_rearm`, `console_launch_drain`,
// `desktop_owns_backdrop`, and the `GUI_CHANNEL` / `GUI_RECV` / `SERIAL_WAKE_PENDING` statics.
// Moving it into `video/render.rs` would mean lifting the shell's whole key path into the library
// first, which is a different and larger arc (S7-CONVERGENCE §3.3, unchanged by this landing).

/// RENDCONV — **what a pass was woken for.** `Input` carries the event the pass is to dispatch;
/// `Tick` is the furniture cadence (the status-strip pulse on this member) and carries nothing.
///
/// A fourth state the design proposed — `Retire`, the x86 revenant order — is deliberately NOT a
/// variant here, and that is a CODE-WINS amendment to S7-CONVERGENCE §3.1 rather than an omission.
/// A retiring instance must NOT unwind: `wm`'s rows hold raw pointers into the pass's own locals
/// (the shell store's heap buffer, the panel `Screen`), and the whole reason those are flat locals
/// in a never-returning task is to keep them alive for the rows' lifetime. A `Wake::Retire` the
/// BODY handled would have to park without returning anyway, so the park belongs where the epoch is
/// read — inside the discipline's own `wait`, which simply never hands a pass back. One fewer
/// variant, one fewer arm in the body, and the invariant is enforced by the type rather than by a
/// comment asking the next reader not to `return`.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
enum Wake {
    Input(unaos_kernel::pal::Event),
    Tick,
}

/// RENDCONV — **THE WAITING AXIS**, one impl per wait discipline, named for the discipline and
/// never for a board (R16: this file compiles on both arches, so a board name in it is a defect).
///
/// `wait` blocks, folds or polls — whatever this member's primitive is — and answers what woke the
/// pass. It may also never answer, which is how a superseded instance retires (see `Wake`).
///
/// `census` is the per-pass report: `presented` is whether the pass composited the panel, `cyc` is
/// what the pass cost. Both are facts the PASS owns; everything else a member's witness needs is
/// the impl's own state.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
trait RenderWait {
    fn wait(&mut self) -> Wake;
    fn census(&mut self, presented: bool, cyc: u64);
}

/// RENDCONV — the BLOCKING-CHANNEL discipline: `GUI_CHANNEL.recv()` parks the task (`STATE_BLOCKED`,
/// `switch_context` to the scheduler), so an idle render core is off the run queue entirely and
/// burns nothing. Woken by a `post` from `gui_send`: the input task's USB pump, the status strip's
/// `Event::Timer` pulse, and the serial wake token.
///
/// It carries the `[sched6]` accumulators that used to be locals of the pass body. They are plain
/// (non-atomic) fields on purpose and that is not an oversight: this task is the sole owner of the
/// render core and the sole reader of these four numbers. The x86 member's twin counters CANNOT be
/// locals for the opposite reason — a re-homed instance has to continue a dead instance's numbers —
/// which is exactly why the census is a hook on the discipline and not a block in the body.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
struct ChannelWait {
    passes: u64,
    composites: u64,
    cyc: u64,
    last_ms: u64,
}

#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
impl ChannelWait {
    fn new() -> Self {
        // `last_ms` is seeded from the same clock the census gate reads, at task start, exactly as
        // the `s6_last_ms` local it replaces was.
        Self { passes: 0, composites: 0, cyc: 0, last_ms: unaos_kernel::arch::ms() }
    }
}

#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
impl RenderWait for ChannelWait {
    fn wait(&mut self) -> Wake {
        // The pass count is charged HERE rather than in the body: a pass is exactly a wake, and the
        // discipline is what knows when one happened. `GUI_RECV` is the GUI-CLICK-2 depth ledger and
        // is charged on the same event, on the same line it always was.
        let ev = GUI_CHANNEL.recv();
        GUI_RECV.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        self.passes += 1;
        // The strip pulse posts an `Event::Timer`; that IS this member's furniture cadence, so it is
        // mapped to `Wake::Tick` and the body's old `Event::Timer` arm is the outer `Wake::Tick` arm.
        // Every other event is the pass's to dispatch, unchanged and in arrival order.
        match ev {
            unaos_kernel::pal::Event::Timer => Wake::Tick,
            other => Wake::Input(other),
        }
    }

    fn census(&mut self, presented: bool, cyc: u64) {
        if presented {
            self.composites += 1;
        }
        self.cyc += cyc;
        // Rate-limited [sched6] witness: incoming pass rate vs presented-composite rate + mean pass
        // cost over the window (proves the pacing — presents track real activity, not the event
        // rate). VERBATIM from the body it moved out of: same clock, same 5 s span, same field
        // order, same `span.max(1)` divisors, same trailing `PSTRIP_PERIOD_MS` term.
        let now = unaos_kernel::arch::ms();
        let span = now.wrapping_sub(self.last_ms);
        if span >= 5000 {
            let passes_per_s = self.passes.saturating_mul(1000) / span.max(1);
            let comps_per_s = self.composites.saturating_mul(1000) / span.max(1);
            let mean_cyc = self.cyc / self.passes.max(1);
            serial_println!(
                // PULSE-4: the strip's cadence moved to 4 Hz; this witness's own 5 s span is
                // deliberately UNCHANGED (wire volume). The label names the strip's rate, not this
                // line's, so it tracks `PSTRIP_PERIOD_MS` rather than restating a stale literal.
                "[sched6] passes={}/s composites={}/s mean={} cyc/pass (dirty-paced strip@{}ms)",
                passes_per_s,
                comps_per_s,
                mean_cyc,
                unaos_kernel::ui_status::PSTRIP_PERIOD_MS
            );
            // SCHED-PRIO: the dispatch-share line, emitted on `[sched6]`'s cadence and immediately
            // after it, so a capture reads "composites=N/s" and "who won the dispatches that
            // produced them" as one pair.
            unaos_kernel::arch::sched::prio_witness(); #[cfg(feature = "witness")] unaos_kernel::arch::sched::stk_probe("render:pass"); // SHELLUP — the render task's own kernel-stack HIGH-WATER on `[sched6]`'s ~5 s cadence, the instrument half of the `RENDER_STACK_SIZE` fix at the spawn site. `witness`-gated exactly as every other `[u7stk]` probe, so the plain `./arroyo kernel8` media build carries none of it. ⚠ FOLDED, `#[cfg]` on the statement — PARITY §5.3. The label is subsystem-named (`render:pass`), never board-named (R16 / LEDGER S6).
            self.passes = 0;
            self.composites = 0;
            self.cyc = 0;
            self.last_ms = now;
        }
    }
}

/// RENDCONV — the Pi member, now a SHIM: build the discipline, run the shared pass. The `cfg` and
/// the spawn site (`spawn_prio("render", …, render_cpu, PRIO_SERVICE)`) are untouched, so nothing
/// about how this task is created, named, prioritised or homed changed with the convergence.
///
/// The `[rendconv]` line is the arc's reachability witness and it is printed by the SHIM rather than
/// by the shared body, for the byte-identity reason the block header gives: a line inside
/// `render_pass` would have moved the pass body, and a line inside a body that x86 will also compile
/// (M2) would move the `knoboff` images for a witness rather than for the arc. It names the
/// discipline, which is the one thing a capture could not otherwise recover once the three members
/// are one body — `wait=channel` is the member, `input=owned` is the other axis.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn render_service(_: usize) {
    serial_println!(
        "[rendconv] service=render wait=channel input=owned family=3 -> RENDER-CONVERGED == witness ::"
    );
    render_pass(&mut ChannelWait::new());
}

// ── ARMUSERS (rmbp-ledger B188; orin-ledger A91; rmbp-ledger B169's aarch64 half) ──────────────────
// THE SITE, measured at 98fd8e66. `fs::users::service()` is called from exactly three places in this
// file, each a storage-ready pass: the `usbdebug` terminal loop, the SHARED main loop that ends
// `kernel_main` (x86 reaches it only when the SCHED-X86 handoff to `run_bsp` is not taken; the aarch64
// virt GICv2 boot lives in it), and `usb_pump`. The login screen's four ignition sites are the Pi `render_pass`
// (`baremetal`), `x86_render_service` (x86), `tegra_desk_arm` (`tegradesk`) and the tegra cascade
// (`tegra`). The virt GICv3 boot (`UNAOS_GICV3=1`, which `UNAOS_VIRT_EL0=1` needs — the EL0 regime is
// installed only on the JC3 drop) reaches none of the seven: inside `if gic::is_v3()` (cfg
// `all(aarch64, not(pi), not(tegra))`) it drops EL2 -> EL1 and diverges into `run_capstone_boot_core`,
// which never returns, BEFORE `arch::pci::init` has brought up the xHCI that carries the stick. So on
// that lane no block device ever registers and nothing calls the service; the login line of the virt
// lane was CAPSTONE-only.
//
// THE PASS. The same per-pass body the shared main loop runs for storage — the xHCI loan's seven
// services, then `users::service` — run BOUNDED and SYNCHRONOUS at EL2 before the drop, the shape
// `virtio_net::vnet_bringup` already takes on this branch. It stops the moment `users::serviced()`
// latches (the store loaded and the `loginst` chain ran, or the service's own refusal bound spoke),
// or at the wall. One pass per millisecond: `service`'s refusal bound counts PASSES (4096), and a
// tight loop would spend it in microseconds where the main loop spends one GUI frame per pass.
//
// THE SCREEN. The ignition is the SO43 seam, never a console route: the screen opens iff a desktop
// exists. This image compiles none — the menu bar the tegra site reads back (`menubar::enabled()`)
// and the console route (`fbcon::console_is_routed()`) are both gated
// `any(all(x86_64, wc), all(aarch64, desktop_firmware))` and `desktop_firmware` is not armable on
// virt — so `desktop_up=false` is a compile-time fact, not a local inferred from control flow, and
// the seam prints `-> HELD` on the wire instead of the lane saying nothing about its screen.
#[cfg(all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra"), feature = "login", not(feature = "skip_xhci")))]
fn virt_users_pass(dtb_addr: u64, dtb_size: usize) {
    const WALL_MS: u64 = 60_000;
    unaos_kernel::arch::pci::init(dtb_addr, dtb_size);
    let t0 = unaos_kernel::arch::ms();
    let mut passes: u64 = 0;
    while !unaos_kernel::fs::users::serviced() && unaos_kernel::arch::ms().saturating_sub(t0) < WALL_MS {
        if let Ok(mut xhci) = unaos_kernel::drivers::xhci::claim() {
            xhci.poll_events();
            xhci.service_ftdi();
            xhci.service_storage();
            xhci.service_hubs();
            xhci.service_hid_setproto();
            xhci.service_slot_disposal();
            xhci.service_enum();
        }
        unaos_kernel::fs::users::service();
        passes += 1;
        let t = unaos_kernel::arch::ms();
        while unaos_kernel::arch::ms() == t {
            core::hint::spin_loop();
        }
    }
    serial_println!(
        "[armusers] virt storage pass serviced={} passes={} ms={} block={} wall={} (EL2, before the JC3 drop; rmbp-ledger B188)",
        unaos_kernel::fs::users::serviced(),
        passes,
        unaos_kernel::arch::ms().saturating_sub(t0),
        if unaos_kernel::drivers::block::info().is_some() { "up" } else { "none" },
        WALL_MS
    );
    unaos_kernel::fs::users::screen_open_at_ignition(false, false);
}

// ── RASTWIN-ARMED (PISPEC, pi-ledger PI23) ───────────────────────────────────────────────────────
// PIWM cause C (docs/dev/evidence/piwm/PIWM.md §4): on a `desktop_firmware` + `pirast` build the
// handoff-line call opened the RASTWIN 3D row (owner `KERNEL_OWNER_BASE + 0x61`) while u7-launch's
// witness cascade was compositing on the APs, and since RASTWIN's park (`28bcd764`) that row stays on
// the desktop for the boot: `[wc-iso] close-iso … forced=0x101018/false -> FAIL` (RW_CLEAR). The move:
// the SHELLWIN-PI mint arm in `render_pass` (the first pass where `video::desktop_firmware::armed()`
// reads true, i.e. after `:: DESK: desktop armed`) calls this on its existing `let info` line, and it
// spawns `rast_demo_maybe` ONCE on a load-balanced kernel task. Never inline — 90 paced frames (~3 s)
// would stall the render pass — and never twice: the mint arm re-fires on a shell quit + relaunch,
// the latch does not. The task stack is SIZED: the demo opens and composites a `wm` row from it, and
// the same chain measured `hw=23232` > 16 KiB on the Orin (`TEGRA_JD2_STACK_SIZE`'s note). The tegra
// call on `tegra_early_stop`'s terminus line is unchanged; every other build gets the inline no-op.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "desktop_firmware", feature = "pirast"))]
fn rast_demo_armed_once() {
    static STARTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, core::sync::atomic::Ordering::AcqRel) {
        return;
    }
    unaos_kernel::arch::sched::spawn_stack(
        "rastwin",
        rast_demo_task,
        0,
        unaos_kernel::arch::sched::CPU_AUTO,
        RAST_TASK_STACK_SIZE,
    );
}

#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "desktop_firmware", feature = "pirast"))]
fn rast_demo_task(_: usize) {
    rast_demo_maybe();
}

/// The RASTWIN-ARMED task's kernel stack: the measured 32 KiB the render-path tasks use.
#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "desktop_firmware", feature = "pirast"))]
const RAST_TASK_STACK_SIZE: usize = 32 * 1024;

#[cfg(all(target_arch = "aarch64", feature = "baremetal", feature = "desktop_firmware", not(feature = "pirast")))]
#[inline(always)]
fn rast_demo_armed_once() {}

// ── PREEMPTOFFARMCURSORMOVE (zenbook-ledger Z85, BP-cores-23) — the router's cursor span on the Pi is preempt-off with PSTATE.I as
// the caller had it (was `without_interrupts`). The mask existed only so the router could not be switched out while it held a
// panel lock (INWEDGE / LOCKFIX, above). Inside: `pal::cursor::move_rel` / `set_abs` (POS under its own mask), the
// `pal_*_hint` reads (`panel_info_nonblocking`, masked try_lock), `video::cursor::repaint_deferred` (SPRITE through
// `claim_bounded`, a 2 ms bounded retry; WRITER through `panel_snapshot`, the copy only). Nothing yields: on `desktop_firmware`
// `repaint_on_move`'s `repaint()` prints (fbcon try_lock, a present through `comp_gate_pass`, a bounded spin then a fold) and
// `repair` takes TABLE (masked holders). No aarch64 ISR (SGI, `timer::on_tick`, PL011 RX) waits on SPRITE or WRITER: in IRQ
// context those doors try once. The inner acquires run exactly as they already do inside COMPGATE's pass, which holds this same
// count at I=1 (`video/wm.rs` `comp_gate_pass`). Counted in the aarch64 audit's `converted=` (sched.rs `CONVERTED_CURSORMOVE`).
// No QEMU line reaches the span (virt does not compile the router; raspi4b has no HID; `input_router_selftest` skips it via
// `ROUTER_SELFTEST`): the Pi bench with a USB mouse under a focused EL0 app is the witness. At the tail: no line above moves.

/// PREEMPTOFFARMCURSORMOVE: `f` under `preemptoff::scoped` (COMPGATE's count, taken masked; PSTATE.I as the caller had it). One
/// fn, not Z83's pair: the router is compiled only on aarch64 + `baremetal`, so a masked arm would have no caller.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn cursormove_span<R>(f: impl FnOnce() -> R) -> R {
    unaos_kernel::arch::sched::preemptoff::scoped(f)
}

// ── F39HIDCENSUSPI (rmbp-ledger B1159, BP-input-11) — HID-CENSUS-PI: the Pi's bracketed HID pass rolls the [hid] census. FILE-TAIL.
// `hidstall::census_minute`'s only periodic caller is `video::lag`'s roll, live only on x86 `wc` (`lag::ON`), so the Pi's
// pass (B1124: `usb_pump` on metal, c3; `input_service`'s poll-nap on QEMU raspi4b, exclusive on `timer::is_live()`) never
// printed the census or B1124's `[hid] gap split`. Both bracket lines now call `hid_census_roll` mid-pass, before
// `pass_done`, and it hands the minute to B1152's ONE pump-side road, `hidstall::census_minute_on_pump`, which moves the
// pass stamps past its own synchronous ~42 ms print. The Pi loop has no sweep counter (the Orin's `% 240`), so the cadence
// is the wall clock it already reads: `arch::ms()` (CNTVCT, live on metal and under raspi4b). One writer per boot, relaxed.
// `who=` is live on metal (c3's 250 Hz tick votes through `hid_wait_tick`), `?` on raspi4b (no tick IRQ).

/// F39HIDCENSUSPI (B1159): the last census roll's `arch::ms()`; 0 = not yet armed.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static HID_CENSUS_ROLL_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// F39HIDCENSUSPI (B1159): called mid-pass by the Pi's hid pump. The first pass arms the stamp; every >= 60 s after it one
/// `hidstall::census_minute_on_pump`. Cost per pass: one counter read and one relaxed load.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn hid_census_roll() {
    use core::sync::atomic::Ordering::Relaxed;
    let now = unaos_kernel::arch::ms();
    let last = HID_CENSUS_ROLL_MS.load(Relaxed);
    if last == 0 {
        HID_CENSUS_ROLL_MS.store(now.max(1), Relaxed);
        return;
    }
    if now.wrapping_sub(last) >= 60_000 {
        HID_CENSUS_ROLL_MS.store(now.max(1), Relaxed);
        unaos_kernel::hidstall::census_minute_on_pump();
    }
}
