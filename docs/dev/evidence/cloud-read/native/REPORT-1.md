A NATIVE RUST COMPILER ON UnaOS NEEDS: (1) rustc with LLVM and the linker, cross-built from Linux for UnaOS, on a small C library and C++ runtime of our own target; (2) kernel room for a program of 1 to 3 GB, where today's limit is 64 MB; (3) Rust's `std` ported to UnaOS; (4) complete threads (thread-locals, timed waits, whole-process exit) and complete child processes (status, environment, long arguments, output that is never dropped).
THE SMALLEST FIRST STEP: one native program written with Rust's ordinary `std`, cross-built on Linux, started by name in the Midden window, that prints, reads a file, starts a second program and shows its output and exit code.

Read cold, nothing built or run. Tree: `cad484287`. `K/` = `unaos/crates/kernel/src/`, `abi` = `unaos/crates/una-abi/src/lib.rs`, `sys` = `K/arch/x86_64/syscall.rs`, `std/` = rust-src `library/std/src/`. **[own]** = from my own knowledge, not checked here.

## 1. What a native program is today
A static ELF at a fixed address: no dynamic linking, no relocation (`K/arch/x86_64/elf.rs:25-27`, `:137`). It calls the kernel through the `una-abi` numbers (dispatch `sys:2581`). Every native program in `unaos/crates/user-*` is `no_std` (e.g. `user-midden/src/main.rs:1`). The two that use `std`, `user-linux-hello` and `user-linux-rust`, are Linux binaries. `handlers/`, `vessels/` and `tools/` are host programs (CLAUDE.md, Layout).

| NEED | HAS TODAY | MISSING |
|---|---|---|
| Load a big program | whole file copied into kernel memory, then mapped; cap 64 MiB (`sys:30122`, `:30983`; `abi:1205`) | 300+ MB images, read a piece at a time |
| Memory | one heap that grows, `SYS_SBRK` (`K/arch/x86_64/memory.rs:4410`), inside the same 64 MiB; all programs together get at most about half the free pool (`K/usermem.rs:13-15`) | a window of several GB, a fairer share; no `mmap` (not needed at first) |
| Files | by path: read, write, truncate, rename, delete, 32 KiB a call (`abi:1290-1307`, `:2605`); size, kind, time in seconds (`abi:1086`). `std` can build its `File` on this | the handle calls (`SYS_OPEN`) are no use here: 4 open files, 40-byte names, 64 KiB files (`sys:11657`, `:11604`, `:11563`). No file locks |
| Folders | list (`abi:1728-1730`, which says own home only); made as parents of a written file (`K/fs/pathauth.rs:130`) | listing the compiler's library folders; plain make and remove |
| Threads | start, exit, join (`sys:9015-9131`); 24 for the whole machine (`sys:8980`) | no thread pointer: x86 restores FS only for Linux programs (`K/arch/x86_64/sched.rs:6417`), aarch64 only zeroes it at entry (`K/arch/aarch64/sched.rs:1816`). `SYS_EXIT` ends one thread, not the program (`abi:144-146`, `sys:2909`) |
| Locks | futex wait and wake (`sys:9176`) | wait with a time limit |
| Time, random | `SYS_TIME`, `SYS_GETINFO`, `SYS_GETRANDOM` (`abi:1577`, `:163`, `:1162`) | nothing |
| Arguments | 32 words in one 4 KiB page (`abi:1340-1342`), 255 bytes each (`abi:2497`) | longer lists; environment is always empty (`abi:1328`); no current folder |
| Start a program, wait | `SYS_SPAWN_PATH` (`sys:30894`) | its exit code never reaches the caller. The kernel has it (`bg_poll`, `sys:17197-17245`); `SYS_WAIT` serves only the fixed `SYS_SPAWN` demo child (`sys:15286`, `:15362`) |
| A child's output | pipe, 64 KiB, 8 at once (`abi:2610-2661`) | a full pipe DROPS bytes (`abi:2616-2617`); stdout and stderr are one; text only (`sys:9645-9652`) |
| Shared libraries | none for native programs. `ldso_core` is a sound loader core, but its shape is Linux/musl (`unaos/libs/sys/ldso_core/src/lib.rs:6-24`) | needed only for proc-macros, see section 4 |

## 2. Rust's `std` on UnaOS: does not exist
There is no `sys` layer and no userspace target. Native programs build for `unaos/x86_64-unknown-none.json` (`"os": "none"`) or `aarch64-base.json`, with `core` and `alloc` only (`unaos/crates/user-big/.cargo/config.toml`). `docs/dev/USERLAND/MIDDEN_CONVERGENCE.md:328-331` already named the right shape: a `sys` layer straight on our calls, no libc under it.

**Yardstick:** rust-src carries such a port for Motor, another from-scratch OS: 1,615 lines without networking, over a runtime crate that is not counted there. Our `vein_ring3` already has part of such a runtime (heap, files, clock, calls).

| `std` part | kernel support | note |
|---|---|---|
| alloc, args, random, time, stdio | HAS | heap from `unaos/libs/sys/vein_ring3/src/heap.rs` |
| fs, paths, io errors | PARTLY | locks, links, permissions may answer "unsupported" |
| env, os | PARTLY | in-process only; a child inherits nothing |
| process, pipe | PARTLY | the gaps in the table above |
| sync (mutex, condvar, once, rwlock, parking) | PARTLY | std's futex versions fit; the timed wait is missing |
| thread | PARTLY | |
| thread_local | NONE | step 1 may use std's single-thread version, as UEFI does (`std/sys/thread_local/mod.rs:37-47`) |
| net | exists | stub it for a compiler |
| unwinding | none needed at first | Motor has none (`std/sys/personality/mod.rs:39-46`). rustc uses unwinding to stop on an error **[own]**, so it is needed later; its source ships in rust-src (`src/llvm-project/libunwind`) |

## 3. What the compiler is
Measured, nightly-2026-10-26 for Linux: rustc's library **165 MB**, LLVM **208 MB**, cargo **36 MB**, `rust-lld` **12 MB** (it uses the LLVM library; a static X86-only one was 68.5 MB, `SELFBUILD5.md:94`).
- **LLVM and lld are C++** and need a C++ runtime and a C library. As built for Linux, rustc's library, LLVM and lld together import **397 distinct C-library functions**. That is a ceiling for the small libc, not a target.
- **cargo** also carries C: it uses SQLite (`selfhost/MAP.md:60`), and curl, git and TLS code **[own]**. It can come last.
- **Smallest honest C runtime:** an existing small libc with its bottom layer rewritten onto una-abi, plus LLVM's own libc++ and libunwind, all cross-compiled on Linux. The rewrite must be in the library, never Linux call numbers answered by the kernel.
- **Cranelift** (`rustc_codegen_cranelift`) **[own]**: pure Rust, x86_64 and aarch64, debug-grade code only. Inline assembly goes through an outside assembler; soft-float targets and custom target files are doubtful. Our kernel has about 550 lines invoking `asm!`-type macros, and its x86 target is soft-float (`unaos/x86_64-unaos.json`). It does not remove the linker, which is C++ too.

## 4. The roads
**A. Native rustc + LLVM + lld, cargo last. RECOMMENDED. Size: months.**
1. `std` port. SEES: the first step below. *Small to a few weeks.*
2. Threads, big memory, big images. SEES: a native test program filling 2 GB from 8 threads. *Weeks.*
3. C runtime, then lld. SEES: UnaOS links a kernel from ready-made objects, natively. *Weeks.*
4. rustc, one static program, run from a fixed list of commands instead of cargo. SEES: hello compiled and run, then the kernel compiled and booted. *Weeks to months; the least certain.*
5. cargo, then proc-macros by shared library. SEES: `cargo build`. *Weeks to months.*

Size depends mostly on step 4: how much of rustc's own build system must learn our target. Each kernel piece is also written twice, x86 and ARM; do x86 first.

**B. The same with Cranelift.** Same steps 1 and 2; LLVM's C++ goes away, lld's does not. SEES: hello compiled sooner, perhaps. A usable kernel from it: doubtful, and slow code if it works. *Weeks less at best.* Not recommended; it stays a fallback if LLVM will not port.

**C. Stop after step 4 of A.** This is the smallest thing that honestly counts as "UnaOS compiles its kernel natively". It avoids cargo and shared libraries. The kernel's dependencies include three proc-macro crates: `thiserror-impl` (through our `unafs`), and `const_fn` and `rustversion` (through the `x86_64` crate). Those uses would be written out by hand. It is not another road, only the first place to stop on A.

**The Linux-layer work, kept without being a layer.**
- *Useful:* what rustc asks for. The plain kernel took 1,118 MiB in the largest program, 1,425 to 1,461 in all, 7 to 8 threads, 1,000 to 1,307 s. The image kernel took 3,201 MiB and 2,647 s. Both gave the host's exact bytes (`selfhost/RUNS2.txt:294`, `:310`, `:330`; QEMU, 6 GB, one core). So the source, the offline crates and the recipe are proven (`MAP.md:134-147`). The UnaFS and frame-memory cures also stay: DIRFIND alone cut time in calls from 828 s to 395 s (`RUNS2.txt:311-312`).
- *Not useful:* the Linux call table, fork, signals, `/proc`, the musl loader hookup, the Linux program-memory rules, and the staged Linux rustc, cargo and lld binaries.

## 5. The smallest first step (x86 first)
**On the glass:** in the Midden window he types the program's name. It prints a line, prints the first line of a file, starts a second program, and prints "child said: ..., exit code 7". Midden already brings a program's output back to its window (`user-midden/src/main.rs:74-79`).

**What it needs:**
1. A target file with `os = "unaos"` and a patched copy of `std` with a UnaOS layer: alloc, args, stdio, fs, process, time, random. Threads and net say "unsupported".
2. **One kernel addition:** wait for a child started by `SYS_SPAWN_PATH` and get its exit code. The kernel already records it, but may reclaim the record before anyone asks (`sys:17217-17221`), so it must be held for the parent.

Nothing else from the table is needed yet.

## 6. What I do not know
- Every size in section 4 is judgement, not measurement. rustc's and LLVM's sources are not on this machine.
- Whether rustc links as one static program without surgery. I believe it has been done for WebAssembly **[own]**.
- How much memory a native rustc takes. The figures above came through the Linux layer, which loads file pages on demand; reading whole files would cost more.
- Whether a Pi 4 could hold the image build (3.2 GB in one program). The same work on ARM was not sized.
- Whether folder listing really stops at the person's home, as `abi:1729` says, or follows the volume's access rules, as `K/fs/pathauth.rs:71` suggests.
- Whether the image kernel's exact feature set uses all three proc-macros: read from the lock file and sources, not from a build.
- Which small libc fits best, its licence, and whether a C library at all needs the owner's word.
- How cargo is best pointed at a patched `std`; not tried.
