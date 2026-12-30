# The syscall surface of a real Rust build

Measured 2026-12-30 on the cloud host for the self-hosting work (ROADMAP 1c, SH-5). No kernel source was changed.

- Toolchain: `rustc 1.101.0-nightly (76456a688 2026-10-25)`, `cargo 1.101.0-nightly (cad07cf8e 2026-10-23)`, LLVM 23.1.4,
  the tree's pin (`nightly-2026-10-26`), host `x86_64-unknown-linux-gnu`. The toolchain's own binaries were run, no rustup shim.
- Host: Linux 6.18.44, x86_64, 4 cores, glibc 2.39, gcc 13 as `cc`. strace 6.8. `CARGO_BUILD_JOBS=2`.
- Sealed: every run was inside `unshare -n` with loopback alone, the proxy variables unset and `CARGO_NET_OFFLINE=true`.
  ptrace works in there. No trace holds one `socket`, `connect`, `bind` or `sendto` call.
- A fresh target directory and an emptied environment each time. Each size was run three times: traced; sampled every
  millisecond from `/proc` for memory and threads; and with a preload that counts what never becomes a syscall.

**Read this first: the libc.** This toolchain is linked to glibc. The rustc staged for UnaOS is the musl build. The calls
rustc, cargo, std and LLVM make themselves are the same; those the libc makes are not. From glibc alone here: `rseq`,
`set_robust_list`, `clone3` for threads, `CLONE_CLEAR_SIGHAND`, `newfstatat` for `fstat`-like calls, `faccessat2`, the
`access` of `/etc/ld.so.preload`, all `ld.so` opens and `pread64`. musl uses `clone` for threads and `clone(CLONE_VM|CLONE_VFORK)` for a
spawn. The musl toolchain is not on this host and nothing was fetched, so it was not measured.

## The runs

| | hello | elf_core | vertex | abiprobe |
|---|---|---|---|---|
| what | `rustc hello.rs` | `cargo build -p elf_core`: 470 lines, `no_std`, no dependency | `cargo build -p vertex`: 29 crates, `serde_derive` and `clap_derive` (proc-macros), 6 build scripts run, one program linked | `user-abiprobe` as arroyo builds it: `build-std=core,compiler_builtins`, `--release`, linked by `rust-lld` with a script and no `cc` |
| syscalls | 5,068 | 11,713 | 134,063 | 44,997 |
| programs started (`execve` that worked) | 5 | 5 | 83 | 18 |
| processes in all / most at once | 4 / 4 | 5 / 2 | 74 / 7 | 17 / 6 |
| deepest tree | 4: rustc, cc, collect2, lld | 2: cargo, rustc | 5: cargo, rustc, cc, collect2, lld | 5 |
| threads at once, all processes (trace / sampled) | 10 / 10 | 10 / 10 | 22 / 21 | 18 / 18 |
| of these, not the first thread of their process | 6 | 8 | 16 | 14 |
| most threads in one process | rustc 6 | rustc 6 | rustc 8, cargo 6 | rustc 8, cargo 6 |
| highest fd number | 10 | 16 (cargo) | 22 (cargo) | 25 (cargo) |
| files opened, distinct / opens | 89 / 135 | 733 / 795 | 1,945 / 4,468 | 955 / 1,333 |
| bytes read / written by calls | 0.44 / 0.01 MB | 31.4 / 0.18 MB | 40.7 / 43.4 MB | 18.4 / 74.1 MB |
| largest single `read` / `write` | 8 KiB / 4 KiB | 4.5 MB / 58 KB | 4.5 MB / 486 KB | 3.0 MB / 1.7 MB |
| peak memory of one process (VmHWM) | rustc 84 MiB | rustc 101 MiB | rustc 320 MiB (`clap_builder`) | **rustc 1,062 MiB (`core`)** |
| peak memory of all, summed | 129 MiB | 169 MiB | 669 MiB | 1,318 MiB |
| largest address space of one process (VmPeak) | 736 MiB (lld) | 471 MiB | 863 MiB (lld) | 1,752 MiB |
| most arguments / bytes in one `execve` | 78 / 4.6 KB | 27 | 100 / 8.7 KB | **348** / 9.8 KB |
| environment in one `execve` | 19 | 33 | 41 | 43 / 3.7 KB |

One job at a time (`CARGO_BUILD_JOBS=1`): vertex 14 threads at once, 9 of them not first; abiprobe with one codegen unit the
same 14 and 9, and rustc still 1,073 MiB. Memory is `core`'s, not the parallelism's.
Two traces of `hello` gave 5,068 and 4,942 calls; the difference is `futex`. Take the counts to a few in a hundred.

Memory of the others: cargo 23 to 70 MiB, rust-lld 45 to 67 MiB, cc, collect2, the lld wrapper and build scripts under 3 MiB.

## What stops a build, tried one by one

A small seccomp launcher (`tools/refuse.c`) made this host answer as the `linuxabi` in this trunk answers (8,057 lines at
54bb45f79; **the bench's is newer, check each against yours**). Three builds each: hello, elf_core twice, and `quote` (which runs build scripts).

| what was refused | hello | elf_core | build scripts |
|---|---|---|---|
| nothing but `rseq` (`ENOSYS`) | built, runs | built | built |
| `tgkill` answering 0 and sending no signal | built, runs | | built, three times slower |
| **`ioctl(FIONBIO)` on a pipe: `ENOTTY`, as `sys.rs` 816-836 answers** | **rustc panics** | **cargo panics before the first crate** | **same** |
| `statfs` 137, `linkat` 265, `utimensat` 280, `faccessat2` 439: `ENOSYS`, each alone | built, runs | built | built |
| `clone3` `ENOSYS`; `fcntl(F_SETLK)` `EINVAL`; `TCGETS` `ENOTTY` | built, runs | built | built |
| every number that is not in the trunk's table, all at once | built, runs | built | built |
| the same and `FIONBIO`, `F_SETLK`, `rseq` as the trunk answers | **rustc panics** | **cargo panics** | **same** |
| one core and at most 256 fds | built, runs | built | built |
| no `/sys`; or `/dev` with `null` alone (no `urandom`, no `/dev/fd`) | built, runs | built | built |
| no `/proc` | rustc does not start: its own `$ORIGIN` comes from `/proc/self/exe` | same | same |
| `/proc` with `self/exe` alone | rustc and cargo do their work (the wrapper of lld needs its own name there) | built | link fails for that reason |
| `execve` with over 256 arguments: `E2BIG` (`proc.rs` 300) | | | abiprobe built: cargo tries again with an `@file` |

The panic is in std: `Command::output` reads two pipes at once and sets both non-blocking with `ioctl(fd, FIONBIO, &1)`,
not with `fcntl`. The text is "Inappropriate ioctl for device", process.rs 2488. `rustc --version` does not do it; every link
from rustc and the first act of cargo (`rustc -vV`) do.

**So the list for the kernel, in order:** `FIONBIO` on pipes and sockets; then room (1.1 GiB resident for one rustc,
16 threads that are not first in their process with two jobs, or 9 with one: the trunk has `MAX_THREADS` 12 and `MAX_PROCS` 16);
then the four missing calls, which cost correctness and not the build. `linkat` refused makes a copy. `utimensat` and file times decide what cargo builds again.

Read, not tried: `statx` by fd and `stat` in the trunk give an mtime of 0 and `statx` by path whole seconds. cargo compares
the times of its files to say what is fresh, so a second build may skip what changed.

## What the calls are for

- **futex** is the largest. Four in five are `WAKE` with nobody asleep. Three wait forms: `WAIT_PRIVATE`; `WAIT_BITSET_PRIVATE` with and without an
  absolute monotonic timeout; and `WAIT_BITSET_PRIVATE|CLOCK_REALTIME` with no timeout (glibc's condition variables). `WAIT_BITSET|CLOCK_REALTIME` without
  `PRIVATE` is `pthread_join` on the child's tid word: `CLONE_CHILD_CLEARTID` must wake it. No `REQUEUE`, no PI futex.
- **readlink** is next: rustc resolves every search path by asking each of its parts. 98 in 100 answer `EINVAL` (not a link).
  Each is a path walk, 28,186 of them for vertex.
- **madvise**: `MADV_DONTNEED` in nearly all (jemalloc in rustc), some `MADV_FREE`. 10,901 for vertex. In the trunk each one flushes.
- **clone**: threads by `clone3` with the flag set below. Programs are started two ways: `clone3(CLONE_VM|CLONE_VFORK|CLONE_CLEAR_SIGHAND)`
  (`posix_spawn`: cargo's three `rustc` probes, build scripts), and a plain fork, `clone(CHILD_CLEARTID|CHILD_SETTID|SIGCHLD)`: every
  rustc that cargo starts for a crate, and every linker rustc starts, 46 of vertex's. gcc uses `vfork`. After a fork std tells the parent of a failed `execve` over
  `socketpair(AF_UNIX, SOCK_SEQPACKET|SOCK_CLOEXEC)`: `recvfrom` answering 0 means it worked. So the socket's other end must close at `execve`.
- **The jobserver** is one pipe made by cargo, inherited as fds 3 and 5 and named in `CARGO_MAKEFLAGS`
  (`-j --jobserver-fds=3,5 --jobserver-auth=3,5`). One byte is one permit. rustc opens its own copy of both ends by `/dev/fd/3` and `/dev/fd/5` where it can. vertex: 43 writes on it. A thread of rustc waits in `read`; to stop it rustc sends **itself** `SIGUSR1` with `tgkill`, and the `read` must
  end with `EINTR`: 58 times for vertex, once for hello. With that signal lost (`tgkill` answering 0 and sending nothing) nothing
  hangs, rustc and cargo give up after a while: `quote` took 7.5 s for 2.5.
- **Other pipes**: two for each program started (its stdout and stderr), read by `poll` and non-blocking `read` until end of file. 128 for vertex; the most through one is 9.8 KB.
- **Signals**: handlers for `SIGSEGV` and `SIGBUS` on a second stack (stack overflow), `SIGUSR1`, `SIGINT`, LLVM's set of crash handlers, `SIGPIPE` both ways, and glibc's `SIGRT_1`. `SIGCHLD` arrives and nobody handles it.
- **mmap**: rustc maps its libraries (`libLLVM` 184 MB, `librustc_driver` 142 MB), then the `.rmeta` and `.rlib` files whole and read-only
  (`libcore` 68.5 MB). Largest single map: 201,326,592 bytes, anonymous, `NORESERVE`, read-write, in rustc building `core`; 186,161,984 `PROT_NONE` when `libLLVM` is reserved;
  134,217,728 `PROT_NONE` for a glibc heap. No map is writable and executable. `MAP_SHARED` for writing is lld's output file alone: `ftruncate`, map, write, `munmap`, `rename`.
  Nothing was unlinked or renamed while still mapped, and no fd was used after its file was unlinked.
- **Thread stacks**: 2 MB and 17 MB in rustc and cargo, 8 MB in rust-lld run alone and 64 MB in rust-lld run by `cc`, which raises `RLIMIT_STACK` first (`prlimit64` set). They are mapped `PROT_NONE` and
  opened by `mprotect` above a guard page, and barely touched. Each thread also maps 16,048 bytes for std's second signal stack (`sigaltstack`, 11,952 bytes).
- **Locks**: `flock` with `LOCK_NB` on cargo's four lock files, `statfs` before each to ask whether the disk is NFS. `fcntl(F_SETLK)` is SQLite's, for `~/.cargo/.global-cache`.
- **Not used at all**: `epoll`, `eventfd`, `waitid`, `pidfd_open`, `io_uring`, `inotify`, `memfd_create`, `copy_file_range`, `sendfile`, `mremap`, `nanosleep`, `uname`, any network socket.

## Files outside the tree

| path | who | how |
|---|---|---|
| `/proc/self/exe` (readlink, both forms) | rustc, cargo, lld | needed |
| `/proc/self/maps` | rustc, cargo, lld wrapper, build scripts | std finding the first thread's stack; a refusal is taken |
| `/proc/self/statm`, `/proc/self/cgroup`, `/sys/fs/cgroup/cpu/cpu.cfs_quota_us`, `cpu.cfs_period_us` | rustc | memory figure, count of cores; a refusal is taken |
| `/proc/sys/vm/overcommit_memory`, `/sys/kernel/mm/transparent_hugepage/enabled` | rustc | jemalloc; a refusal is taken |
| `/dev/null` | cargo, build scripts | stdin of every program started |
| `/dev/urandom` | cargo (48 bytes), rust-lld (4) | SQLite, temporary names; a refusal is taken |
| `/dev/fd/3`, `/dev/fd/5` | rustc | the jobserver; a refusal is taken |
| `/dev/tty` | rustc building `core` | `ENXIO` here |
| `/etc/ld.so.cache`, `/etc/ld.so.preload` | the glibc loader | not on UnaOS |

Where files were opened (distinct files / opens / MB read by calls):

| | hello | elf_core | vertex | abiprobe |
|---|---|---|---|---|
| toolchain | 42 / 65 / 0.04 | 5 / 12 / 0.02 | 49 / 1,238 / 0.6 | 677 / 787 / 16.4 |
| the tree | | 248 / 249 / 0.5 | 248 / 249 / 0.4 | 11 / 27 / 0.2 |
| cargo's index | | 428 / 428 / **30.7** | 428 / 428 / **30.7** | 21 / 21 / 0.5 |
| crate sources | | | 337 / 340 / 4.7 | 14 / 14 / 0.02 |
| target directory | 10 / 14 / 0.4 | 21 / 28 / 0.01 | 667 / 1,100 / 3.0 | 150 / 218 / 0.7 |

The 30.7 MB of index is read by each of the two cargo commands in the root workspace. The elf_core build again from the vendored tree of `offline.md`: 15,900 calls for
11,713 (it looks into every one of the 476 directories) and 5.7 MB read for 31.4. That is the shape UnaOS will meet.

## What never becomes a syscall here

With no vDSO the clock is a syscall. Counted by preload: `clock_gettime` in hello 33 times, elf_core 1,439, vertex 35,418, abiprobe 9,256.
Clock 6 (`MONOTONIC_COARSE`) is nine tenths of it, from rustc; the rest clock 1 and a few of clock 0. So for vertex a kernel that gives no vDSO
answers about one call in four more than the table says. No `gettimeofday`, no `getcpu`.

`getauxval` is asked for 51 (`AT_MINSIGSTKSZ`) and 6 (`AT_PAGESZ`); a kernel that leaves 51 out is asked nothing more. The loader's own reading of the vector does not show.

Environment read by name (`getenv`), and present: `PATH`, `TMPDIR`, `HOME`, `CARGO_HOME`, `CARGO_MAKEFLAGS`, `RUSTC_BOOTSTRAP` (set by cargo for `core`),
and in build scripts `OUT_DIR`, `TARGET`, `RUSTC`, `OPT_LEVEL`, `CARGO_CFG_*`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_MANIFEST_DIR`, `CARGO_PKG_VERSION_PATCH`.
Code that walks the whole environment (`std::env::vars`) does not show by name.

## The linker

rustc for the host target calls `cc`, which calls `collect2`, which calls `gcc-ld/ld.lld`, which calls `rust-lld`: four programs where one does the work.
The same hello linked by `rust-lld` named to rustc (`-Clinker=rust-lld -Clinker-flavor=gnu-lld`, the C start files given by path) takes
4,146 calls for 5,068 and 2 processes for 4, and drops `vfork`, `wait4` with a chain, and most of `access`. The kernel's own targets do this already.
`cc` is asked for only by proc-macros, build scripts and host programs: on UnaOS those need this second form too.

`rust-lld` alone on one small object: 863 calls, 616 of them `futex`, 5 threads (one per core and the first), 299 MB of files mapped, 13 opened. The host's
`ld.lld` 18.1.3 on the same object: 798, 478, 5 threads, 212 MB, 20 opened (each LLVM's own libraries). Both write by one `MAP_SHARED` file and a `rename`.
Beside rustc a linker is small: no process started, no pipe, no signal used. `tcc` is not on this host.

## Every call, counted

"trunk copy" is whether `linuxabi` at 54bb45f79 has an arm for the number; a `yes` does not say every shape below is answered.
`rseq` is refused there on purpose and that is fine. `restart_syscall` is put in by the Linux kernel after a signal; no program calls it.
`clone3` counts the process form too.

| syscall | nr | hello | elf_core | vertex | abiprobe | made by | errors met (all four) | trunk copy |
|---|---|---|---|---|---|---|---|---|
| `futex` | 202 | 1747 | 1127 | 31834 | 6932 | cargo, rust-lld, rustc | EAGAIN 624, ETIMEDOUT 144 | yes |
| `readlink` | 89 | 1096 | 164 | 28186 | 11033 | cargo, cc, lld-wrapper, rustc | EINVAL 39823, ENOENT 532 | yes |
| `madvise` | 28 | 42 | 74 | 10901 | 8890 | cargo, rustc |  | yes |
| `statx` | 332 | 128 | 4876 | 10598 | 3914 | build-script, cargo, rustc | ENOENT 3223 | yes |
| `openat` | 257 | 182 | 1307 | 6155 | 1728 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc | ENOENT 2751, ENXIO 4 | yes |
| `read` | 0 | 98 | 1380 | 4321 | 2269 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc | EAGAIN 198 | yes |
| `mprotect` | 10 | 410 | 92 | 6378 | 718 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `mmap` | 9 | 227 | 314 | 5834 | 1188 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `close` | 3 | 148 | 814 | 4814 | 1409 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `rt_sigprocmask` | 14 | 121 | 66 | 3054 | 487 | build-script, cargo, rust-lld, rustc |  | yes |
| `write` | 1 | 6 | 56 | 1464 | 1463 | build-script, cargo, rustc |  | yes |
| `newfstatat` | 262 | 168 | 60 | 2052 | 332 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc | ENOENT 2035 | yes |
| `munmap` | 11 | 70 | 57 | 2055 | 297 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `fstat` | 5 | 81 | 182 | 1719 | 322 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `lseek` | 8 | 53 | 24 | 1187 | 721 | rust-lld, rustc | ESPIPE 78 | yes |
| `access` | 21 | 151 | 11 | 1387 | 172 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc | ENOENT 1392 | yes |
| `sigaltstack` | 131 | 21 | 45 | 1381 | 251 | build-script, cargo, lld-wrapper, rust-lld, rustc |  | yes |
| `rt_sigaction` | 13 | 58 | 52 | 937 | 202 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `gettid` | 186 | 13 | 32 | 926 | 170 | build-script, cargo, lld-wrapper, rustc |  | yes |
| `brk` | 12 | 30 | 308 | 663 | 103 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `getdents64` | 217 | 8 | 232 | 564 | 88 | build-script, cargo, rustc |  | yes |
| `ioctl` | 16 | 15 | 42 | 457 | 279 | build-script, cargo, cc, collect2, rust-lld, rustc | ENOTTY 706 | yes |
| `pread64` | 17 | 37 | 31 | 565 | 130 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `set_robust_list` | 273 | 15 | 18 | 584 | 107 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `sched_getaffinity` | 204 | 12 | 23 | 573 | 113 | build-script, cargo, lld-wrapper, rust-lld, rustc |  | yes |
| `rseq` | 334 | 14 | 17 | 538 | 99 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | **no** |
| `fcntl` | 72 | 8 | 31 | 512 | 114 | build-script, cargo, rustc |  | yes |
| `getcwd` | 79 | 4 | 14 | 365 | 210 | build-script, cargo, rustc |  | yes |
| `clone3` | 435 | 9 | 15 | 465 | 88 | build-script, cargo, rust-lld, rustc |  | yes |
| `exit` | 60 | 4 | 7 | 379 | 62 | cargo, rustc |  | yes |
| `mkdir` | 83 | 4 | 16 | 355 | 72 | build-script, cargo, rustc | ENOENT 75, EEXIST 67 | yes |
| `prctl` | 157 | 4 | 9 | 319 | 61 | cargo, rustc |  | yes |
| `poll` | 7 | 3 | 22 | 259 | 78 | build-script, cargo, lld-wrapper, rustc |  | yes |
| `prlimit64` | 302 | 10 | 28 | 216 | 72 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `faccessat2` | 439 | 1 | 4 | 39 | 268 | cargo, rustc |  | **no** |
| `unlink` | 87 | 6 | 3 | 208 | 68 | cargo, cc, collect2, rust-lld, rustc | ENOENT 64 | yes |
| `unlinkat` | 263 | 5 | 6 | 185 | 31 | build-script, rustc |  | yes |
| `dup2` | 33 | 2 | 12 | 154 | 40 | build-script, cargo, rustc |  | yes |
| `pipe2` | 293 | 5 | 10 | 128 | 35 | build-script, cargo, cc, collect2, rustc |  | yes |
| `getrandom` | 318 | 6 | 8 | 119 | 25 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `getpid` | 39 | 2 | 18 | 106 | 30 | cargo, rustc |  | yes |
| `execve` | 59 | 8 | 5 | 110 | 21 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc | ENOENT 33 | yes |
| `open` | 2 | 2 | 8 | 80 | 22 | rustc |  | yes |
| `arch_prctl` | 158 | 5 | 5 | 83 | 18 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `set_tid_address` | 218 | 5 | 5 | 83 | 18 | build-script, cargo, cc, collect2, lld-wrapper, rust-lld, rustc |  | yes |
| `exit_group` | 231 | 4 | 5 | 74 | 17 | build-script, cargo, cc, collect2, rust-lld, rustc |  | yes |
| `wait4` | 61 | 3 | 4 | 73 | 16 | build-script, cargo, cc, collect2, rustc |  | yes |
| `readlinkat` | 267 | 3 | 5 | 59 | 15 | cargo, lld-wrapper, rust-lld, rustc |  | yes |
| `flock` | 73 | 0 | 20 | 20 | 34 | cargo |  | yes |
| `stat` | 4 | 2 | 14 | 34 | 22 | cargo, rust-lld | ENOENT 49 | yes |
| `tgkill` | 234 | 1 | 2 | 59 | 6 | cargo, rustc |  | yes |
| `sched_yield` | 24 | 1 | 2 | 59 | 6 | cargo, rustc |  | yes |
| `rename` | 82 | 1 | 2 | 54 | 11 | cargo, rust-lld, rustc |  | yes |
| `rt_sigreturn` | 15 | 1 | 2 | 58 | 6 | cargo, rustc | EINTR 66 | yes |
| `socketpair` | 53 | 1 | 1 | 46 | 8 | cargo, rustc |  | yes |
| `clone` | 56 | 1 | 1 | 46 | 8 | cargo, rustc |  | yes |
| `recvfrom` | 45 | 1 | 1 | 46 | 8 | cargo, rustc |  | yes |
| `statfs` | 137 | 0 | 13 | 13 | 23 | cargo |  | **no** |
| `chdir` | 80 | 0 | 1 | 37 | 6 | cargo |  | yes |
| `utimensat` | 280 | 0 | 1 | 37 | 6 | cargo |  | **no** |
| `ftruncate` | 77 | 2 | 0 | 18 | 4 | rust-lld |  | yes |
| `vfork` | 58 | 2 | 0 | 18 | 2 | cc, collect2 |  | yes |
| `lstat` | 6 | 1 | 3 | 12 | 5 | cargo, rust-lld |  | yes |
| `linkat` | 265 | 0 | 0 | 1 | 18 | cargo, rustc |  | **no** |
| `pwrite64` | 18 | 0 | 0 | 0 | 14 | cargo |  | yes |
| `geteuid` | 107 | 0 | 3 | 3 | 4 | cargo |  | yes |
| `getuid` | 102 | 0 | 3 | 3 | 3 | cargo |  | yes |
| `fsync` | 74 | 0 | 0 | 0 | 4 | cargo |  | yes |
| `restart_syscall` | 219 | 0 | 0 | 1 | 0 | cargo |  | **no** |
| `fchown` | 93 | 0 | 0 | 0 | 1 | cargo |  | yes |
| total | | 5068 | 11713 | 134063 | 44997 | | | |

## Every shape

Counts are hello / elf_core / vertex / abiprobe. `syscalls.tsv` has the same split by program, with the errors and the special
paths: columns `size`, `program`, `nr`, `syscall`, `shape`, `count`; a shape that begins `->` is an error count and `(path)` rows are files of `/proc`, `/sys` and `/dev`.

- `access`
  - 81 / 5 / 736 / 88 : F_OK
  - 50 / 6 / 471 / 64 : R_OK
  - 18 / 0 / 162 / 18 : X_OK
  - 2 / 0 / 18 / 2 : R_OK|W_OK|X_OK
- `arch_prctl`
  - 5 / 5 / 83 / 18 : ARCH_SET_FS
- `brk`
  - 20 / 298 / 497 / 67 : grow
  - 10 / 10 / 166 / 36 : query
- `clone`
  - 1 / 1 / 46 / 8 : CLONE_CHILD_CLEARTID|CLONE_CHILD_SETTID|SIGCHLD
- `clone3`
  - 9 / 12 / 456 / 82 : CLONE_VM|CLONE_FS|CLONE_FILES|CLONE_SIGHAND|CLONE_THREAD|CLONE_SYSVSEM|CLONE_SETTLS|CLONE_PARENT_SETTID|CLONE_CHILD_CLEARTID
  - 0 / 3 / 9 / 6 : CLONE_VM|CLONE_VFORK|CLONE_CLEAR_SIGHAND
- `faccessat2`
  - 1 / 4 / 39 / 268 : F_OK AT_EACCESS
- `fcntl`
  - 3 / 5 / 169 / 29 : F_GETFL
  - 3 / 3 / 95 / 17 : F_SETFD FD_CLOEXEC
  - 1 / 4 / 76 / 17 : F_SETFL O_RDONLY|O_NONBLOCK
  - 0 / 2 / 74 / 12 : F_GETFD
  - 0 / 2 / 74 / 12 : F_SETFD 0
  - 0 / 3 / 5 / 5 : F_SETLK {l_type=F_RDLCK, l_whence=SEEK_SET, l_start=1073741826, l_len=N}
  - 0 / 3 / 5 / 5 : F_SETLK {l_type=F_UNLCK, l_whence=SEEK_SET, l_start=1073741824, l_len=N}
  - 1 / 2 / 2 / 5 : F_SETFL O_RDONLY
  - 0 / 2 / 3 / 3 : F_SETLK {l_type=F_RDLCK, l_whence=SEEK_SET, l_start=1073741824, l_len=N}
  - 0 / 2 / 3 / 3 : F_SETLK {l_type=F_UNLCK, l_whence=SEEK_SET, l_start=0, l_len=N}
  - 0 / 1 / 2 / 2 : F_SETLK {l_type=F_WRLCK, l_whence=SEEK_SET, l_start=1073741825, l_len=N}
  - 0 / 1 / 2 / 2 : F_SETLK {l_type=F_WRLCK, l_whence=SEEK_SET, l_start=1073741824, l_len=N}
  - 0 / 1 / 2 / 2 : F_SETLK {l_type=F_WRLCK, l_whence=SEEK_SET, l_start=1073741826, l_len=N}
- `flock`
  - 0 / 10 / 10 / 17 : LOCK_UN
  - 0 / 6 / 6 / 11 : LOCK_EX|LOCK_NB
  - 0 / 4 / 4 / 6 : LOCK_SH|LOCK_NB
- `fstat`
  - 77 / 171 / 1541 / 283 : file
  - 2 / 6 / 121 / 25 : pipe
  - 2 / 5 / 56 / 14 : /proc/self/maps
  - 0 / 0 / 1 / 0 : /dev/null
- `futex`
  - 1481 / 1097 / 28566 / 6307 : FUTEX_WAKE_PRIVATE
  - 215 / 4 / 1867 / 291 : FUTEX_WAIT_BITSET_PRIVATE|FUTEX_CLOCK_REALTIME
  - 9 / 15 / 698 / 205 : FUTEX_WAIT_BITSET_PRIVATE
  - 0 / 5 / 329 / 64 : FUTEX_WAIT_BITSET_PRIVATE timeout
  - 38 / 2 / 266 / 47 : FUTEX_WAIT_PRIVATE
  - 4 / 4 / 108 / 18 : FUTEX_WAIT_BITSET|FUTEX_CLOCK_REALTIME
- `getrandom`
  - 2 / 6 / 74 / 17 : len=16 GRND_INSECURE
  - 4 / 1 / 44 / 7 : len=8 GRND_NONBLOCK
  - 0 / 1 / 1 / 1 : len=48 0
- `ioctl`
  - 3 / 24 / 388 / 234 : TCGETS on pipe
  - 3 / 9 / 51 / 24 : FIONBIO on pipe
  - 9 / 9 / 9 / 9 : TCGETS on file
  - 0 / 0 / 9 / 0 : TCGETS on /dev/null
  - 0 / 0 / 0 / 8 : TIOCGWINSZ on pipe
  - 0 / 0 / 0 / 4 : TIOCGWINSZ on /dev/null
- `linkat`
  - 0 / 0 / 1 / 18 : 0
- `lseek`
  - 9 / 14 / 615 / 642 : SEEK_CUR
  - 43 / 9 / 541 / 74 : SEEK_SET
  - 1 / 1 / 31 / 5 : SEEK_END
- `madvise`
  - 41 / 70 / 10861 / 8879 : MADV_DONTNEED
  - 1 / 4 / 40 / 11 : MADV_FREE
- `mkdir`
  - 4 / 16 / 355 / 72 : mode=0777
- `mmap`
  - 47 / 11 / 1295 / 134 : PROT_READ MAP_PRIVATE file addr=NULL
  - 17 / 40 / 842 / 189 : PROT_READ|PROT_WRITE MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE anon addr=NULL
  - 25 / 50 / 592 / 152 : PROT_READ|PROT_WRITE MAP_PRIVATE|MAP_FIXED|MAP_DENYWRITE file addr=given
  - 25 / 50 / 588 / 152 : PROT_READ|PROT_EXEC MAP_PRIVATE|MAP_FIXED|MAP_DENYWRITE file addr=given
  - 22 / 42 / 495 / 128 : PROT_READ MAP_PRIVATE|MAP_FIXED|MAP_DENYWRITE file addr=given
  - 7 / 20 / 481 / 93 : PROT_READ|PROT_WRITE MAP_PRIVATE|MAP_ANONYMOUS|MAP_STACK anon addr=NULL
  - 19 / 34 / 410 / 104 : PROT_READ MAP_PRIVATE|MAP_DENYWRITE file addr=NULL
  - 19 / 31 / 346 / 79 : PROT_READ|PROT_WRITE MAP_PRIVATE|MAP_ANONYMOUS anon addr=NULL
  - 9 / 12 / 223 / 52 : PROT_NONE MAP_PRIVATE|MAP_ANONYMOUS|MAP_STACK anon addr=NULL
  - 20 / 0 / 242 / 23 : PROT_READ MAP_PRIVATE|MAP_NORESERVE file addr=NULL
  - 8 / 13 / 172 / 42 : PROT_READ|PROT_WRITE MAP_PRIVATE|MAP_FIXED|MAP_ANONYMOUS anon addr=given
  - 3 / 8 / 89 / 24 : PROT_NONE MAP_PRIVATE|MAP_ANONYMOUS|MAP_DENYWRITE anon addr=NULL
  - 4 / 3 / 35 / 10 : PROT_NONE MAP_PRIVATE|MAP_ANONYMOUS anon addr=NULL
  - 2 / 0 / 18 / 4 : PROT_READ|PROT_WRITE MAP_SHARED|MAP_NORESERVE file addr=NULL
  - 0 / 0 / 6 / 2 : PROT_NONE MAP_PRIVATE|MAP_ANONYMOUS anon addr=given
- `mprotect`
  - 368 / 15 / 5152 / 443 : PROT_READ|PROT_WRITE
  - 32 / 52 / 665 / 164 : PROT_READ
  - 10 / 25 / 561 / 111 : PROT_NONE
- `munmap`
  - 23 / 17 / 760 / 108 : <=64K
  - 26 / 16 / 569 / 81 : <=64M
  - 16 / 13 / 495 / 76 : <=1M
  - 4 / 10 / 169 / 31 : <=4K
  - 1 / 1 / 62 / 1 : >64M
- `newfstatat`
  - 166 / 60 / 2034 / 330 : path 0
  - 2 / 0 / 18 / 2 : path AT_SYMLINK_NOFOLLOW
- `open`
  - 1 / 4 / 40 / 11 : O_RDONLY|O_CLOEXEC
  - 1 / 4 / 40 / 11 : O_RDONLY
- `openat`
  - 168 / 743 / 4868 / 1451 : AT_FDCWD O_RDONLY|O_CLOEXEC
  - 1 / 534 / 614 / 130 : AT_FDCWD O_RDONLY|O_NONBLOCK|O_CLOEXEC|O_DIRECTORY
  - 4 / 11 / 410 / 86 : AT_FDCWD O_WRONLY|O_CREAT|O_TRUNC|O_CLOEXEC mode=0666
  - 2 / 3 / 86 / 15 : AT_FDCWD O_RDONLY|O_NOFOLLOW|O_CLOEXEC|O_DIRECTORY
  - 0 / 2 / 47 / 6 : AT_FDCWD O_RDWR|O_CREAT|O_TRUNC|O_CLOEXEC mode=0666
  - 1 / 1 / 31 / 7 : AT_FDCWD O_RDWR|O_CREAT|O_EXCL|O_CLOEXEC mode=0666
  - 0 / 1 / 33 / 5 : AT_FDCWD O_WRONLY|O_CLOEXEC
  - 3 / 0 / 27 / 3 : AT_FDCWD O_RDWR|O_CREAT|O_EXCL mode=0600
  - 0 / 8 / 8 / 14 : AT_FDCWD O_RDWR|O_CREAT|O_CLOEXEC mode=0666
  - 1 / 3 / 12 / 5 : AT_FDCWD O_RDONLY
  - 1 / 0 / 9 / 2 : AT_FDCWD O_RDWR|O_CREAT|O_EXCL|O_CLOEXEC mode=0777
  - 1 / 0 / 9 / 2 : dirfd O_RDONLY|O_NOFOLLOW|O_CLOEXEC|O_DIRECTORY
  - 0 / 1 / 1 / 2 : AT_FDCWD O_RDWR|O_CREAT|O_NOFOLLOW|O_CLOEXEC mode=0644
- `pipe2`
  - 5 / 10 / 128 / 35 : O_CLOEXEC
- `poll`
  - 1 / 17 / 191 / 62 : fds=2 timeout=-1
  - 2 / 5 / 56 / 14 : fds=3 timeout=0
  - 0 / 0 / 12 / 2 : fds=1 timeout=-1
- `prctl`
  - 4 / 9 / 319 / 61 : PR_SET_NAME
- `pread64`
  - 37 / 31 / 565 / 130 : file
- `prlimit64`
  - 9 / 10 / 157 / 35 : RLIMIT_STACK get
  - 0 / 18 / 50 / 36 : RLIMIT_NOFILE get
  - 1 / 0 / 9 / 1 : RLIMIT_STACK set
- `pwrite64`
  - 0 / 0 / 0 / 14 : file
- `read`
  - 67 / 1252 / 2851 / 1724 : file
  - 6 / 55 / 648 / 321 : pipe
  - 12 / 38 / 386 / 102 : /proc/self/maps
  - 4 / 8 / 132 / 36 : /proc/self/cgroup
  - 2 / 8 / 80 / 22 : /proc/self/statm
  - 2 / 4 / 66 / 18 : /sys/fs/cgroup/cpu/cpu.cfs_quota_us
  - 2 / 4 / 66 / 18 : /sys/fs/cgroup/cpu/cpu.cfs_period_us
  - 1 / 4 / 40 / 11 : /proc/sys/vm/overcommit_memory
  - 1 / 4 / 40 / 11 : /sys/kernel/mm/transparent_hugepage/enabled
  - 1 / 2 / 11 / 4 : /dev/urandom
  - 0 / 1 / 1 / 2 : /dev/null
- `rseq`
  - 14 / 17 / 538 / 99 : 0x20 0 0x53053053
- `rt_sigaction`
  - 2 / 5 / 86 / 18 : SIGPIPE SIG_DFL SA_RESTORER|SA_RESTART
  - 3 / 4 / 58 / 13 : SIGINT handler SA_RESTORER|SA_RESTART
  - 2 / 5 / 56 / 14 : SIGSEGV query
  - 2 / 5 / 56 / 14 : SIGSEGV handler SA_RESTORER|SA_ONSTACK|SA_SIGINFO
  - 2 / 5 / 56 / 14 : SIGBUS query
  - 2 / 5 / 56 / 14 : SIGBUS handler SA_RESTORER|SA_ONSTACK|SA_SIGINFO
  - 2 / 5 / 50 / 14 : SIGRT_1 handler SA_RESTORER|SA_ONSTACK|SA_RESTART|SA_SIGINFO
  - 1 / 4 / 40 / 11 : SIGILL handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|0xffffffff00000000
  - 1 / 4 / 40 / 11 : SIGBUS handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|0xffffffff00000000
  - 1 / 4 / 40 / 11 : SIGSEGV handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|0xffffffff00000000
  - 1 / 2 / 32 / 6 : SIGUSR1 handler SA_RESTORER|SA_SIGINFO
  - 2 / 1 / 25 / 4 : SIGPIPE SIG_IGN SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGINT SIG_IGN SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGHUP SIG_IGN SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGHUP handler SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGTERM SIG_IGN SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGTERM handler SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGPIPE handler SA_RESTORER|SA_RESTART
  - 2 / 0 / 18 / 2 : SIGCHLD SIG_DFL SA_RESTORER|SA_RESTART
  - 0 / 3 / 9 / 6 : SIGPIPE SIG_DFL SA_RESTORER
  - 1 / 0 / 9 / 2 : SIGHUP handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGINT handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGTERM handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGUSR2 handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGILL handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGTRAP handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGABRT handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGFPE handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGBUS handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGSEGV handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGQUIT handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGSYS handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGXCPU handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGXFSZ handler SA_RESTORER|SA_ONSTACK|SA_NODEFER|SA_RESETHAND|SA_SIGINFO|0xffffffff00000000
  - 1 / 0 / 9 / 2 : SIGUSR1 handler SA_RESTORER|SA_ONSTACK
  - 1 / 0 / 9 / 1 : SIGQUIT SIG_IGN SA_RESTORER|SA_RESTART
  - 1 / 0 / 9 / 1 : SIGQUIT handler SA_RESTORER|SA_RESTART
  - 1 / 0 / 9 / 1 : SIGALRM SIG_IGN SA_RESTORER|SA_RESTART
  - 1 / 0 / 9 / 1 : SIGALRM handler SA_RESTORER|SA_RESTART
  - 1 / 0 / 9 / 1 : SIGSEGV SIG_IGN SA_RESTORER|SA_RESTART
- `rt_sigprocmask`
  - 62 / 33 / 1540 / 246 : SIG_SETMASK []
  - 43 / 1 / 552 / 65 : SIG_SETMASK ~[RTMIN RT_1]
  - 10 / 17 / 524 / 94 : SIG_BLOCK ~[]
  - 4 / 7 / 379 / 62 : SIG_BLOCK ~[RT_1]
  - 2 / 5 / 50 / 14 : SIG_UNBLOCK [RTMIN RT_1]
  - 0 / 3 / 9 / 6 : SIG_BLOCK NULL
- `sched_getaffinity`
  - 7 / 17 / 473 / 87 : size=32
  - 5 / 6 / 100 / 26 : size=128
- `set_robust_list`
  - 15 / 18 / 584 / 107 : 24
- `sigaltstack`
  - 8 / 17 / 481 / 89 : query
  - 7 / 17 / 472 / 87 : set ss_size=11952
  - 4 / 7 / 379 / 62 : disable
  - 1 / 4 / 40 / 11 : set ss_size=77488
  - 1 / 0 / 9 / 2 : set ss_size=67584
- `socketpair`
  - 1 / 1 / 46 / 8 : AF_UNIX SOCK_SEQPACKET|SOCK_CLOEXEC 0
- `statx`
  - 75 / 4283 / 7757 / 2384 : path AT_STATX_SYNC_AS_STAT STATX_ALL
  - 49 / 586 / 2688 / 1483 : fd AT_STATX_SYNC_AS_STAT|AT_EMPTY_PATH STATX_ALL
  - 4 / 7 / 153 / 47 : path AT_STATX_SYNC_AS_STAT|AT_SYMLINK_NOFOLLOW STATX_ALL
- `unlinkat`
  - 3 / 3 / 95 / 17 : AT_REMOVEDIR
  - 2 / 3 / 90 / 14 : 0
- `utimensat`
  - 0 / 1 / 37 / 6 : 0
- `wait4`
  - 3 / 4 / 73 / 16 : 0
- `write`
  - 4 / 30 / 1227 / 1242 : file
  - 2 / 26 / 237 / 221 : pipe

## To run it again

`tools/` holds the scripts as they were run: `one.sh` (the three runs of a size), `ana.py` and `gen.py` (the reader of a trace and this
table), `lim.py` (fds, arguments, mapped files), `sample.py`, `pre.c`, `refuse.c` with `refall.sh` and `ref.sh`, `big.c`. Their paths are the
run's scratch directory and need changing. The traces (95 MB) were not kept.
