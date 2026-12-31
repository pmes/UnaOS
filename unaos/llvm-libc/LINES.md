# UnaOS in LLVM's C library

`build.sh <llvm-project> <out-dir>` builds `crt1.o`, `libc.a`, `libm.a` and `check/hello.c`. `lay.sh` only makes the
tree. `mkpatch.sh --list` prints the numbers below. Our files are in `libc/` and `compiler-rt/` at the paths they have
in LLVM's tree; the nearest system in it is Linux, and the shape is Linux's.

## Every line of theirs that changed (+262 -52, 68 files)

Files under `libc/`:

| File | Lines | Why |
|---|---|---|
| `cmake/modules/LLVMLibCArchitectures.cmake` | +3 -1 | The triple has the system as its third word, as FreeBSD's; `LIBC_TARGET_OS_IS_UNAOS`. |
| `cmake/modules/LLVMLibCCompileOptionRules.cmake` | +2 | Our kernel headers are found, as Linux's are. |
| `config/app.h`, `src/__support/OSUtil/{io,path,syscall}.h`, `src/__support/threads/futex_utils.h`, `src/stdlib/abort_utils.h` | +12 | One branch each, to our file. |
| `hdr/errno_macros.h`, `include/errno.h.def`, `include/sys/syscall.h.def` | +11 -1 | The same, for the public headers. |
| `include/llvm-libc-macros/*.h` (14) | +29 -3 | The same, for each header with a system's own numbers. |
| `include/llvm-libc-types/*.h` (6) | +6 -6 | These types are as on Linux. |
| `src/__support/StringUtil/*` (3) | +4 -3 | Our errno and signal numbers are Linux's, so their texts are. |
| `src/__support/macros/properties/os.h` | +4 | `LIBC_TARGET_OS_IS_UNAOS` for C++. |
| `src/__support/threads/{callonce,mutex}.h` | +2 -2 | They stand on the futex, which we have. |
| `src/time/time_utils.h` | +4 -4 | `struct tm` has Linux's two extra fields. |
| `src/CMakeLists.txt` | +1 -1 | The folders that are built only with a system. |
| `src/__support/HashTable/{CMakeLists.txt,randomness.h}`, `src/stdlib/{CMakeLists.txt,mkstemp.cpp}` | +31 -8 | They named Linux's `getrandom` and `open`; now the target's. |
| `src/__support/threads/linux/callonce.h`, `src/pthread/CMakeLists.txt` | +4 -4 | The same, for the futex and the barrier. |
| `src/pthread/pthread_attr_setguardsize.cpp` | +4 | The page size is in our `unaos/param.h`, not `linux/param.h`. |
| `src/link/{CMakeLists.txt,dl_iterate_phdr.cpp}` | +11 -1 | There is no auxiliary vector, and no vDSO to report from it. |
| `src/err/{CMakeLists.txt,report.cpp}` | +6 | The program's name comes from the start code. |
| `src/__support/threads/identifier.h` | +6 -1 | The kernel's thread number; and the next row. |
| `src/__support/threads/thread.h` | +17 | **Threads that this library did not start**: `get_self_attributes()`, and our page size. |
| `src/__support/threads/{CMakeLists.txt,thread.cpp}` | +31 -6 | The same: `adopt_calling_thread()`. And **destructors in rounds**, below. |
| `src/pthread/{pthread_self,pthread_getthreadid_np}.cpp`, `src/threads/thrd_current.cpp` | +3 -3 | The same: they ask `get_self_attributes()`. |
| `src/stdlib/exit.cpp` | +6 | **`exit` writes out the streams**, below. |

Files under `compiler-rt/`:

| File | Lines | Why |
|---|---|---|
| `cmake/config-ix.cmake` | +2 -2 | Scudo can be built for UnaOS, which has no auxiliary vector. |
| `lib/scudo/standalone/CMakeLists.txt` | +4 | Our four files. |
| `lib/scudo/standalone/platform.h` | +6 | `SCUDO_UNAOS`. |
| `lib/scudo/standalone/{common.h,mem_map.h,mutex.h,report_linux.h,report_linux.cpp}` | +11 -5 | One branch each. The mutex is a futex, and reports go to handle 2, as on Linux. |
| `lib/scudo/standalone/allocator_config.h` | +41 | `UnaOSConfig`: see its comments. |
| `lib/scudo/standalone/flags.inc` | +1 -1 | Pages are not given back while a size class is in use: only protection 0 gives them back. |

## Three of them are for every system

Each can go to LLVM alone, before UnaOS.

1. **`exit` did not write out the streams.** From reading 23.1.4, what is still in a buffer is lost on Linux too. A weak function that does nothing is in `exit.cpp`; the real one is with the platform's `File`. For
   Linux it still has to be written there.
2. **Thread-specific destructors ran once, with the value still set.** POSIX sets it to null first and goes round again
   while a destructor sets new values, up to `PTHREAD_DESTRUCTOR_ITERATIONS`. Scudo counts on it to be last: without
   it a thread's cache stayed in Scudo's list after the thread's memory was gone, and the next thread crashed.
3. **A thread that the library did not start** had no attributes: `pthread_self` gave null, and recursive mutexes and
   the end of a thread read through it. Now it gets them on first use. Rust's std starts its threads itself on UnaOS.

## What an installed clang needs told

clang 18 builds all of it, with no version check changed. It does not know the name `unaos`, so `build.sh` gives it
what `../llvm` makes clang do by itself: `-D__unaos__ -fPIE -fno-plt -mno-red-zone`. CMake does not know UnaOS either:
`cmake/Platform/UnaOS.cmake`, for the CMake project one day, not for LLVM.

The linker must not be LLD 18. It cuts addresses short, without a word, when it relaxes a GOT load in a
static program above 2 GiB. The nightly's `rust-lld`, 23.1.4, is right;
the versions between were not tried.
