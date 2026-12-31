# NATIVE-PLAN: the plans for the code not yet written

**MERGED TREE, 2026-12-31:** exec-waitpid c5aeda059 (on the remote) holds pipes and spawn, threads and memory, files, the loader, stop calls, console size, machine name. One x86_64 boot (QEMU, NVMe volume): the loader's test, the threads, memory, pipes and wait tests PASS; Rust's std-check 47 passed, 1 lacking as expected, 0 failed; std-unwind all pass; the C hello fixed and static PIE, 17 lines each. NOT YET: aarch64 boot; USB volume at this tip; the whole type-check; files tip bebc97e47.

**aarch64, same day:** exec-waitpid 5a9cf6951 (with the files tip), one boot on the emulated Pi: the loader's test PASS; THE FIRST RUST PROGRAM MADE BY OUR rustc WITH LLVM RAN ("hello from aarch64"); a C++ exception thrown and caught in a static PIE; the unwind checks and Rust's std-unwind pass. Failing there, causes ours: the first write of a boot refused, 140 to 145 absent, nobody signed in for std-check's file part, thread and memory tests on a board with no timer. 
**x86_64 of the same tip, same day:** booted (NVMe): loader test PASS, the Rust hello made by our rustc ran ("hello from x86_64"), C and C++ programs as on aarch64, std-check "50 passed, 16 lacking (16 expected), 0 failed", thread, memory, pipe and wait tests PASS. So position-independent programs pass on both processors on one tip; the std side may make them the default. Still to come: USB, the threads merge, the wall-clock call 147, the whole type-check.

One file. Both seats' builders. Kept by the bench seat; updated when a
builder states a plan, changes it, or lands a piece. Last update: 2026-12-31.

Goal: the Rust project's own compiler (rustc, LLVM, lld, cargo) runs on UnaOS
as a native program and compiles UnaOS. C library: LLVM's own (owner's choice).

State words: PLANNED (stated, no code) · WRITING · WRITTEN (committed, not
booted) · BOOTED (its one boot ran) · ON REMOTE (sha seen there).

WRITTEN means it compiles or links. It does NOT mean it has run. Of all the
new work, only the wait call and the first std layer have run on UnaOS (one
x86_64 boot in QEMU).

## 1. Kernel calls (bench seat)

| No. | Call | What it does | Builder / branch | State |
|---|---|---|---|---|
| 82 | SYS_WAIT_PID(pid, out, flags) | wait for a child, its exit record kept until collected; the child's pipe named before it runs | exec-waitpid | BOOTED, ON REMOTE efd4f3c6f0: `tests waitpid` PASS on x86_64; Rust's std test program ran natively: 20 passed, 10 lacking (10 expected), 0 failed. aarch64: the first boot failed; with the wired pieces `tests waitpid` PASS on QEMU raspi4b at 717461f12. Not reviewed |
| 83 | SYS_SPAWN_REQ(struct) | one spawn: path, args, env, cwd, three handles; all in place before the child runs; up to 2 MiB of arguments and variables (today: one page, 32 words); MORE THAN THREE handles to a child, each at a named number (cargo's job server) | exec-waitpid | BOOTED 717461f12: `tests childio` (11 legs) PASS on x86_64 and on aarch64 (QEMU raspi4b). The longer form (more than three handles) WRITTEN, not booted |
| 84 | SYS_PIPE | two handles; reader gets 0 when all writers are gone; writer waits, never drops; EPIPE; raw bytes | exec-waitpid | BOOTED 717461f12 (x86_64 and aarch64, `tests childio`) |
| 85 | SYS_STOP_HANDLE() | how a program is asked to stop (Ctrl-C), no Unix signals: a pollable handle, one record per request; a program without the handle is ended as today | exec-waitpid | WRITING |
| 86 | SYS_STOP(pid) | ask a child and all its descendants to stop, collected before the first is ended; the terminal's and the kernel shell's Ctrl-C use it; Kill (72) stays the end | exec-waitpid | WRITING |
| 89 | SYS_POLL(items, count, timeout ns) | number ready, 0 = timeout; a closed other end reported unasked; EBADF for a handle not open | exec-waitpid | BOOTED 717461f12 (x86_64 and aarch64, `tests childio`) |
| 90 | SYS_THREAD_PTR(op, value) | get/set the thread pointer, kept across switches | exec-nativethreads | BOOTED 92330f822 (x86_64) |
| 91 | SYS_THREAD_START(desc, len) | entry, stack, argument, thread pointer, plus memory the kernel unmaps when the thread is gone | exec-nativethreads | BOOTED 92330f822 (x86_64); unmap part BOOTED fe2a16e42 (x86_64) |
| 92 | SYS_FUTEX_WAIT_FOR(addr, expected, ns) | timed wait; EAGAIN only for "value differs" | exec-nativethreads | BOOTED 92330f822 (x86_64) |
| 93 | SYS_THREAD_DETACH(handle) | | exec-nativethreads | BOOTED 92330f822 (x86_64) |
| 94 | SYS_QUERY_NUM(what) | CPU count, nanoseconds since boot, own pid, own thread id | exec-nativethreads | BOOTED 92330f822 (x86_64) |
| 95-97 | map / unmap / protect | anonymous zeroed pages, any page range, guard pages; reserve without memory; writable then executable, never both. Room: 512 GiB of addresses on x86, about 29 GiB on aarch64. Memory is charged when mapped, so "no memory" comes from the call, never from a later touch. First stack 8 MiB with a guard. Known limits, as rows: programs together may hold about half of free memory (one fixed rule); no page cache, so a mapped file costs memory once per program | exec-nativethreads | BOOTED fe2a16e42 (x86_64, own tests PASS; aarch64 not booted; not yet in the merged tree) |
| 98 | map a file (handle, offset, len, prot) | a file handle mapped read-only or private, filled on fault; rustc reads crate metadata this way | exec-nativethreads | BOOTED fe2a16e42 (x86_64, own tests PASS; aarch64 not booted; not yet in the merged tree) |
| - | SYS_EXIT | ends the whole program on x86 too; a fault in any thread ends the program | exec-waitpid (x86 exit, aarch64 fault) WRITTEN; rest exec-nativethreads | WRITING |
| - | wait queues | were 32 sleepers, one more a kernel panic; now no size limit | exec-nativethreads | BOOTED 92330f822 (x86_64: `tests nativethreads` PASS, 40 of 40 queued). Rust's std test program on it: 7 passed, 35 lacking, 0 failed, AS EXPECTED. aarch64: type-checked only, never booted. Open rows on aarch64: 128 kernel stacks for all program threads; an address-space id reusable too early (a kill could reach the next program): both ordered cured in piece 2 |
| - | big images | no 64 MiB limit, no whole-file kernel copy | exec-nativethreads | PLANNED (piece 2) |
| 100 | FILE_OPEN(path, len, flags) | read, write, append, create, create-only, truncate; also opens a folder | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 101-102 | FILE_READ / FILE_WRITE | at an offset or at the position; append is one step | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 103-108 | SEEK, STAT, PATH_STAT, SET_LEN, SYNC, CLOSE | | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 109 | handle DUP (handle, onto) | second handle, same position | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 110-112 | folder LIST (lengths, place kept in the handle), MKDIR, RMDIR | | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 113-114 | RENAME that replaces, REMOVE | on FAT a true replace is ordered (today it refuses onto a taken name) | exec-nativefiles | WRITTEN, not booted; FAT replace WRITING |
| 115-116 | current directory get / set | | exec-nativefiles | BOOTED 19c820054 (x86_64) |
| 117 | START_INFO(which, buf, len) | a program reads its environment, working directory, own path, and its arguments | exec-nativefiles | WRITTEN (arguments part not committed yet), not booted |
| 118 | SYS_FILE_LOCK(handle, op) | shared, exclusive, try, unlock; whole file; freed when the handle closes or the program ends; waiters in order, writers not starved. The compiler's incremental mode and cargo need it | exec-nativefiles | WRITTEN b43d3555b, boot building |
| 119 | SYS_FILE_SET_TIMES(handle, FileTimes, 32) | set a file's or folder's modified and accessed time, also through a read-only handle; rounded down to the volume's grain | exec-nativefiles | WRITTEN b43d3555b, boot building |
| 120 | SYS_FILE_FLAGS(handle, mask, value), FILE_FLAG_NOWAIT | a read or write that would wait answers at once; the mode is the handle's, never inherited; cargo's job server reads its token pipe this way | exec-nativefiles | WRITTEN b43d3555b, boot building |

FILE CALLS, FIRST BOOT (x86_64, e751c74d1): `fatover` PASS; `nativefile` FAIL;
`filesfat` FAIL. Three causes named; for one (an error when emptying a 5 MB
FAT file) the cause is not shown by the log. SECOND BOOT (19c820054): all
three PASS on x86_64. The 5 MB error counts as "passes, cause not shown"; the
next boot prints every step that can answer it. No aarch64 boot. Rust's std
test program on the file calls: in the next boot.

One handle table per program (decided 2026-12-31): a handle is a file, a
folder, a pipe end or the console; 0, 1, 2 filled at start. The files builder
owns the table; the pipes builder plugs the pipe object into it. The table's
interface is WRITTEN: exec-nativefiles 47fbbcf8a (`kernel/src/handle.rs`),
type-checked on both processors, not booted; the killed-sleeper cure is in it.
DUP is final: 109 (handle, onto).

| 87 | SYS_FILE_RENAME_NEW | a rename that fails if the new name exists, as one step (no caller in cargo or the compiler; for std's completeness, last) | exec-nativefiles | PLANNED |
| 88 | SYS_CONSOLE_SIZE(handle) | columns and rows of the console behind a handle; cargo's progress bar | exec-waitpid | PLANNED |
| 99 | SYS_HOST_NAME(buf, len) | the machine's name (today a constant) | exec-waitpid | PLANNED |
| 104/105 | two more flag bits in FileStat: the object has an owner; the caller is that owner | git's trust check inside cargo | exec-nativefiles | PLANNED |
| 140-144 | open, stat, remove, make-folder and rename RELATIVE TO A FOLDER HANDLE (the lookup starts at the folder object, so a name never leaves it and a renamed folder is still meant) | C++ and Rust remove-a-tree; Rust's Dir. 140 and 142 first | exec-nativefiles | PLANNED |
| 145 | SYS_VOLUME_STAT(handle, out, size) | a volume's total, free and available bytes; C++ space(), C statvfs | exec-nativefiles | PLANNED |
| 94 what 4, 5 | processor features on aarch64 (the two words Linux calls HWCAP), only bits that truly work in user mode on this kernel | exec-nativethreads | PLANNED, after piece 2 |

ROW (performance, x86_64): the kernel does not enable or save AVX state, so
every program runs without AVX and AVX2. PLANNED, exec-nativethreads, after
piece 2.

SOCKETS (numbers 121 to 139 kept; WRITING, exec-nativenet): cargo, std::net and
the C library need them. The std side writes the shape. WHAT IS THERE TODAY
(read 2026-12-31, docs/dev/evidence/bench-seat/reviews/net/NET-TODAY.txt): an
old socket family (calls 40 to 48) on IPv4 that programs use on x86, but in the
old 8-slot table, so poll, read, write and dup do not know sockets; nothing
wakes a program when a packet arrives; the stack is written twice (once per
processor) and is off by default on aarch64; 6 sockets a program, 2 KiB
buffers; no loopback, no IPv6, no socket options, no true error names; a fixed
random seed. The new family on handles replaces the old one; the old numbers
are removed when the existing programs have moved.

ALSO ORDERED BY THE OWNER 2026-12-31, alongside the compiler (not on its road):
exec-diskcipher (every native volume enciphered from its creation; the
password seals the key; a wiped slot leaves it closed) and exec-safesave (one
safe save in the shared file library on calls 107 and 113, every program on
it). Both WRITING.

## 2. Loader (bench seat, exec-nativeload; its builder has handed back)

| Piece | State |
|---|---|
| static-PIE programs accepted on both processors; RELATIVE relocations applied in writable segments only, other kinds refused by name; link gate | BOOTED f7aece505: one test line PASS on x86_64 and one on aarch64 (QEMU raspi4b). ON REMOTE exec-nativeload 4094ccb0d |
| ONE relocation core: the kernel's two loaders and the link gate all go through the cloud's `dynobj_core` (unchanged); the kernel's old own relocation code is deleted | BOOTED, same two boots |
| init arrays and PT_TLS accepted and left to the program's start code; an interpreter or a needed library refused | BOOTED, same |
| file header and program headers mapped with the first segment; start code finds them at the linker's `__ehdr_start` | BOOTED, same |
| aarch64: thread entry accepted anywhere in the program's code | on the branch |
| NOT DONE: merged with the call branches; the settings program started on the new core (only gated); the wall; anything on metal. Other tests in those boots were red as before the change (Pi spec 136 of 139; one x86 run red on two screenshot tests, not looked into) | - |

## 3. Rust std for UnaOS (cloud seat, exec-rmbp-native)

| Piece | State |
|---|---|
| std layer on today's kernel; test program std-check | ON REMOTE f7deee8aa8 |
| wanted call shapes 83-110 (next.rs) | ON REMOTE 7eefcd3757 |
| threads, thread-locals, futex, allocator on anonymous memory, files on handles, processes, pipes, the three streams, environment | ON REMOTE exec-rmbp-native 0b87ce349c (compiles; NOT RUN) |
| the test program for those: ONE build for every kernel stage, 42 checks, exact expected counts per set of calls present (all: 41 passed, 1 lacking) | ON REMOTE exec-rmbp-native 887a9e940d (std's platform part WHOLE, both processors, unwinding in; its builder handed back; the tip to boot); seen on the stand-in kernel only. std's OWN tests, once, before unwinding: 419 pass, 17 fail, 35 ignored; of the 17 run again, 14 pass, 3 left (two expect Windows paths on any non-Unix system, one too slow for the stand-in) |
| switch the target to static PIE | WRITTEN, ON REMOTE exec-rmbp-native 0da21c11f1 (not switched on; on the stand-in kernel both test programs run at a picked address, 41 / 1; only RELATIVE relocations); waits for our loader |

2026-12-31: std has its side of calls 85, 86, 118, 119, 120 and the longer 83
(exec-rmbp-native 284f4e948b, on the remote). Its test program has 48 checks:
47 pass on the stand-in kernel; only listening on a network socket lacks. None
of the new calls has run on UnaOS.

2026-12-31: std::net is written on the socket calls 121 to 132
(exec-rmbp-native 94f676e5b7) and passes 75 of std's own network tests on the
stand-in kernel, which has no IPv6 (a second IPv4 loopback address stood in
for it). Nothing of it has run on UnaOS; our sockets are still being written.

## 4. The compiler itself (cloud seat)

| Piece | State |
|---|---|
| Rust source for our pin on both machines (sha256 9cb193c3...c1cf) | DONE |
| x86_64-unknown-unaos as a built-in target in rustc's tree (2 new source files, the platform page, +15 -4 lines of theirs in 10 files); their tidy passes; rustc_target's test passes for all 342 targets; no LLVM built | ON REMOTE exec-rmbp-rustctarget 2c67249419 (corrected: position-independent code, thread-locals on; a program with threads, files, a child and thread-locals LINKS against std 0b87ce349c; not run) |
| THE WHOLE COMPILER, LLVM's binding included, passes `cargo check` for UnaOS with NOTHING stood in for; their tidy passes in full; 342 target tests pass. All eight missing parts written (Ctrl-C's waits for kernel call 85). A check is type-checking: NOT LINKED, NOT RUN. A link without LLVM is building | ON REMOTE exec-rmbp-rustctarget be9d8adf56 |
| rustc WITHOUT the code generator: links as ONE static UnaOS program (353 MB unoptimised) and, on the stand-in kernel, type-checks a real program against our std in 0.75 s, reports errors, exits by unwinding, writes and reads library metadata through the file map. NOT run: rustc with LLVM, a proc macro loaded by rustc, starting a linker, anything on UnaOS. Found by running it: no file locks (call 118), the compiler stops at its start without call 85 (made soft on their side), a lock crate whose waiters spin (a real part being written), more than three handles to a child | ON REMOTE exec-rmbp-rustctarget c06502f9ea |
| aarch64-unknown-unaos built into rustc beside x86_64: 343 target tests pass; the whole compiler with the LLVM binding type-checks for aarch64. One difference: building rustc FOR aarch64 needs a C compiler and C headers for the target even without LLVM (one crate compiles a C file there) | ON REMOTE exec-rmbp-rustctarget 0e35e999c3; nothing run |
| rustc itself loads and expands a procedural macro (function-like, derive, attribute) through the small loader, at the first try with nothing changed; a panic in the macro becomes the ordinary error. The lock crate's waiters sleep (0.00 s of processor time against 2.08 s spinning). On the stand-in kernel, NOT UnaOS. Not run: the long-command-line path with a real linker | ON REMOTE exec-rmbp-rustctarget 9caafe863a |
| Rust's own build system (x.py) ran for our target on LINUX: "build --stage 1 library" finishes for x86_64-unknown-unaos. A PROBE ONLY: the machine there cannot build LLVM, so it used another backend whose programs do not link; nothing from it has run. It found four faults in our target lines (mended) and one in our std (x.py enforces lints; being mended; until then x.py cannot build std from our tree). The real run, with LLVM, is the bench machine's after step 0 | ON REMOTE exec-rmbp-rustctarget f4d14321cd |
| The list runner started the rustc without LLVM as a UnaOS program on the stand-in kernel, and it type-checked ALL OF core for aarch64-unknown-unaos (604 s, unoptimised); then it stopped on a call that stand-in lacked; being run again. No machine code made. OWED BY THE BENCH MACHINE: the bootloaders' command list (a crate it needs is only in this machine's registry); no hurry | ON REMOTE exec-rmbp-cargo 71d7603883 |
| The compiler's tree holds the new std and the new loader together; Rust's own build system builds the library with it (still by the stand-in backend, not LLVM); incremental compiling works on the stand-in kernel because std has file locks (call 118). NOT DONE: the compiler hosted on UnaOS through Rust's build system. NEXT ON THE BENCH MACHINE after step 0: the same with LLVM from the step 0 folder (the cloud sends the line) | ON REMOTE exec-rmbp-rustctarget 2b60da47a1 |
| SAME BYTES, where it stands (stand-in kernel, metadata only, no machine code): the runner drove the rustc for UnaOS through 40 of the aarch64 kernel's 41 crates and all 40 metadata files equal the released Linux compiler's, once two causes are set aside: one setting left out of the cloud's direct build (being mended), and one slip in Rust itself (a set walked in hash order; any tree with an added target has it; mended in our patch, an upstream report is kept written and NOT sent) | cloud, 2026-12-31 note 365 |
| std is AT A REST: all agreed calls have their std side; panics print backtraces with function, file and line (stand-in kernel, x86_64; aarch64 built, never run). Two limits, the cloud's to add: no names for code in a loaded object; the program's file is recognised by its header only | ON REMOTE exec-rmbp-native 2aadb7b024 |
| cargo: THE LIST IS IN AND IT IS LARGER THAN THIS PLAN SAID. cargo type-checks for UnaOS (287 packages) only with stand-ins for seven crates, which prove nothing but what is missing. The cargo PROGRAM cannot be built without its fetching libraries (curl, git2, SQLite are not optional upstream; six of its crates compile C). Missing: SOCKETS (kernel calls, std::net, the C library, the socket2 crate); a TLS and crypto library (OpenSSL, as cargo uses everywhere else; its source is in the Rust tarball); clang and the C library behind the C crates; about 10 more C functions; the UnaOS lines of the libc, curl and git2 crates. So cargo comes AFTER the C library and sockets | LISTED (cloud, exec-rmbp-cargo); parts PLANNED |
| FIRST MILESTONE WITHOUT cargo: rustc alone compiles the aarch64 kernel on UnaOS, crate by crate, from the list of commands cargo would have run. THE LIST EXISTS (exec-rmbp-cargo 102e99a67f): 42 rustc runs, no procedural macro, none for the host; run on LINUX without cargo it gave the same bytes as cargo's kernel. On UnaOS it needs rustc with LLVM, rust-lld, the rust-src tree and about 8 crates unpacked. Not covered: the Pi 4 image's user blob. A milestone on the road, not the end: the end is cargo itself running on UnaOS | LIST WRITTEN (cloud); the run on UnaOS PLANNED |
| two-page plan, ten steps (PLAN-RUSTC.md), its own estimate: 34 to 62 seat-weeks, six months to a year with two seats | ON REMOTE exec-rmbp-rustcplan db5325cd34 |
| the gap list, one for both seats (APPENDIX-C): to write 48 small OS bodies, 35 honest refusals, 9 absent functions, plus futex, file, start-up and allocator layers | ON REMOTE db5325cd34 |
| procedural-macro loader, first shape, in std's UnaOS layer (shared objects on calls 95, 97, 100, 101; nothing from the C library) | WRITING (cloud) |

WHAT "UnaOS BUILDS ITSELF" STILL NEEDS BEYOND THE COMPILER (found by the cloud's
cargo builder, 2026-12-31, exec-rmbp-cargo 71160bfb80, CARGO-1.md). None of it
is needed for the first milestone; all of it is needed for the full claim:
- Both kernels build by rustc alone on LINUX with cargo's bytes: aarch64 42
  runs, no proc macro; x86_64 54 runs, 2 proc macros, 5 build scripts replaced.
  Not covered: the Pi 4 and Jetson images, the x86 bootloader, the programs.
- The runner of such a list is now a Rust program (`rustc-list`, exec-rmbp-cargo
  821436e5ae): on LINUX it ran the aarch64 kernel's 42 rustc runs and gave
  cargo's exact bytes, twice. Not run on UnaOS; no Python is needed for the
  milestone.
- THE KERNEL BUILD IS A 15,468-LINE bash SCRIPT (arroyo) that also uses git,
  awk, sed, python3, curl, the LLVM tools, mtools and mkfs. A native build needs
  arroyo's work done as a native program, not those tools ported one by one.
  PLANNED, no owner yet.
- OpenSSL's own build runs perl and make. For cargo to rebuild ITSELF on UnaOS
  both are needed natively, or OpenSSL is built beforehand. Two traps in
  OpenSSL: its random seed can silently go missing in a static link; its
  aarch64 processor detection relies on signals, which UnaOS does not have.
- None of the kernel's crates.io packages are in the repository (38, or 43 with
  the optional ones). A native build needs them brought along.
- SQLite (inside cargo) wants byte-range file locks; call 118 locks whole
  files. Which of SQLite's own locking styles fits is being read (cloud); no
  range lock will be faked.
- Three small kernel asks from cargo's code: the owner's user id in FileStat;
  a rename that fails if the target exists; the console's width. PLANNED,
  exec-nativefiles and exec-waitpid.

## 5. LLVM's C library and C++ runtime (not started)

The road, from the bench planner's reading of the source
(`docs/dev/evidence/bench-seat/reviews/llvmlibc/PLAN.md`; nothing built):

| Step | Piece | Size | State |
|---|---|---|---|
| 0 | target lines for clang, LLVM, libc++ (+59 -8 in 12 of their files; exec-rmbp-llvmlibc 43f78500e5): WRITTEN, ON REMOTE, unbuilt. THE TREE'S OWN clang and lld built on Linux with the unaos target in it (libc++ in this tree needs clang 21 or later; no released clang knows unaos). An LLVM-sized build, for the bench machine | medium to large | STEP 0 DONE (bench, 2026-12-31): the cloud's one script ran from the top to its end here with no change of ours: 39 minutes, 3.8 GB of memory at most, 8.1 GB of disk; the programs to boot are built (seven per processor, not run). THEN DONE THE SAME DAY: Rust's own build system built A COMPILER WITH LLVM THAT KNOWS UnaOS (rustc 1.101.0-nightly, LLVM 23.1.4; 10 minutes, 5.4 GB of memory) and its standard library for both UnaOS targets, first try, nothing downloaded; a Rust hello linked for each processor (NOT RUN). It is a Linux program that makes UnaOS programs. RUNNING NOW (bench): LLVM built AS UnaOS programs, then the compiler as a UnaOS program (the cloud gave its word 2026-12-31; faults are expected and come back as findings). KNOWN LIMIT of a clang on UnaOS, no signals and none faked: no crash report files, and a stray temporary file if it is stopped from outside (never a wrong output). Earlier: the tree's clang 23.1.4 and lld with the unaos target, 3,638 steps, no error; measured 36 minutes, 4.0 GB of memory at most, 4.1 GB of disk; it defines __unaos__ for both processors with no stand-in flag; the static-PIE driver lines compiled. x86_64 THROUGH: the C library, builtins and C++ libraries built with it (one more fault in the recipe, the seventh, reported), and four hellos linked with the target name alone, two of them static PIE (C and C++); NOT RUN. aarch64 building. Before that, with the installed clang 21 and a stand-in flag: all of them built for both processors and three hellos linked (not run); six faults found in the build scripts, all mended by the cloud |
| a | llvm-libc UnaOS part; a C hello linked for our target (cloud, exec-rmbp-llvmlibc), then booted (bench) | small to medium | A C HELLO IS LINKED for UnaOS from our crt1.o and libc.a (exec-rmbp-llvmlibc 3ec520d118; clang 18 with `-D__unaos__` standing in for the target name until our own clang exists). The program and its 17 expected lines are on the remote (eb752b08a8, hello.ELF; two builds gave the same bytes). NOT BOOTED: needs calls 90, 95-97 and the handle calls merged in one kernel |
| a+ | the C library's first leg, its builder handed back (PORT-1.md): crt1.o, libc.a, libm.a build with 877 entry points; ours 160 files, +262 -52 lines of theirs in 68 files; three of those fix faults of LLVM's own. NOT DONE: aarch64, signals/fork/exec/links (no kernel call), sockets, LLVM's own tests of the library; nothing booted | - | ON REMOTE exec-rmbp-llvmlibc eb752b08a8 |
| b1 | memory (LLVM's Scudo allocator on calls 95-97) | medium | WRITTEN, linked into the hello (reserves with no access, opens with protect); not booted |
| b2 | files and stdio on the handle calls | large | PLANNED |
| b3 | threads on calls 90-93 | medium to large | PLANNED |
| t | THE TRIAL: one program, Rust main with two std threads calling a C function that uses a thread-local, malloc and a mutex from llvm-libc | small | WRITTEN, ON REMOTE exec-rmbp-llvmlibc dbc20a58ba: YES, they live in one static program: 6 of 6 runs on the stand-in kernel (two std threads in C, a thread of the C library's own, both kinds of clean-up, a caught panic). No std change beyond the three weak hooks. Never booted on UnaOS |
| b4 | the rest of C | medium | PLANNED |
| c | libc++abi and libc++ built on this C library (threads, exceptions, RTTI, locale turned on); then the C library's aarch64 part | medium to large | waits on step 0's clang, which is building on the bench machine. Done meanwhile: compiler-rt's builtins build from the tree with no line of theirs changed (exec-rmbp-llvmlibc afbc41acad); the commands for the bench machine are being written (cloud) |
| d | a C++ hello | small | PLANNED |
| e | one small LLVM tool native (llvm-nm) | medium | PLANNED |
| f | lld native | medium | PLANNED |
| g | rustc without procedural macros; compiles our programs that use none | large | PLANNED |
| g2 | procedural macros: a small loader is enough, and it is the Rust project's own design (a proc macro always carries its own std, exports one symbol, needs nothing back from rustc: DESIGN.md, exec-rmbp-dynload 73cc48a543). No full dynamic linker. One shared core for this loader and the kernel's (`libs/sys/dynobj_core`); THEN the kernel compiled and booted | medium | WRITTEN, ON REMOTE exec-rmbp-dynload 933a63e993: core, loader, the loading crate's UnaOS part (28 lines of theirs). On the cloud builder's stand-in kernel (NOT UnaOS) a macro built for UnaOS loads and expands, 21 of 21 checks; rustc itself has not loaded one. NOT WRITTEN: unwinding (a macro that panics ends the compiler), cleanup of a loaded object's thread data, aarch64 |
| u | unwinding for the target (panic=unwind in std for UnaOS; rustc relies on catching panics): the Rust project's own vendored `unwinding` crate, as their tree wires it for Xous; ONE provider of the unwind names in rustc-with-LLVM, so LLVM's libunwind is NOT linked there | medium | design ON REMOTE exec-rmbp-unwind d6b5811ada; WRITTEN, ON REMOTE b45fcde580: 12 of 12 on the stand-in kernel (never on UnaOS); a panicking procedural macro comes back as an error. NOT DONE: backtraces, aarch64 |
| arm | aarch64-unknown-unaos: std's UnaOS layer, the built-in target and the loader for aarch64 (none of the new code builds there yet; the aarch64 kernel is the first the native compiler is to compile) | medium | WRITTEN, ON REMOTE exec-rmbp-arm64 7a51cb6ca6: std's aarch64 part, both target files, the built-in rustc target and the loader's part; the three test programs LINK (fixed address and static PIE) and pass our link gate. NOTHING aarch64 has run. Depends on the kernel flushing the instruction cache in calls 97 and 98 (ordered, not written) |
| h | cargo | large | PLANNED |

Gap, bench planner's count: 9 functions LLVM always calls are missing or off
(sinh, cosh, tanh, erf, getpwnam_r, getpwuid_r, umask, usleep, realpath); 75
more exist only as Linux code and need UnaOS versions; the five dl* are stubs.

Kernel needs this adds beyond section 1: programs far above 64 MiB (the Linux
libLLVM is 208 MB, the rustc library 165 MB); a first stack above 1 MiB;
reserving address space without memory and giving pages back; a thread's own
id; later, making loaded code executable, and file locks.

Measured by the cloud's planner in the source (exec-rmbp-rustcplan c918f9784d,
APPENDIX-B-c-libraries.md; counted from listings, nothing built):
- LLVM's system layer calls 107 C functions: llvm-libc has real bodies for 92; 5 are empty (dlopen, dlsym, dlclose, dlerror, dladdr); 10 are missing (backtrace, futimens, getpwnam_r, getpwuid_r, getrusage, mallinfo, pthread_setschedparam, syscall, umask, usleep). 56 of the 107 reach the kernel and get a UnaOS body.
- libc++ on this C library ships with threads, locale, wide characters and files turned OFF. LLVM needs threads and locale: turning them on is our work (locale 31 of 47 names present).
- rustc refuses an LLVM built without threads, and starts threads through Rust's std: std and llvm-libc must share ONE thread-pointer layout (call 90, one start code for TLS).
- The full gap list (each name, who needs it, its UnaOS call) is WRITING (cloud).

DECIDED 2026-12-31 (bench seat, on the cloud's reasoning): ONE std, on UnaOS's
own calls, as today. Not a second std on the C library. In a program holding
both (rustc), threads are kernel threads, per-thread data is the standard ELF
layout set up once by the start code, memory comes from map, each allocator
frees only its own. The linker chooses the start code, as Motor OS does in the
Rust tree: std's start is weak; with llvm-libc linked in, its start sets up
the C side and calls main. Three weak hooks, no new names: _start,
__cxa_thread_finalize, exit. llvm-libc must make its per-thread record on
first use for threads it did not create: that is the risk. The
trial (row t) says it holds, on the stand-in kernel; the fallback is not
needed by that evidence. Our boot of it is still owed.

Procedural macros in our kernel build (cloud, cargo metadata, 68 packages):
four: const_fn, ptr_meta_derive, rustversion, uefi-macros. So the kernel cannot
be compiled by a compiler without procedural macros as it stands. Which of the
four the kernel's own crates pull: const_fn and rustversion come through the
outside crate x86_64 (kernel); uefi-macros and ptr_meta_derive through the
outside crate uefi (bootloader). None of our own crates uses one directly.
DECIDED (bench seat): they are NOT cut out or replaced; the native compiler
loads procedural macros (step g2), which cargo needs anyway. So the kernel is
compiled natively after g2, not after g. EXCEPT: the aarch64 kernel needs no
procedural macro (cloud, measured), so it can be the first kernel the native
compiler compiles, before the loader exists.

THE MACHINE CHECK of the call texts (cloud, exec-rmbp-native 35ac350b74):
`unaos/std/abi-check.sh <una-abi lib.rs>` compares number, argument count,
struct sizes, field offsets and constants between the kernel's una-abi, std's
copy and the C library's header, from the compiled code. First run against our
four kernel branches: 0 differences. It caught every planted fault. una-abi
gets a declared table of calls with argument NAMES so a swapped pair is caught
too: WRITING (bench, exec-waitpid). Against our merged exec-waitpid
3513589503: 201 facts the same, 0 different, 14 not there yet.

ROW (responsiveness, x86_64; from reading, nothing measured): a program's disk
call on a USB volume holds its processor core with interrupts off for the
length of one USB transfer, because the USB driver polls for the end of its
own transfer. SMALL STEP (files builder, after the compiler-road calls):
interrupts on during that polling, for both volumes, with the longest masked
span measured before and after. FULL CURE: the transfer's end comes by
interrupt and wakes the sleeping task; that is in the USB controller driver,
a guarded file, so it needs the owner's leave when its turn comes.

THE DISK IS ENCIPHERED (exec-diskcipher 202ad1fb1, 2026-12-31; QEMU only, no metal): every new volume AES-256-XTS from its first write; the first administrator's password (Argon2id) and 24 recovery words lock the key slot. Red first on the old tree (known contents readable, a zeroed slot opened), then PASS on x86 and aarch64; a whole install beside another system passed and the installed image read from outside held none of the contents. OPEN: a machine without AES instructions (a real Pi 4) uses slow software AES: being measured before a second cipher is chosen; aarch64 boot from an enciphered disk; metal. Limits written in docs/SECURITY.md (start partition readable, XTS does not detect changes, never-written space keeps old content).

BUILD 3 (LLVM as UnaOS programs, x86_64), 2026-12-31: every file compiled, all 127 libraries made, with three cmake settings and no source edit. The linker (lld for UnaOS) does not link yet: the C library lacks the double sinh, cosh, tanh, erf (cloud's to add). A probe shows nothing else is missing. aarch64 not built. BUILD 4 (rustc hosted on UnaOS) begun from 5bad6b29f2.

SAME BYTES, 2026-12-31: a rustc built from our tree (Linux, with LLVM, commit 2613d2a414) builds BOTH kernels equal to the released compiler's in every section that is loaded into memory; only the tool-name note and the symbol names' LLVM endings differ. Its 41 metadata files for the aarch64 kernel equal those written by the rustc hosted on the cloud's stand-in: 41 of 41.

DECIDED (seat, 2026-12-31): THE TEMPORARY FOLDER. Today /var/tmp is shared by name, never emptied, and no program is told where it is. It becomes one folder per person (and one for nobody signed in), private to its owner, emptied at every boot, and a program asks the kernel for its path (a new START info word). Files builder, after calls 140 and 142.
WRITTEN 2026-12-31: exec-nativefiles 60bbd6859: the six folder-relative calls, rename-new and the temporary folder (/var/tmp/<name>.<uid>, START info word 4). Booted in part on x86; one wrong error answer cured, that cure and call 145 and the reboot leg not booted yet. Not in the merged tree.

ROW (same bytes, 2026-12-31): the aarch64 kernel built from its command list on Linux: with the released compiler = cargo's bytes exactly; with OUR compiler (build 1) the kernel differs in about 100 bytes of code and every name's crate letters. So the yardstick is our own Linux compiler, which the one on UnaOS must match exactly. Cause of the code difference not traced.

ROW (speed, aarch64): the kernel leaves `dc zva` off for programs, so the C
library's memset takes its plain loop for large blocks. Safe; slower. Turning
it on needs device memory mapped for programs in a way that tolerates it.

ROW (2026-12-31): 26 long double maths functions (acosl ... tgammal) and erfcf,
lgammaf, tgammaf are NOT WRITTEN in LLVM's C library upstream. A C++ program
that uses one fails at the link, loudly; no stand-in on the double version
will be written (it would lose precision silently). If clang or lld itself
calls one, that function is written properly and offered upstream.

## 6. Open points between plans

- AGREED: the handle table is `kernel/src/handle.rs` (`trait Object`: kind, read, write, as_file; `start`, `install`, `get`); the spawn record is `kernel/src/startinfo.rs` `StartInfo { env, cwd, exe }`, written by 83, read by 117. Not committed yet.
- A writer can wait inside the handle trait's write. FOUND by the pipes builder in the draft: a program killed while waiting would keep its pipe end open for ever (the scheduler drops a killed task where it stands). Cure ordered in handle.rs before it is committed: the object in use is recorded in the program's row, not on the stack.
- Futex table must never answer "full" to a waiter (threads builder to say how).
- aarch64 kernel-stack pool (76 program slots) limits thread count (threads builder).
- AGREED: thread pointer and static TLS laid out as the standard x86_64 ELF TLS ABI (variant II); the std builder writes the layout in five lines for the llvm-libc port. aarch64 layout (variant I) not yet stated.
- DECIDED: one relocation core, the cloud's `dynobj_core` (exec-rmbp-dynload 56a5b3c721; host tests over 24,000 damaged files, no panic; not yet compiled in a kernel build). The kernel loader moves onto it: PLANNED (bench, exec-nativeload).
- The word at fs:8 (used by a loaded object's thread variables) must be left alone by both std's and llvm-libc's start code.
- The native volume cannot keep a file time of exactly 0 (1970-01-01): its format uses 0 for "not kept". Call 119 refuses that time. A format limit; row, no cure in this work.
