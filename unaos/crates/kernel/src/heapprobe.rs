// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CHARTER: Kernel — driver (physical memory: a bench instrument, off unless UNAOS_HEAPPROBE)
//
// HEAPPROBE (LEDGER SR10721) — one boot of the bench Pi that answers one question: does anything we do not know of write
// in the memory a grown heap would take? Before the heap is placed it prints what the firmware says about memory. Then it
// keeps `frames::probe_range` (the window the heap would grow to, 32..288 MiB on the bench) out of the frames pool and
// fills what is free there with a pattern. From the desktop on it reads the range back EVERY MINUTE, for as long as the
// machine runs, and prints one numbered line each time, `[heapprobe] readback <n> …`. The last line is the strongest.
//
// It writes only to the pieces of that range that `frames::probe_pieces` calls free: RAM, not reserved, not the heap. The
// heap is held at 48 MiB in every build that carries the probe, so QEMU runs the same path as the board. It sees a write
// only if it lands between the fill and a readback and changes the word. How to run it:
// docs/dev/evidence/heapsize/metal.md.

use crate::arch::{cache, fdt_tegra, mailbox};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// From one readback to the next; the first comes this long after the desktop.
const EVERY_MS: u64 = 60_000;
const WORDS: usize = 4096 / 8;
const MAX: usize = 16;

struct Pieces(UnsafeCell<[(u64, u64); MAX]>);
// Written once by `fill` on the boot core before SMP; `N`'s Release store publishes it to the render task.
unsafe impl Sync for Pieces {}
static PIECES: Pieces = Pieces(UnsafeCell::new([(0, 0); MAX]));
static N: AtomicUsize = AtomicUsize::new(0);
/// Readbacks done. The render task alone takes them.
static DONE: AtomicU64 = AtomicU64::new(0);
/// The first foreign write seen: address, what stood there, the words changed then, the number of that readback (0 = none
/// yet). And our own stray writes: the first address and the words so far. Kept for every later line.
static FOREIGN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static OURS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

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

/// At `frames::init`, after the pool is built without the range and before anything is taken from it.
pub fn fill() {
    let v = unsafe { &mut *PIECES.0.get() }; // boot core, before SMP, the one writer
    let (lo, hi) = crate::frames::probe_range();
    let n = crate::frames::probe_pieces(lo, hi, v);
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
        serial_println!("[heapprobe] readback SKIP reason=nothing-free range=[{:#x},{:#x}) (the heap or a reserve holds it, or there is no RAM figure)", lo, hi);
    } else {
        serial_println!("[heapprobe] filled bytes={:#x} range=[{:#x},{:#x}); the heap's own 48 MiB is not filled", bytes, lo, hi);
    }
    N.store(n, Ordering::Release);
}

/// A device is in use now, not merely looked for.
fn usb_now() -> bool {
    #[cfg(feature = "piusb")]
    return crate::arch::piusb::device_in_use();
    #[cfg(not(feature = "piusb"))]
    false
}

/// The cable is in now and a DHCP server gave us our address; the static fallback does not count.
fn net_now() -> bool {
    #[cfg(feature = "genet")]
    return crate::arch::genet::netinfo().is_some_and(|i| i.leased && i.link_up);
    #[cfg(not(feature = "genet"))]
    false
}

/// The render task's paced pass (`frames::desktop_tick`); `desk` = `cnt_ms` when the desktop came up, 0 before.
pub fn tick(desk: u64) {
    let n = DONE.load(Ordering::Relaxed) + 1;
    let pieces = N.load(Ordering::Acquire);
    let now = crate::frames::cnt_ms();
    if desk == 0 || pieces == 0 || now.saturating_sub(desk) < n * EVERY_MS {
        return;
    }
    DONE.store(n, Ordering::Relaxed);
    let v = unsafe { &(&*PIECES.0.get())[..pieces] }; // written before SMP, never again
    let (mut bytes, mut count, mut first, mut last) = (0u64, 0u64, None, 0u64);
    for &(a, e) in v {
        for page in (a..e).step_by(4096) {
            // Two looks. The first goes through the cache, so it sees a line one of our cores wrote and RAM has not got
            // yet. Then the page is dropped from the cache, and the second look is at RAM, where a device or the firmware
            // writes. Wrong in the first look only: our own late write. Wrong in RAM: anyone's, ours too if it got there.
            let mut wrong = [0u64; WORDS / 64];
            for i in 0..WORDS {
                let pa = page + i as u64 * 8;
                if unsafe { core::ptr::read_volatile(pa as *const u64) } != word(pa) { wrong[i / 64] |= 1 << (i % 64); }
            }
            cache::invalidate_range(page as usize, 4096);
            for i in 0..WORDS {
                let pa = page + i as u64 * 8;
                let got = unsafe { core::ptr::read_volatile(pa as *const u64) };
                if got != word(pa) {
                    count += 1;
                    last = pa;
                    if first.is_none() { first = Some((pa, got)); }
                } else if wrong[i / 64] >> (i % 64) & 1 == 1 && OURS[1].fetch_add(1, Ordering::Relaxed) == 0 {
                    OURS[0].store(pa, Ordering::Relaxed);
                }
            }
        }
        bytes += e - a;
    }
    if let Some((pa, got)) = first {
        if FOREIGN[3].load(Ordering::Relaxed) == 0 {
            for (slot, x) in FOREIGN.iter().zip([pa, got, count, n]) { slot.store(x, Ordering::Relaxed); }
        }
    }
    // What was true at this readback, not earlier. The device services start once somebody has logged in, so that is `user`.
    let (user, usb, net) = (crate::boot::services_up(), usb_now(), net_now());
    let since = now.saturating_sub(desk) / 1000;
    let weak = if user && usb && net { "" } else { " WEAK:" };
    let (w1, w2, w3) = (
        if user { "" } else { " nobody-logged-in" },
        if usb { "" } else { " no-usb-device-in-use" },
        if net { "" } else { " no-network-lease" },
    );
    let [pa, got, words, at] = [0, 1, 2, 3].map(|i: usize| FOREIGN[i].load(Ordering::Relaxed));
    let (ours_at, ours) = (OURS[0].load(Ordering::Relaxed), OURS[1].load(Ordering::Relaxed));
    let tail = format_args!("since_desktop_s={} user={} usb={} net={}{}{}{}{}", since, user as u8, usb as u8, net as u8, weak, w1, w2, w3);
    if at != 0 {
        serial_println!(
            "[heapprobe] readback {} CHANGED first={:#x} words={} at_readback={} want={:#x} got={:#x} now_words={} now_last={:#x} ours_words={} bytes={:#x} {}",
            n, pa, words, at, word(pa), got, count, last, ours, bytes, tail
        );
    } else if ours != 0 {
        serial_println!("[heapprobe] readback {} OURS first={:#x} words={} (our own kernel wrote there) bytes={:#x} {}", n, ours_at, ours, bytes, tail);
    } else {
        serial_println!("[heapprobe] readback {} UNCHANGED bytes={:#x} {}", n, bytes, tail);
    }
}
