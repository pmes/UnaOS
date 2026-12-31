# The C library, second leg: builtins, aarch64, static PIE, and the way to libc++

Branch `exec-rmbp-llvmlibc`. What was run here ran on a test kernel: a Python program on Linux that answers UnaOS's
calls. It is not UnaOS, and nothing for aarch64 can run here. UnaOS itself has since booted the x86_64 `hello.ELF` of
the first leg (the coordinator's word: 16 of 17 lines, exit 0, the 17th held by the kernel).

| Piece | State |
|---|---|
| compiler-rt's builtins | built for both processors, linked, run on x86_64 |
| aarch64 of the C library, with Scudo | compiled and linked; the machine code read; never run |
| static PIE | both hellos linked; x86_64 run; clang's driver written, not compiled here |
| `swprintf`, `utimes`, the `htonl` family, `inet_addr`, `inet_aton`, `getegid`, `FILENAME_MAX` | written or switched on; 16 checks right |
| libunwind | compiles with clang 18 |
| libc++abi, libc++ | **not built here**: they need clang 21. Script, cache file, C++ hello and C++ trial are written |
| Rust and C in one program, with the builtins | right 5 times of 5 |

## Files for the kernel seat

All print `hello.expected.txt` (17 lines) and exit 0. They write and remove one file: name one as the first word, or
they take `hello-c.txt` in their folder.

| File | sha256 |
|---|---|
| `hello.ELF`, x86_64, at 0x10000200000 | `c81d3438...` |
| `hello-pie.ELF`, x86_64, static PIE | `e6a08f24...` |
| `hello-aarch64.ELF`, at 0x7840200000 | `16430ec1...` |
| `hello-pie-aarch64.ELF`, static PIE | `79853b46...` |

The static PIEs have 24 and 32 relocations, all `R_*_RELATIVE`, no undefined symbol and no interpreter. The files name
`DT_INIT_ARRAY`; the start code runs it, so the kernel must not.

A new thread is entered as if by a jump, with `sp` exactly as given and 16-byte aligned: right for both processors.
On x86_64 the entry makes the call itself; on aarch64 it branches with `x29` and `x30` zero.

## The builtins next to Rust's

compiler-rt's archive is last on the line. The linker takes a member of it only for a name nobody has defined yet, so
where both have a function, Rust's stays. Shown by a link with one of each: `__umodti3` came from Rust's
`compiler_builtins`, `__mulxc3`, which Rust does not have, from compiler-rt. A C program needs no Rust.

`COMPILER_RT_DISABLE_AARCH64_FMV` is on: without it the aarch64 archive reads the processor's ID registers, and the
kernel ends a program for that. `__clear_cache` is in the archive and must not be called on aarch64, for the same
reason.

## Why libc++ was not built here

libc++ 23 ends its ABI annotations with a pragma, in every header. To clang 18 that is an error:
`attribute '__visibility__' is not supported by '#pragma clang attribute'`. The version check itself only warns; I
changed neither. As a throwaway, in scratch only, I blanked the pragma: 66 files still failed, on
`__builtin_popcountg`, `__builtin_clzg`, `__GCC_DESTRUCTIVE_SIZE` and other things that clang 18 lacks. clang 21 or
the tree's own clang is needed. GCC would have to be 15.

## Building it: two ways

**A. The whole toolchain**, one script:

    unaos/llvm/build.sh <rustc source>/src/llvm-project <out-dir>

Order: this machine's compiler builds clang and lld with UnaOS in them; that clang builds the builtins, then the C
library, libunwind, libc++abi and libc++ for both targets; then it builds the three hellos for both with
`--target=<arch>-unknown-unaos` and no other flag. **GCC is enough for the first step** (the tree's floor is GCC 7.4
or clang 5). It needs cmake 3.20, ninja and python3 with yaml. lld is used if it is there; zlib, zstd, libxml2 and
libedit are off.

The kernel seat's machine **measured** clang and lld: 3,638 steps in 2,148 s, with 6 compilers and 1 link at once
beside six other builders, at most 4.0 GB resident; 4.1 GB for the build folder, 1.4 GB for the source, 323 MB
installed. The libraries with that clang: 101 s for x86_64, 87 s for aarch64.

**B. The libraries alone**, with an installed clang 21: 279 s for aarch64 with 2 jobs, measured there.

    CC=clang CXX=clang++ unaos/llvm-libc/build.sh [--arch aarch64] --cxx <rustc source>/src/llvm-project <out-dir>
    unaos/std/lay.sh <std>
    CC=clang CXX=clang++ unaos/llvm-libc/check/trial/build.sh --cxx <std> unaos/x86_64-unknown-unaos.json <out-dir>/sysroot <work>

It links with the pinned nightly's `rust-lld`; `LLD=` names another.

## The C++ libraries' settings, and what LLVM itself wants

| Setting | Value | Why |
|---|---|---|
| Threads | on, pthread | libc++ knows llvm-libc's pthreads; every function it uses is there |
| Localization | **on** | LLVM uses `<sstream>` in 37 files, `<regex>` in 5; rustc's wrapper `<iostream>`. libc++'s own layer for llvm-libc compiles on our headers |
| Wide characters, Unicode | on | |
| `random_device`, monotonic clock | on | `getentropy` (call 56), `clock_gettime` (call 94) |
| `std::filesystem` | **on** since the third leg (PORT-3.md) | This table said off, for want of `openat`, `unlinkat`, `fdopendir`, `statvfs` and `utimensat`, and that LLVM has no use of it. Both were wrong: clang uses `<filesystem>` and file streams, and a build with it on lacked exactly `openat`, `unlinkat`, `pathconf` and `statvfs`. `fdopendir` was there; `utimensat` is not needed where there is `utimes` |
| Time zone database | off | there is none |
| Exceptions, RTTI | on in the library | LLVM itself is built without both |
| Static unwinder | off | in a program with Rust, Rust's unwinder is the only one; it has every `_Unwind_*` function that libc++abi calls (names compared). libunwind is for a program of C++ alone |

## What the C library still lacks

**For libc++.** None stops the build: libc++ passes such names on only if they exist. The list comes from reading and
from the throwaway build above; the real build must confirm it.

| Header | Missing |
|---|---|
| `<cstdio>` | `fgetpos` `fsetpos` `freopen` `tmpfile` `tmpnam` |
| `<cstdlib>` | `system` |
| `<cwchar>` | `wprintf` `fwprintf` `vwprintf` `vfwprintf` `vswprintf`; `wscanf` `fwscanf` `swscanf` and their `v` forms; `wcsftime` |
| `<cwctype>` | `wctrans` `towctrans` |
| `<cuchar>` | `c8rtomb` `c16rtomb` `c32rtomb` `mbrtoc8` `mbrtoc16` `mbrtoc32` |
| `<cmath>` | for `double`: `sinh` `cosh` `tanh` `asinh` `acosh` `atanh` `erf` `erfc` `lgamma` `tgamma`; for `float`: `erfcf` `lgammaf` `tgammaf`; 27 for `long double`. LLVM 23 has none of these, but `atan2l`, where the compiler has a 128-bit type: ours has one on aarch64 |

**For cargo's C crates and OpenSSL**, compiled here against our headers, files only, not linked into a program:

| Crate | Result |
|---|---|
| zlib, nghttp2 | every file compiles; no name missing |
| SQLite | wants `struct flock` and `F_SETLK` (locks on parts of a file; the kernel has whole-file locks, call 118), and an empty `sys/ioctl.h` |
| libgit2 | wants `sys/param.h`, `pwd.h` with `getpwuid_r`, `sys/select.h`, `getppid`, `getpgid`, `sigismember`, `sigpending`, `sigwait`. Its SHA-1 and SHA-256 parts were not set up here, so 105 of 170 files stopped early: more may follow |
| OpenSSL 3.6.3, `no-asm no-sock` | wants `syslog.h` (or `no-syslog`), `fd_set` in one QUIC file (or `no-quic`), and `pthread_t` as a number in one line of `rsa_ossl.c`; ours, LLVM's, is a struct. No other name is missing in the 1015 objects |

Not looked at: curl, libssh2, and everything with sockets. `mremap` is not there; SQLite asks for it only on Linux.
`CARGO-1.md` did not exist when I looked.

## Mended on the way

- `utimes` stands on call 119. The kernel-call header has the call, and `abi-facts.c` prints it.
- TLS: the linker's formula has the alignment of the program header, mine had at least 8. No program so far had less.
- `UnaOS.cmake`: the two findings of the kernel seat's builder, commits `c312276397` and `dea82c8fe0`.
- Scudo's checksum on aarch64 is in software: the kernel does not tell what the processor has.

## Not checked

At the end of this leg; what the kernel seat's machine has built since is above. The driver's `-static-pie` lines and
their test. `build.sh --cxx` past libunwind. `unaos/llvm/build.sh`. `hello.cpp` and the trial's C++ half are right on Linux with its libstdc++, and never met libc++. The new
`swprintf` test file was not run in LLVM's own test program; the same cases were, on the test kernel. Default static
PIE is one word, `StaticPIEDefault` in `UnaOS.cpp`, for when the kernel's loader is merged.
