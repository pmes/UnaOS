# Appendix B: which C library to port, for the owner's one choice

Why one is needed: LLVM and lld are C++ and call a C library. Rust's std on UnaOS does not. So the C library is
used by the compiler and linker, not by ordinary Rust programs.

**Recommendation**
1. Port LLVM's own C library: it is already in the source we have, under a licence that fits, and its guide has a place for a new system.
2. Of the 107 C functions LLVM's own system layer calls, it has real bodies for 92; we would write the other 15 and offer them back.
3. The price is that we would probably be the first to run the whole compiler on it. If that proves too much, mlibc is second.

[measured] and [read] are from the Rust source at 76456a688 (`L/` = `src/llvm-project/`). [knowledge] was not checked:
those libraries are not on this machine.

| | Licence | Size | What porting it means | LLVM and libc++ on it | Who uses it | Costs |
|---|---|---|---|---|---|---|
| **LLVM's libc** (C++) | Apache-2.0 with LLVM exception [read: `L/libc/LICENSE.TXT`]. Fits | 381,000 lines, all systems [measured]; in the tree, no download | A folder of settings and our own bodies for the calls that reach the kernel [read: `L/libc/docs/porting.md`]. 56 of the 107 are such calls, now written for Linux [measured] | libc++ has a branch for it [read: `L/libcxx/include/__locale_dir/locale_base_api.h:123`]. LLVM itself on it: I know of nobody | Android and Fuchsia take parts of it [read: `L/libc/docs/platform_support.md`] | "missing many critical functions", its own warning [read: `L/libc/docs/full_host_build.md:97`]. Details below |
| **mlibc** (C++) | MIT. Fits | about 100,000 lines | Made for new kernels: one `sysdeps` folder, some 15 functions to start, 60 to 100 for a compiler | LLVM has run on Managarm with it. The libc++ here never names it [measured] | Managarm and many hobby systems. Rust lists Managarm as a target, without std [read: `src/doc/rustc/src/platform-support/managarm.md`] | A third project to follow. It keeps its own block for each thread, so threads that Rust's std starts must be given one |
| **relibc** (Rust, some C) | MIT. Fits | about 100,000 lines | One platform trait, about 100 functions, written for Redox and Linux | LLVM and rustc run on Redox with it, using GNU's C++ library, not libc++ | Redox | Shaped by Redox, and brings outside crates. Also has its own thread block |
| **musl** (C) | MIT. Fits | about 90,000 lines | No system layer: Linux calls and Linux thread rules run through the whole source. A true port rewrites those places and is ours to maintain for ever. The easy way, a kernel that answers Linux numbers, is what the owner forbade | Yes, both, very well proven, on Linux | Alpine Linux | The most complete, the least portable |
| **newlib** (C) | BSD-style mix. The library fits; some of its system folders are GPL or LGPL and must be left out | several hundred thousand lines with all processors | About 20 small functions | libc++ has a branch for it. LLVM: Cygwin's C library is built from it | Cygwin, embedded boards, many hobby systems | Declares threads but does not implement them; thin on folders and starting programs. We would write those |
| **picolibc** (C) | BSD-style mix. Fits; some of its tests are GPL | smaller than newlib | As newlib, fewer functions | libc++ is tested on it for small boards [read: `L/libcxx/cmake/caches/Armv7M-picolibc.cmake`]. LLVM itself: I know of nobody | Embedded boards | As newlib, thinner still |

Sizes and function counts without a mark are [knowledge] and rough.

## LLVM's libc against what the compiler needs [measured]

| Question | Answer |
|---|---|
| C functions LLVM's system layer calls (names found both in `L/llvm/lib/Support` and among libLLVM's imports) | 107 |
| listed for Linux x86_64 | 97 |
| of those, empty bodies | 5: `dlopen`, `dlsym`, `dlclose`, `dlerror`, `dladdr` |
| missing | 10: `backtrace`, `futimens`, `getpwnam_r`, `getpwuid_r`, `getrusage`, `mallinfo`, `pthread_setschedparam`, `syscall`, `umask`, `usleep` |
| all names imported by the installed Linux libLLVM, rustc library and rust-lld, less compiler and toolchain internals | 417, of which it lists 300 on Linux x86_64, 271 on Linux aarch64, 117 on "baremetal" |
| what a new system starts with | FreeBSD's settings cover 69 of the 417, macOS's 72. A new system starts low and is filled in |
| libc++'s thread functions (26 checked) | all there |
| libc++'s file functions (24 checked) | all there |
| libc++'s wide-character functions (17 checked) | 16; `vswprintf` missing |
| libc++'s locale functions (47 checked) | 31. libc++ goes round most of the rest with its "no locale" files |

The 417 are not a target: they include what GNU's C++ library and Rust's Linux std want, which we do not use. The lists of
functions I checked for libc++ are mine, from its headers, not from a build.

**The honest warning.** The settings file the project ships for libc++ on this C library turns threads, locale, wide characters,
files and the steady clock OFF, "not yet fully implemented" [read: `L/libcxx/cmake/caches/Generic-llvm-libc.cmake`].
LLVM needs threads, and 27 of its files use string streams, which need the locale part. The functions exist, but turning
these on is work nobody hands us. "Listed" also does not mean "works": nothing was built here.

**Why threads decide against the others.** rustc starts its threads through Rust's std, and LLVM then runs on them. The C
library must accept threads it did not start. LLVM's libc keeps its per-thread data in ordinary thread-local variables
[read: `L/libc/src/errno/libc_errno.cpp:25`, `L/libc/src/__support/threads/thread.h:235`], so it should. mlibc and relibc
keep their own block [knowledge].

## Corrections to the list as it stood
- **mlibc was missing.** It is the strongest alternative.
- **relibc**: right, but "carried through one trait" hides about 100 functions and a thread layout made for Redox.
- **musl**: right.
- **newlib, picolibc**: "thin on threads" is too kind. They have no threads of their own.
- **LLVM's libc**: "not yet complete" is right, and is now a number: 15 functions short for LLVM's system layer.
