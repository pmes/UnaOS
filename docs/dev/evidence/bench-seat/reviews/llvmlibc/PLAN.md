# PLAN: LLVM's own C library on UnaOS, and the road to a native rustc

Nothing was built. All of this was read from the source, or listed from installed binaries with `nm`.

- `S/` = `/home/pmes/.cache/unaos/rust-source/nightly-2026-10-26/tree/rustc-nightly-src/`
- `L/` = `S/src/llvm-project/`
- Kernel facts: `/home/pmes/src/github.com/pmes/UnaOS-rmbp`, branch `exec-join-stage`. Calls 90-94 and 100-108 are from the
  uncommitted trees `/home/pmes/src/github.com/pmes/exec/nativethreads` and `.../nativefiles`; they may still change.
- Calls 83-89, 95-97 and 109-117 are known to me only from the task text.
- "My reading" marks a judgement. FROM MEMORY marks what I did not read here.

## 0. Short answer

1. The port is realistic for C. A full build exists in this version for Linux only. A new OS repeats much of the Linux part.
2. Few functions are absent. Of 229 plain C functions that Rust's libLLVM uses and llvm-libc has, **75 exist only as Linux
   code**, and 5 more are the allocator. Those 80 are the main writing work.
3. 9 functions LLVM calls without a switch are missing or switched off.
4. libc++ on llvm-libc is shipped with threads, exceptions, RTTI, locale and filesystem all OFF. We need the first four on.
5. The largest hole is dynamic loading. `dlopen` is a stub, there is no dynamic linker and no shared libc. rustc loads
   procedural macros with it.
6. clang, cmake and ninja are missing on this machine.
7. Today's kernel gives a program 64 MiB and a stack of at most 1 MiB. rustc with LLVM does not fit.

## 1. How llvm-libc is laid out for an OS

Their guide is `L/libc/docs/porting.md`. The OS directories in this tree:

| OS | Entry points | Public headers of its own / start code / files / threads | Use to us |
| --- | --- | --- | --- |
| linux | 1352 (x86_64), 1130 (aarch64) | all | the content to follow |
| freebsd | 598 (x86_64), 498 of them math | 7 headers; no start code, files or threads | the newest layout |
| darwin | 696 / 156 | futex and clock only; `platform_support.md` says bitrot | futex example |
| windows | 370 | full build refused in `LLVMLibCArchitectures.cmake` | none |
| uefi | 1 (`errno`) | start code | smallest start example |
| baremetal | about 870 | start code, own allocator, hooks for I/O | first C program |
| gpu | about 680 | start code | none |
| fuchsia | only `OSUtil/fuchsia/io.h`; overlay mode in their own tree | | none |

**Best precedent: FreeBSD for the shape, Linux for the content.** FreeBSD's `src/__support/OSUtil/freebsd/` has the new form:
one small header per system call in `syscall_wrappers/`, each returning `ErrorOr<T>`, in its own namespace. The style is
described in `L/libc/docs/dev/syscall_wrapper_refactor.md`. FreeBSD is not a precedent for a full libc.

### What a unaos port adds

Changed files (a few lines each):

| File | Change |
| --- | --- |
| `libc/cmake/modules/LLVMLibCArchitectures.cmake` | name `unaos`; an unknown OS is a fatal error today |
| `libc/src/__support/macros/properties/os.h` | `LIBC_TARGET_OS_IS_UNAOS` |
| `libc/src/__support/OSUtil/{io.h,syscall.h,path.h}` | the unaos arm. Without it `io.h` takes the bare-metal arm (`__ELF__`) |
| `libc/src/__support/threads/{futex_utils.h,callonce.h,mutex.h}` | today `#if defined(__linux__)` (mutex.h also Apple) |
| `libc/src/__support/threads/{thread.h,identifier.h}` | `thread.h` includes `<linux/param.h>`, marked as a TODO to fix; `identifier.h` calls `SYS_gettid` |
| `libc/hdr/errno_macros.h`, `libc/include/errno.h.def` | which error numbers |
| about 25 files in `include/llvm-libc-macros/` and `include/llvm-libc-types/` | they give their contents only for `__linux__` (fcntl, signal, sys-stat, sys-wait, time, unistd, dirent, ...) |

New files:

| Place | Contents |
| --- | --- |
| `libc/config/unaos/x86_64/{entrypoints.txt,headers.txt}`, `config/unaos/{config.json,app.h}` | the list of what we offer; aarch64 later |
| `libc/src/__support/OSUtil/unaos/` | `syscall.h`, `x86_64/syscall.h`, `exit.cpp`, `io.h`, `path.h`, `syscall_wrappers/*.h`, a descriptor table (below), CMake files |
| `libc/startup/unaos/` | `crt1`: start, arguments, TLS block, init and fini arrays. Linux's is `do_start.cpp` (173 lines) plus `x86_64/{start,tls,irelative}.cpp` |
| `libc/src/__support/threads/unaos/` | `futex_utils.h`, `futex_word.h`, `thread.cpp` (Linux's is 525 lines), `callonce.h`, `barrier` |
| `libc/src/__support/File/unaos/` | `file.cpp` (179 lines on Linux), `dir.cpp` (76) |
| `libc/src/__support/time/unaos/` | clocks |
| `libc/include/llvm-libc-macros/unaos/` | constants (20 files on Linux) |
| `libc/src/<header>/unaos/*.cpp` | the OS functions: unistd (50 files on Linux), sys/stat, fcntl, sys/mman, time, signal, stdio, stdlib, spawn, sys/wait, sched, ... |
| `compiler-rt/lib/scudo/standalone/{unaos.*,mem_map_unaos.*}` | the allocator's memory layer; plus arms in `platform.h`, `mem_map.h`, `mutex.h` |

**The descriptor table.** C uses one small integer for a console, a file and a pipe. UnaOS has separate call families for them.
llvm-libc needs a table from descriptor to kind and kernel handle, with 0, 1 and 2 ready at start. `dup2` and spawn actions
work on it. No OS in this tree has one, so it needs a design of its own.

**Where the call numbers come from.** Linux and FreeBSD include the OS's `<sys/syscall.h>`; llvm-libc does not carry numbers.
UnaOS should ship its own C header the same way (`LIBC_KERNEL_HEADERS` names the folder). BUILD-1 says una-abi is GPL. A header
that others' C programs include needs terms that allow it. That is the owner's step.

**Compiler side.** `__unaos__` must be defined and a triple must exist: `L/llvm/include/llvm/TargetParser/Triple.h` and
`TripleName.def`, `L/clang/lib/Basic/Targets.cpp`, `Targets/OSTargets.h`, `L/clang/lib/Driver/ToolChains/UnaOS.{h,cpp}`.
Managarm, a small OS, is the example (its `Managarm.cpp` is 217 lines).

**Upstream rules** (`porting.md`, `arch_support.md`): open an issue before starting, name a maintainer, run at least one CI
builder. A target whose CI is broken for long, or that gets no contributions, can be removed.

## 2. What it has and lacks (Linux x86_64 list)

| Area | State |
| --- | --- |
| string, ctype, stdlib numbers, qsort | there, OS-independent |
| stdio | there: FILE, printf and scanf families, fopen, fseeko, ungetc. **Not there:** `fgetpos fsetpos freopen tmpfile tmpnam` |
| malloc | not its own on Linux: **Scudo** from compiler-rt (`LLVM_LIBC_INCLUDE_SCUDO`). Without it a full build has no malloc. Bare metal has a simple free-list heap with one fixed region (`src/stdlib/baremetal/malloc.cpp`) |
| pthread, C11 threads | there (77 + 22): mutex, condition, rwlock, once, keys, attributes, names. **Not there:** `pthread_getattr_np` (header only), `pthread_kill`, `pthread_setschedparam`; no `sem_*` on the list |
| locale | 7 functions; `strtod_l`, `strftime_l` and such are there. My reading: C locale only |
| wide characters | 56 + 16. **Not there:** `wcsftime`, `vswprintf`, `fwprintf`, `wprintf`, wide scanf; `swprintf` is experimental |
| time | there. `localtime` has no time zones that I could see |
| math | 500 entries. **Not there as double:** `sinh cosh tanh erf` (the float forms are), and most long double functions |
| signal | 11, all Linux code |
| setjmp, errno, environment | there; `setenv` and `unsetenv` are Linux code |
| dirent, unistd, fcntl, sys/stat, mmap, spawn, poll, wait | there, Linux code; `posix_spawnattr_*` and `posix_spawnp` are not |
| `realpath`, regex | written, but only with `LLVM_LIBC_ENABLE_EXPERIMENTAL_ENTRYPOINTS` |
| **dlopen, dlsym, dlclose, dladdr** | **stubs**: they return failure (`src/dlfcn/*.cpp`). `dl_iterate_phdr` is real, for one static program |
| shared `libc.so` | none. `runtimes/cmake/Modules/HandleLibC.cmake`: "no support for building LLVM libc as a shared library yet" |

`docs/full_host_build.md` warns that it "is missing many critical functions" for non-trivial programs.

**Is a full build for a new OS realistic?** Yes for static programs, with the Linux files as the pattern. Only Linux has one on
an OS with files and threads, so expect to meet code that is Linux-only without saying so (`thread.h` is one case).

## 3. What LLVM and lld need

Measured with `nm -D --undefined-only` on `~/.rustup/toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu/lib`.

Limit of the measure: this libLLVM has libstdc++ linked in. Its list is LLVM **plus libstdc++ plus zstd**. With libc++ the
libstdc++ part goes away. Socket and shared-memory names come from parts of LLVM a compiler hardly uses (my reading).

| Program | C-level names it takes from outside |
| --- | --- |
| libLLVM.so.23.1 | 299 |
| rust-lld | 48 (the rest comes from libLLVM) |
| librustc_driver | 278, mostly from Rust's own std for Linux. UnaOS's std calls the kernel directly, so these do not carry over |

libLLVM by group:

- **memory, string, ctype, stdlib:** malloc, calloc, realloc, free, aligned_alloc, mem*, str*, strto*, qsort, getenv, realpath, ...
- **stdio:** fopen, fread, fwrite, fputs, snprintf, vsnprintf, sscanf, stdin/stdout/stderr, ...
- **files:** open, close, read, write, pread, lseek, ftruncate, fcntl, the stat family, access, chmod, mkdir, opendir, readdir, readlink, link, symlink, rename, unlink, getcwd, chdir
- **memory maps:** mmap, munmap, mprotect, msync, posix_madvise
- **threads:** create, join, detach, attributes with stack size, mutex, cond, rwlock, once, keys, names, sched_getaffinity
- **processes:** posix_spawn and its file actions, fork, execv, execve, wait4, pipe, dup2, kill
- **signals:** sigaction, sigaltstack, the sigset functions, raise, alarm
- **system facts:** sysconf, getpagesize, getrlimit, getauxval, uname, getpid
- **time:** clock_gettime, gettimeofday, nanosleep, strftime, localtime_r
- **libm:** sin, cos, tan, their inverses, sinh, cosh, tanh, exp, exp2, log, log2, log10, log1p, pow, fmod, erf, floor, ceil, round, rint, sqrt, fenv
- **dl:** dlopen, dlsym, dlclose, dlerror, dladdr, dl_iterate_phdr
- **C++ runtime and unwinder:** `__cxa_*`, `_Unwind_*`, `__register_frame`

Headers asked for by `L/llvm/cmake/config-ix.cmake`: pthread.h, sys/mman.h, sysexits.h, unistd.h, sys/ioctl.h, fenv.h, dlfcn.h,
spawn.h, signal.h, malloc.h, sys/auxv.h, sys/resource.h, sys/time.h, sys/stat.h. Functions asked for there and optional:
getpagesize, sysconf, getrusage, isatty, futimens, futimes, getauxval, sigaltstack, mallinfo, mallinfo2, posix_spawn, pread,
sbrk, strerror_r, setenv, dlopen, pthread_setname_np, arc4random.

### The gap list

70 of the 299 names are not on llvm-libc's Linux list. 39 start with an underscore: glibc's inner names, or names that
libunwind or compiler-rt brings. The other 31:

| Kind | Names | Count |
| --- | --- | --- |
| **LLVM calls them with no switch** | `sinh cosh tanh erf` (constant folding), `getpwnam_r getpwuid_r umask usleep` (`Support/Unix/Path.inc`) | **8** |
| LLVM calls them behind a configure check or an OS check | `futimens getrusage mallinfo backtrace iconv iconv_open iconv_close statfs fstatfs flock pthread_setschedparam syscall` | 12 |
| no caller found in LLVM or lld; my reading is libstdc++ | `bindtextdomain bind_textdomain_codeset dgettext get_nprocs isinf logl` | 6 |
| zlib, not libc | `crc32 compress2 compressBound uncompress` | 4 |
| second name of something present | `_setjmp` | 1 |

Add **`realpath`**: on the list, but experimental and off by default. So **9 functions must be written or finished**, and up to 12
more are optional. `futimens` and `getrusage` are the two optional ones worth having.

**Present in name only:** dlopen, dlsym, dlclose, dlerror, dladdr.

**Present but Linux-only: 75 functions**, each needing a unaos version (or an honest `ENOSYS`):

- unistd: access alarm chdir close dup dup2 execv execve fchown fork ftruncate getcwd gethostname getpid getsid getuid isatty link lseek pipe pread read readlink setsid symlink sysconf unlink write, and exit
- files: open fcntl chmod fchmod mkdir remove rename realpath stdin stdout stderr ioctl poll
- memory: mmap mprotect msync munmap posix_madvise shm_open shm_unlink
- processes: posix_spawn wait wait4 getrlimit setrlimit sched_getaffinity
- time and system: clock_gettime gettimeofday nanosleep getauxval uname
- signals: kill raise pthread_sigmask sigaction sigaddset sigaltstack sigemptyset sigfillset sigprocmask
- sockets: accept bind connect listen shutdown socket

Below these sit the threads, File, dirent and start layers from section 1, which the count does not include.
`stat`, `fstat` and `lstat` are also Linux code; glibc hides them behind `__xstat`, so the count misses them.

LLVM's own source needs a few arms too. `getMainExecutable` ends in `#error` if no arm fits (`Path.inc`); the `HAVE_DLOPEN` arm
would compile, but `dladdr` is a stub, so UnaOS needs its own arm.

## 4. libc++ on llvm-libc

Supported by name. `RUNTIMES_USE_LIBC=llvm-libc` sets `_LIBCPP_LIBC_LLVM_LIBC` (`L/libcxx/CMakeLists.txt`). There is a locale file
(`libcxx/include/__locale_dir/support/llvm_libc.h`), thread-id arms (`__thread/support/pthread.h`) and a ready configuration,
`L/libcxx/cmake/caches/Generic-llvm-libc.cmake`. That configuration says:

| Feature | There | Their reason | We need it? |
| --- | --- | --- | --- |
| localization (so `iostream`, `sstream`) | OFF | "Not yet fully implemented" | **yes**: about 30 LLVM files include `<sstream>`, `<iomanip>` or `<regex>`; rustc's `RustWrapper.cpp` includes `<iostream>` |
| wide characters | OFF | same | not by LLVM that I saw; `wcsftime` and wide printf are missing |
| filesystem | OFF | "Still missing some components" | no: no use of `<filesystem>` in LLVM or lld |
| monotonic clock | OFF | "Still missing some components" | **yes**, threads depend on it. I found no `_POSIX_TIMERS` in llvm-libc's headers, which `chrono.cpp` looks for |
| threads | OFF | needs the clock | **yes** (mutex, future, thread, condition_variable) |
| random device | OFF | "Still needs validation" | probably; `<random>` is used |
| exceptions, RTTI | OFF | none given | exceptions yes, for a general C++ runtime. LLVM itself builds without both by default (FROM MEMORY) |
| shared library | OFF | no shared libc | see section 8 |

Good sign: every C function named in libc++'s `no_locale` support files is on llvm-libc's Linux list. About 66 libc++ test files are
marked `LLVM-LIBC-FIXME`, 47 of them numerics.

libunwind finds unwind tables with `dl_iterate_phdr` on an unknown ELF system (`libunwind/src/config.h`). llvm-libc's version works
from `__ehdr_start`, which suits a static program. It also asks the auxiliary vector for a vDSO; ours leaves that out.

## 5. The build

| Tool | Here |
| --- | --- |
| clang, clang++ | **missing** |
| cmake | **missing** (3.20 at least; LLVM 24 will ask for 3.31) |
| ninja | **missing** |
| lld, llvm-ar, llvm-nm, llvm-tblgen | 21.1.8, in `/usr/bin` |
| gcc, g++ | 15.2.0 |
| make, python3, PyYAML | 4.4.1, 3.14.4, 6.0.3 (PyYAML is needed for the header generator) |

- clang is needed. llvm-libc accepts GCC, but its CMake stops when the target differs from GCC's own.
- clang's source is in the tree (`L/clang`). It can be built with g++ once cmake is here. Our own clang is needed in any case for the
  `unaos` triple.
- Room: 20 cores, 22 GiB memory, 139 GiB free disk. LLVM links are memory-hungry; `llvm.link-jobs` limits them.

**Can x.py build LLVM for a target with its own libc? Yes, with small changes to bootstrap.** What is there:

| Where | What |
| --- | --- |
| `S/bootstrap.example.toml`, `[target.<triple>]` | `cc cxx ar ranlib linker crt-static llvm-config llvm-libunwind allocator`. **No `sysroot` key** except `musl-root` and `wasi-root`. The sysroot goes in a compiler wrapper or in per-target flag variables |
| `[llvm]` | `use-libcxx`, `static-libstdcpp`, `link-shared`, `link-jobs`, `build-config` (free CMake settings), `cflags cxxflags ldflags` (for all targets), `download-ci-llvm` must be off |
| `[build]` | `host = [...]` with unaos in it, which makes bootstrap build LLVM and rustc for it |

What must change:

1. `S/src/bootstrap/src/core/build_steps/llvm.rs`, about line 926: the table of `CMAKE_SYSTEM_NAME`. An unknown target becomes
   `Generic`. LLVM then sets `LLVM_ON_UNIX` to 0 (`L/llvm/cmake/modules/HandleLLVMOptions.cmake`) and its OS layer does not build.
2. CMake must know the system name and set `UNIX` for it. That is a `Platform/UnaOS.cmake` file, at first through `CMAKE_MODULE_PATH`.
3. `S/src/bootstrap/src/core/build_steps/compile.rs`, about line 1493, looks for `libstdc++.a` except on one Windows target.
   `S/compiler/rustc_llvm/build.rs`, about line 487, needs unaos in the list that uses `c++`. A static libc++ also needs libc++abi
   and libunwind named; the only example there is AIX.
4. The target file: `llvm-target` is `x86_64-unknown-none-elf`, `host_tools` false, `panic-strategy` abort, `singlethread` true today.
   rustc needs unwinding (it uses `catch_unwind`) and threads.

Alternative with less bootstrap work: build LLVM alone with CMake and give x.py `llvm-config`. That serves steps e and f; for upstream
the bootstrap way is the right one.

## 6. The road

Each step ends with a program that runs on UnaOS.

| Step | Produces | Size, and why | Calls from the list | Needs not on the list |
| --- | --- | --- | --- | --- |
| **0. Tools** | cmake, ninja; clang from this tree with the `unaos` triple; the C header of call numbers | medium: little code, one long build | none | the owner's yes to install cmake and ninja |
| **a. Hello in C** | OS layer, start code, `write`, `exit`, `errno`, string, printf to memory | small to medium | older calls 1 (write), 2 (exit); 90 (thread pointer) | none |
| **b1. Memory** | mmap family, Scudo | medium: a new Scudo platform, about 200 lines each in the Linux and Fuchsia ones | 95-97 | reserve address space without memory; give pages back (K3) |
| **b2. Files** | descriptor table, FILE, stat, dirent, cwd, environment | large: most of the 75 functions | 83-89, 100-113, 115-117 | none for the first version |
| **b3. Threads** | futex, pthread, thread-local data, once, keys | medium to large: errors here are hard to find | 90-93, and 94 (core count, in the builder's tree) | own thread id (K4) |
| **b4. The rest of C** | spawn, wait, clocks, the 9 gap functions, signals as honest errors | medium; correctly rounded `sinh cosh tanh erf` in their style are real work | 82, 114 | none |
| **c. C++ runtime** | compiler-rt builtins, libunwind, libc++abi, libc++ with threads, locale, exceptions, RTTI | medium to large: mostly switches, but switches nobody has on for this libc | those of b | none |
| **d. Hello in C++** | iostream, an exception caught, a thread, a `thread_local` with a destructor | small | same | none |
| **e. LLVM small** | `libLLVMSupport`, then `llvm-nm` | medium: arms for unaos in `Support/Unix` | 100-111 | program size (K1) |
| **f. lld** | links a UnaOS program on UnaOS | medium | 91-93, 95, 100-108 | K1; a bigger first stack (K2) |
| **g. rustc with LLVM** | compiles a program without procedural macros, linked by native lld | large: std with threads and unwinding, bootstrap changes, Rust crates that know only `unix` and `windows` | all, 114 to start lld | K1, K2, K5 |
| **g2. Procedural macros** | `dlopen` for real: a dynamic loader, or another way (section 8) | large | 95-97, 100-108 | K6 |
| **h. cargo** | builds a project with dependencies from disk | large: cargo brings C libraries (curl, libgit2, sqlite; OpenSSL optional) and wants sockets | 82-89, 100-117 | file locks (K7), sockets for downloads |

b1, b2 and b3 can go side by side after a. In g, `libloading`, `memmap2`, `jobserver`, `ctrlc`, `termize` and `tempfile` need checking;
I saw `cfg(unix)` arms in the first two and did not read the rest.

### Kernel needs that are not on the list

| | Need | Why |
| --- | --- | --- |
| K1 | **Programs far larger than 64 MiB.** `USER_WINDOW_BYTES` is 64 MiB for image, stack and heap together | on Linux libLLVM is 208 MB and librustc_driver 165 MB. Reading pages in as they are touched would help a lot |
| K2 | A first stack above 1 MiB (`USER_STACK_MAX`) | rustc makes its own threads with a chosen stack; lld and `llvm-nm` run on the first one |
| K3 | Map with no access and no memory behind it, for ranges of many GiB; give pages back but keep the range | Scudo's 64-bit default reserves 2^32 bytes for each size class at start. A smaller setting or its 32-bit allocator are ways round, with a cost |
| K4 | A thread's own id | `gettid` in locks and thread attributes. 91 gives a handle to the starter, not an id to the thread |
| K5 | The program's own path | LLVM's `getMainExecutable`; rustc finds its libraries from it. Also on BUILD-1's list |
| K6 | Making freshly loaded code executable (write first, then execute) | only for `dlopen`. It depends on what call 97 allows |
| K7 | File locks | cargo and rustc's incremental folder; both could start without |

Not needed at first: mapping a file into memory (LLVM's `MemoryBuffer.cpp` reads the file when the map fails; lld writes its output
from memory unless told otherwise), links between files, real signals, `fork` (LLVM uses `posix_spawn` when it is there), moving
waiters between futexes (`CndVar.h` uses it; waking all is the plain substitute and needs a small change there).

Calls 101 and 102 move at most 1 MiB each, so libc must loop. A program has 1024 file handles.

### One decision before b3: two runtimes in one program

UnaOS's std has its own start code, allocator and, soon, threads, with no C library. llvm-libc has all of these too. rustc holds both.
llvm-libc keeps a per-thread `self` object in thread-local memory (`src/__support/threads/thread.h`) that its own thread start fills.
A C++ function on a thread that std started would find it empty.

Recommendation: one layout of the thread block, written down once and used by both. When a Rust program links llvm-libc, llvm-libc owns
start and threads, and std starts threads through it. Pure Rust programs stay as they are. The std seat must agree to this first.

## 7. Written code versus configuration

**Written, in llvm-libc's style:** the OS layer, start code, threads, File and dirent, the 75 functions, the descriptor table, constants;
`sinh cosh tanh erf` in double; `getpwnam_r getpwuid_r umask usleep futimens getrusage`; `realpath` for unaos; a dynamic loader if
chosen. In Scudo: the unaos platform. In clang and LLVM: the triple, the toolchain, the `Support/Unix` arms.

The math functions, `usleep`, `umask` and the `getpw*` pair, plus the repair of `thread.h`, help every user of llvm-libc. They can be
offered upstream first and alone.

**Configuration only:** entrypoints.txt, headers.txt, config.json, the libc++ switches, CMake cache files, bootstrap.toml.

**Licence.** Every file starts with this header (from `OSUtil/freebsd/io.h`):

```
//===----------------------------------------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//
///
/// \file
/// FreeBSD implementation of IO utils.
```

Nothing GPL may be copied into these files, una-abi's comments and code included. Their style also asks for `LIBC_NAMESPACE_DECL`,
`LLVM_LIBC_FUNCTION`, `ErrorOr<T>`, a CMake target for each file, and a test for each function. Changes in `S/` outside
`src/llvm-project` follow Rust's terms (MIT or Apache-2.0). LLVM changes go to LLVM first; Rust carries LLVM as a copy.

## 8. The biggest risk, and what is harder than it may look

**The biggest risk is loading code at run time.**

- rustc runs a procedural macro by loading it as a shared library (`S/compiler/rustc_metadata/src/host_dylib.rs`, through `libloading`).
  A great many Rust projects use such macros, `serde` for example.
- rustc refuses to build a procedural macro for a target without dynamic linking (`S/compiler/rustc_session/src/output.rs`,
  `invalid_output_for_target`).
- llvm-libc has stubs for this, no dynamic linker and no shared libc. Nobody has written it for Linux either. We would be the first.
- rustc itself is built as shared libraries by default (`rustc_driver` is a `dylib`). A fully static rustc has to be made to work.

Ways forward, to be decided before g2, not now:

1. Write a real loader in llvm-libc. Useful to LLVM as a whole, large.
2. A small loader inside a static program, for libraries that need nothing from outside. A macro library could carry its own std. Smaller;
   whether LLVM would take it is open.
3. This nightly has `-Z wasm-proc-macros` (macros as WebAssembly). It is unfinished here: the compiler finds the file, but the next step in
   `creader.rs` still calls `dlsym`, and I found no WebAssembly runner in the compiler. Worth watching.

rustc without macros comes first and does not depend on this.

**Other things harder than they may look:**

- llvm-libc is young. LLVM's own documents steer non-developers to the system's libc. UnaOS would be its first full OS besides Linux,
  and I found no example in the tree of LLVM, lld or rustc running on it.
- Bugs met in step g may be in our kernel, our port, llvm-libc, libc++ in settings nobody else uses, or std. Steps a to d exist so that
  few of these are left by then.
- The libc is not the longest part. Program size in the kernel, std with threads and unwinding, and macro loading weigh as much.
- To be accepted upstream we need a maintainer and a CI builder that runs for years.
- The tree moves daily. Work pinned to 2026-10-26 needs regular merging.

## 9. Open

- I read `una-abi` and the loader's limits, not the kernel code for the new calls.
- The libstdc++ share of the 299 names is a judgement. A build of LLVM against libc++ would give the exact list.
- Calls 83-89, 95-97 and 109-117: their exact terms decide K3 and K6.
