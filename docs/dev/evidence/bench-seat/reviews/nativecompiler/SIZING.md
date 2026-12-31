# Sizing: a native Rust compiler on UnaOS

Read on 2026-12-31 from `/home/pmes/src/github.com/pmes/exec/selfhost`, branch `exec-selfhost`, commit `0534fed79`.
That worktree had another agent's edits in it. Line numbers can move.
Nothing was built, booted or fetched. Sizes are judgements from reading.

How to read the marks:
- A path and a line number means it was read in the tree.
- **FROM MEMORY** means it was not looked up. Check it before work depends on it.
- **SDK** means it was read in the installed toolchain, `nightly-2026-10-26` (rustc 1.101.0-nightly, LLVM 23.1.4).

Short paths: `abi` = `unaos/crates/una-abi/src/lib.rs`. `sys` = `unaos/crates/kernel/src/arch/x86_64/syscall.rs`.
`mem` = `unaos/crates/kernel/src/arch/x86_64/memory.rs`. `linuxabi/` = `unaos/crates/kernel/src/arch/x86_64/linuxabi/`.

## Short answer

- The road exists. It is large.
- UnaOS has no Rust `std` and no C library. Every native program is `no_std`.
- The native program interface was made for small desktop programs. A program gets 64 MiB at most. The compiler has needed 1.1 GiB for the
  plain kernel and 3.2 GiB for the full image's kernel (`docs/dev/evidence/selfhost/RUNS2.txt:310,330`).
- The biggest missing piece in UnaOS is a native process and memory interface sized for big programs.
- The biggest piece of outside code is LLVM. It is C++ and needs a C library, a C++ library and an unwinder.
- A first native `std` program needs almost nothing new from the kernel. That is the first step.
- A shorter compiler road through Cranelift does not build today's kernel (section 5).

## 1. The native program interface today

The numbers are in `abi`. The x86_64 dispatch is at `sys:2581`.

| Area | What exists | What is missing for a compiler and a build tool |
|---|---|---|
| Files by handle | `SYS_OPEN` 175, `SYS_READ` 177, `SYS_SEEK` 187, `SYS_CLOSE` 193, `SYS_UNLINK` 190, `SYS_WRITE` 143 | 4 open files per program (`sys:11687`). 8 handles (`sys:14856`). Names up to 40 bytes (`sys:11634`). A file cannot grow past 64 KiB this way (`sys:11593`). The open goes to the FAT volume and fixed test names, not to the main file system (`sys:13069` on). No append, no create-only-if-absent, no truncate, no lock. |
| Files by path | `SYS_PATH_READ` 1294, `SYS_PATH_WRITE` 1298. Flags: truncate, make parents, unlink, rename, replace (1299-1301, 2605, 3670). Goes through the volume's access rules. | 32 KiB per call (1307). Paths up to 255 bytes, absolute only (1305, `sys:30907`). Each call finds the path again, so a file replaced between two reads gives mixed contents. Every write prints a serial line (`fs/pathauth.rs:42`). Rename refuses an existing target. Replace takes the whole contents from memory. |
| Folders | List with `PATH_R_LIST` (1730). Parents are made with `PATH_W_MKDIRS` (1300). | No plain "make folder". `user-una` writes a `.keep` file and deletes it (`crates/user-una/src/fs.rs:200`). No "remove folder" call for programs. A listing gives names joined by newlines and no other facts. |
| File facts | `SYS_STAT` 967: kind, size, id, change time in seconds (`UserStat`, 1086) | No sub-second time; cargo compares file times. No permission bits. No symbolic links. No "real path". |
| Start a program | `SYS_SPAWN_PATH` 2488 with arguments | At most 32 arguments (1342) of 255 bytes (2497), all in 4 KiB (1340). rustc and linker lines are longer. No environment: it is empty in v1 (1328). No working folder. No choice of input, output and error. |
| Wait and exit code | `SYS_EXIT` 146, `SYS_WAIT` 168, `SYS_KILL` 2665 | `SYS_WAIT` takes only a child from the old `SYS_SPAWN`, which starts one fixed file (`sys:15316`, `sys:15392`). A child started by path gives back a pid and no handle. Its exit code cannot be read. A build tool cannot work without it. |
| Pipes | `SYS_PIPE_READ` 2651, `SYS_PIPE_WRITE` 2663 | 8 in the whole system (2661). Output that does not fit is dropped and counted, so compiler messages could be lost. Input arrives as key presses. Error output has no pipe of its own. No pipe between two children. |
| Threads | `SYS_THREAD_SPAWN` 208, exit, join | 24 joinable threads in the whole system (`sys:9010`). No thread pointer: `FS_BASE` is set only for Linux programs (`sched.rs:6449`). The compiler's `thread_local` needs one, or slower keys. |
| Locks | `SYS_FUTEX` 222: wait and wake | No wait with a time limit. 64 wait buckets in the system (`sched.rs:4055`). |
| Memory | `SYS_SBRK` 1189, `SYS_MEM_ROOM` 3680 | One window of 64 MiB for code, heap and stack (1205). Stack at most 1 MiB (1209). No map, unmap or protect call. No file mapping. Heap pages are all taken at once (`mem:4427` on), not on first touch. |
| Program loading | Fixed-address ELF only: no relocation, no libraries (`arch/x86_64/elf.rs:26`, `:137`) | At most 8 segments (`elf.rs:64`). The whole file is copied into kernel memory, 64 MiB at most (`sys:30152`). The rustc driver spans 232 MB. |
| Time | `SYS_TIME` 1577 in whole seconds, `SYS_GETINFO` 163 in milliseconds on x86 and 4 ms steps on aarch64 (553-558), `SYS_SLEEP_MS` 157 | Finer time is wanted, not strictly needed. |
| Random, user, network | `SYS_GETRANDOM` 1162, `SYS_WHOAMI` 1336, sockets 281-304 | Enough. An offline build needs no network. |
| Working folder, environment | Nothing | Both can live in the `std` port and be passed at spawn. |

Two arches: most of the above is on both. The numbers here are for x86_64. The Linux layer is x86_64 only.

## 2. What native programs build against

- There is no Rust `std` for UnaOS. No file for one was found. The target file says `"os": "none"` (`unaos/x86_64-unknown-none.json`).
- The native programs are the `unaos/crates/user-*` crates, about 44,600 lines. They are `no_std`. They use `core`, sometimes `alloc`, the
  `una-abi` crate, and the project's own `*_core` libraries.
- `user-linux-hello` and `user-linux-rust` are Linux programs. They are not part of the native set.
- Each program carries its own system-call stubs, allocator and start code. There is no shared run-time library.
- Build: `cargo build` with `build-std` for `core`, `compiler_builtins` and often `alloc` (each crate's `.cargo/config.toml`).
- Link: `rust-lld` with one linker script per program. The program is static and sits at address `0x10000200000`
  (for example `user-elessar/user-elessar-x86.ld`). `unaos/arroyo:4629` passes the flags and then strips the file.
- The scripts throw away `.eh_frame`. So a native program cannot unwind a panic today. All use `panic = "abort"`.
- The x86 program target already allows SSE and SSE2, and the kernel keeps each task's SSE state (`sched.rs:473`, `:6451`).
- The root `libs/`, `handlers/` and `vessels/` are programs for a host system. They use the host's `std`.

## 3. What rustc and cargo need

| Need | Large? | Notes |
|---|---|---|
| Rust `std`: files, processes, threads, environment, input/output, time | Medium | SDK: `std` already carries small non-Unix ports. The one for Motor OS is about 2,150 lines in `std`, plus a 3,258-line helper crate `moto-rt`. That is a good model for UnaOS. |
| The kernel calls under that `std` | **Large** | Section 1. |
| Memory allocator | Small | Rust has several that sit on a map call. |
| Unwinding | Medium | FROM MEMORY: rustc uses unwinding to stop after a fatal error, and catches panics. SDK: the source of LLVM's `libunwind` ships with `rust-src`. |
| LLVM | **Large** | C++. SDK: `libLLVM` is one shared library; `librustc_driver` is 165 MB beside it. |
| C library | **Large** | SDK count: `libLLVM` imports 290 names from the host's C library. `librustc_driver` imports 267. Together 395 different names. This is glibc's list and part of it belongs to Rust's `std`, which a native `std` removes. So 290 is the better guide for LLVM. About 25 are threads. About 70 are text, memory and stream calls. |
| C++ library | Medium | FROM MEMORY: LLVM's own `libc++` and `libc++abi` can be built for a new system once a C library exists. |
| Linker, `rust-lld` | Large, but mostly the same work | It is LLVM code. Once LLVM's needs are met it comes along. |
| Loading libraries at run time | Medium to large | Needed for proc macros. See below. |
| cargo | Medium | FROM MEMORY: cargo carries C code: `libgit2`, `curl`, a TLS library and SQLite. The tree notes that cargo used SQLite locks (`docs/dev/evidence/selfhost/MAP.md`, section 3a). For offline builds most of this is dead weight but still has to link. |
| Network | Not needed | The offline crate set is worked out (`MAP.md`, section 3b). |

**Proc macros.** rustc loads each one as a shared library into itself.
- The kernel workspace uses three: `thiserror-impl`, `ptr_meta_derive` and `uefi-macros` (`unaos/Cargo.lock`).
- `thiserror` comes in through `unafs`, in five source files. Writing those error texts by hand is small.
- The other two come in through the `uefi` crate, which the bootloader uses. Replacing that crate is small to medium. The bootloader's own source is
  2,871 lines.
- So the kernel can be built with no proc macro at all. None of the 21 `user-*` lock files names `syn` or `proc-macro2`.
- FROM MEMORY: a rustc built with no dynamic loading refuses to make or use proc macros. Running them as separate programs would mean changing
  rustc.

**What the kernel itself asks of a compiler.** It uses soft-float with SSE off and the `kernel` code model (`unaos/x86_64-unaos.json`), about 544 inline
assembly uses in 67 files (kernel and bootloader, a text count), and the `x86-interrupt` calling convention. LLVM has all of these.

## 4. The steps, in order

### Step 1. A native `hello` that uses `std`. Size: small to medium
- Make a target named for UnaOS (for example `x86_64-unknown-unaos`). Copy the shape of `std`'s "unsupported" and Motor ports.
- Fill in: printing, exit, arguments, heap over `SYS_SBRK`, random, time. Threads and processes answer "not supported" at first.
- Kernel needs: none for this. The calls exist.
- Useful at once: native programs can start to use `std` and stop carrying their own stubs.
- Cost that stays: a patched copy of `library/std`, moved with each toolchain change, until it is accepted upstream.

### Step 2. Native processes and files. Size: large
- One handle table that grows, with files on the main file system, folders, pipes and children in it.
- Open by path with create, create-new, append and truncate. Read and write at an offset with no 64 KiB limit. Make and remove folder. List with
  facts. Rename over an existing file. Finer file times. File lock.
- Start a program with long arguments, environment, working folder, and chosen input, output and error. Wait for it and read its exit code.
- Pipes that make the writer wait when full, and never drop.
- A thread pointer per thread. A lock wait with a time limit. More than 24 threads.
- UnaFS can already remove an empty folder (`unaos/libs/fs/unafs/src/fs.rs:5228`, `fs/vfs.rs:2523`). Only the call for programs is missing.
- Reuse:
  - `fs/openobj.rs` (724 lines) holds open files by object, with read, write, truncate and stat. It is already outside the Linux layer.
  - `fs/pathauth.rs` holds the access rules.
  - `linuxabi/fd.rs` shows shared open files and pipes. `linuxabi/reclock.rs` shows locks. `linuxabi/thread.rs` has timed waits.
- The layer's own shape (numbers, flags, fork, signals, terminal) is not needed. rustc and cargo can live on plain "start a program".

### Step 3. Native memory for big programs. Size: large
- Reserve, map, unmap and protect. Pages given on first touch. Files mapped for reading. Stack guard. Room for several GiB.
- Load a program from the file as its pages are touched, not by copying the whole file into the kernel.
- Reuse: this is where the Linux work pays back most.
  - `linuxabi/vm.rs` (1,372 lines): ranges, first-touch pages, map, unmap, protect.
  - `linuxabi/pages.rs`: pages of mapped files kept between programs. `linuxabi/exec.rs`: loading on touch.
  - `usermem.rs`: the memory budget, already shared. `crates/linuxmem-host`: host tests that compile the same files.
- The code is tied to a `LinuxProc` record. `vm.rs` names it on 11 lines. The work is to move the neutral part out into its own module and give it a native
  record. It is a careful move, not a rename.
- Not needed: `cow.rs` and `loan.rs` (they serve `fork` and `vfork`).
- Steps 2 and 3 can run side by side.

### Step 4. The full `std`, with unwinding. Size: medium
- Fill in files, processes, threads, locks, thread-local data and environment over steps 2 and 3.
- Keep `.eh_frame` in the link and add the unwinder.
- Test: a native twin of `crates/user-linux-rust`. It already tries threads, a map, files, arguments, time and a caught panic.
- Useful at once: most ordinary Rust command-line programs can be cross-built for UnaOS.

### Step 5. A C and C++ run-time for LLVM only. Size: large
- A small C library with what LLVM calls: memory, text, streams, number formatting, locale stubs, threads, files, maths.
- Then `libc++`, `libc++abi` and `libunwind` on top.
- See section 5 for the choice between writing it and taking one.
- Needs steps 2 and 3.

### Step 6. A native linker. Size: medium, after step 5
- Cross-build LLVM's `lld` for UnaOS and link one program on UnaOS with it.
- Do this before rustc. It is one program, it tests the whole C++ base, and a link of a small program peaked at 79 MiB
  (`docs/dev/evidence/rmbp-1005/SELFBUILD5.md`, M2).
- Reuse: `arroyo` has a recipe for a static `ld.lld`. The one it makes is a Linux program; the flags and the source trimming carry over.
- Build cost on the host: that recipe took about 2 h 20 min on a busy machine (same file).

### Step 7. A native rustc. Size: large
- Teach rustc the UnaOS target, then cross-build rustc and LLVM for it on the host.
- Aim for one static program first. FROM MEMORY: rustc's driver is normally a shared library, so a static build needs small changes to rustc's own
  build.
- Milestones: `rustc --version`; `core` only; `hello` with `std`; then the `elf_core` crate, whose expected output is known.
- Work for the host: LLVM and rustc from source need much disk and memory. This machine had 143 GB free disk and about 9 GB free memory when I looked.
  The rustc source is not on it in full; only `rust-src` is.
- Needs steps 4, 5 and 6.

### Step 8. Build the kernel. Size: small to medium, after step 7
- Remove the three proc macros first, or do step 10 first.
- Drive rustc with a small native build tool of our own (section 5), or with cargo.
- Reuse: tests 8 to 11 of the self-build list compare with the host's own output byte for byte. The offline sources, the crate set and the expected sums carry
  over (`MAP.md`, sections 3b, 3d and 4).
- Speed will need work. The plain kernel took 1,000 to 1,307 s in the guest, the full image's 2,647 s (`RUNS2.txt:294,310,330`), most
  likely with much of it in disk commands. Those figures are for the Linux-built compiler.

### Step 9. cargo. Size: medium
- Port cargo with its C parts, or cut them out. FROM MEMORY: some of the C parts can be switched off or have Rust stand-ins; which ones was not checked.
- It uses the C library of step 5 again.

### Step 10. Proc macros. Size: medium to large
- Load shared libraries in a native program, and build rustc so that it can.
- Reuse: `unaos/libs/sys/ldso_core` (2,056 lines). It is `no_std` and works against a small `Space` interface (`src/lib.rs:99`). The Linux layer is one user
  of it and a host runner is another. A native version that runs inside the program would be a third.
- The parts of it that serve musl's start-up are not needed.
- It can wait until ordinary crates from outside are to be built on UnaOS.

### What happens to the Linux layer
- It is about 18,700 lines. Nothing in steps 1 to 10 needs it to run.
- Move the reusable parts out first. Then the layer can be judged by itself.

### aarch64
- Everything in step 3 has to be done again for that memory hardware, and parts of step 2.
- Build x86_64 first. An x86_64 UnaOS can cross-build for the Pi and the Orin.

## 5. Smaller roads that are still native

**A. Cranelift in place of LLVM. Not enough today.**
- It is Rust, so steps 5 and 6 shrink or go away. A linker is still needed and `rust-lld` is C++. A Rust linker would have to be found or written. For our own static
  programs a small one is thinkable.
- FROM MEMORY, and each needs a check:
  - Cranelift on x86_64 needs SSE2. Our kernel is compiled with SSE off. This alone would stop the kernel.
  - It hands inline assembly to an outside assembler. The kernel has about 544 uses.
  - The `x86-interrupt` convention and the bootloader's UEFI target may not be supported.
  - It makes slower code and has no link-time optimisation. The native programs use `lto = true`.
- It could be a useful early milestone: a native rustc that builds native `std` programs before LLVM is ready. That does not reach "UnaOS builds UnaOS".
- Cost: medium to large, and part of it is thrown away later.

**B. A small C library of our own, only for LLVM. Honest, still large.**
- About 290 names is the ceiling seen on Linux. Some are trivial and some are not: number formatting, locale, threads.
- It can be written in Rust over the same kernel calls as `std`.
- It fits the project's rule to build things in UnaOS where possible (`docs/dev/LAWS.md:297`).

**C. Take an existing small C library and port it.**
- FROM MEMORY: `relibc` (Rust, from Redox) and `mlibc` (C++, made to be ported) are candidates.
- SDK: a comment in `std`'s Motor port says that system links C programs with `mlibc` beside the native Rust `std`. So this split has been used on another
  small system.
- Size: medium in place of large. Cost: outside code to carry. Licences were not checked.
- This is my recommendation for getting LLVM up: the small base underneath can be replaced piece by piece later.

**D. Our own small build tool instead of cargo at first.**
- The host can write down cargo's list of compile steps. A native Rust program replays it.
- Size: small to medium. It removes cargo, SQLite, `libgit2` and `curl` from the road to the first self-built kernel.
- Cost: the list has to be made again when the crates change. It is a step on the way, not the end.

**E. Remove the three proc macros from the kernel workspace.**
- Size: small to medium. It takes step 10 off the road to the first self-built kernel.

**Not counted as native here:** running a compiler built for WebAssembly in a UnaOS runtime. It would be another compatibility layer.

**Shortest native road to a self-built kernel:** steps 1, 2, 3, 4, then C, 6, 7, E, D, 8.

## 6. The single biggest risk

**LLVM and rustc as a moving target on a system only we support.**
- We would carry our own patches to `std`, rustc's target list, LLVM's system files and a C library.
- The project moves its toolchain often: nightlies of 26 October and 30 December are both installed here. Each move can break the patches. A break means a long
  rebuild on the host.
- Nothing shows whether it works until steps 1 to 6 are done. A fault in our memory or thread code will look like a compiler bug.
- What lowers it:
  - Hold one toolchain version until step 8 is done.
  - Do the linker (step 6) before rustc.
  - Compare output with the host's byte for byte, as the present tests do.
  - Offer the `std` target upstream early.

## What I did not settle

- Whether Cranelift's limits listed above still hold. They are from memory.
- Which of cargo's C parts can be switched off.
- Whether rustc can be built as one static program without larger changes.
- How much of `vm.rs` moves out cleanly. I counted uses; I did not try it.
