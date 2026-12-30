# A kernel build under UnaOS's own answers

Measured 2026-12-30 with `tools/una-lane` at 715290e13's `linuxabi` (8,057 lines), on the cloud host's own disk: Linux 6.18.44, x86_64, 4 cores shared
with three other builders. Toolchain: the pin, `rustc 1.101.0-nightly (76456a688 2026-10-25)`. Every run sealed (loopback alone), `cargo --offline --locked`
from the vendor directory of `offline.md`, `CARGO_BUILD_JOBS=1`, PATH with the toolchain's `bin` alone. No `cc`: host programs are linked by `hostld.c`
(30 lines: the C start files, then `rust-lld`). Nothing was booted; no kernel source was changed.

**The kernel crate, with the image line's features, builds under this trunk's answers when three of them are waived: `/dev/null`, `ioctl(FIONBIO)`, and `mkdir` of
the home folder itself. The ELF is byte for byte the one plain Linux makes** (27,290,824 bytes, sha256 a7865dca..., four builds: trunk, rung 7, shaping off, no lane).

## The list, as this trunk stands: in order of first failure

A failure stops the build. After each, that one answer was waived and the build went on. The last column counts the later calls the waiver let through, in the kernel build.

| | program, stage | call | told | what the program did | said by | let through |
|---|---|---|---|---|---|---|
| 1 | cargo, its first act (`rustc -vV`). rustc run by hand does not meet it | `openat("/dev/null")`, the child's stdin | ENOENT | exit 101: `could not execute process rustc -vV (never executed)`, `No such file or directory (os error 2)` | `shell.rs:7440` vfs_mount_table: no mount serves /dev | 94 |
| 2 | cargo, the same act after 1; rustc, at every link | `ioctl(pipe, FIONBIO, 1)` | ENOTTY | exit 101: panic at `std/src/process.rs:2488`, `Inappropriate ioctl for device`. rustc had already linked its program | `sys.rs:816` | 48 |
| 3 | cargo, before the first crate | `mkdir("/home/una")`, the folder that is to hold `target` | EACCES | exit 101: `failed to create directory`, `Permission denied (os error 13)` | `sys.rs:687` do_mkdir asks may_write (`sys.rs:82`: longer than the home) before it looks whether the folder is there. Linux: EEXIST, which std forgives | 1 |

After these three nothing stops: rustc hello, `elf_core`, the builder, the bootloader (two proc-macros, three build scripts), the kernel crate. 3 is met only when the target directory lies straight in the home.

## The list after rung 7

`--set rung7` waives what the bench has taken: FIONBIO, `utimensat`, `linkat`, `statfs`, `fstatfs`, `tgkill` to the thread, times by descriptor, 64 threads. (Its sixth, close-on-exec on the
SEQPACKET pair, needs no waiver: this copy keeps the flag, `sys3.rs:470`, and `execve` closes by it. Its signal masks cannot be shown here.)

1. `/dev/null`, as above, at once. 2. `mkdir` of the home, as above. Nothing after them, to the end of the kernel crate.

## What is wrong and stops nothing

| | what | seen | said by |
|---|---|---|---|
| a | **A source edited in the same second as the build before it is not built again, and the old program stays, with exit 0.** Times are whole seconds; cargo asks whether the source is newer. | 8 tries: 7 edits fell in the second, 7 old programs kept; with rung 7 5 and 5; Linux 6 and 0 (`sec.sh`) | `sys3.rs:168` statx |
| b | `fcntl(F_SETLK)` EINVAL: cargo's own database fails at every cargo run, `failed to save last-use data`, `disk I/O error`, code 3850. A warning | 7 calls a run | `sys.rs:567` |
| c | `tgkill` to a thread is taken by the process: rustc's and cargo's helper waits its 100 rounds out. | 100 calls for 1 | `proc.rs:458` |
| d | Every clock is uptime: a crash file of rustc is dated 1970, and a program prints that date. No build minded | `hello-trunk.txt` | `sys.rs:760` |
| e | `execve` of 344 and more arguments: E2BIG. cargo tries again with an `@file` | 3 in the kernel build | `proc.rs:270` |
| f | `statfs`, `linkat`, `utimensat`, `faccessat2`, `copy_file_range`, `rseq`: ENOSYS, each survived | 25, 1, 83, 1,218, 2, 111 | no arm |
| g | no /proc, /sys, /dev/urandom, /dev/tty: survived by every program | 84 each of four paths | `shell.rs:7440` |
| h | reads and writes over 1 MiB are cut; every program goes on from there | 18 and 86 | `sys.rs:284`, `:343` |

Read before and **never met by any build here**: `rename` onto an existing name (EACCES), a missing execute bit being asked for, the limits of 12 threads, 16 processes, 256 files, 128 MiB a file, 256 polled descriptors.

## The size of it

| kernel crate and all it depends on, x86_64, image line | trunk's answers | after rung 7 | shaping off | no lane |
|---|---|---|---|---|
| wall, one job | 514 s | 487 s | 468 s, 4 cores | 581 s |
| largest rustc, resident / mapped | **2,981 / 3,823 MiB** | 2,982 / 3,823 | 2,982 / 4,012 | 2,985 |
| threads in that rustc | 6 | 6 | 7 | |
| at once: processes / threads / not first of their process | 3 / 10 / **8** | 3 / 10 / 8 | 3 / 12 / 9 | |
| programs started | 111 | 111 | 131 | |
| calls the supervisor answered | 465,726 | 464,786 | 200,728 | |

The wall figures are not a cost of the lane: core 0 was shared, the run with no lane was the slowest, and its processor time was 518 s. No cost can be told from the noise.
131 programs for 111: the run with shaping off began without the bootloader's build products. The next largest rustc: `core` 1,113 MiB, `timeline_core` 631. All processes together: 3,028 MiB. Other stages: hello 0.2 s, `elf_core` 0.4 s, builder 14 s, bootloader 48 s.

## What the lane could not judge, counted in the kernel build

`signal-mask` 4,685 changes of a mask in a process of several threads (UnaOS keeps one mask); `pipe-partial-write` 2,274 writes over 4 KiB into a pipe; `dir-order` 1,908; `loader` 102 programs started by the host's
ld.so (this toolchain is glibc, SR2144; the staged musl one was not here); `futex-shared` 101, all inside one process by their shape (`pthread_join`); `signal-delivery` 100; `socketpair-stream` 87; `renamed-open` 10, each `rust-lld` renaming its own finished
output; `unlinked-open` 3, cargo's argument file; `fsync` 0. With shaping off cargo makes 4 `fsync`, all for its database: with F_SETLK refused it never gets there. `msync`, `O_SYNC`, `vfork`, `readv`/`writev`, `sysinfo`: none.
Memory maps by address, and what a page fault does, are not shown.

Guessed shapes, and what they rest on: the console is 25 by 80 (the kernel asks its own console); a `tgkill` handed to the process reaches the thread Linux picks, where UnaOS takes the first to leave a call; that no folder
called /dev lies on the root volume (`hand.tsv`, the one line marked `inferred`).

## To run it again

`una-lane run --home DIR -- ...`; the scripts of these runs are in `../tools/lane/` (`stage.sh` names the exact lines; their paths are the run's scratch directory). The kernel's line is the builder's own, caught by a recording
`cargo`. The reports are here, one a run: `<stage>-trunk` as the tree stands, `-t1` to `-t3` with one waiver more each, `-r` rung 7, `-off` measuring only.
