# UnaOS in LLVM's C library

`build.sh [--arch aarch64] [--cxx] <llvm-project> <out-dir>` builds `crt1.o`, `libc.a`, `libm.a`, compiler-rt's
builtins and `check/hello.c`; with `--cxx` the C++ libraries and `check/hello.cpp`. `lay.sh` only makes the
tree. `mkpatch.sh --list` prints the numbers below. Our files are in `libc/` and `compiler-rt/` at the paths they have
in LLVM's tree; the nearest system in it is Linux, and the shape is Linux's.

## Every line of theirs that changed (+1118 -107, 107 files)

Files under `libc/`:

| File | Lines | Why |
|---|---|---|
| `cmake/modules/LLVMLibCArchitectures.cmake` | +3 -1 | The triple has the system as its third word, as FreeBSD's; `LIBC_TARGET_OS_IS_UNAOS`. |
| `cmake/modules/LLVMLibCCompileOptionRules.cmake` | +2 | Our kernel headers are found, as Linux's are. |
| `config/app.h`, `src/__support/OSUtil/{io,path,syscall}.h`, `src/__support/threads/futex_utils.h`, `src/stdlib/abort_utils.h` | +12 | One branch each, to our file. |
| `hdr/errno_macros.h`, `include/errno.h.def`, `include/sys/syscall.h.def` | +11 -1 | The same, for the public headers. |
| `include/llvm-libc-macros/*.h` (16) | +33 -3 | The same, for each header with a system's own numbers. |
| `include/llvm-libc-types/*.h` (7) | +7 -7 | These types are as on Linux. |
| `src/__support/StringUtil/*` (3) | +4 -3 | Our errno and signal numbers are Linux's, so their texts are. |
| `src/__support/macros/properties/os.h` | +4 | `LIBC_TARGET_OS_IS_UNAOS` for C++. |
| `src/__support/threads/{callonce,mutex}.h` | +2 -2 | They stand on the futex, which we have. |
| `src/time/time_utils.h` | +4 -4 | `struct tm` has Linux's two extra fields. |
| `src/CMakeLists.txt` | +3 -1 | The folders that are built only with a system. |
| `src/__support/HashTable/{CMakeLists.txt,randomness.h}`, `src/stdlib/{CMakeLists.txt,mkstemp.cpp}` | +31 -8 | They named Linux's `getrandom` and `open`; now the target's. |
| `src/__support/threads/linux/callonce.h`, `src/pthread/CMakeLists.txt` | +4 -4 | The same, for the futex and the barrier. |
| `src/pthread/pthread_attr_setguardsize.cpp` | +4 | The page size is in our `unaos/param.h`, not `linux/param.h`. |
| `src/link/{CMakeLists.txt,dl_iterate_phdr.cpp}` | +22 -10 | There is no auxiliary vector, and no vDSO to report from it. And `dlpi_addr` in a static PIE, which was 0: an unwinder found nothing. |
| `src/dlfcn/CMakeLists.txt` | +23 -10 | `dladdr`, which was a stub on every system: ours tells the program's own path. |
| `include/{CMakeLists.txt,llvm-libc-macros/CMakeLists.txt,llvm-libc-types/CMakeLists.txt}`, `src/sys/CMakeLists.txt`, `hdr/{CMakeLists.txt,types/CMakeLists.txt}` | +74 | `pwd.h`, `sys/file.h`, `netdb.h` and `useconds_t`, which LLVM does not have. |
| `include/llvm-libc-types/socklen_t.h` | +5 | 32 bits on UnaOS: programs keep a length in an `int` and give its address, and upstream's `unsigned long` would write over what is behind it. |
| `include/netinet/tcp.yaml`, `include/sys/ioctl.yaml` | +8 | `TCP_KEEPIDLE`, `TCP_KEEPINTVL`, `TCP_KEEPCNT`, `FIONBIO`. |
| `include/arpa/inet.yaml`, `src/arpa/inet/CMakeLists.txt`, `src/__support/net/address.{cpp,h}`, `test/src/arpa/inet/CMakeLists.txt` | +134 | `inet_pton`, which no system had. Ours, for every system, with its test. |
| `src/__support/time/{clock_conversion,monotonicity}.h`, `src/__support/threads/{CndVar,raw_mutex,raw_rwlock}.h`, `src/pthread/pthread_cond_utils.h`, `src/threads/linux/cnd_timedwait.cpp` | +34 -21 | **A timed wait on a clock without a time**, below. |
| `src/err/{CMakeLists.txt,report.cpp}` | +6 | The program's name comes from the start code. |
| `src/__support/threads/identifier.h` | +6 -1 | The kernel's thread number; and the next row. |
| `src/__support/threads/thread.h` | +17 | **Threads that this library did not start**: `get_self_attributes()`, and our page size. |
| `src/__support/threads/{CMakeLists.txt,thread.cpp}` | +31 -6 | The same: `adopt_calling_thread()`. And **destructors in rounds**, below. |
| `src/pthread/{pthread_self,pthread_getthreadid_np}.cpp`, `src/threads/thrd_current.cpp` | +3 -3 | The same: they ask `get_self_attributes()`. |
| `src/wchar/{swprintf.cpp,CMakeLists.txt}`, `test/src/wchar/swprintf_test.cpp` | +450 -12 | **`swprintf`**, below. |
| `src/unistd/CMakeLists.txt`, `include/unistd.yaml` | +40 | `getegid`, `sleep` and `usleep`, which no system had. |
| `include/llvm-libc-macros/stdio-macros.h`, `include/stdio.yaml` | +4 | `FILENAME_MAX`. |
| `include/{fcntl,stdio,sys/stat}.yaml`, `src/{stdio,sys/stat}/CMakeLists.txt` | +55 | `renameat`, `fstatat`, `futimens` and `umask`, which no system had. `fcntl.h` did not give `struct flock`. |
| `include/sys/statvfs.yaml` | +5 | `ST_RDONLY` and `ST_NOSUID`. |
| `src/stdlib/exit.cpp` | +6 | **`exit` writes out the streams**, below. |

Files under `compiler-rt/`:

| File | Lines | Why |
|---|---|---|
| `cmake/config-ix.cmake` | +2 -2 | Scudo can be built for UnaOS, which has no auxiliary vector. |
| `lib/scudo/standalone/CMakeLists.txt` | +4 | Our four files. |
| `lib/scudo/standalone/checksum.cpp` | +4 -1 | The kernel does not tell what an aarch64 processor has: the checksum in software. |
| `lib/scudo/standalone/platform.h` | +6 | `SCUDO_UNAOS`. |
| `lib/scudo/standalone/{common.h,mem_map.h,mutex.h,report_linux.h,report_linux.cpp}` | +11 -5 | One branch each. The mutex is a futex, and reports go to handle 2, as on Linux. |
| `lib/scudo/standalone/allocator_config.h` | +41 | `UnaOSConfig`: see its comments. |
| `lib/scudo/standalone/combined.h` | +2 -1 | Without memory tagging there is no code for it either: one test of a constant was made at run time. |
| `lib/scudo/standalone/flags.inc` | +1 -1 | Pages are not given back while a size class is in use: only protection 0 gives them back. |

## Six of them are for every system

Each can go to LLVM alone, before UnaOS.

1. **`exit` did not write out the streams.** From reading 23.1.4, what is still in a buffer is lost on Linux too. A weak function that does nothing is in `exit.cpp`; the real one is with the platform's `File`. For
   Linux it still has to be written there.
2. **Thread-specific destructors ran once, with the value still set.** POSIX sets it to null first and goes round again
   while a destructor sets new values, up to `PTHREAD_DESTRUCTOR_ITERATIONS`. Scudo counts on it to be last: without
   it a thread's cache stayed in Scudo's list after the thread's memory was gone, and the next thread crashed.
3. **`swprintf` was a stub** that returned -1, always. libc++'s `to_wstring(double)` would go round for ever on it.
   It is whole now but for `%1$d`, with the converters of `snprintf`.
4. `getegid` and `FILENAME_MAX` were missing.
5. **A thread that the library did not start** had no attributes: `pthread_self` gave null, and recursive mutexes and
   the end of a thread read through it. Now it gets them on first use. Rust's std starts its threads itself on UnaOS.
6. **A timed wait on a clock without a time never ended.** A deadline in the time of day is turned into one of the
   monotonic clock, and nobody looked whether the clocks answered: it went on with whatever was in memory. Linux's
   clocks always answer; UnaOS's call 63 fails until something has set the clock, and a Pi has no battery. Now such a wait
   fails with the clock's own error, `EAGAIN`, before it has done anything, and a timed wait that the system refuses
   for any reason but `EINTR` is over. A lock without a time limit still goes on: whoever called it must not believe
   that it has the lock.

## Files

- `openat`, `fstatat`, `unlinkat`, `mkdirat` and `renameat` give an open folder's handle to calls 140 to 144, which look
  the name up from the folder itself. An absolute path and `AT_FDCWD` go to the calls that take a path. What cannot be
  said fails and is not made up from the folder's path, which another program may change at any time: `..` above the
  folder, and a rename between a path and a name in a folder, are `ENOTSUP`. `.` is the empty name of calls 140 and
  141: `openat(folder, ".")` is a second handle on the same folder, wherever it is by then.
- `flock` and `fcntl`'s locks are call 118: the whole file, held by the open file and not by the process. That is what
  `F_OFD_SETLK` means. `F_SETLK` with the whole file is given the same lock: it is stricter than POSIX, where a second
  open file of the same process would not have to wait. A lock on a part of a file is `ENOTSUP`, and so is `F_GETLK`.
- `umask` is 0 and stays 0. `st_uid` is the caller's when the kernel says that the file is its own, and else -2, for
  somebody whom it does not name. `getpwuid` and `getpwnam` know the user who is logged in and nobody else.
- `chmod` and its kind: a file has no permission bits. The mode that `stat` reports can be set, any other is `ENOSYS`.
  libc++'s `copy_file` gives a file the mode of the other.
- `O_NONBLOCK` is on a handle (call 120). `F_GETFL` tells no more than it: the kernel does not say how a file was opened.
- `statvfs` opens the path and asks for the volume of the handle (145). `pathconf`: names of 255 bytes, paths of 4096.
- `link`, `symlink`: `ENOSYS`. The file systems have no links.

## Clocks

- The time of day is call 147, read anew each time. While nothing has set the machine's clock it is 1970 and the time since
  the machine started, `time()` and its kind succeed, and `unaos_wall_clock_is_set()` in `<unaos/time.h>` says 0. A
  kernel without 147 answers `ENOSYS`; then it is call 63, with the same made-up time. That part of
  `clock_gettime.cpp` goes when every kernel has 147.
- Nothing waits on the time of day. A deadline in it is turned into one of the monotonic clock once, at the call, so a
  clock that is set in the meantime does not make a wait longer or shorter.
- `EAGAIN` from a timed wait, as in 6 above, is for a kernel whose clock fails in some other way.

## aarch64

The call, `_start`, the thread entry and the TLS layout are written for both processors; the rest is one. On aarch64
the thread-local data is after the thread pointer and two words, and the first of these words stays zero for the
loader. `memset` asks `DCZID_EL0` before it uses `DC ZVA`; the kernel keeps that off, so it stores. `__clear_cache`
is in the builtins, but the kernel ends a program that calls it. Atomics are the ARMv8.0 loops.

## What an installed clang needs told

clang 18 builds all of it, with no version check changed. It does not know the name `unaos`, so `build.sh` gives it
what `../llvm` makes clang do by itself: `-D__unaos__ -fPIE -fno-plt`, `-mno-red-zone` on x86_64 and `-mno-outline-atomics` on aarch64. With a
clang that knows the name it gives none. CMake does not know UnaOS either:
`cmake/Platform/UnaOS.cmake`, for the CMake project one day, not for LLVM.

The linker must not be LLD 18. It cuts addresses short, without a word, when it relaxes a GOT load in a
static program above 2 GiB. The nightly's `rust-lld`, 23.1.4, is right;
the versions between were not tried.
