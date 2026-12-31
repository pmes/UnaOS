# BUILD-1: a real Rust std for UnaOS, and the first programs on it

Two ordinary Rust programs with `fn main()`, `println!`, `std::fs` and `std::process` build for a target with
`os = "unaos"`, offline, from the Rust project's own std plus our files. **They have not run on UnaOS**: this machine
has no QEMU. They ran here on a test kernel of mine (below), which is not UnaOS.

## What to do at the other seat

    unaos/std/lay.sh <out-dir>              # outside the repo; UNA_ABI=<file> to compare with another tree's una-abi
    export RUSTC=<out-dir>/toolchain/bin/rustc CARGO_TARGET_DIR=<a folder outside the repo>
    export RUSTFLAGS=...                      # copy the line lay.sh prints: it keeps the build folder out of the programs
    cd unaos/crates/user-std-child && <out-dir>/toolchain/bin/cargo build --release --offline
    cd unaos/crates/user-std-check && <out-dir>/toolchain/bin/cargo build --release --offline

Put both files from `$CARGO_TARGET_DIR/x86_64-unknown-unaos/release/` in `/apps/` on the system volume, set the clock,
log in, and start it one of these two ways:

- in the Midden window: `std-check`
- in the kernel shell: `bg /apps/std-check.ELF`

**Not** `run /apps/std-check.ELF`, and not the bare name in the kernel shell: both stop a program after 5 seconds, and
what is printed by then looks like a run that broke off.

Expected last line (30 checks; predicted from my test kernel, never seen on UnaOS):

| Start | kernel without SYS_WAIT_PID | kernel with it |
| --- | --- | --- |
| Midden (its output is a pipe) | 16 passed, 14 lacking, 0 failed | 19 passed, 11 lacking, 0 failed |
| `bg` in the kernel shell | 16 passed, 14 lacking, 0 failed | 20 passed, 10 lacking, 0 failed |

A home on FAT turns two more from passed to lacking (`create_new`, `rename`). `LACKS` is a check on the
program's own list of what UnaOS is known to lack, refused with exactly the error named there. `FAIL` is anything else, any
other "unsupported" too. The last lines are `16 passed, 14 lacking (14 expected), 0 failed` and `AS EXPECTED`; only then is
the exit code 0.

**The one line to change when SYS_WAIT_PID lands:** `const KERNEL_WAITS: bool = false` in
`unaos/crates/user-std-check/src/main.rs`. Until it is `true`, the program on such a kernel says NOT AS EXPECTED, exit code
5 with `bg` and 4 in Midden: the checks "known to lack" that now pass, and one that lacks with another error. The table's right column is with it
`true`. For any later kernel piece, its line in `KNOWN` goes.

The program itself says so when nobody is logged in, when the child is missing or refused, when the home is not on
UnaFS, and that a panic at the last check means the clock was never set.

## What changed after REVIEW-1

The rule: what std promises and the kernel cannot do is an error, never an Ok that is not true. One commit each.

| Review item | Now | Commit |
| --- | --- | --- |
| 1. piped stderr always empty | piping stdout or stderr alone, and so plain `Command::output`, is Unsupported. A program that wants both as one says so: `stderr_to_stdout()` in the new `std::os::unaos::process::CommandExt` | `93790f9683` |
| 2. inherit does not inherit | stdin: always Unsupported, and that is the default of `spawn` and `status`, so they need `Stdio::null()` or `piped()`. Output: allowed when this program's own output is the console, where the child's goes too; Unsupported when it is a pipe | `a24f4cf8b5` |
| 3. cut character lost | `flush` is an error while one is held; on stderr the write itself is | `b894c7b4f3` |
| 4. line break in a name | refused by every call that takes a path. In a listing, an empty or repeated name is an error; **another program's `a\nb` still shows as `a` and `b`**, which std cannot tell | `8948d3dc77` |
| 5. listing over 32 KiB | read until two whole readings in a row agree, at most 8 times, else `ResourceBusy`. **A folder that changes and changes back between the same calls of two readings is not seen** | `9a98c52aa1` |
| 6. no login | "nobody is logged in ...", and not `NotFound`. Programs that use whole paths can start children | `230dcb55ed` |
| 7. creating a file | `File::create` and `fs::write` are the one TRUNC call. The random name and rename stay for `create_new`, and for `create` without `truncate` on a missing file: TRUNC would empty a file another program made in that moment. On FAT these two are Unsupported | `466a4dfe32` |
| 8. end of a child's input given up | kept as owed and tried again whenever the child is read or waited for | `85b7e8e2fa` |
| exit value cut to 32 bits | kept whole; `code()` is `None` for one that is no i32, and only 0 is success | `e5b5178455` |
| build folder in the bytes | `--remap-path-prefix` to `/rustc/<commit>`. Built from two checkouts in differently named folders, both programs are identical byte for byte | `de1678d0e8` |
| two NotFound checks could pass for a wrong reason | whole paths, after showing that the same step works with a file that is there | `369f6a34f5` |
| 8 again (REVIEW-2, B) | see below | `9da1fc5512` |
| LACKS could hide a broken layer (REVIEW-2, C) | see below | `7c69a16623`, `93ed09a22d` |
| 9, 10, 11 | cannot be cured in std; on the platform page and in the kernel's list below | `669fb3648d` |

### After REVIEW-2

**B, a child left waiting for its input's end.** What the kernel does at `cad484287` when the parent ends: nothing for the
child. The only thing that ends a child's input is a zero-length `SYS_PIPE_WRITE`, which only the living launcher may
make (`arch/x86_64/syscall.rs:31320` on: `pipe_parent_of`, `sys_pipe_write`) and which is refused with EAGAIN while the
child's 32 places are full or it holds the keyboard. The parent's teardown (`clear_handle_row`, 15105) only makes its pipe
unowned, and the entry is thrown away at somebody's next launch (`pipe.rs`, `reserve`). So I did not put the 10 seconds
back, as the review proposes: after them the child would still be left. Instead std keeps a list of the inputs it still has
to end, tries again whenever the program reads, writes, sleeps, waits or starts a child, and **a program does not end
before each such child has been told or has ended**. That covers the end of `main`, `process::exit` with the pipe still in
hand, and a panic. The price: a parent of a child that never reads its input stays until that child ends. It does not
cover a parent that the kernel kills or that faults; only the kernel can (item 5 below).

**C, LACKS.** As above. Whether the output is a pipe and whether the home's volume can rename, std-check asks the kernel
itself, not std. With the pipe-write call broken it now says 11 passed, 11 lacking (14 expected), 8 failed.

**A, inherited output that goes missing.** Real, and std cannot detect it: until the pipe has its name the kernel answers
exactly as if there were none, every other pipe call looks it up by the same name, `SYS_GETINFO` has only the pid and the
clock, and the time is that of a disk read (`syscall.rs:31008`, `appres::sight` before `pipe_named`). Waiting a fixed time
first would be a guess and not a proof, so std does not. It is in the list of wrong Oks and is item 2 below.

**D** is a sentence on the platform page: every child std starts has a pipe, so it cannot give its own output to a child.

### The bare name

**Where I differ.** The review says to start it by its bare name in the shell. In the kernel shell a bare name runs the
same body as `run`, with the same 5 seconds, unless the program carries the windowed note, which ours does not
(`shell.rs:7570`, limit at 6801, the note at 9183). Hence the two ways above. REVIEW-2 agrees.

**Not reported even now:** what a program wrote and never flushed, if it cannot be written when the program ends. Rust
ignores that on every system.

## What is built, and where

| Path | What |
| --- | --- |
| `unaos/std/library/std/src/sys/` | our files of std: `<part>/unaos.rs` and `pal/unaos/` (14 files), and `std/src/os/unaos/` (2) |
| `unaos/std/library/unaos-abi/` | the numbers and layouts std uses |
| `unaos/std/std.patch` | the lines of the Rust project's own files we change; written by `mkpatch.sh`, not by hand |
| `unaos/std/lay.sh`, `mkpatch.sh`, `abi-check.sh` | make the tree and a toolchain that has it; write the patch again; compare unaos-abi with una-abi |
| `unaos/std/doc/x86_64-unknown-unaos.md` | the platform-support page |
| `unaos/x86_64-unknown-unaos.json` | the target |
| `unaos/crates/user-std-check`, `user-std-child` | the two programs |

Built with rustc 1.101.0-nightly (76456a688 2026-10-25). std-check.ELF is 126,040 bytes, std-child.ELF 44,576.

## How it was checked

| Check | Result |
| --- | --- |
| Offline build of std and both programs | passes. Nothing is missing: every outside crate is in rust-src's `library/vendor`. cargo does not look there by itself, so `lay.sh` points it there |
| `scripts/elf-entry-check.sh` | PASS for both |
| the kernel's own load planner (`libs/sys/elf_core`, run here as a host program) | accepts both: 4 segments, 1 MiB stack, guard page |
| `abi-check.sh` | 83 comparisons with una-abi hold; 92 with the una-abi of `exec-waitpid`, which has the wait names. Given a wrong number, it fails |
| std-check on the test kernel | the counts above, for all four cases and FAT |
| the same with nobody logged in; no clock; child missing; pipes that lose bytes; a child that holds the keyboard | 8 FAILs that say nobody is logged in; the panic it announced, after 29 checks; 10 FAILs that name the child; 6 FAILs that say output was lost; as normal |
| a second program, in scratch: exit values up to 64 bits, a listing of 3,000 names, one that keeps changing, a name with a line break, a grandchild | each as in the table above |
| std-check with the pipe-write call broken; with all path calls broken | 8 FAILs; 6 FAILs; NOT AS EXPECTED both times |
| std-check with `KERNEL_WAITS` set wrong, both ways | NOT AS EXPECTED, exit code 5 (4 when piped, on a kernel that waits) |
| a parent that fills its child's input, then returns, exits, panics, sleeps, or keeps the pipe | the child reads all of it and its end, every time. If the parent faults, the child is left waiting |
| std's own `library/std/tests` on the test kernel | 295 pass, 141 fail, 35 marked ignored by std, as before |
| `std.patch` made again from the laid tree | the same bytes |
| Boot of UnaOS | NOT RUN: no QEMU here |

**The test kernel** is a script in my scratch folder, not in the repo. It runs the real program file on Linux with every
system call stopped, and answers UnaOS's numbers as una-abi's comments describe them. It shows that std's side is
consistent with that text. It cannot show that the kernel matches the text, or anything about loading, the console or
disks.

## std, part by part

"Ran" means on the test kernel. Nothing here has been seen on UnaOS.

| Part | State | Limits |
| --- | --- | --- |
| alloc | RAN | std's own dlmalloc over SYS_SBRK |
| args | RAN | |
| env | RAN | starts empty, stays inside the program |
| stdout, stderr | RAN | UTF-8 only, else an error; one stream |
| stdin | RAN for a child's piped input; BUILDS for the keyboard | no echo or line editing. Enter sends `\n` (`drivers/xhci/mod.rs:98`, from the review). Ctrl with a digit and Page Up arrive as bytes `read_line` refuses |
| fs: open, read, write, seek, append, create_new, set_len to 0 or longer, metadata, read_dir, rename, remove_file, exists | RAN | below |
| time | RAN | `Instant` 1 ms, `SystemTime` 1 s; panics if the clock was never set |
| random | RAN | |
| process: spawn, piped stdin, stdout and stderr as one pipe, `kill` | RAN | below |
| process: `wait`, `try_wait`, `status`, `output` | RAN only against my answer to call 82 | UNSUPPORTED on today's kernel |
| process: stdin inherited; stdout or stderr piped alone | UNSUPPORTED | |
| thread: sleep, yield | sleep RAN, yield BUILDS | |
| thread_local | RAN | std's single-thread version |
| thread::spawn, net, unwinding, `current_exe`, `io::pipe()` | UNSUPPORTED | |
| fs: make or remove a folder, links, permissions, locks, sync_all, set times, set_len to a shorter non-zero length | UNSUPPORTED | |

**wait.** One function, `wait_child` in `sys/process/unaos.rs`, holds the real body for SYS_WAIT_PID. Today's kernel
answers an unknown number with -ENOSYS (-38), which std reports as `ErrorKind::Unsupported`. `output()` asks before it
starts the child, so nothing runs whose result would be lost. `status()` is std's own spawn-then-wait, so there the child
does start and the error comes after.

**`Command::output`** promises all of the child's output, or an error. By itself it is refused, because the child's two
outputs cannot be kept apart; after `stderr_to_stdout()` both arrive in `stdout`. The kernel's pipe keeps 64 KiB and drops
what does not fit, so a child that writes faster than it is read gives an error, not short text. Piped output is printed
on the console as well.

**Differences a program can notice in fs.** A `File` is a path and a position, not a handle, so a renamed file is lost to
those who have it open. `rename` does not replace an existing file, which std promises: it answers `AlreadyExists`.
Appending asks for the size and then writes, so two programs can overwrite each other. On a FAT volume `create_new` is
unsupported, and so is `create` without `truncate` for a file that is not there.

**Command** looks for a name without `/` in `/apps/` exactly as written (no `.ELF` added), and refuses what the kernel
cannot give a child: variables, a folder other than the home, thrown-away output, a file as input or output.

## una-abi

- Used from it: the 18 calls and the constants and layouts in `unaos-abi/src/lib.rs`: 28 error numbers, the argument page,
  whoami, input event and path request layouts, `UserInfo`, `UserStat`, `SpawnArg`, and the limits. Values, names and
  field names only; the comments there are mine. That file is the complete list of what was copied.
- **Needed from the kernel: SYS_WAIT_PID = 82**, `WaitStatus { kind u32, rsv u32, code u64 }`, WAIT_EXITED 0,
  WAIT_KILLED 1, WAIT_FAULTED 2, WAIT_NOHANG 1. When una-abi has them, `abi-check.sh` compares them without an edit. If it
  gets different values, `lay.sh` stops.
- `exec-waitpid` now has these in una-abi (seen at `b31a63f257`), with the same values and layout. Its kernel still
  answered -38 there, so `wait` is untested against a real one.
- una-abi, `elf_core` and the x86_64 loader do not differ at all between `cad484287` and `bfcfbaeb8`.
- una-abi cannot itself be std's crate: it is GPL, has no `rustc-dep-of-std` feature, and carries the whole window, bus
  and desktop vocabulary. std's table is a second copy, and `lay.sh` refuses to build if the two differ.

## What std needs from the kernel, in order

Each is an error in std today, with two kinds of exception. One hang: a child whose parent was killed or faulted too early
waits for ever (5). And five known cases where std can still give a wrong answer with Ok:

- a child's inherited output never reaches the program that reads its parent, if the parent started it in its own first
  moments (2);
- a line break in a name that another program made (8);
- a large folder that changes and changes back while it is read (8);
- two programs that append to one file at the same moment (11);
- a file replaced by another while it is open, because a `File` is a path. No kernel need is proposed for that: it takes
  open-file handles.

No call numbers proposed except the first.

1. **The wait call**, SYS_WAIT_PID, answered. Turns 3 to 4 checks from LACKS to PASS.
2. **A child's pipe named before the icon lookup** (`syscall.rs:31008`: `pipe_named` before `appres::sight`), or better
   before the child can run.
3. **A child's stdout and stderr apart**, or at least separately routed. Then plain `Command::output` works.
4. **A child that shares its parent's stdin and stdout**, a pipe included. Then plain `spawn()` and `status()` work.
5. **A child's input that ends when its writer is gone**, however the writer ended.
6. **A full pipe that makes the writer wait** instead of dropping, and more than 8 pipes in the system.
7. **A console write that takes any bytes.** Then output need not be UTF-8.
8. **A listing with a length for each name and a cursor**, or a refusal of line breaks in names (`path_ok`). Then
   `read_dir` is exact.
9. **A different error for a program the loader refuses** than for "no room, try again"; both are EAGAIN now.
10. **Rename that replaces**, and create-only-if-absent as one call on every volume, FAT included.
11. Make and remove a folder; cut a file to a length; append in one step; a flush to the disk that can be waited for.
12. Variables, a starting folder and thrown-away output for a child.
13. Keys that are not text sent some other way than as single bytes among text.
14. Threads: start, end, a thread pointer, a timed wait on an address.
15. The program's own path. Network calls, when there is a design for them.

## Relocations, measured on std-check

| Link | Kind | Relocations left for a loader |
| --- | --- | --- |
| the target as it is (fixed at 0x10000200000) | EXEC, no dynamic section | none. The linker resolved all 308 absolute ones |
| the same program as a static PIE | DYN | 310, all R_X86_64_RELATIVE |

The fixed address is the kernel's present contract for programs that own their address space, and it is how thirteen of
UnaOS's programs link today. It was not chosen to avoid the loader's fault. A static PIE is the better long-term form,
because the address can then vary. It needs a loader that applies one kind of relocation, R_X86_64_RELATIVE.

## The Rust project's side

**Precedent.** Motor OS, for the shape: a from-scratch OS, no libc, one file per part, a small crate of its own. Where
Motor's crate holds runtime code reached through a table, UnaOS has a plain `syscall` contract, so the calls are inline in
`sys/pal/unaos` and the crate holds only numbers, as Fortanix SGX does with `fortanix-sgx-abi`. The public
`std::os::unaos` holds one method, `stderr_to_stdout`, unstable as new platform extensions are. In the Rust tree a crate
such as `unaos-abi` comes from crates.io, so it would have to be published there; that is the owner's step.

**Every line of theirs we change**: +100 -2 in 24 files of `library/`, line numbers as they are after the patch.

| File | Lines | Change | Why |
| --- | --- | --- | --- |
| `Cargo.lock` | 352, 390-396 | +8 -0 | std gains the crate unaos-abi |
| `compiler-builtins/compiler-builtins/build.rs` | 40 | +1 -0 | memcpy and its family come from compiler-builtins, as on every target with no C library |
| `std/Cargo.toml` | 65, 76-78 | +4 -1 | dlmalloc and unaos-abi as dependencies on this target |
| `std/build.rs` | 61 | +1 -0 | names the target as one std supports |
| `std/src/env.rs` | 1162 | +1 -0 | the documented list of `env::consts::OS` values |
| `std/src/os/mod.rs` | 142-143 | +2 -0 | names the module `std::os::unaos` |
| `std/src/sys/alloc/mod.rs` | 95-98 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/args/mod.rs` | 10, 44-47 | +5 -0 | the arm that takes our `unaos` file |
| `std/src/sys/env/mod.rs` | 9, 43-46 | +5 -0 | the arm that takes our `unaos` file |
| `std/src/sys/env_consts.rs` | 337-347 | +11 -0 | `env::consts` for the target |
| `std/src/sys/exit.rs` | 135 | +1 -0 | `process::exit` |
| `std/src/sys/fs/mod.rs` | 46-49 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/io/error/mod.rs` | 30-33 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/pal/mod.rs` | 31-34 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/path/unix.rs` | 61-67 | +7 -1 | a path is absolute when it starts with `/` |
| `std/src/sys/paths/mod.rs` | 41-44 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/pipe/mod.rs` | 12-16 | +5 -0 | the arm that takes our `unaos` file |
| `std/src/sys/process/mod.rs` | 14-17 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/random/mod.rs` | 84-87 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/stdio/mod.rs` | 36-39 | +4 -0 | the arm that takes our `unaos` file |
| `std/src/sys/thread/mod.rs` | 121-130 | +10 -0 | sleep and yield are ours, the rest is std's `unsupported.rs` |
| `std/src/sys/thread_local/mod.rs` | 43, 119 | +2 -0 | std's single-thread `thread_local`, and nothing to run at a thread's end (two lists) |
| `std/src/sys/time/mod.rs` | 21-24 | +4 -0 | the arm that takes our `unaos` file |
| `test/src/lib.rs` | 672 | +1 -0 | libtest runs tests one after another on this target instead of starting threads |

`lay.sh` also edits the toolchain's copy of `Cargo.toml` and `Cargo.lock` so that cargo finds the vendored crates. That is
for building here and is not part of what would be offered.

**The built-in target** would be `compiler/rustc_target/src/spec/targets/x86_64_unknown_unaos.rs` with the JSON's fields:
`llvm_target: "x86_64-unknown-none-elf"`, `os: Os::UnaOs`, `linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes)`,
`linker: "rust-lld"`, `cpu: "x86-64"`, `exe_suffix: ".ELF"`, `disable_redzone: true`, `singlethread: true`,
`stack_probes: StackProbeType::Inline`, `panic_strategy: PanicStrategy::Abort`, `max_atomic_width: Some(64)`, the same
`pre_link_args`, tier 3, `std: Some(true)`. It also needs a line in the list of targets, the OS name in the `Os` list, and
a line in `platform-support.md`. From knowledge: rustc's source is not here.

**Their standards**

| | State |
| --- | --- |
| rustfmt | our files are clean. rust-src does not carry the project's `rustfmt.toml`; the settings in `unaos/std/rustfmt.toml` are from knowledge. Two of them are confirmed by `compiler-builtins/.rustfmt.toml`, which says it matches rustc |
| tidy | NOT RUN: needs their whole tree. By hand, from knowledge: no line over 100, no trailing space, no TODO, `SAFETY` comments, lists kept in order where they are ordered |
| clippy, `x.py test`, docs build | NOT RUN |
| std's unit tests inside `library/std/src` | NOT RUN: they need std built as a test, inside their tree |
| std's `library/std/tests` | built for the target; `sync` needed one `#![feature]` line in my scratch copy. Run one at a time on the test kernel, again after the cures |
| `pipe_subprocess` test | NOT RUN: it is empty on systems that are not Unix or Windows |

The 141 that fail: 133 start a thread; 2 are should-panic tests, which cannot pass where a panic ends the program; 2 path
tests expect Windows separators unless the system is named in the test file, which would be a further change to theirs;
1 each for `available_parallelism`, making a folder, and the program's own path (twice: `env`, `process_spawning`).
std's tests found one real fault in my layer, an `Instant` from before boot; fixed.

So today, on UnaOS, the parts of std's tests that could run are: `env`, `env_modify`, `error`, `istr`, `num`, `path`,
`time`, `sync_view`, the one-file language tests, and the half of `sync` that starts no thread.

## Licences

Done as you relayed the owner's decision, in commit `a4f76c35dc`. The Rust tree's library files carry no licence header;
the licence is in the crate's manifest and in the tree's top-level files. So:

- MIT OR Apache-2.0, no header: `unaos/std/library/`, `std.patch`, `unaos/std/doc/`, `unaos/x86_64-unknown-unaos.json`.
  `unaos/std/COPYRIGHT` says so, beside the two licence texts copied from the Rust project.
- GPL-3.0-or-later, unchanged: the three scripts, which would not go upstream, and the two programs, which are UnaOS
  programs.

Commits `1a950aadb8` and `1204553099`, before that one, carry the same files under the GPL.
