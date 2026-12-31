// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DISKCIPHER: AES by the processor's own instructions — x86 AES-NI and the ARMv8 Cryptography Extension — for the
//! one bulk consumer, [`crate::xts`]. The bitsliced [`crate::aes::Aes`] stays the cipher everywhere the instructions
//! are absent or were not turned on.
//!
//! OFF UNTIL [`enable`]: the instructions use the vector registers, and only the owner of the machine knows when
//! those may be touched. The caller hands in a SECTION, a function that runs a short closure with the vector unit
//! usable (the x86 kernel: interrupts masked and CR4.OSFXSR set; a program: the closure alone). The x86 code saves and
//! restores every XMM register it uses, so what a ring-3 task left there is still there afterwards.
//!
//! The assembler text names its registers itself: the x86 kernel target is soft-float, where the compiler has no
//! XMM registers to hand out.
//!
//! CONSTANT-TIME: yes, by the instructions' definition; the key schedule is `aes.rs`'s table-free one.
#![allow(unsafe_code)]

use crate::aes::{expand, BLOCK};
use crate::ct::Zeroize;
use core::sync::atomic::{AtomicUsize, Ordering};

/// Runs a closure with the vector unit usable on this core.
pub type Section = fn(&mut dyn FnMut());

/// The [`Section`] as an address; 0 = off.
static SECTION: AtomicUsize = AtomicUsize::new(0);

/// Blocks one pass of the assembler loop takes.
const LANES: usize = 8;
/// The most one section runs over (one 4096-byte disk block: a few microseconds).
const SPAN: usize = 4096;

/// Does this processor have the AES instructions?
fn present() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        core::arch::x86_64::__cpuid(1).ecx & (1 << 25) != 0
    }
    #[cfg(target_arch = "aarch64")]
    {
        let isar: u64;
        // SAFETY: a read of an identification register.
        unsafe { core::arch::asm!("mrs {}, id_aa64isar0_el1", out(reg) isar, options(nomem, nostack, preserves_flags)) };
        (isar >> 4) & 0xf != 0
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

/// Use the AES instructions from now on, if the processor has them: keys expanded after this call carry them.
/// Returns whether it does. `section` must leave the vector unit usable for the closure it runs.
pub fn enable(section: Section) -> bool {
    let on = present();
    if on {
        SECTION.store(section as usize, Ordering::Release);
    }
    on
}

/// Are the AES instructions in use?
pub fn enabled() -> bool {
    SECTION.load(Ordering::Acquire) != 0
}

/// Back to the software cipher for keys expanded from now on (a test compares the two).
pub fn disable() {
    SECTION.store(0, Ordering::Release);
}

/// An expanded AES key for the instructions. Zeroized on drop.
#[derive(Clone)]
#[repr(C, align(16))]
pub(crate) struct HwKeys {
    enc: [[u8; BLOCK]; 15],
    /// The equivalent inverse cipher's schedule (FIPS 197 §5.3.5).
    dec: [[u8; BLOCK]; 15],
    rounds: usize,
    section: Section,
}

fn xtime(b: u8) -> u8 {
    (b << 1) ^ ((b >> 7).wrapping_neg() & 0x1b)
}

/// InvMixColumns of one round key (FIPS 197 §5.3.3), branch-free.
fn inv_mix(k: &[u8; BLOCK]) -> [u8; BLOCK] {
    let mut o = [0u8; BLOCK];
    for c in 0..4 {
        for r in 0..4 {
            let at = |i: usize| k[4 * c + (r + i) % 4];
            let m = |b: u8| (xtime(b), xtime(xtime(b)), xtime(xtime(xtime(b))));
            let (a2, a4, a8) = m(at(0));
            let (b2, _, b8) = m(at(1));
            let (_, c4, c8) = m(at(2));
            let (_, _, d8) = m(at(3));
            o[4 * c + r] = (a8 ^ a4 ^ a2) ^ (b8 ^ b2 ^ at(1)) ^ (c8 ^ c4 ^ at(2)) ^ (d8 ^ at(3));
        }
    }
    o
}

impl HwKeys {
    /// `key` expanded for the instructions; `None` when they are off, or for a length AES does not have.
    pub(crate) fn new(key: &[u8]) -> Option<Self> {
        let at = SECTION.load(Ordering::Acquire);
        if at == 0 {
            return None;
        }
        // SAFETY: a non-zero value is a `Section` that `enable` stored.
        let section = unsafe { core::mem::transmute::<usize, Section>(at) };
        let (enc, rounds) = expand(key).ok()?;
        let mut dec = [[0u8; BLOCK]; 15];
        for (i, d) in dec.iter_mut().enumerate().take(rounds + 1) {
            *d = if i == 0 || i == rounds { enc[rounds - i] } else { inv_mix(&enc[rounds - i]) };
        }
        Some(HwKeys { enc, dec, rounds, section })
    }

    /// Every 16-byte block of `data` (a whole number of them) through the cipher, each on its own.
    pub(crate) fn blocks(&self, data: &mut [u8], decrypt: bool) {
        debug_assert!(data.len() % BLOCK == 0);
        let keys = if decrypt { &self.dec } else { &self.enc };
        for part in data.chunks_mut(SPAN) {
            let whole = part.len() / (LANES * BLOCK) * (LANES * BLOCK);
            let (body, tail) = part.split_at_mut(whole);
            let mut pad = [0u8; LANES * BLOCK];
            pad[..tail.len()].copy_from_slice(tail);
            (self.section)(&mut || {
                // SAFETY: the section makes the vector unit usable; both slices are whole groups of eight blocks and
                // the schedule holds `rounds + 1` keys.
                unsafe {
                    if !body.is_empty() {
                        groups(body.as_mut_ptr(), body.len() / (LANES * BLOCK), keys.as_ptr().cast(), self.rounds, decrypt);
                    }
                    if !tail.is_empty() {
                        groups(pad.as_mut_ptr(), 1, keys.as_ptr().cast(), self.rounds, decrypt);
                    }
                }
            });
            tail.copy_from_slice(&pad[..tail.len()]);
            pad.zeroize();
        }
    }
}

impl Drop for HwKeys {
    fn drop(&mut self) {
        for k in self.enc.iter_mut().chain(self.dec.iter_mut()) {
            k.zeroize();
        }
    }
}

#[cfg(target_arch = "x86_64")]
macro_rules! x86_groups {
    ($round:literal, $last:literal, $data:expr, $n:expr, $keys:expr, $inner:expr, $save:expr) => {
        core::arch::asm!(
            "movups [{s}], xmm0", "movups [{s} + 16], xmm1", "movups [{s} + 32], xmm2", "movups [{s} + 48], xmm3",
            "movups [{s} + 64], xmm4", "movups [{s} + 80], xmm5", "movups [{s} + 96], xmm6", "movups [{s} + 112], xmm7",
            "movups [{s} + 128], xmm8",
            "2:",
            "movups xmm0, [{d}]", "movups xmm1, [{d} + 16]", "movups xmm2, [{d} + 32]", "movups xmm3, [{d} + 48]",
            "movups xmm4, [{d} + 64]", "movups xmm5, [{d} + 80]", "movups xmm6, [{d} + 96]", "movups xmm7, [{d} + 112]",
            "mov {k}, {keys}",
            "movups xmm8, [{k}]",
            "pxor xmm0, xmm8", "pxor xmm1, xmm8", "pxor xmm2, xmm8", "pxor xmm3, xmm8",
            "pxor xmm4, xmm8", "pxor xmm5, xmm8", "pxor xmm6, xmm8", "pxor xmm7, xmm8",
            "mov {c}, {inner}",
            "3:",
            "add {k}, 16",
            "movups xmm8, [{k}]",
            concat!($round, " xmm0, xmm8"), concat!($round, " xmm1, xmm8"), concat!($round, " xmm2, xmm8"), concat!($round, " xmm3, xmm8"),
            concat!($round, " xmm4, xmm8"), concat!($round, " xmm5, xmm8"), concat!($round, " xmm6, xmm8"), concat!($round, " xmm7, xmm8"),
            "dec {c}",
            "jnz 3b",
            "movups xmm8, [{k} + 16]",
            concat!($last, " xmm0, xmm8"), concat!($last, " xmm1, xmm8"), concat!($last, " xmm2, xmm8"), concat!($last, " xmm3, xmm8"),
            concat!($last, " xmm4, xmm8"), concat!($last, " xmm5, xmm8"), concat!($last, " xmm6, xmm8"), concat!($last, " xmm7, xmm8"),
            "movups [{d}], xmm0", "movups [{d} + 16], xmm1", "movups [{d} + 32], xmm2", "movups [{d} + 48], xmm3",
            "movups [{d} + 64], xmm4", "movups [{d} + 80], xmm5", "movups [{d} + 96], xmm6", "movups [{d} + 112], xmm7",
            "add {d}, 128",
            "dec {n}",
            "jnz 2b",
            "movups xmm0, [{s}]", "movups xmm1, [{s} + 16]", "movups xmm2, [{s} + 32]", "movups xmm3, [{s} + 48]",
            "movups xmm4, [{s} + 64]", "movups xmm5, [{s} + 80]", "movups xmm6, [{s} + 96]", "movups xmm7, [{s} + 112]",
            "movups xmm8, [{s} + 128]",
            s = in(reg) $save,
            d = inout(reg) $data => _,
            n = inout(reg) $n => _,
            keys = in(reg) $keys,
            inner = in(reg) $inner,
            k = out(reg) _,
            c = out(reg) _,
            options(nostack),
        )
    };
}

/// `n` groups of eight blocks at `data`, in place, under the schedule at `keys`.
///
/// SAFETY: `data` spans `n * 128` bytes, `n > 0`, `keys` holds `rounds + 1` round keys, and SSE is usable here.
#[cfg(target_arch = "x86_64")]
unsafe fn groups(data: *mut u8, n: usize, keys: *const u8, rounds: usize, decrypt: bool) {
    let mut save = [0u8; 9 * 16]; // the caller's registers: every one is put back
    let s = save.as_mut_ptr();
    unsafe {
        if decrypt {
            x86_groups!("aesdec", "aesdeclast", data, n, keys, rounds - 1, s);
        } else {
            x86_groups!("aesenc", "aesenclast", data, n, keys, rounds - 1, s);
        }
    }
}

#[cfg(target_arch = "aarch64")]
macro_rules! arm_groups {
    ($round:literal, $mix:literal, $data:expr, $n:expr, $keys:expr, $inner:expr) => {
        core::arch::asm!(
            ".arch_extension aes",
            "2:",
            "ld1 {{v0.16b, v1.16b, v2.16b, v3.16b}}, [{d}]",
            "add {e}, {d}, #64",
            "ld1 {{v4.16b, v5.16b, v6.16b, v7.16b}}, [{e}]",
            "mov {k}, {keys}",
            "mov {c}, {inner}",
            "3:",
            "ld1 {{v16.16b}}, [{k}], #16",
            concat!($round, " v0.16b, v16.16b"), concat!($mix, " v0.16b, v0.16b"),
            concat!($round, " v1.16b, v16.16b"), concat!($mix, " v1.16b, v1.16b"),
            concat!($round, " v2.16b, v16.16b"), concat!($mix, " v2.16b, v2.16b"),
            concat!($round, " v3.16b, v16.16b"), concat!($mix, " v3.16b, v3.16b"),
            concat!($round, " v4.16b, v16.16b"), concat!($mix, " v4.16b, v4.16b"),
            concat!($round, " v5.16b, v16.16b"), concat!($mix, " v5.16b, v5.16b"),
            concat!($round, " v6.16b, v16.16b"), concat!($mix, " v6.16b, v6.16b"),
            concat!($round, " v7.16b, v16.16b"), concat!($mix, " v7.16b, v7.16b"),
            "subs {c}, {c}, #1",
            "b.ne 3b",
            "ld1 {{v16.16b, v17.16b}}, [{k}]",
            concat!($round, " v0.16b, v16.16b"), concat!($round, " v1.16b, v16.16b"),
            concat!($round, " v2.16b, v16.16b"), concat!($round, " v3.16b, v16.16b"),
            concat!($round, " v4.16b, v16.16b"), concat!($round, " v5.16b, v16.16b"),
            concat!($round, " v6.16b, v16.16b"), concat!($round, " v7.16b, v16.16b"),
            "eor v0.16b, v0.16b, v17.16b", "eor v1.16b, v1.16b, v17.16b",
            "eor v2.16b, v2.16b, v17.16b", "eor v3.16b, v3.16b, v17.16b",
            "eor v4.16b, v4.16b, v17.16b", "eor v5.16b, v5.16b, v17.16b",
            "eor v6.16b, v6.16b, v17.16b", "eor v7.16b, v7.16b, v17.16b",
            "st1 {{v0.16b, v1.16b, v2.16b, v3.16b}}, [{d}], #64",
            "st1 {{v4.16b, v5.16b, v6.16b, v7.16b}}, [{d}], #64",
            "subs {n}, {n}, #1",
            "b.ne 2b",
            "movi v16.2d, #0", "movi v17.2d, #0", // the round keys do not stay in the registers
            d = inout(reg) $data => _,
            n = inout(reg) $n => _,
            keys = in(reg) $keys,
            inner = in(reg) $inner,
            e = out(reg) _,
            k = out(reg) _,
            c = out(reg) _,
            out("v0") _, out("v1") _, out("v2") _, out("v3") _, out("v4") _, out("v5") _, out("v6") _, out("v7") _,
            out("v16") _, out("v17") _,
            options(nostack),
        )
    };
}

/// As the x86 one; the compiler keeps the vector registers named here for us.
#[cfg(target_arch = "aarch64")]
unsafe fn groups(data: *mut u8, n: usize, keys: *const u8, rounds: usize, decrypt: bool) {
    unsafe {
        if decrypt {
            arm_groups!("aesd", "aesimc", data, n, keys, rounds - 1);
        } else {
            arm_groups!("aese", "aesmc", data, n, keys, rounds - 1);
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
unsafe fn groups(_: *mut u8, _: usize, _: *const u8, _: usize, _: bool) {
    unreachable!("`present` is false here") // `enable` never stores a section, so no `HwKeys` exists
}
