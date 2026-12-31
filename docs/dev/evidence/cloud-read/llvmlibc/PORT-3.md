# PORT-3: what cargo's C libraries need of the C library

## 1. Asked of the kernel: which instructions this processor has (aarch64)

**The shape.** Two more values of call 94, `QUERY_NUM(what)`:

    QUERY_HWCAP  = 4    the bits Linux gives as AT_HWCAP
    QUERY_HWCAP2 = 5    the bits Linux gives as AT_HWCAP2

- The answer is the word, the same for the life of the machine: only what **every** processor that runs programs has. 0 is "nothing beyond what I say".
- Bit 63 of either is never set, so no answer looks like an error. (It is `POE` in the second, which needs the kernel anyway.)
- x86_64: `EINVAL`. Nothing needs it there: CPUID and XGETBV work in user mode, and this kernel sets neither CPUID faulting nor CR4.TSD (nothing in
  `arch/x86_64` writes them). It leaves CR4.OSXSAVE clear, which CPUID shows, so programs that ask as they should do not use AVX.
- A kernel without it answers `EINVAL`; the C library's `getauxval` then answers 0, and everyone falls back to plain NEON code. Nothing breaks.

**Who reads it.** `getauxval(AT_HWCAP)`, `(AT_HWCAP2)` in the C library is the carrier. OpenSSL `crypto/armcap.c` (its other way is SIGILL; one line adds our name);
compiler-rt's function multi-versioning and `__aarch64_have_lse_atomics` (`cpu_model/aarch64.c`: with the query both can be on; add our name to two lists, drop
`COMPILER_RT_DISABLE_AARCH64_FMV`; it never reads a register on that path); Rust's `std_detect` (a new system gives one branch in `detect/mod.rs` and one
`detect_features()`; Linux's table fits as it is; without it we get `os/other.rs`: every run-time answer is no). The crates `cpufeatures` (under `sha2`) and `ring` name their systems
too and use `getauxval`. `blake3` takes NEON at build time and needs nothing.

**Why these bits are honest.** They are Arm's architectural features, one bit each, and Linux's numbering is only the numbering; every reader has that table.
What would be a lie is to copy the ID registers: **a bit may be set only if the instruction works in user mode here.** From the kernel's text (`boot.rs`, `boot_tegra.rs`:
SCTLR_EL1 0x30D0_0800 + M, C, I; CPACR_EL1 FPEN only; CPTR_EL2 0x33FF; HCR_EL2 RW only; v0 to v31, FPSR and FPCR saved):

| May be set now, if the ID registers say so | HWCAP bits 0, 1, 3 to 10, 12 to 15, 17 to 21, 23 to 29; HWCAP2 bits 7, 8, 13, 14, 16 (fp to sb without those below; flagm2, frint, i8mm, bf16, rng) |
| --- | --- |
| **Needs the kernel first** | `cpuid` (11): emulating MRS. OpenSSL reads MIDR_EL1 when it sees this bit, and would be ended |
| | `dcpop` (16), `dcpodp` (2: 0): SCTLR_EL1.UCI. `evtstrm` (2), `ecv` (2: 19): CNTKCTL_EL1. `wfxt` (2: 31): SCTLR_EL1.nTWE, nTWI |
| | `paca`, `pacg` (30, 31): keys for each program, HCR_EL2.API and APK. `bti` (2: 17): the page bit. `mte` (2: 18): tag memory |
| | `sve` (22), `sve2` and all `sve*`, `sme*`: CPACR_EL1.ZEN, SMEN, CPTR_EL2, and their registers saved. `fpmr` and `f8*`: FPMR saved. `mops` (2: 43): SCTLR_EL1.MSCEn |
| The rest | not set until someone has looked |

**Against raw ID registers** (Linux emulates `mrs` from user mode): that is a trap handler that decodes instructions, and it must mask the same fields. It can come later, with bit 11.

A Cortex-A72 should then say 0x83 (fp, asimd, crc32; the Pi 4 has no AES), and the Orin's A78AE much more. From memory of those processors, not measured.
