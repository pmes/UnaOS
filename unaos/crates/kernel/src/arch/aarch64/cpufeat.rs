//! KERNEL: which instructions this processor has, for programs (una-abi's QUERY_HWCAP, QUERY_HWCAP2; NATIVETHREADS, SR11300).
//!
//! The words are the ones Linux gives as AT_HWCAP and AT_HWCAP2, because every reader has that table. A bit is set only if
//! EVERY core that came up has the instruction, and only if it works in user mode under THIS kernel, so an ID register is
//! never passed on as it is. Left out until the kernel does its share:
//!   cpuid (MRS from user mode is not emulated); dcpop, dcpodp (SCTLR_EL1.UCI is 0); evtstrm, ecv, wfxt; paca, pacg (no
//!   keys per program); bti (no page bit); mte (no tag memory); sve*, sme*, fpmr, f8* (their registers are not saved);
//!   mops (SCTLR_EL1.MSCEn is 0). In the second word bit 23, SME, above all: an unwinder that sees it asks for ZA's state.

use core::sync::atomic::{AtomicU64, Ordering};

/// (register, lowest bit of its field, least value, bit of the word). Each field here is a plain 4-bit count.
type Row = (usize, u32, u64, u32);
const ISAR0: usize = 0;
const ISAR1: usize = 1;
const PFR0: usize = 2;
const PFR1: usize = 3;
const MMFR2: usize = 4;

const FIRST: [Row; 21] = [
    (ISAR0, 4, 1, 3),    // aes
    (ISAR0, 4, 2, 4),    // pmull
    (ISAR0, 8, 1, 5),    // sha1
    (ISAR0, 12, 1, 6),   // sha2
    (ISAR0, 16, 1, 7),   // crc32
    (ISAR0, 20, 2, 8),   // atomics
    (ISAR0, 28, 1, 12),  // asimdrdm
    (ISAR1, 12, 1, 13),  // jscvt
    (ISAR1, 16, 1, 14),  // fcma
    (ISAR1, 20, 1, 15),  // lrcpc
    (ISAR0, 32, 1, 17),  // sha3
    (ISAR0, 36, 1, 18),  // sm3
    (ISAR0, 40, 1, 19),  // sm4
    (ISAR0, 44, 1, 20),  // asimddp
    (ISAR0, 12, 2, 21),  // sha512
    (ISAR0, 48, 1, 23),  // asimdfhm
    (PFR0, 48, 1, 24),   // dit
    (MMFR2, 32, 1, 25),  // uscat
    (ISAR1, 20, 2, 26),  // ilrcpc
    (ISAR0, 52, 1, 27),  // flagm
    (PFR1, 4, 2, 28),    // ssbs
];
const SB: Row = (ISAR1, 36, 1, 29);
const SECOND: [Row; 5] = [
    (ISAR0, 52, 2, 7),   // flagm2
    (ISAR1, 32, 1, 8),   // frint
    (ISAR1, 52, 1, 13),  // i8mm
    (ISAR1, 44, 1, 14),  // bf16
    (ISAR0, 60, 1, 16),  // rng
];

/// What every core so far has; all ones until the first.
static COMMON: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(u64::MAX)];

fn word(regs: &[u64; 5], rows: &[Row]) -> u64 {
    rows.iter().filter(|r| (regs[r.0] >> r.1) & 0xF >= r.2).fold(0, |w, r| w | 1 << r.3)
}

/// The two words for one core's registers.
fn words(regs: &[u64; 5]) -> [u64; 2] {
    let mut first = word(regs, &FIRST) | word(regs, &[SB]);
    // These two fields are signed: 0xF is "none", 0 "there", 1 "with half precision".
    for (shift, there, half) in [(16, 0, 9), (20, 1, 10)] {
        let f = (regs[PFR0] >> shift) & 0xF;
        if f != 0xF {
            first |= 1 << there;
            if f >= 1 {
                first |= 1 << half;
            }
        }
    }
    [first, word(regs, &SECOND)]
}

/// This core's share. Every core comes here on its way up (`percpu::init`), before it runs a program.
pub fn note_core() {
    let mut r = [0u64; 5];
    // SAFETY: ID registers, readable at EL1 and EL2 on every Armv8 processor; reading changes nothing.
    unsafe {
        core::arch::asm!(
            "mrs {}, ID_AA64ISAR0_EL1", "mrs {}, ID_AA64ISAR1_EL1", "mrs {}, ID_AA64PFR0_EL1", "mrs {}, ID_AA64PFR1_EL1",
            "mrs {}, S3_0_C0_C7_2", // ID_AA64MMFR2_EL1, by number: 0 on a processor older than it
            out(reg) r[ISAR0], out(reg) r[ISAR1], out(reg) r[PFR0], out(reg) r[PFR1], out(reg) r[MMFR2],
            options(nomem, nostack, preserves_flags)
        );
    }
    for (all, one) in COMMON.iter().zip(words(&r)) {
        all.fetch_and(one, Ordering::AcqRel);
    }
}

/// QUERY_HWCAP (`which` 0) and QUERY_HWCAP2 (1). Bit 63 is in neither table, so no answer looks like an error.
pub fn hwcap(which: usize) -> i64 {
    match COMMON[which].load(Ordering::Acquire) {
        u64::MAX => 0,
        w => w as i64,
    }
}
