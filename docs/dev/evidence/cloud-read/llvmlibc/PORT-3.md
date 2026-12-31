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

## 2. LLVM itself built for UnaOS: what it asks of the C library

**How it was found.** Not by reading alone. LLVM's own CMake was configured for `x86_64-unknown-unaos` with our headers and a scratch copy of libc++'s, and
`LLVMSupport` and `LLVMDemangle` were compiled to objects (176 steps). Then the other files of LLVM, lld and clang that include a system header were type-checked one
by one: `lib/CAS` (19), Orc and RuntimeDyld (8 of 9), `Host.cpp`, `ArchiveWriter.cpp`, `Magic.cpp`, `GCOV.cpp`, lld's `Filesystem.cpp`, clang's `AtomicLineLogger.cpp` and
`DirectoryWatcher`. **All pass but one, which wants sockets** (Orc's `SimpleRemoteEPCUtils.cpp`, for a JIT on another machine). Every C name that `LLVMSupport` leaves open is in our library. Not tried: clang's
`Interpreter`, `libclang` and `cc1_main.cpp`, which need generated files; by reading, the first two want sockets and `netdb.h` too. aarch64 was not tried.
clang 18 did it, with stand-ins in the scratch copy for three builtins that libc++ 23 wants. **Nothing was linked and nothing ran.**

What works without a word is not in the table: `posix_spawn` and `wait4`, `pipe`, `dup2`, `getcwd`, `chdir`, `realpath`, `getpid`, `stat`, `rename`, `mkdir`, folders, `statvfs`, `mmap` of a
file to read, `isatty`, `sysconf`, clocks, threads, `getentropy`.

| What LLVM asks | Now | What LLVM does with it |
|---|---|---|
| `getpwuid_r`, `getpwnam_r` | **written** on call 61 | the home, and `~name` for the logged-in user |
| `umask` | **written**: always 0 | the mode of a new file; a file has no permission bits here |
| `flock`, `fcntl(F_SETLK)` | **written** on call 118, the whole file | LLVM only locks whole files. See below |
| `getauxval` | **written** (page size; the processor's bits on aarch64) | asserts that `AT_PAGESZ` is not 0 |
| `ioctl(TIOCGWINSZ)` | **written** on call 88 | the width of help texts |
| `dladdr` | **written**: the program's own path | how clang finds itself, and with it its headers and `ld.lld` |
| `gethostname` | **written** on call 99 | the owner's name in a lock file |
| `usleep`, `sleep` | **written** | waiting for a lock |
| `struct rusage` with `ru_maxrss` | **written**; all zero | `-ftime-report` of a child shows 0 |
| `<endian.h>` in `ADT/bit.h` | one line in LLVM | nothing compiled without it |
| `getrusage` | not there. **Needs the kernel**, below | says so in a `#warning`; `-ftime-report` shows no processor time |
| memory in use (`mallinfo2`) | not there | a `#warning`; `-print-stats` shows 0 |
| `sigaction`, `sigaltstack`, `sigprocmask` | `ENOSYS` | see Signals |
| `alarm` with a handler, to end a wait | cannot be | our lines in `Program.inc` look for the child every millisecond until the time is over |
| `getrlimit`, `setrlimit` | `ENOSYS` | `ProgramStack.cpp` used the answer without looking: our line there says 8 MB. clang's own goes on without (by reading) |
| `mmap` of a file, shared and to write | `ENOTSUP` | `FileOutputBuffer` takes memory and writes the file at the end: `lld` works that way. The CAS on disk cannot work; clang does not use it unless asked |
| `fork`, `setsid` | `ENOSYS` | only to start a process that stays on its own (the module build daemon): an error message |
| `getsid` | `ENOSYS` | only asks if the owner of a lock file still lives. It takes it for alive, and waits until its time is over: a lock file that a killed clang left costs that wait |
| `fstatfs` flags: is it a network disk? | our line: no | with yes it would not map files |
| `getppid`, `waitid`, `sched_getaffinity`, `sysctl`, `arc4random`, `posix_fallocate`, `futimes`, `shm_open` | not asked on UnaOS | other systems' branches |
| `socket(AF_UNIX)`, `sys/un.h` | not there; our lines in LLVM's `raw_socket_stream.cpp` say "address family not supported" | only its own unit test uses the file. No other system has a way around it, and a `sys/un.h` would promise what the kernel has not |
| `shutdown`, `netdb.h` and other sockets | **next** | `clang-repl` and `libclang`, for work on another machine; clang and lld do not need them |

**Locks: what `F_SETLK` is.** Call 118 locks a whole file, and the open file holds the lock, not the process. That is Linux's `F_OFD_SETLK` and `flock`. Our `F_SETLK` over a whole file
takes the same lock. The difference to POSIX: two opens of one file **in one process** exclude each other, and closing some other handle of the file does not drop the
lock. It is stricter, never laxer, and it is how LLVM's own code behaves on Windows. A lock on a part of a file is `ENOTSUP`, and so is asking who holds one (`F_GETLK`).
Nothing is faked. `F_SETLKW` waits in the kernel.

**Signals.** UnaOS has none and the library says so. LLVM installs its handlers and does not look whether it could, so: no stack trace when clang crashes, no "reproducer" files,
and a half-written output stays when clang is ended from outside (`RemoveFileOnSignal`). clang runs its `cc1` in its own process and relies on a handler to survive its crash: here a
crash of `cc1` ends clang with the kernel's code for a fault. That is right for cargo and make, which look at the code. **One was fatal**: `SafelyCloseFileDescriptor` returned before
`close` when it could not mask signals, so every output file would have been an error. All this is by reading, but for that it compiles.

**The stack.** clang wants 8 MB on every thread that compiles. The kernel gives the first thread 8 MiB, counted as it is touched, when a program declares nothing or 1 MiB or
more, and our driver declares 1 MiB: nothing to add when clang is linked. That is what the kernel's text says (`SYS_MAP`'s "first stack"); a kernel without
piece 2 (memory and threads) gives 1 MiB, too little for clang. LLVM's own threads ask for 8 MB by our line in `Threading.cpp`.

### Asked of the kernel, not needed to start

1. **What a program used**: for `getrusage` and `wait4`. Two more values of call 94, `QUERY_NUM(what)`: 6 = this program's processor time in nanoseconds, all threads; 7 = the most memory
   it was charged, in bytes. For a child: both beside its status in the answer of the wait. One number for the time is enough: `ru_utime` gets it and `ru_stime` stays 0.
   LLVM runs without it. It is for `-ftime-report`, and to see what a build takes.
2. **A process group or "ends with me"**: when somebody ends clang's driver, its children go on. No C program here depends on it yet.
