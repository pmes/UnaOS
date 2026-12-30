// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CHARTER: Kernel — driver (physical memory: a bench instrument, off unless UNAOS_HEAPPROBE)
//
// HEAPPROBE (LEDGER SR10721) — one boot of the bench Pi that answers one question: does anything we do not know of write
// in the memory a 256 MiB heap would take? Before the heap is placed it prints what the firmware says about memory. Then
// it keeps `[LO, HI)` out of the frames pool, fills what is free there with a pattern and, once the desktop, USB and the
// network have been up for a minute, reads it back and prints ONE line, `[heapprobe] readback …`.
//
// It writes only to the pieces of `[LO, HI)` that `frames::probe_pieces` calls free: RAM, not reserved, not the heap. The
// heap keeps the place and size it has without the probe; where the two meet (QEMU raspi4b's 256 MiB heap) the probe has
// nothing to fill and says SKIP. How to run it: docs/dev/evidence/heapsize/metal.md.

use crate::arch::{cache, fdt_tegra, mailbox};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

pub const LO: u64 = 96 << 20;
pub const HI: u64 = 288 << 20;
/// How long all three must have run, and how long after the desktop the readback stops waiting for USB or the network.
const SOAK_MS: u64 = 60_000;
const WAIT_MS: u64 = 300_000;
const MAX: usize = 16;

struct Pieces(UnsafeCell<[(u64, u64); MAX]>);
// Written once by `fill` on the boot core before SMP; `N`'s Release store publishes it to the render task.
unsafe impl Sync for Pieces {}
static PIECES: Pieces = Pieces(UnsafeCell::new([(0, 0); MAX]));
static N: AtomicUsize = AtomicUsize::new(0);
static ALL_UP: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicBool = AtomicBool::new(false);

/// The word that belongs at `pa`: its own address, spread over all 64 bits, so a copy from elsewhere does not pass.
fn word(pa: u64) -> u64 {
    pa.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5AA5_C33C_0FF0_9669
}

/// Before the heap is placed (nothing here allocates): every source of the memory map, as the firmware gives it.
pub fn report(dtb: (u64, usize), fb: (u64, usize)) {
    unsafe extern "C" { static __stack_top: u8; }
    serial_println!("[heapprobe] image end={:#x}", &raw const __stack_top as u64);
    serial_println!("[heapprobe] dtb at={:#x} bytes={:#x}", dtb.0, dtb.1);
    let mut v = [(0u64, 0u64); 32];
    for (what, reserved) in [("memory", false), ("reserved-memory", true)] {
        let mut capped = false;
        let n = fdt_tegra::mem_banks(dtb.0, dtb.1, reserved, &mut v, &mut capped);
        for &(a, l) in &v[..n] { serial_println!("[heapprobe] {} base={:#x} bytes={:#x}", what, a, l); }
        serial_println!("[heapprobe] {} entries={} capped={}", what, n, capped as u8);
    }
    let mut capped = false;
    let n = fdt_tegra::mem_reserve(dtb.0, dtb.1, &mut v, &mut capped);
    for &(a, l) in &v[..n] { serial_println!("[heapprobe] memreserve base={:#x} bytes={:#x}", a, l); }
    serial_println!("[heapprobe] memreserve entries={} capped={}", n, capped as u8);
    for (what, got) in [("arm", mailbox::get_arm_memory()), ("vc", mailbox::get_vc_memory())] {
        match got {
            Some((a, l)) => serial_println!("[heapprobe] mailbox {} base={:#x} bytes={:#x}", what, a, l),
            None => serial_println!("[heapprobe] mailbox {} none", what),
        }
    }
    serial_println!("[heapprobe] framebuffer base={:#x} bytes={:#x}", fb.0, fb.1);
}

/// At `frames::init`, after the pool is built without `[LO, HI)` and before anything is taken from it.
pub fn fill() {
    let v = unsafe { &mut *PIECES.0.get() }; // boot core, before SMP, the one writer
    let n = crate::frames::probe_pieces(LO, HI, v);
    let mut bytes = 0;
    for &(a, e) in &v[..n] {
        for pa in (a..e).step_by(8) {
            // RAM of the identity map that no pool, no heap and no reserve holds (`probe_pieces`).
            unsafe { core::ptr::write_volatile(pa as *mut u64, word(pa)) };
        }
        // To RAM, and out of the cache: a dirty line written back later would hide a foreign write.
        cache::clean_invalidate_range(a as usize, (e - a) as usize);
        serial_println!("[heapprobe] filled [{:#x},{:#x})", a, e);
        bytes += e - a;
    }
    if n == 0 {
        serial_println!("[heapprobe] readback SKIP reason=nothing-free range=[{:#x},{:#x}) (the heap or a reserve holds it, or there is no RAM figure)", LO, HI);
        DONE.store(true, Ordering::Relaxed);
    } else {
        serial_println!("[heapprobe] filled bytes={:#x} of {:#x}; the readback line comes a minute after desktop, usb and network are up", bytes, HI - LO);
    }
    N.store(n, Ordering::Release);
}

fn usb_up() -> bool {
    #[cfg(feature = "piusb")]
    return crate::arch::piusb::enumerated();
    #[cfg(not(feature = "piusb"))]
    false
}

fn net_up() -> bool {
    #[cfg(feature = "genet")]
    return crate::net_phy::settled_ipv4().is_some();
    #[cfg(not(feature = "genet"))]
    false
}

/// The render task's paced pass (`frames::desktop_tick`); `desk` = `cnt_ms` when the desktop came up, 0 before.
pub fn tick(desk: u64) {
    if desk == 0 || DONE.load(Ordering::Relaxed) {
        return;
    }
    let now = crate::frames::cnt_ms();
    let (usb, net) = (usb_up(), net_up());
    if usb && net && ALL_UP.load(Ordering::Relaxed) == 0 {
        ALL_UP.store(now, Ordering::Relaxed);
        serial_println!("[heapprobe] desktop, usb and network are up; readback in {} s", SOAK_MS / 1000);
    }
    let up = ALL_UP.load(Ordering::Relaxed);
    let due = if up != 0 { now.saturating_sub(up) >= SOAK_MS } else { now.saturating_sub(desk) >= WAIT_MS };
    if !due || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let v = unsafe { &(&*PIECES.0.get())[..N.load(Ordering::Acquire)] }; // written before SMP, never again
    let (mut bytes, mut count, mut first, mut last) = (0u64, 0u64, None, 0u64);
    for &(a, e) in v {
        // No line of the range is dirty (`fill` cleaned it, nothing of ours writes it): this drops what was prefetched,
        // so the reads below come from RAM.
        cache::invalidate_range(a as usize, (e - a) as usize);
        for pa in (a..e).step_by(8) {
            let got = unsafe { core::ptr::read_volatile(pa as *const u64) };
            if got != word(pa) {
                count += 1;
                last = pa;
                if first.is_none() { first = Some((pa, got)); }
            }
        }
        bytes += e - a;
    }
    let soak = now.saturating_sub(if up != 0 { up } else { desk }) / 1000;
    match first {
        None => serial_println!("[heapprobe] readback UNCHANGED bytes={:#x} soak_s={} desktop=1 usb={} net={}", bytes, soak, usb as u8, net as u8),
        Some((pa, got)) => serial_println!(
            "[heapprobe] readback CHANGED first={:#x} words={} last={:#x} want={:#x} got={:#x} bytes={:#x} soak_s={} desktop=1 usb={} net={}",
            pa, count, last, word(pa), got, bytes, soak, usb as u8, net as u8
        ),
    }
}
