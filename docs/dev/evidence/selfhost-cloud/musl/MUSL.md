# The musl toolchain on UnaOS's answers

Measured 2026-12-30 on a cloud host (Linux 6.18.44, x86_64, 4 cores shared), sealed to loopback, no kernel booted. Two payloads from static.rust-lang.org, checksums verified: 2026-07-15
(1.99.0, what arroyo stages) and 2026-10-26 (1.101.0, the tree's pin): rustc, rust-std, cargo, all `x86_64-unknown-linux-musl`. They run under `ldrun`, the host face of `ldso_core`, with musl's `libc.a`
relinked as arroyo relinks it. Unless a date is given the figures are the pin's. The glibc figures are those of `../syscalls.md`, `../lane/LANE.md` and `../../wave36-seat/ldso/for-bench.md`.

## 1. The loader

**Asked of the loader and refused: nothing.** Both dates; rustc, rustdoc's driver, cargo, rust-lld, the `gcc-ld/ld.lld` wrapper, proc-macros; hello, `elf_core`, `vertex` (25 crates compiled here, 2 of them proc-macros), `user-abiprobe` with `core` from source.

| what was asked | glibc toolchain | musl 2026-07-15 | musl 2026-10-26 | the loader now |
|---|---|---|---|---|
| program-header table far into the file (BOLT) | 2 objects | 0 | 0 (at byte 64 in all) | serves it (SR2137) |
| DT_RELR | 6 system libraries | 0 | 0 | serves it |
| R_X86_64_IRELATIVE, indirect functions | 68 in 3 objects | 0 | 0 | serves it |
| own symbol in an older version | libgcc_s.so.1 | 0 | 0 | serves it |
| a libc that needs its own ld.so | every program | 0: musl's libc.a | 0 | refuses it by name |
| RELATIVE / GLOB_DAT / 64 / TPOFF64 / JUMP_SLOT / DTPMOD64 / DTPOFF64 in the driver | 106,213 / 1,176 / 265 / 234 / 394 / 7 / 6 | 249,004 / 10,679 / 4,741 / 235 / 144 / 7 / 3 | 221,772 / 13,399 / 4,550 / 238 / 143 / 7 / 3 | served |
| DT_VERNEED | 4 to 23 versions an object | 1 library | 1 library (libgcc_s) | served |
| library path | DT_RUNPATH | DT_RPATH | DT_RPATH | both |
| a program at a fixed address (ET_EXEC) | none | rust-lld, rust-objcopy | the same | served |
| RELRO | every object | every object, libc.so too | the same | closed before start |
| dlopen, dlsym in `vertex` | 10 dlopens in a larger build | 4 and 4 | 4 and 4, all RTLD_LAZY | served |
| late TLS of one proc-macro, of the 16 KiB | 224 to 248 bytes | 216 | 216: about 73 in one rustc | SR2146 open, not met |
| TLSDESC, COPY, TEXTREL, DT_REL, DT_PREINIT_ARRAY | 0 | 0 | 0 | refused, not met |

- **RELRO of the relinked `libc.so`, the doubt of the glibc round: it holds and nothing crashes.** Its pages a4000 to a6000 are `r--p` while rustc runs (`first-*.txt`); what musl writes at start-up lies in `.data` and `.bss` behind them.
- rustc links with `cc` unless told otherwise, and says ``linker `cc` not found`` without it. `-Clinker=rust-lld -Clinker-flavor=gnu-lld -Zunstable-options -Clink-self-contained=yes` needs nothing beside the toolchain. A proc-macro needs `-L` to the relinked libc.so besides. Host programs come out static-pie: a build script needs no loader.
- rust-lld is found through the sysroot, which rustc takes from `dladdr` of its driver. `/proc/self/exe` is read by cargo (it hands its own path on as `CARGO`) and by the wrapper `gcc-ld/ld.lld`, which insists on its name. Here a hard link of `ldrun` by the program's name answers that; on UnaOS the link names the program.
- `rustc --version`: 4 objects, 58,484 pages, 240,780 relocations, 16,539 lookups, 9.5 MB read, 19 ms.

## 2. The calls

`table.md` has every difference both ways, `syscalls-musl.tsv` the split by program. What matters to linuxabi:

| | musl | glibc |
|---|---|---|
| **a file's time and size** | `stat` 4, `lstat` 6, `fstat` 5. **Never `statx`.** put_stat answers 0 for the times: section 4 | `statx` 332 |
| **memory** | **no `madvise` at all; `mmap` and `munmap` for nearly every block**: 495,315 and 492,978 in the rustcs of `vertex`; `mremap` 414 | 5,690 `mmap`, 10,901 `madvise` (jemalloc) |
| **maps alive at once in one process** | **43,684 in the rustc that builds `core`**, 6,155 in `vertex`, 3,271 in cargo | not counted |
| threads | `clone` 56, flags of glibc's `clone3` and 0x400000 (CLONE_DETACHED, a relic) | `clone3` 435 |
| a program started | `clone(CLONE_VM\|CLONE_VFORK\|SIGCHLD)` 56, or plain `fork` 57 | `clone3` with CLONE_CLEAR_SIGHAND, or `clone` with two tid flags |
| a signal to a thread | `tkill` 200 | `tgkill` 234 |
| shared futex | `pthread_join` waits with plain FUTEX_WAIT on one word that ALL threads name as CLONE_CHILD_CLEARTID | the same call as a bitset wait, a word a thread |
| no arm in linuxabi | `membarrier` 324 (at the first thread; result not looked at), `sched_yield` 24 (one a tkill), `futimesat` 261, `utimes` 235 (after a refused `utimensat`) | `rseq`, `statfs`, `faccessat2` |
| is it a terminal? | `ioctl(TIOCGWINSZ)` alone: linuxabi answers it on descriptors 0 to 2 whatever they are, so a rustc whose stderr is a pipe takes it for a terminal | `TCGETS` |
| clock | a system call each time (no vDSO given): 4,134 in `vertex` | vDSO |
| not asked | `/proc/self/maps`, `prlimit64`, `rseq`, `set_robust_list`, `gettid`, `statfs`, `faccessat2`, transparent huge pages | |
| AT_FDCWD, fd -1 of `mmap` | sign-extended to 64 bits, always (`raw.txt`) | 32 bits: 0xffffff9c, 0xffffffff |

**The mask around a thread** (`sequences.txt`; the bench cures one mask a process now):
- creator: `SIG_BLOCK ~[RTMIN RT_1 RT_2]`, `clone`, `SIG_SETMASK old`. Its three own signals, 32 to 34, stay open, where glibc blocks all.
- new thread: `SIG_SETMASK old` first of all. Ending thread: `SIG_BLOCK ~[RTMIN RT_1 RT_2]`, a private wake for its joiner, `exit`. Never undone: with one mask a process every signal of the program stays blocked from the first thread that ends, as with glibc.
- `posix_spawn`: `SIG_BLOCK ~[]`, `pipe2(O_CLOEXEC)`, `clone(VM|VFORK)`; the child sets handlers and mask and calls `execve`; a failure comes back **through the pipe**, not through memory. So a plain fork in its place is sound.
- `fork`: application signals blocked, then all, `fork`, both sides restore twice; the child calls `set_tid_address`.

**What the maps cost.** linuxabi keeps one entry a call in a sorted `Vec`, never joined: `mmap` looks for the first gap from the start, `munmap` walks the list twice. Its own lines (vm.rs, `Vm`) driven by the recorded calls of the
rustc that builds `core`: 213,112 `mmap` 7.2 s, 213,053 `munmap` 6.7 s, at 43,627 entries (`maps.txt`; this host, under load; 5.6 and 5.1 when quiet). That is the list alone: each `munmap` also reloads CR3.
The remedy with the least code, tried on the same stream (`tools/vmbench.rs`, 14 lines): join an anonymous map to a neighbour of the same rights, as Linux does: **3,859 entries at most, 0.6 s in all.** The recording and its replay: `vmbench/README.md` (on a quieter host 9.4 to 9.8 s, joined 0.4).

## 3. The lane

`una-lane` runs the musl toolchain under `ldrun`. The two go together without a change: the lane's filter stands in the host's kernel, so it sees each call of the launcher, of `ldrun`, and of the program `ldrun` loads into its own process.
**What it cannot see then:** the loading itself is `ldrun`'s `mmap` and `pread`, not UnaOS's (its bounds, its lazy pages, its two windows); the gates 7504 to 7507 are never called, `ldrun` answers dlopen inside the process; and `ldrun` is a glibc
program, so its own start-up (`set_robust_list`, `rseq`, one `prlimit64`, `/proc/self/maps`, `ld.so`'s opens) is counted under the program's name.

First failures, in order (`lane/`): 1. `openat("/dev/null")` ENOENT, cargo; 2. `ioctl(FIONBIO)` ENOTTY, cargo and each link; 3. `mkdir` of the home EACCES, cargo. **glibc met the same three in the same order.** With them waived: hello, a proc-macro, `elf_core`, `vertex`, the builder, the
bootloader and **the kernel crate** by the builder's own line, exit 0 each (`chain-trunk.txt`, `chain-rung7.txt`). Silent, and not glibc's: every edit is lost (section 4). `utimensat` refused is tried again as `futimesat` and `utimes`. The other silent ones of LANE.md (a to h) are met by musl too, but
for `statfs`, `faccessat2`, `rseq` and `/proc/self/maps` (h: 186 reads and 86 writes cut at 1 MiB; e: 3 programs with over 256 arguments).

| kernel crate, one job | musl, trunk | musl, rung 7 | glibc, trunk |
|---|---|---|---|
| wall | 954 s | 1,118 s | 514 s |
| largest rustc, resident / mapped | 3,049 / 3,399 MiB | 3,050 / 3,399 MiB | 2,981 / 3,823 MiB |
| programs started, launchers and `ldrun` counted | 197 | 197 | 111 |
| calls answered | 2,398,440 | 2,380,394 | 465,726 |

Both musl ELFs are the same file (sha256 7957c56f...); with glibc it was another tree, so not compared. The wall figures were taken while others used the machine.
**The slowness is the toolchain's own**, not the lane's: `vertex` with no lane, one job, twice: glibc 83 and 86 s, musl 147 and 139 s, 1.7 times the processor time, nearly all of it in the program (`speed.txt`). That it is musl's malloc is likely and was not tried.
 Resident memory of other rustcs: `core` 1,139 MiB, `timeline_core` 665, `clap_builder` (the largest of `vertex`) 390, `elf_core` 162.

## 4. File times

With the musl toolchain and this trunk's answers, an edit is never built: cargo asks by path with `stat`, and is told 0 (`stat-by-path.txt`). Only cargo sets times, by path, to a value it read before (`times.txt`). The bench cured the first and built finer times; the lane shows builds
under their rule: `stamps-d3440535e.md` now, `matrix.md`, `keepdate.md` and `clockback.md` at an earlier sha. A source dated in the future is built again at every build, without a word (`future.txt`).

## 5. Runs that were thrown away

One of this folder's first scripts gave `/dev/null` to `rustc -o`. rustc writes beside its output and renames, and as root that replaced the device for the whole machine, 17:15:25 to 17:39:01. Every measurement of that time was dropped; soon after, the container was replaced and all of it was made again.
`devok.sh` now stands before and after every run. No file here is from before.
