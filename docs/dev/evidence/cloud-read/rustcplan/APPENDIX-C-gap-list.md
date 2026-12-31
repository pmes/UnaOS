# Appendix C: the gap list, LLVM's own C library on UnaOS

The owner chose LLVM's own C library (llvm-libc), ported from the compiler's own source tree in its
own structure and under its licence, so the UnaOS part can be offered to LLVM. The C++ runtime is
libc++, libc++abi and libunwind from the same tree.

**This is the ONE list for both seats.** It starts from the other seat's plan (branch
`exec-benchlog`, `docs/dev/evidence/bench-seat/reviews/llvmlibc/PLAN.md`, "the bench plan" below).
How the port is laid out, which files it changes, the upstream rules and the licence header are in
its sections 1, 2 and 7 and are not repeated here.

How it was made. Paths are in `src/llvm-project` of the source for compiler commit 76456a688;
`Path.inc`, `Process.inc`, `Program.inc`, `Signals.inc`, `Threading.inc`, `Memory.inc` are in
`llvm/lib/Support/Unix/`. Names: what the nightly's libLLVM and rust-lld import [measured, symbol
tables], and calls found in the source of each component [measured, a text search: it can miss a
call made through a macro and can count one that is compiled out]. "Ready" means the body has no OS
part. Nothing has been built or run.

## The two counts, made one

**The nine LLVM calls with no switch: the bench plan's nine stand.**

| Name | My first count | Now |
|---|---|---|
| getpwnam_r getpwuid_r umask usleep | missing | agree |
| sinh cosh tanh erf | not in my ten, which was the Support library only | agree: `llvm/lib/Analysis/ConstantFolding.cpp:2885-3179` |
| realpath | "Linux body": I had read the list without its last switch | agree: written, off by default (`LLVM_LIBC_ENABLE_EXPERIMENTAL_ENTRYPOINTS`, `libc/config/linux/x86_64/entrypoints.txt:1549`) |

**My other six are behind checks, as it implies.** Leave the check unset and LLVM compiles them out:

| Name | The check |
|---|---|
| backtrace | `HAVE_BACKTRACE`, `Signals.inc:49,905`; option `LLVM_ENABLE_BACKTRACES`, `llvm/CMakeLists.txt:649` |
| futimens | `HAVE_FUTIMENS`, `Path.inc:830`, `config-ix.cmake:396`; without it "function not supported", `Path.inc:858` |
| getrusage | `HAVE_GETRUSAGE`, `Process.inc:51`, `config-ix.cmake:394`; without it, zero |
| mallinfo | `HAVE_MALLINFO`, `Process.inc:94`, `config-ix.cmake:407` |
| pthread_setschedparam | `__linux__` or Cygwin, and `SCHED_IDLE`: `Threading.inc`, set_thread_priority |
| syscall | `__linux__`: `Signals.inc:468`, `Threading.inc:161` |

**The 75 that exist only as Linux code: the same 75 here, with 40 to write and 35 to refuse.** I
counted 56 because I took only what LLVM's Support library calls; the bench plan took all of libLLVM.
Four of its names have no file of their own under `*/linux/` (exit, stdin, stdout, stderr: their
Linux part lies one layer down). Of the 75, 40 have a UnaOS call or need none and get a real
body. 35 have no kernel call and get an honest "not supported" (rows below). Eight more belong
on the writing list: `stat fstat lstat` (the bench plan says why its count misses them) and
`getpagesize fdopen sched_yield timespec_get getentropy`, which libc++ or LLVM's source calls.
**So: 48 small bodies to write, 35 refusals, 9 absent functions, plus the layers below them.**

Two open points of the bench plan, answered from source:
- `_POSIX_TIMERS` is not needed: libc++ takes `timespec_get` on this library (`libcxx/src/chrono.cpp:32-34`).
- `isinf` and `logl`: no caller in LLVM here either; from libstdc++, so they go with it.
One difference: wide characters ARE needed in libc++, because `llvm/include/llvm/Support/ConvertUTF.h:244-256`
uses `std::wstring`. The missing `wcsftime` and wide printf are not asked for by libc++'s `no_locale` files.

## Counts for the merged list

317 names. "Needs a UnaOS body" counts every name that stands on one: all mutexes and
conditions share one file, all of stdio another.

| Group | Ready | Needs a UnaOS body, call exists | No kernel call | Empty | Missing, no call needed |
|---|---|---|---|---|---|
| Memory | 0 | 11 | 1 | 0 | 0 |
| Strings and maths (no OS part) | 80 | 0 | 0 | 0 | 4 |
| Stdio and files | 6 | 52 | 14 | 0 | 0 |
| Time | 4 | 5 | 1 | 0 | 1 |
| Threads and locks | 8 | 30 | 3 | 0 | 0 |
| Locale and wide characters | 43 | 0 | 0 | 0 | 0 |
| Dynamic loading | 0 | 1 | 0 | 5 | 0 |
| Process and signals | 4 | 12 | 13 | 0 | 0 |
| Host, users and the rest | 0 | 2 | 14 | 0 | 3 |
| **All** | 145 | 113 | 46 | 5 | 8 |

The 46 do not stop rustc or lld. **LLVM can honestly do without every one of them**; each row
says how. What is lost: links and locks between two builds in one folder, crash reports, file times
and permissions set by tools, processor-time figures, sockets.

## Questions for the kernel side

The bench plan's K1-K7 stand. In the merged call text: K5 (own path) is answered by 114 START_INFO
and its descriptor table by the one handle table. Still open:

1. **K1, the largest: a program may use 64 MiB in all.** The nightly's libLLVM is 208 MB and
   librustc_driver 165 MB [measured]; one compile of our kernel used 1,118 MiB [measured, on the
   Linux layer]. K2: a first stack above 1 MiB.
2. **95 MAP, 97 PROTECT (K3).** The allocator reserves a large range with no access and opens it piece
   by piece, then gives pages back while keeping the range
   (`compiler-rt/lib/scudo/standalone/mem_map_linux.cpp`). Is memory spent only at first touch?
   Giving back has no call; mapping again over the same range would serve.
3. **97 PROTECT (K6)** must allow "was writable, now executable": a loaded proc macro needs it.
4. **88 DUP** must take the number to land on (`dup2`).
5. **82 WAIT_PID** needs an answer without waiting (WNOHANG).
6. **Own thread number (K4):** not in 90-94. A field in 94 would do.
7. **23 join** must return only when the ended thread's stack is no longer in use; llvm-libc
   otherwise waits on a word the kernel clears (`threads/linux/thread.cpp`, Thread::wait).

## Memory

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `malloc` `calloc` `realloc` `free` `aligned_alloc` `posix_memalign` | Support, libc++, libc++abi, libunwind, builtins, lld, shim | from Scudo | 95 MAP, 96 UNMAP, 97 PROTECT, 92/26 futex, random | Scudo from `compiler-rt/lib/scudo/standalone`, switched on by `LLVM_LIBC_INCLUDE_SCUDO` (`libc/src/stdlib/CMakeLists.txt:505`). Needs a UnaOS map file and OS file like its Fuchsia pair (`mem_map_fuchsia.cpp` 266 lines, `fuchsia.cpp` 236). See kernel question 1. |
| `mmap` `munmap` `mprotect` | Support, builtins | Linux body `src/sys/mman/linux/` | 95, 96, 97 | Memory without a file only; `Memory.inc:115`. Mapping a file is the next row. |
| `msync` | LLVM elsewhere | Linux body `src/sys/mman/linux/msync.cpp` | none (file mapping) | `mmap` of a file answers "not supported": MemoryBuffer then reads the file (`MemoryBuffer.cpp:517-560`), FileOutputBuffer keeps the output in memory and writes it (`FileOutputBuffer.cpp:146-147`). LLVM does without. |
| `posix_madvise` | Support, lld | Linux body `src/sys/mman/linux/posix_madvise.cpp` | none needed | Advice: doing nothing and returning 0 is what the standard allows. `Path.inc:928-954`. |
| `getpagesize` | Support | Linux body `src/unistd/linux/getpagesize.cpp` | none needed | 4096, or from 114 START_INFO. |

## Strings and maths (no OS part)

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| memcmp memcpy memmove memset memchr bcmp strchr strcmp strcpy strdup strlen strncmp strncpy strnlen strpbrk strrchr strstr strsignal strerror strerror_r strtok_r strtod strtof strtold strtol strtoll strtoull atoi qsort rand srand getenv setjmp longjmp isalnum isalpha isblank isdigit islower isprint isspace isupper isxdigit tolower toupper abs strcat atexit | Support, lld, libc++, builtins, libc++abi, libunwind, shim, LLVM elsewhere | OS-independent | none |  |
| acos asin atan atan2 ceil cos exp exp2 fabs floor fmod log log10 log1p log2 logb ldexp modf pow rint round scalbn sin sqrt tan trunc ilogb hypot copysign isnan feclearexcept fetestexcept | libc++, LLVM elsewhere, builtins, Support | OS-independent | none |  |
| `cosh` `sinh` `tanh` `erf` | libc++, LLVM elsewhere | missing | none | The double versions are not written; only the float ones are (`src/math/generic/{cosh,sinh,tanh,erf}f.cpp`). Wanted by `llvm/lib/Analysis/ConstantFolding.cpp:2885-3179`. To write, in `src/math/generic/`: real numerical work, and wanted upstream. |

## Stdio and files

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `snprintf` `vsnprintf` `sprintf` `asprintf` `vasprintf` `sscanf` | Support, libc++, libc++abi, libunwind, lld, builtins | OS-independent | none | Formatting only. |
| fopen fclose fread fwrite fflush fgets fputs fputwc getc getwc ungetc ungetwc fseek fseeko ftell ftello feof ferror clearerr fileno rewind setbuf printf fprintf vfprintf putchar | libc++, builtins, Support, libunwind, libc++abi, LLVM elsewhere | OS-independent | 100-103, 108 | All written above ONE OS file: `src/__support/File/linux/file.cpp` (179 lines), plus `src/stdio/linux/` stdin/out/err. |
| `fdopen` | libc++ | Linux body `src/stdio/linux/fdopen.cpp` | 104 |  |
| `open` | Support, libc++ | Linux body `src/fcntl/linux/open.cpp` | 100 OPEN |  |
| `close` | Support, lld, libc++ | Linux body `src/unistd/linux/close.cpp` | 108 CLOSE |  |
| `read` `write` `pread` | Support, libc++, shim, LLVM elsewhere | Linux body `src/unistd/linux/` | 101 READ, 102 WRITE | Offset or at-position is in the call text. |
| `lseek` | Support | Linux body `src/unistd/linux/lseek.cpp` | 103 SEEK |  |
| `ftruncate` | LLVM elsewhere | Linux body `src/unistd/linux/ftruncate.cpp` | 106 SET_LEN |  |
| `stat` `lstat` | Support | Linux body `src/sys/stat/linux/` | 105 STAT by path | No links, so both are the same. |
| `fstat` | Support | Linux body `src/sys/stat/linux/fstat.cpp` | 104 STAT by handle |  |
| `isatty` | Support, libc++ | Linux body `src/unistd/linux/isatty.cpp` | 104 (kind = console) |  |
| `access` | Support | Linux body `src/unistd/linux/access.cpp` | 105 | Exists / is a folder. No permission answer: see chmod. |
| `mkdir` | Support | Linux body `src/sys/stat/linux/mkdir.cpp` | 110 |  |
| `unlink` `remove` | Support, libc++ | Linux body `src/unistd/linux/`; Linux body `src/stdio/linux/` | 113, 111 |  |
| `rename` | Support | Linux body `src/stdio/linux/rename.cpp` | 112 |  |
| `opendir` `readdir` `closedir` | Support, libc++ | OS-independent | 100, 109 LIST, 108 | Above one OS file: `src/__support/File/linux/dir.cpp` (76 lines). |
| `dup` | Support | Linux body `src/unistd/linux/dup.cpp` | 88 DUP |  |
| `dup2` | Support | Linux body `src/unistd/linux/dup2.cpp` | 88 DUP | Only if 88 can take the number to land on (`Process.inc:248`). Kernel question 2. |
| `pipe` | Support | Linux body `src/unistd/linux/pipe.cpp` | 84 PIPE | `raw_socket_stream.cpp` only. |
| `poll` | Support | Linux body `src/poll/linux/poll.cpp` | 89 POLL | `raw_socket_stream.cpp` only. |
| `getcwd` | Support, libc++ | Linux body `src/unistd/linux/getcwd.cpp` | 114 START_INFO |  |
| `realpath` | Support, libc++ | Linux body `src/stdlib/linux/realpath.cpp` | 105, 114 | Written for Linux but behind `LLVM_LIBC_ENABLE_EXPERIMENTAL_ENTRYPOINTS` (`config/linux/x86_64/entrypoints.txt:1549`), so off by default. Without links ours only tidies the text and checks that the path exists. |
| `chdir` | Support | Linux body `src/unistd/linux/chdir.cpp` | none | `Path.inc:414` set_current_path, reached only from `VirtualFileSystem.cpp:381`. rustc never calls it. Answers "not supported". |
| `chmod` `fchmod` `fchown` | Support, libc++ | Linux body `src/sys/stat/linux/`; Linux body `src/unistd/linux/` | none (permissions) | Used when copying or finishing tool outputs (`FileUtilities.cpp:322-324`, `FileCollector.cpp:226`), not by rustc's object writer or lld's ELF writer. |
| `umask` | Support | missing | none (permissions) | Missing. `Path.inc:808`, no feature check. One caller, `FileUtilities.cpp:320`. Written as a value kept by the library. |
| `futimens` | Support | missing | none (setting file times) | Missing. Remove honestly: leave `HAVE_FUTIMENS` unset, `Path.inc:834-858` then returns function_not_supported. |
| `link` `symlink` | Support, lld, libc++ | Linux body `src/unistd/linux/` | none (links) | Return "not supported". Callers: `LockFileManager.cpp:239`, `ThinLTOCodeGenerator.cpp:955` (which copies when the link fails). |
| `readlink` | Support | Linux body `src/unistd/linux/readlink.cpp` | none (links) | "Not a link" is the true answer for every existing file. |
| `fcntl` | Support | Linux body `src/fcntl/linux/fcntl.cpp` | none (file locks; copy of a handle = 88) | `Path.inc:1106` copies a handle: 88. `:1337` locks: "no locks available". |
| `flock` | LLVM elsewhere | missing | none (file locks) | Missing. LLVM's own use is a struct of that name; the call is Rust's, and rustc has an unsupported arm for it. |
| `statfs` `fstatfs` | LLVM elsewhere | missing | none (what file system) | Missing; llvm-libc has `statvfs`. `Path.inc:66-109, 492`: is the file local? One UnaOS arm answering yes, as Fuchsia has. |
| `ioctl` | Support, libc++ | Linux body `src/sys/ioctl/linux/ioctl.cpp` | none (console width) | `Process.inc:325`. Fails, width 0 = unknown, as with output to a file. |

## Time

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `clock_gettime` `gettimeofday` `timespec_get` `time` | libc++, lld | Linux body `src/time/linux/`; OS-independent | 94 QUERY_NUM (ns since boot); existing time call | Steady and wall clock. `src/time/linux/`, `src/__support/time/linux/`. |
| `nanosleep` | libc++ | Linux body `src/time/linux/nanosleep.cpp` | existing sleep |  |
| `usleep` | Support | missing | existing sleep | Missing. `Path.inc:1344`. Three lines above nanosleep; to write in `src/unistd/`. |
| `localtime` `localtime_r` `gmtime_r` `strftime` | lld, Support, libc++ | OS-independent | none | UTC until something names a time zone. |
| `getrusage` | Support | missing | none (processor time used) | Missing. Remove honestly: `HAVE_GETRUSAGE` unset, `Process.inc:53` reports zero. |

## Threads and locks

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `pthread_create` | Support, libc++, libunwind, lld | OS-independent | 91 THREAD_START | `src/__support/threads/linux/thread.cpp` (525 lines) becomes `threads/unaos/thread.cpp`. |
| `pthread_join` | Support, libc++ | OS-independent | 23 join |  |
| `pthread_detach` | Support, libc++ | OS-independent | 93 detach |  |
| `pthread_self` `pthread_attr_init` `pthread_attr_destroy` `pthread_attr_setstacksize` | Support, libc++ | OS-independent | 90 THREAD_PTR at start |  |
| `pthread_setname_np` `pthread_getname_np` | Support | OS-independent | none needed | Linux uses prctl and /proc. Kept in the library's thread record; or left out (`HAVE_PTHREAD_SETNAME_NP`, config-ix.cmake:454). |
| pthread_mutex_init pthread_mutex_lock pthread_mutex_trylock pthread_mutex_unlock pthread_mutex_destroy pthread_mutexattr_init pthread_mutexattr_settype pthread_mutexattr_destroy pthread_cond_wait pthread_cond_timedwait pthread_cond_clockwait pthread_cond_signal pthread_cond_broadcast pthread_cond_destroy pthread_rwlock_init pthread_rwlock_rdlock pthread_rwlock_wrlock pthread_rwlock_tryrdlock pthread_rwlock_trywrlock pthread_rwlock_unlock pthread_rwlock_destroy pthread_once | libc++, builtins, lld, Support, libunwind | OS-independent | 92 FUTEX_WAIT_FOR, 26 wake | All above ONE OS file: `src/__support/threads/linux/futex_utils.h` (137 lines) and `callonce.h`. |
| `pthread_key_create` `pthread_key_delete` `pthread_getspecific` `pthread_setspecific` | libc++, builtins, lld | OS-independent | none | See "Two kinds of thread". |
| `sched_yield` | libc++ | Linux body `src/sched/linux/sched_yield.cpp` | existing yield |  |
| `gettid` | Support | OS-independent | none named yet: ask for "my own thread number" in 94 | `threads/identifier.h:37`; locks and thread records use it. |
| `sched_getaffinity` `__sched_cpucount` | Support, LLVM elsewhere | Linux body `src/sched/linux/`; missing | none (which processors) | LLVM asks only under `__linux__` (`Threading.inc:364-429`). On UnaOS it asks `sysconf` for the count: 94. |
| `sysconf` | Support, libc++, builtins | Linux body `src/unistd/linux/sysconf.cpp` | 94 (CPUs); constants | `Threading.inc:415`, `libcxx/src/thread.cpp:68`. |
| `pthread_setschedparam` | Support | missing | none (thread priority) | Missing. Remove honestly: `Threading.inc` compiles it under `__linux__`/Cygwin only. |

## Locale and wide characters

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| setlocale newlocale freelocale localeconv strcoll strxfrm btowc wctob mbtowc mbrlen mbrtowc wcrtomb mbsrtowcs mbsnrtowcs wcsnrtombs wcscoll wcsxfrm iswctype iswalpha iswblank iswcntrl iswdigit iswlower iswprint iswpunct iswspace iswupper iswxdigit towlower towupper wcslen wcscmp wcsncmp wcscpy wcschr wcsrchr wcspbrk wcsstr wmemchr wmemcmp catopen catgets catclose | libc++ | OS-independent | none | All present at this commit. |

## Dynamic loading

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `dlopen` `dlsym` `dlclose` `dlerror` `dladdr` | Support, libc++, libunwind, builtins | empty | none | Listed, bodies empty (`src/dlfcn/*.cpp`). |
| `dl_iterate_phdr` | Support, libunwind | OS-independent | none needed | `src/link/dl_iterate_phdr.cpp` reads `__ehdr_start` but reports load address 0: "TODO: Calculate dlpi_addr in the PIE case". Right for a program at its fixed address, wrong for a relocated one: one fix, wanted upstream too. |

## Process and signals

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `posix_spawn` | Support | Linux body `src/spawn/linux/posix_spawn.cpp` | 83 SPAWN_REQ | `src/spawn/linux/posix_spawn.cpp` is fork+exec; ours fills the struct. |
| `posix_spawn_file_actions_init` `posix_spawn_file_actions_destroy` `posix_spawn_file_actions_addopen` `posix_spawn_file_actions_adddup2` | Support | OS-independent | become stdio[3] | LLVM only ever redirects 0, 1, 2 (`Program.inc:196-224`). |
| `wait` `wait4` | Support, libc++ | Linux body `src/sys/wait/linux/` | 82 WAIT_PID | `Program.inc:417`. Kernel question 3 (ask without waiting). |
| `kill` | Support | Linux body `src/signal/linux/kill.cpp` | existing kill |  |
| `getpid` | Support | Linux body `src/unistd/linux/getpid.cpp` | 94 |  |
| `_exit` `exit` `abort` `_Exit` | Support, shim, lld, libc++, libc++abi, libunwind, builtins, LLVM elsewhere | OS-independent | 2 EXIT | `src/__support/OSUtil/unaos/exit.cpp`. |
| `fork` `execv` `execve` | Support | Linux body `src/unistd/linux/` | none (copying a program) | `Program.inc:260-313`, reached only with a memory limit or a detached child (`Program.inc:189`); rustc and lld use neither. Return "not supported". |
| `sigemptyset` `sigfillset` `sigaddset` | Support | Linux body `src/signal/linux/` | none needed | Bits in memory; the Linux files move as they are. |
| `sigaction` `sigprocmask` `pthread_sigmask` `sigaltstack` `raise` `alarm` | Support | Linux body `src/signal/linux/`; Linux body `src/unistd/linux/` | none (signals) | `Signals.inc`, `Process.inc:262-279`, `Watchdog.inc:23`. Installing answers "not supported" (LLVM ignores the result, `Signals.inc:375`): no crash report, a temporary file may stay after a crash. `raise` ends the program with 2. |
| `getrlimit` `setrlimit` | Support | Linux body `src/sys/resource/linux/` | none (limits) | `Process.inc:140,160`: turn off crash files. We make none. `Program.inc:144` only with a memory limit. |
| `getsid` `setsid` | Support | Linux body `src/unistd/linux/` | none (sessions) | getsid is "is that program alive?" in `LockFileManager.cpp:122`; when unsure LLVM treats it as alive. |

## Host, users and the rest

| Name | Who needs it | State in llvm-libc | UnaOS call | Remark |
|---|---|---|---|---|
| `getentropy` | libc++ | Linux body `src/unistd/linux/getentropy.cpp` | existing random | libc++ random_device. |
| `getauxval` | Support, libunwind, builtins | Linux body `src/sys/auxv/linux/getauxval.cpp` | 114 START_INFO | Or left out: `HAVE_GETAUXVAL`, `Process.inc:72`. |
| `gethostname` `uname` | Support | Linux body `src/unistd/linux/`; Linux body `src/sys/utsname/linux/` | none (machine name) | `LockFileManager.cpp:103`; `TargetParser/Unix/Host.inc:33`. Fixed answers "unaos". |
| `getuid` | Support | Linux body `src/unistd/linux/getuid.cpp` | none (user number) | Only to look up a home folder, `Path.inc:1503`. |
| `getpwnam_r` `getpwuid_r` | Support | missing | none (users) | Missing. `Path.inc:715,1503`, no feature check. Fuchsia-style `#if` or a body saying "no such user", which both callers accept. HOME comes from the environment. |
| `socket` `bind` `listen` `accept` `connect` `shutdown` `setsockopt` | Support, libc++ | Linux body `src/sys/socket/linux/` | none (sockets) | One file, `lib/Support/raw_socket_stream.cpp`. Must compile (headers); is never linked into rustc or lld. |
| `shm_open` `shm_unlink` | LLVM elsewhere | Linux body `src/sys/mman/linux/` | none (shared memory) | `lib/ExecutionEngine/Orc/` only: running code just made. Must compile; not linked. |
| `backtrace` | Support | missing | none | Missing. Remove honestly: `HAVE_BACKTRACE` unset, `LLVM_ENABLE_BACKTRACES=OFF` (`llvm/CMakeLists.txt:649`, `Signals.inc:903`). |
| `mallinfo` | Support | missing | none | Missing. Remove honestly: `HAVE_MALLINFO` unset (`Process.inc:96`); a statistic. |
| `syscall` | Support, libc++, libc++abi, libunwind | Linux body `src/unistd/linux/syscall.cpp` | none | Built, not listed. All of LLVM's callers sit under `__linux__`. libc++ needs its own UnaOS arm in `libcxx/src/atomic.cpp:60` (the general one only polls). |

`__cxa_atexit`, `__cxa_finalize` (`libc/src/stdlib/atexit.cpp:23,27`) and `__cxa_thread_atexit_impl`
(`libc/src/__support/threads/thread.cpp:145`) are there. zlib, libxml2, iconv
(`LLVM_ENABLE_ICONV`, off by default, `llvm/CMakeLists.txt:699`) and libedit are options.
`copy_file_range`, `sendfile`, `openat`, `unlinkat`, `utimensat`, `pathconf`, `fdopendir` belong to
libc++'s `<filesystem>`, which LLVM does not use [measured: 0 files].

## Localization: ON, and its 16 missing names do not matter

llvm-libc lacks 16 per-locale names (`iswalpha_l` and ten like it, `towlower_l`, `towupper_l`,
`wcscoll_l`, `wcsxfrm_l`, `nl_langinfo_l`). libc++ does not call them on this library: its
`llvm_libc.h` takes the `no_locale/` headers, which use the plain names, all present. It cannot be
switched off: that removes `<sstream>`, `<iomanip>`, `<regex>` and the streams
(`libcxx/include/sstream:320`, `ostream:180`), used by `rustc_llvm/llvm-wrapper/RustWrapper.cpp:43`,
`lld/Common/ErrorHandler.cpp` and about 22 files of `llvm/lib`.

LLVM's own recipe for this pair has threads, localization, wide characters and the steady clock OFF.
**So we are the first in this tree to switch them on together: expect faults to fix in libc++ and
llvm-libc themselves, and to offer back.**

## The five empty dl functions

LLVM's callers: `DynamicLibrary.inc:19-57` (plugins), `Signals.inc:933,952` (naming a crash address),
`Path.inc:332` (where am I). `LLVM_ENABLE_PLUGINS=OFF` (`llvm/CMakeLists.txt:1146`) and no
`HAVE_DLOPEN` (`config-ix.cmake:466`) remove the first two; "where am I" gets a UnaOS arm on 114.
In a statically linked rustc nothing in C++ calls them. The one caller that matters is Rust:
`compiler/rustc_metadata/src/host_dylib.rs:16,34`, through the `libloading` crate.

**What a proc macro needs, at least.** A small one, built here for Linux [measured]: one 5.8 MB
shared file that carries its own std, exports one symbol, `__rustc_proc_macro_decls_<id>__`, and asks
the loader for relocation of its own addresses and for thread variables (`__tls_get_addr`; 5 such
entries). With UnaOS's std, which calls the kernel directly, it should import almost nothing else
[judgement]. So:
- **From the OS:** 100/101 to read the file, 95 to place it, 97 to make its code executable. No
  other call.
- **From us:** a loader that places the segments, relocates, gives the library its thread-variable
  block on every thread that enters it, registers its unwind tables, runs its constructors and finds
  one symbol. No search paths, no libraries that need libraries, no unloading (rustc never unloads,
  `host_dylib.rs`, load_symbol_from_dylib). The bench plan's option 2.
- **From the C library:** nothing, if that loader lives in std's UnaOS layer behind `libloading`.
  Option 1, a real `dlopen` in llvm-libc, can be put on top later.

**Statically linked proc macros: there is no accepted way in this tree.** A crate marked as a proc
macro must have a dylib (`compiler/rustc_metadata/src/creader.rs:641-651`: `expect("no dylib for a
proc-macro crate")`, then dlsym; `locator.rs:551` demands that flavour). A target without dynamic
linking may not build one (`compiler/rustc_session/src/output.rs:132-140`). The one exception is the
unstable `-Z wasm-proc-macros` (`options.rs:3028`, `output.rs:141-147`): the file is found, then the same dlsym
is called on it, and there is no WebAssembly runner in the compiler. Building our four macros into
rustc would be a special case, so it is out.

Which crates want one [measured, `cargo tree --offline --locked`]: the **x86_64 kernel** const_fn and
rustversion (both through the `x86_64` crate); the **aarch64 kernel none**; the **boot loader**
ptr_meta_derive and uefi-macros. So the aarch64 kernel can be compiled before the loader exists.

## Two kinds of thread in one program

rustc has threads made by Rust std and threads LLVM makes through pthread.

- llvm-libc keeps everything per thread in ordinary ELF thread variables: errno
  (`libc/src/errno/libc_errno.cpp:25`), the thread record `self` (`threads/thread.h:235`), pthread
  keys (`thread.cpp:104`), end-of-thread callbacks (`:137`). Nothing sits in a private place at the
  thread pointer. So a C function works on ANY thread whose pointer leads to a proper copy of the
  program's thread-variable image, whoever started it.
- **The shared rule**, written once and kept by both: x86_64, image below the pointer, the word AT
  the pointer holds the pointer itself, stack guard at +0x28 (`startup/linux/x86_64/tls.cpp`);
  aarch64, 16 bytes at the pointer, image above.
- On a thread std started, `self` has no record. errno, locks and `pthread_getspecific` work. Thread
  names, join, and the callbacks at thread end follow the empty record, so C++ thread variables with
  destructors would leak or crash.
- **The two plans differ on the cure.** The bench plan: when a Rust program links llvm-libc, that
  library owns start and threads and std starts threads through it. Mine: std stays as it is;
  llvm-libc makes a record on first use for a thread it did not start (about 40 lines in
  `threads/thread.cpp`) and std's thread end runs its callbacks. I lean to mine: std is one
  compiled library for all programs, and theirs gives it two ways of starting a thread. **The std
  seat decides, before pthread is written.** Neither has been tried.
- Start-up: std owns `_start` and runs the constructor table (`sys/pal/unaos/mod.rs`, `start`). In a
  Rust program llvm-libc's own preparation (environment, main thread's record:
  `startup/linux/do_start.cpp`) runs as the first constructor; a pure C program uses its `_start`.
- **One unwinder only.** The Rust crate `unwinding` (as std uses on Xous) and libunwind define the
  same global names (`vendor/unwinding-0.2.10/src/unwinder/mod.rs:61`). In rustc, std's serves both;
  libunwind goes into pure C++ programs.

## Build order and settings

Names found in the tree; values are what we need; not one step has been run.

| Step | Settings |
|---|---|
| 0. clang, lld, llvm-tblgen for the build machine, knowing `unaos` (built by the machine's clang 18) | `LLVM_ENABLE_PROJECTS=clang;lld`, `LLVM_TARGETS_TO_BUILD=X86;AArch64`, `CMAKE_BUILD_TYPE=Release`, `LLVM_INCLUDE_{TESTS,EXAMPLES,BENCHMARKS}=OFF`, `LLVM_PARALLEL_LINK_JOBS=1` |
| 1. compiler-rt builtins (from here on built by step 0) | `COMPILER_RT_DEFAULT_TARGET_ONLY=ON`, `COMPILER_RT_BUILD_BUILTINS=ON`, `COMPILER_RT_BUILD_{SANITIZERS,XRAY,LIBFUZZER,PROFILE,CTX_PROFILE,MEMPROF,ORC,GWP_ASAN}=OFF`, `CMAKE_C_COMPILER_TARGET=x86_64-unknown-unaos` |
| 2. llvm-libc with Scudo | `LLVM_LIBC_FULL_BUILD=ON`, `LIBC_TARGET_TRIPLE=x86_64-unknown-unaos`, `LLVM_LIBC_INCLUDE_SCUDO=ON`, `COMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC=ON` |
| 3. libunwind | `LIBUNWIND_ENABLE_SHARED=OFF`, `LIBUNWIND_USE_COMPILER_RT=ON` |
| 4. libc++abi | `LIBCXXABI_ENABLE_SHARED=OFF`, `LIBCXXABI_USE_LLVM_UNWINDER=ON`, `LIBCXXABI_USE_COMPILER_RT=ON`, `LIBCXXABI_ENABLE_THREADS=ON`, `LIBCXXABI_HAS_PTHREAD_API=ON` |
| 5. libc++ | `RUNTIMES_USE_LIBC=llvm-libc`, `LIBCXX_CXX_ABI=libcxxabi`, `LIBCXX_ENABLE_SHARED=OFF`, `LIBCXX_HAS_PTHREAD_API=ON`, `LIBCXX_ENABLE_{THREADS,MONOTONIC_CLOCK,LOCALIZATION,WIDE_CHARACTERS,RANDOM_DEVICE,EXCEPTIONS,RTTI}=ON`, `LIBCXX_ENABLE_FILESYSTEM=OFF` |
| 6. LLVM and lld for UnaOS | `LLVM_HOST_TRIPLE=x86_64-unknown-unaos`, `CMAKE_SYSTEM_NAME=UnaOS`, `CMAKE_SYSROOT`, `LLVM_NATIVE_TOOL_DIR` (step 0), `LLVM_ENABLE_PROJECTS=lld`, `LLVM_TARGETS_TO_BUILD=X86;AArch64`, `LLVM_ENABLE_{THREADS,LIBCXX,LLVM_LIBC,LLD}=ON`, `LLVM_ENABLE_{PLUGINS,ZLIB,ZSTD,LIBXML2,LIBEDIT,Z3_SOLVER,BACKTRACES,CRASH_OVERRIDES}=OFF`, `LLVM_BUILD_{LLVM_DYLIB,TOOLS}=OFF`, tests off |

**Can clang 18.1.3 build libc and libc++ 23 for UnaOS? No; the tree's own clang comes first.** It is
new enough to build LLVM and clang (least version 5.0,
`llvm/cmake/modules/CheckCompilerVersion.cmake:10`) and by its document llvm-libc (11,
`libc/docs/compiler_support.md`). But libc++ supports only clang 21 and later: 18 gets a warning, not
an error (`libcxx/include/__configuration/compiler.h:35-37`), and may then fail in the headers. And
clang 18 does not know the name `unaos`, which has to be written into clang itself. The rest of this
machine is enough: ld.lld 18.1.3 for step 0, cmake 3.28.3 (a warning asks for 3.31,
`libc/CMakeLists.txt:2`), ninja 1.11.1, gcc 13.3.0 not needed. llvm-libc's header maker wants PyYAML, which is here.

**Can this cloud machine do it?** (4 cores at 2.1 GHz, 15 GB, 25 GB free [measured].) Steps 0 to 6,
yes, one after another, on a copy of the source. Source files [measured]: step 0 about 3,300; steps
1-5 about 1,800 small ones; step 6 about 2,200. `-j4`, one link at a time; `-j2` only if memory runs
out, for twice the hours. Estimates, not measured: step 0, 3-5 hours and 4 GB; steps 1-5, under an
hour and 1 GB; step 6, 2-4 hours and 3 GB. The whole rustc for UnaOS does not fit here well: Rust's
guide asks for 30 GB free for an ordinary build
(`src/doc/rustc-dev-guide/src/building/prerequisites.md:18`). It belongs on the bench machine
(20 cores, 139 GB free by the bench plan).
