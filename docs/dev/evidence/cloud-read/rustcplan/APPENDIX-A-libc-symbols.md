# Appendix A: every C library name the compiler asks for

Measured, not guessed: the undefined symbols (`readelf --dyn-syms -W`, section UND) of the four
programs in the installed nightly, compiler commit 76456a688, on Linux x86_64. Linux spellings are
folded (`open64` is `open`, `__isoc23_strtol` is `strtol`). Compiler, C++ and unwinder internals
(`_Unwind_*`, `__cxa_*`, `_ZT*`) are left out.

R = librustc_driver, L = libLLVM, D = rust-lld, C = cargo. `!` = not listed for Linux x86_64 in
llvm-libc at this commit. `0` = listed, body empty. "Listed" does not mean tested, and `realpath` is
listed behind a switch that is off by default.

**This is what the LINUX build asks for: the ceiling, not the bill.** Names marked only R or C come
from Rust's std for Linux, from Rust crates that use Linux directly, or from C libraries inside
cargo. UnaOS's std asks no C library, so they fall away as each crate is taught UnaOS. What the C++
side needs on UnaOS is Appendix C.

451 names: rustc_driver 269, libLLVM 289, rust-lld 38, cargo 271. In llvm-libc: 323.

| Group | Names | R | L | D | C | Not in llvm-libc |
|---|---|---|---|---|---|---|
| zlib (its own source, or off) | 9 | 0 | 4 | 5 | 0 | 9 |
| Threads | 49 | 27 | 28 | 9 | 40 | 8 |
| Memory | 15 | 9 | 13 | 4 | 9 | 1 |
| Locale and wide characters | 45 | 42 | 42 | 0 | 3 | 26 |
| Sockets and names | 23 | 21 | 6 | 0 | 20 | 4 |
| Dynamic loading | 6 | 6 | 6 | 0 | 6 | 0 |
| Signals | 16 | 16 | 9 | 0 | 6 | 5 |
| Processes, users, the machine | 64 | 43 | 33 | 3 | 45 | 30 |
| Time | 13 | 2 | 8 | 2 | 11 | 2 |
| Files and folders | 70 | 59 | 39 | 1 | 59 | 15 |
| Stdio | 35 | 20 | 21 | 2 | 25 | 0 |
| Strings and conversions | 51 | 14 | 41 | 12 | 32 | 5 |
| Maths | 36 | 0 | 36 | 0 | 2 | 6 |
| The rest | 19 | 10 | 3 | 0 | 13 | 17 |

## zlib (its own source, or off)

`adler32`! D, `adler32_combine`! D, `compress2`! L, `compressBound`! L, `crc32`! L, `deflate`! D, `deflateEnd`! D, `deflateInit2_`! D, `uncompress`! L.

## Threads

`__pthread_key_create`! RLD, `__sched_cpucount`! L, `gettid` RC, `prctl` R, `pthread_attr_destroy` RLC, `pthread_attr_getguardsize` RC, `pthread_attr_getstack` RC, `pthread_attr_init` RLC, `pthread_attr_setdetachstate` C, `pthread_attr_setstacksize` RLC, `pthread_cond_broadcast` LC, `pthread_cond_destroy` LC, `pthread_cond_init` C, `pthread_cond_signal` LC, `pthread_cond_timedwait` C, `pthread_cond_wait` LC, `pthread_create` RLDC, `pthread_detach` RLC, `pthread_getattr_np`! RC, `pthread_getname_np` L, `pthread_getspecific` LDC, `pthread_join` RLC, `pthread_key_create` RLDC, `pthread_key_delete` RLDC, `pthread_kill`! RC, `pthread_mutex_destroy` C, `pthread_mutex_init` C, `pthread_mutex_lock` RLDC, `pthread_mutex_trylock` C, `pthread_mutex_unlock` RLDC, `pthread_mutexattr_destroy` C, `pthread_mutexattr_init` C, `pthread_mutexattr_settype` C, `pthread_once` RLDC, `pthread_rwlock_destroy` C, `pthread_rwlock_init` C, `pthread_rwlock_rdlock` LC, `pthread_rwlock_unlock` LC, `pthread_rwlock_wrlock` LC, `pthread_self` RLC, `pthread_setname_np` RLC, `pthread_setschedparam`! L, `pthread_setspecific` RLDC, `pthread_sigmask` RL, `sched_getaffinity` RLC, `sched_yield` RC, `sem_init`! R, `sem_post`! R, `sem_wait`! R.

## Memory

`aligned_alloc` L, `calloc` RLDC, `free` RLDC, `mallinfo`! L, `malloc` RLDC, `mmap` RLC, `mprotect` RLC, `mremap` C, `msync` RL, `munmap` RLC, `posix_madvise` LD, `posix_memalign` RC, `realloc` RLC, `shm_open` L, `shm_unlink` L.

## Locale and wide characters

`__ctype_b_loc`! LC, `__ctype_tolower_loc`! LC, `__ctype_toupper_loc`! LC, `__duplocale`! RL, `__freelocale`! RL, `__iswctype_l`! RL, `__newlocale`! RL, `__nl_langinfo_l`! RL, `__strcoll_l`! RL, `__strftime_l`! RL, `__strtod_l`! RL, `__strtof_l`! RL, `__strxfrm_l`! RL, `__towlower_l`! RL, `__towupper_l`! RL, `__uselocale`! RL, `__wcscoll_l`! RL, `__wcsftime_l`! RL, `__wcsxfrm_l`! RL, `__wctype_l`! RL, `bind_textdomain_codeset`! RL, `bindtextdomain`! RL, `btowc` RL, `dgettext`! RL, `getwc` R, `iconv`! RL, `iconv_close`! RL, `iconv_open`! RL, `mbrtowc` RL, `mbsnrtowcs` RL, `mbsrtowcs` RL, `putwc` R, `setlocale` RL, `strtold_l` RL, `ungetwc` R, `wcrtomb` RL, `wcscmp` RL, `wcslen` RL, `wcsnrtombs` RL, `wctob` RL, `wmemchr` RL, `wmemcmp` RL, `wmemcpy` RL, `wmemmove` RL, `wmemset` RL.

## Sockets and names

`accept` L, `accept4` RC, `bind` RLC, `connect` RLC, `freeaddrinfo`! RC, `gai_strerror`! RC, `getaddrinfo`! RC, `getpeername` R, `getsockname` RC, `getsockopt` RC, `inet_pton`! C, `listen` RLC, `recv` RC, `recvfrom` R, `recvmsg` RC, `send` RC, `sendfile` RC, `sendmsg` RC, `sendto` RC, `setsockopt` RC, `shutdown` RLC, `socket` RLC, `socketpair` RC.

## Dynamic loading

`dl_iterate_phdr` RLC, `dladdr`0 RLC, `dlclose`0 RLC, `dlerror`0 RLC, `dlopen`0 RLC, `dlsym`0 RLC.

## Signals

`alarm` RL, `kill` RLC, `killpg`! R, `raise` RL, `sigaction` RLC, `sigaddset` RLC, `sigaltstack` RLC, `sigdelset` R, `sigemptyset` RLC, `sigfillset` RL, `sigismember`! R, `signal` RC, `signalfd`! R, `sigprocmask` RL, `sigsuspend`! R, `sigwait`! R.

## Processes, users, the machine

`_Exit` L, `_exit` RLC, `abort` RLDC, `backtrace`! RL, `backtrace_symbols_fd`! R, `environ` RLC, `execv` L, `execve` L, `execvp`! RC, `exit` RLDC, `fork` RLC, `get_nprocs`! L, `getauxval` RLC, `getenv` RLDC, `geteuid` C, `getgid` C, `gethostname` RLC, `getpagesize` C, `getpgid`! C, `getpid` RLC, `getppid` RC, `getpwnam`! C, `getpwnam_r`! L, `getpwuid_r`! RLC, `getrlimit` L, `getrusage`! L, `getsid` LC, `getuid` RLC, `posix_spawn` L, `posix_spawn_file_actions_addchdir`! RC, `posix_spawn_file_actions_addchdir_np`! RC, `posix_spawn_file_actions_addclose` R, `posix_spawn_file_actions_adddup2` RLC, `posix_spawn_file_actions_addopen` L, `posix_spawn_file_actions_destroy` RLC, `posix_spawn_file_actions_init` RLC, `posix_spawnattr_destroy`! RC, `posix_spawnattr_getflags`! R, `posix_spawnattr_getpgroup`! R, `posix_spawnattr_getsigdefault`! R, `posix_spawnattr_getsigmask`! R, `posix_spawnattr_init`! RC, `posix_spawnattr_setflags`! RC, `posix_spawnattr_setpgroup`! RC, `posix_spawnattr_setsigdefault`! RC, `posix_spawnattr_setsigmask`! R, `posix_spawnp`! RC, `secure_getenv`! C, `setenv` RC, `setgid`! RC, `setgroups`! RC, `setpgid`! RC, `setrlimit` L, `setsid` RLC, `setuid`! RC, `syscall`! RLC, `sysconf` RLC, `umask`! LC, `uname` LC, `unsetenv` RC, `wait` L, `wait4` LC, `waitid`! RC, `waitpid` RC.

## Time

`clock_gettime` RLC, `clock_nanosleep`! RC, `difftime` C, `gettimeofday` LC, `gmtime` C, `gmtime_r` LC, `localtime` D, `localtime_r` LC, `mktime` C, `nanosleep` LC, `strftime` LC, `time` LDC, `usleep`! L.

## Files and folders

`__xmknod`! L, `access` LC, `chdir` RLC, `chmod` RLC, `chown` R, `close` RLDC, `closedir` RLC, `copy_file_range`! RC, `dirfd` RC, `dup` RLC, `dup2` RLC, `fchmod` RLC, `fchmodat` R, `fchown` RLC, `fcntl` RLC, `fdatasync`! R, `fdopendir` RC, `flock`! RLC, `fstat` RLC, `fstatat`! RC, `fstatfs`! L, `fsync` RC, `ftruncate` RLC, `futimens`! RLC, `getcwd` RLC, `getentropy` C, `getrandom` RC, `ioctl` RLC, `isatty` RLC, `lchown`! RC, `link` LC, `linkat` RC, `lseek` RLC, `lstat` RLC, `mkdir` RLC, `mkdirat` R, `open` RLC, `openat` RC, `opendir` RLC, `pipe` RL, `pipe2` RC, `poll` RLC, `pread` RLC, `preadv`! R, `pwrite` RC, `pwritev`! R, `read` RLC, `readdir` RLC, `readlink` RLC, `readv` RC, `realpath` RLC, `remove` LC, `rename` RLC, `renameat`! R, `renameat2`! R, `rmdir` RC, `select` C, `splice`! RC, `stat` RLC, `statfs`! LC, `statx`! RC, `symlink` RLC, `tcgetattr` C, `tcsetattr` C, `unlink` RLC, `unlinkat` RC, `utimensat` RC, `utimes` C, `write` RLC, `writev` RC.

## Stdio

`clearerr` L, `fclose` RLC, `fdopen` RC, `feof` LC, `ferror` LC, `fflush` RC, `fgets` LC, `fileno` RLC, `fopen` RLC, `fprintf` C, `fputc` RLC, `fputs` RLC, `fread` RLC, `fseek` C, `fseeko` R, `ftell` C, `ftello` R, `fwrite` RLC, `getc` R, `getcontext` C, `printf` L, `putc` R, `putchar` L, `rewind` C, `scanf` L, `setvbuf` RC, `snprintf` LDC, `sprintf` RL, `sscanf` LC, `stderr` RLC, `stdin` RLC, `stdout` RLC, `ungetc` R, `vfprintf` C, `vsnprintf` RLDC.

## Strings and conversions

`__assert_fail` C, `__errno_location`! RLC, `__rawmemchr`! C, `__xpg_strerror_r`! RC, `_longjmp`! C, `_setjmp`! LC, `bcmp` RLDC, `bsearch` C, `isalnum` L, `isalpha` L, `isblank` L, `islower` L, `isspace` L, `isupper` L, `isxdigit` L, `longjmp` L, `memchr` RLDC, `memcmp` RLDC, `memcpy` RLDC, `memmove` RLDC, `memset` RLDC, `qsort` LDC, `rand` L, `srand` L, `strcasecmp` C, `strchr` LDC, `strcmp` RLDC, `strcpy` LC, `strcspn` C, `strdup` RLC, `strerror` RLC, `strerror_r` L, `strlen` RLDC, `strncasecmp` C, `strncmp` LC, `strncpy` LDC, `strnlen` RLDC, `strpbrk` LC, `strrchr` LC, `strsignal` L, `strspn` C, `strstr` C, `strtod` L, `strtof` L, `strtok_r` L, `strtol` LC, `strtoll` L, `strtoul` RLC, `strtoull` L, `tolower` L, `toupper` L.

## Maths

`acos` L, `asin` L, `atan` L, `atan2` L, `ceil` L, `cos` L, `cosh`! L, `erf`! L, `exp` L, `exp2` L, `fabs` L, `feclearexcept` L, `fetestexcept` L, `floor` L, `fmod` L, `fmodf` L, `isinf`! L, `isnan` L, `ldexp` L, `log` LC, `log10` L, `log1p` L, `log2` L, `log2f` LC, `logb` L, `logf` L, `logl`! L, `modf` L, `pow` L, `rint` L, `round` L, `sin` L, `sinh`! L, `sqrt` L, `tan` L, `tanh`! L.

## The rest

`__ctype_get_mb_cur_max`! RL, `__isnan`! C, `__popcountdi2`! L, `__res_init`! RC, `ceilf` L, `chroot`! RC, `daemon`! R, `gnu_get_libc_version`! RC, `lutimes`! C, `makecontext`! C, `mkfifo`! R, `pause`! RC, `pidfd_getpid`! RC, `pidfd_spawnp`! RC, `setcontext` C, `shmat`! C, `shmdt`! C, `shmget`! C, `sysinfo`! R.
