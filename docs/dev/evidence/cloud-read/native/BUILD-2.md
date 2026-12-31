# BUILD-2: std's platform part, written against the kernel's new calls

Rust's std for UnaOS is written in full but for links and permissions (sockets: `NET-1.md`): threads, thread-local data, locks,
children with pipes and environment, files and folders on handles, memory by mapping, unwinding. **Little of the new part
has run on UnaOS** (next section). It ran on `tk2.py`, a Linux program in my scratch folder that answers UnaOS's calls as una-abi describes
them. It shows that std agrees with that text, and nothing about the kernel.

## Runs on UnaOS itself, all by the kernel seat, x86_64

| What | Kernel | Last line | A pass? |
| --- | --- | --- | --- |
| BUILD-1's std-check, one boot in QEMU | before the new calls | 20 passed, 10 lacking, as predicted | yes |
| std-check of 26b590e230, on UnaOS's own volume on USB | `exec-nativefiles` d4cd1a4b1 | 21 passed, 26 lacking (26 expected), 1 failed | **no** |
| the same std-check, started by a road that names its file; one boot in QEMU | `exec-nativefiles` 5ecff04ba (files, no threads yet) | 22 passed, 26 lacking (26 expected), 0 failed | **yes** |
| parts of std 887a9e940d | the threads branch, fe2a16e426 | the kernel seat says: all thread, sync and alloc parts pass | those parts |

In the second, `env: current_exe` is NotFound: the kernel shell's `bg` starts a program without its own path, so call 117 has none to
tell. In the third, started by a road that names the file, it passes. `fs: read_dir` with its 300 names passes
there since a cure in the kernel.

## At the other seat

    unaos/std/abi-check.sh <the kernel tree's una-abi lib.rs>     # before every boot of a std program
    UNA_ABI=<the same file> unaos/std/lay.sh <out-dir>            # then build with the lines it prints

Build in `unaos/crates/user-std-child`, `user-std-check` and `user-std-unwind`; put the three files in `/apps/`. Start:

    /apps/std-check.ELF /apps/std-child.ELF <what the kernel has>

The last word is `all`, `none`, or the first numbers of the pieces it has: `82,91,95`. No rebuild for another kernel. Good is:
no FAIL line, `std-check: AS EXPECTED` at the end, exit code 0. `std-unwind.ELF` needs no words: `std-unwind: ALL PASS`, 14 checks. On a
kernel without 98 (map a file) give it the word `without-98`: a backtrace has no names there.

| Kernel has (always 90) | passed | lacking |
| --- | --- | --- |
| nothing more; also with 91 | 5 | 61 |
| 91, 92, 94, 95 (threads, waiting, numbers, memory) | 13 | 53 |
| 91, 92, 94, 95, 100, 106, 107, 109, 110, 111, 113, 114, 115, with or without 82 | 25 | 41 |
| those with 82, and 83 (start) | 30 | 36 |
| and 84 (pipe) | 36 | 30 |
| and 89 (wait for several) | 38 | 28 |
| and 117 (what it was started with) | 41 | 25 |
| and 83+ (83 with a request of 104 bytes) | 42 | 24 |
| and 85, 86 (be asked to stop, ask a child to) | 43 | 23 |
| and 118 (locks) | 45 | 21 |
| and 119 (a file's times) | 46 | 20 |
| and 120 (not wait) | 47 | 19 |
| and 121 (sockets) | 52 | 14 |
| and 130 (their options) | 54 | 12 |
| and 131 (groups) | 55 | 11 |
| and 132 (names) | 56 | 10 |
| and 87 (rename without replacing) | 57 | 9 |
| and 88 (the console's size) | 58 | 8 |
| and 99 (the machine's name) | 59 | 7 |
| and 104+ (104 and 105 tell the owner) | 60 | 6 |
| and 140, 141, 142, 143, 144 (from a folder's handle), one more each | 61 to 65 | 5 to 1 |
| and 145 (a volume): all | 66 | 0 |

All but one piece, passed/lacking: 82 55/11, 83 48/18, 84 52/14, 89 62/4, 91 60/6, 95 59/7, 100 22/44, 109 61/5, 110 64/2, 111 61/5, 113 63/3,
114 62/4, 115 64/2, 117 63/3, 118 64/2, 120 64/2, 121 58/8, 130 64/2; every other one 65/1. All of it was run, 0 failed. Older
programs have fewer checks: their counts are in this file at their commit.

With nobody signed in there is no home, and `fs: whose a file is` says NOT RUN and why: 65 passed, AS EXPECTED. That is neither
good nor bad, whether the list names `104+` or not.

91 stands for 91 and 93; 95 for 95 to 97; 100 for 100 to 105 and 108; 111 for 111 and 112; 115 for 115 and 116; 121 for 121 to 129. A FAT volume tells
no owner: leave out `104+` if the home is on one. Without 90 no std program starts. The word must name everything the kernel has: a check that passes against the list is NEWS, and the exit
code is not 0.

## What std does with the calls

| Part | Now | Limits |
| --- | --- | --- |
| alloc | std's own dlmalloc over 95 and 96, as its Linux port sits on `mmap`; Xous and SGX in std also put it over their own pages | takes 64 KiB steps, reserves nothing, gives free memory back |
| threads | 91, 93, 23. One mapping holds a guard page, the stack, the thread-local data; the kernel unmaps it at the thread's end | a stack (2 MiB unless asked otherwise) is charged whole at the start |
| `Mutex`, `Condvar`, `RwLock`, `Once`, `park` | std's futex versions, on 92 and 26 | without 92 a wait sleeps and looks again |
| fs | 87, 100 to 116, 118, 119, 140 to 145. `remove_dir_all` goes by the folders' handles, so nobody can turn it aside; without 140 to 144 it goes by paths | links, read-only: Unsupported |
| `hostname`, terminal size, volume, owner | 99, 88, 145, 104 | the last three in `std::os::unaos` |
| `is_aarch64_feature_detected!` | 94, questions 4 and 5 | never run |
| `CommandExt::handle`, `ChildExt::stop`, `HandleExt::set_nonblocking` | 83 with 104 bytes; 86; 120 | on UnaOS only, in `std::os::unaos` |
| process | 83, 84, 89, 82, 72. A bare name is looked for in `PATH`, also with `.ELF` | words and variables together over 2 MiB: `ArgumentListTooLong` |
| `ExitStatus` | for a fault it says only that there was one: the kernel's number is not read, since 0 means several things | |
| args, env, `current_exe` | 117; without it, args from the old page | |
| `std::os::unaos::io` | `RawHandle`, `OwnedHandle`, `BorrowedHandle` and the four traits, for files, pipe ends, a child's streams, the standard streams, `Stdio` | |
| `is_terminal` | the kernel's word on the handle | |
| backtraces | 98, 117 and the unwinder, next section | |
| `unaos-abi` alone | 85 stop handle | std does not use it; the `ctrlc` part does |

## Unwinding

BUILD-1 said unsupported. It is **supported**, by another builder (`../unwind/UNWIND-1.md`), merged here: panics unwind by the
crate `unwinding`, as on Xous, with a finder of ours that reads the program's own headers. `panic = "abort"` still works. Its five
rows are in the table of their lines below. 14 of 14 on the test kernel in this tree.

**Backtraces** work, by std's own crate `backtrace` and its feature of that name: `RUST_BACKTRACE`, and `std::backtrace`. The frames
come from the unwinder; names and lines from the program's own file, which it opens by its name (117) and maps (98). A panic in a
thread and in main shows function, file and line on the test kernel. What it needs and does not do:

- Build std with the feature `backtrace`, as cargo does unless told otherwise; `strip = "none"`, and `debug = "line-tables-only"` or
  more for the lines. `std-unwind` has all three and is 2.4 MB.
- Without names (stripped, no 98, no file) `RUST_BACKTRACE=full` shows addresses, and `=1` no frames: std leaves out what has no name.
- It compares the file's ELF header with the one in memory first, so another file under that name is not used. That does not find
  every rebuilt program: one with the same header would give wrong names.
- std inside a loaded object finds no names there: the loader has no call that lists its objects. Not run.

## The end of a thread, and loaded objects: two things that go together

std has the lines of `unaos/dynload/std-thread-end.patch` (`exec-rmbp-dynload` 847dd259ef) since df93bbb2c7: destructors of thread-local
data in loaded objects run when a thread ends. **Take this std only together with that `unaos-dl`**: std calls through the first word of the
loader's block, and an older `unaos-dl` has something else there: the program crashes when a thread ends. A program that loads
nothing does not notice. The patch file itself is no longer to be applied. The two were not run together here; the loader's builder did, on
his copy of std.

## What rustc and cargo need of it

- rustc's incremental: `rustc_data_structures::flock` calls std's `File::try_lock` and `try_lock_shared` on every system, so it needs no
  arm for UnaOS, only a kernel with 118. It unlocks by closing.
- cargo's lock also goes through std; its test for "unsupported" has arms for Unix and Windows only and needs a third.
- jobserver: `CommandExt::handle` for the two ends of the pipe, `HandleExt::set_nonblocking` on a duplicate for reading.
None of the three was run.

## Thread-local data, for the C library's porter (x86_64)

1. ELF variant II: the data ends at the thread pointer `tp`; it starts at `tp - (memsz + ((-vaddr - memsz) & (align - 1)))`, `tp` is aligned to `p_align`.
2. The word at `tp` is `tp` itself. The word at `tp + 8` is zero at the start and **must stay the loader's**: `__tls_get_addr` uses it.
3. 64 bytes from `tp` on are reserved and zero but for the first word; `tp + 0x28` is where compiled C may look for a stack guard.
4. The first thread's block comes from the allocator and is never freed. Another thread's lies above its stack, in the same mapping.
5. `tp` is set by call 90 (op 1) for the first thread, and by `ThreadStart.tp` for the others, before their first instruction.

**One std for programs with C in them.** Three weak symbols let a C library in: std's `_start` gives way to its own; at a thread's
end std calls `__cxa_thread_finalize` if there is one; `process::exit` calls C's `exit` if there is one. std's `main` is weak too, because a
shared object has std's start code and no `main`. Not tried with llvm-libc.

## The two tables of calls, compared by machine

`abi-check.sh` compiles una-abi and unaos-abi, lets each print its constants, layouts and calls, and compares: every value, every
field's place and size, every call's arguments with their names in order. It fails on any difference and counts, never passes, what
the kernel does not have yet. std cannot pass a call another number of arguments than its table says: it does not compile.
Planted faults (a short record, fields swapped, an argument less, arguments swapped, a flag, an errno, a name) are each named.

Why it exists: by hand, three calls differed from the kernel's (91 record of 48 bytes for 56; 104 and 105 without a length; 109 with 0,
**which would have replaced handle 0**). The C library's builder found them, not I.

Now, against `exec-nativenet` cd3a1cd643: **231 the same, 0 different, 104 not there yet**. aarch64: 239 compared, none different.
Until una-abi has `CALLS`,
arguments are counted by its comments, without their order.

## Static PIE

`unaos/static-pie/x86_64-unknown-unaos.json` is ready. To switch: `git mv` it over `unaos/x86_64-unknown-unaos.json`. Differences: the two
`position-independent-executables` lines are true, `--image-base` is gone. In the compiler's built-in target, in the same commit:
`position_independent_executables` and `static_position_independent_executables` true in `base/unaos.rs`, and the image base out of
`targets/x86_64_unknown_unaos.rs`. std-check built so gives the same 41/1 on the test kernel. It has 524
relocations, all `R_X86_64_RELATIVE`. Its loader is not written by me.

## Std's own tests

`library/std/tests`, 471 tests on the test kernel, each in a program of its own: **run once, 419 pass, 17 fail, 35 ignored by Rust itself**. (With
BUILD-1's std it was 295 pass.) Then only the 17 again, after unwinding came and with the cures below: 14 pass, 3 fail. The 419 were not
run again after the merges.

| The 17 | |
| --- | --- |
| 12 need unwinding | pass since it is merged |
| `issue_15149`, a program found in `PATH` | pass. std did not look for the name with `.ELF`; it does now. The test kernel had set no `PATH` |
| `test_rwlock_max_readers` | pass. Their list of systems lacked ours: one line in std.patch |
| `test_push`, `test_set_file_name` | **fail**: the tests take every system that is not Unix for Windows, with `\` |
| `instant_monotonic_concurrent` | **not finished**: 40 million calls are too slow under a tracer |

std's unit tests inside `src/` were not run but for those of `net` (`NET-1.md`). `x.py`, tidy and clippy were
not run. The lints that `x.py` turns on for std were, by a wrapper around rustc, for both processors: nothing of ours. What is left (core 24,
alloc 552, std 5) says `unexpected cfg`, about the Rust project's own lines, because `x.py` names those cfgs and the wrapper does not.

## Not shown

- Anything new on UnaOS itself, and anything on aarch64: std was split per processor by its builder and only the x86_64 side was run.
- llvm-libc and std in one program; rustc or cargo on this std.
- `std::os::unaos::io` is marked stable so that ordinary crates can use it. The Rust project would probably ask for an unstable feature
  first, as Motor's module has. Open.
- std's own tests of `Dir` and of the calls 87, 88, 99, 140 to 145 on UnaOS. The aarch64 programs are built, never run.

## The Rust project's lines that we change

Line numbers are in the changed file. All of it is in `std.patch`, written by `mkpatch.sh`: 48 files, +175 -13.

| File in `library/` | Lines | Change | Why |
| --- | --- | --- | --- |
| `Cargo.lock` | 352, 368, 391-397 | +9 -0 | std gains the crate unaos-abi |
| `backtrace/src/backtrace/libunwind.rs` | 192, 202 | +2 -2 | two types that the crate libc does not have here |
| `backtrace/src/backtrace/mod.rs` | 184 | +1 -0 | frames come from the unwinder, as on Unix |
| `backtrace/src/symbolize/gimli/elf.rs` | 6-8 | +3 -0 | `OsStrExt` from `os::unaos` |
| `backtrace/src/symbolize/gimli.rs` | 50-52, 253-255 | +6 -0 | the arms that take our two files |
| `backtrace/src/symbolize/mod.rs` | 441 | +1 -1 | names and lines are read by the crate itself, as on Unix |
| `compiler-builtins/compiler-builtins/build.rs` | 40 | +1 -0 | memcpy and its family come from compiler-builtins, as on every target with no C library |
| `panic_unwind/src/lib.rs` | 39 | +1 -0 | the ordinary implementation |
| `std/Cargo.toml` | 65, 76-78 | +4 -1 | dlmalloc and unaos-abi as dependencies on this target |
| `std/build.rs` | 61 | +1 -0 | names the target as one std supports |
| `std/src/env.rs` | 1162 | +1 -0 | the documented list of `env::consts::OS` values |
| `std/src/net/tcp/tests.rs` | 700-704, 713-719 | +12 -2 | the field's name in the debug tests is `handle`; the tests compile without file descriptors |
| `std/src/net/udp/tests.rs` | 178-184 | +7 -1 | the field's name in the debug tests is `handle`; the tests compile without file descriptors |
| `std/src/os/mod.rs` | 142-143 | +2 -0 | `std::os::unaos` |
| `std/src/sys/alloc/mod.rs` | 95-98 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/args/mod.rs` | 10, 44-47 | +5 -0 | the arm that takes our `unaos` file |
| `std/src/sys/env/mod.rs` | 9, 43-46 | +5 -0 | the arm that takes our `unaos` file |
| `std/src/sys/env_consts.rs` | 337-347 | +11 -0 | `env::consts` for the target |
| `std/src/sys/exit.rs` | 135 | +1 -0 | `process::exit` |
| `std/src/sys/fs/mod.rs` | 46-49 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/io/error/mod.rs` | 30-33 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/io/mod.rs` | 23-26 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/net/connection/mod.rs` | 32-35 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/net/hostname/mod.rs` | 11-14 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/pal/mod.rs` | 31-34 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/path/unix.rs` | 61-67 | +7 -1 | a path is absolute when it starts with `/` |
| `std/src/sys/paths/mod.rs` | 41-44 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/personality/mod.rs` | 32 | +1 -0 | the ordinary personality function |
| `std/src/sys/pipe/mod.rs` | 12-15 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/process/mod.rs` | 14-17, 56-57, 95-96 | +8 -2 | the arm that takes our `unaos` file |
| `std/src/sys/random/mod.rs` | 84-87 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/stdio/mod.rs` | 36-39 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/sync/condvar/mod.rs` | 10 | +1 -0 | std's futex version |
| `std/src/sys/sync/futex/mod.rs` | 35-38 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/sync/mutex/mod.rs` | 9 | +1 -0 | std's futex version |
| `std/src/sys/sync/once/mod.rs` | 18 | +1 -0 | std's futex version |
| `std/src/sys/sync/rwlock/mod.rs` | 13 | +1 -0 | std's futex version |
| `std/src/sys/sync/thread_parking/mod.rs` | 12 | +1 -0 | std's futex version |
| `std/src/sys/thread/mod.rs` | 121-130 | +10 -0 | our `unaos` file, and which common parts it goes with |
| `std/src/sys/thread_local/mod.rs` | 142-145 | +4 -0 | destructors run from std's own list |
| `std/src/sys/time/mod.rs` | 21-24 | +4 -0 | the arm that takes our `unaos` file |
| `std/tests/sync/rwlock.rs` | 921 | +1 -0 | their list of systems with the futex version |
| `std_detect/Cargo.toml` | 25-27 | +3 -0 | unaos-abi as a dependency on this target |
| `std_detect/src/detect/mod.rs` | 80-83 | +4 -0 | the arm that takes our `unaos` file |
| `std_detect/src/detect/os/linux/aarch64.rs` | 408 | +1 -1 | its tests read Linux's own files, so not here |
| `unwind/Cargo.toml` | 22-24 | +3 -0 | the crate `unwinding` |
| `unwind/src/lib.rs` | 33 | +1 -0 | the target has an unwinder |
| `unwind/src/libunwind.rs` | 5-6 | +2 -2 | the finder's types, as for Xous |

Our own files: 5,365 lines of Rust under `unaos/std/library`. Licence and list: `unaos/std/COPYRIGHT`.
