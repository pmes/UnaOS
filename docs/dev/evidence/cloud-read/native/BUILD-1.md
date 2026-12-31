# BUILD-1: a real Rust std for UnaOS, and the first programs on it

Two ordinary Rust programs with `fn main()`, `println!`, `std::fs` and `std::process` build for a target with
`os = "unaos"`, offline, from the Rust project's own std plus our files. **They have not run on UnaOS**: this machine
has no QEMU. They ran here on a test kernel of mine (below), which is not UnaOS.

## What to do at the other seat

    unaos/std/lay.sh <out-dir>              # outside the repo; UNA_ABI=<file> to compare with another tree's una-abi
    export RUSTC=<out-dir>/toolchain/bin/rustc CARGO_TARGET_DIR=<a folder outside the repo>
    cd unaos/crates/user-std-child && <out-dir>/toolchain/bin/cargo build --release --offline
    cd unaos/crates/user-std-check && <out-dir>/toolchain/bin/cargo build --release --offline

Put both files from `$CARGO_TARGET_DIR/x86_64-unknown-unaos/release/` in `/apps/` on the system volume, log in, run
`std-check.ELF`. Expected until the kernel has SYS_WAIT_PID: `17 passed, 2 failed`, exit code 2; the two are "child's
exit code" and "Command::output", each saying "this kernel does not have the call". Expected with it: `19 passed, 0
failed`. Anything else is a finding.

## What is built, and where

| Path | What |
| --- | --- |
| `unaos/std/library/std/src/sys/` | our files of std: `<part>/unaos.rs` and `pal/unaos/` (14 files) |
| `unaos/std/library/unaos-abi/` | the numbers and layouts std uses |
| `unaos/std/std.patch` | the lines of the Rust project's own files we change; written by `mkpatch.sh`, not by hand |
| `unaos/std/lay.sh`, `mkpatch.sh`, `abi-check.sh` | make the tree and a toolchain that has it; write the patch again; compare unaos-abi with una-abi |
| `unaos/std/doc/x86_64-unknown-unaos.md` | the platform-support page |
| `unaos/x86_64-unknown-unaos.json` | the target |
| `unaos/crates/user-std-check`, `user-std-child` | the two programs |

Built with rustc 1.101.0-nightly (76456a688 2026-10-25). std-check.ELF is 108,520 bytes, std-child.ELF 42,208.

## How it was checked

| Check | Result |
| --- | --- |
| Offline build of std and both programs | passes. Nothing is missing: every outside crate is in rust-src's `library/vendor`. cargo does not look there by itself, so `lay.sh` points it there |
| `scripts/elf-entry-check.sh` | PASS for both |
| the kernel's own load planner (`libs/sys/elf_core`, run here as a host program) | accepts both: 4 segments, 1 MiB stack, guard page |
| `abi-check.sh` | 84 comparisons with una-abi hold |
| std-check on the test kernel, no wait call | 17 pass, 2 fail with `Unsupported` |
| std-check on the test kernel, wait call as agreed | 19 pass |
| std-check on the test kernel with pipes that lose bytes | the three checks that read a pipe fail with "some of its output is lost"; none passes on partial output |
| std's own `library/std/tests` on the test kernel | 295 pass, 141 fail, 35 marked ignored by std |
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
| stdout, stderr | RAN | UTF-8 only; one stream |
| stdin | RAN for a child's piped input; BUILDS for the keyboard | no echo or line editing. Which byte Enter sends I did not establish; UnaOS's programs accept both `\n` and `\r`, and `read_line` ends only at `\n` |
| fs: open, read, write, seek, append, create_new, set_len to 0 or longer, metadata, read_dir, rename, remove_file, exists | RAN | below |
| time | RAN | `Instant` 1 ms, `SystemTime` 1 s; panics if the clock was never set |
| random | RAN | |
| process: spawn, piped stdin and stdout | RAN | below |
| process: `wait`, `status`, `output` | RAN only against my answer to call 82 | UNSUPPORTED on today's kernel |
| process: `try_wait`, `kill` | BUILDS | `kill` needs a pipe |
| thread: sleep, yield | sleep RAN, yield BUILDS | |
| thread_local | RAN | std's single-thread version |
| thread::spawn, net, unwinding, `current_exe`, `io::pipe()` | UNSUPPORTED | |
| fs: make or remove a folder, links, permissions, locks, sync_all, set times, set_len to a shorter non-zero length | UNSUPPORTED | |

**wait.** One function, `wait_child` in `sys/process/unaos.rs`, holds the real body for SYS_WAIT_PID. Today's kernel
answers an unknown number with -ENOSYS (-38), which std reports as `ErrorKind::Unsupported`. `output()` asks before it
starts the child, so nothing runs whose result would be lost. `status()` is std's own spawn-then-wait, so there the child
does start and the error comes after.

**`Command::output`** promises: all of the child's output, or an error. The kernel's pipe keeps 64 KiB and drops what
does not fit, so a child that writes faster than it is read gives an error, not short text. A child that writes much
will hit this. The cure is in the kernel: a full pipe must make the writer wait. The child also has one output stream, so
`stderr` is always empty and its text arrives in `stdout`; and piped output is printed on the console as well.

**Differences a program can notice in fs.** A `File` is a path and a position, not a handle, so a renamed file is lost to
those who have it open. `rename` does not replace an existing file, which std promises: it answers `AlreadyExists`.
Appending asks for the size and then writes, so two programs can overwrite each other. On a FAT volume `create_new` is
unsupported and `create` is not safe against another program creating the same file at that moment.

**Command** looks for a name without `/` in `/apps/` exactly as written (no `.ELF` added), and refuses what the kernel
cannot give a child: variables, a folder other than the home, thrown-away output, a file as input or output.

## una-abi

- Used from it: the 18 calls and the constants and layouts in `unaos-abi/src/lib.rs`: 28 error numbers, the argument page,
  whoami, input event and path request layouts, `UserInfo`, `UserStat`, `SpawnArg`, and the limits. Values, names and
  field names only; the comments there are mine. That file is the complete list of what was copied.
- **Needed from the kernel: SYS_WAIT_PID = 82**, `WaitStatus { kind u32, rsv u32, code u64 }`, WAIT_EXITED 0,
  WAIT_KILLED 1, WAIT_FAULTED 2, WAIT_NOHANG 1. When una-abi has them, `abi-check.sh` compares them without an edit. If it
  gets different values, `lay.sh` stops.
- `exec-waitpid` had no commit of its own when I last fetched it (it stood at `bfcfbaeb8`), so my half is untested against
  the real one.
- una-abi, `elf_core` and the x86_64 loader do not differ at all between `cad484287` and `bfcfbaeb8`.
- una-abi cannot itself be std's crate: it is GPL, has no `rustc-dep-of-std` feature, and carries the whole window, bus
  and desktop vocabulary. std's table is a second copy, and `lay.sh` refuses to build if the two differ.

Wanted later, no numbers proposed: a pipe that waits instead of dropping, with stderr apart; variables and folder for a
child; output thrown away; kill without a pipe; make and remove folders; cut a file to a length; rename that replaces;
atomic create and append; a flush that can be waited for; threads (a thread pointer, a timed wait); the program's own path.

## Relocations, measured on std-check

| Link | Kind | Relocations left for a loader |
| --- | --- | --- |
| the target as it is (fixed at 0x10000200000) | EXEC, no dynamic section | none. The linker resolved all 206 absolute ones |
| the same program as a static PIE | DYN | 208, all R_X86_64_RELATIVE |

The fixed address is the kernel's present contract for programs that own their address space, and it is how thirteen of
UnaOS's programs link today. It was not chosen to avoid the loader's fault. A static PIE is the better long-term form,
because the address can then vary. It needs a loader that applies one kind of relocation, R_X86_64_RELATIVE.

## The Rust project's side

**Precedent.** Motor OS, for the shape: a from-scratch OS, no libc, one file per part, a small crate of its own. Where
Motor's crate holds runtime code reached through a table, UnaOS has a plain `syscall` contract, so the calls are inline in
`sys/pal/unaos` and the crate holds only numbers, as Fortanix SGX does with `fortanix-sgx-abi`. There is no public
`std::os::unaos`: UnaOS has no handle worth exposing yet. In the Rust tree such crates come from crates.io, so
`unaos-abi` would have to be published there; that is the owner's step.

**Every line of theirs we change**: +98 -2 in 23 files of `library/`, line numbers as they are after the patch.

| File | Lines | Change | Why |
| --- | --- | --- | --- |
| `Cargo.lock` | 352, 390-396 | +8 -0 | std gains the crate unaos-abi |
| `compiler-builtins/compiler-builtins/build.rs` | 40 | +1 -0 | memcpy and its family come from compiler-builtins, as on every target with no C library |
| `std/Cargo.toml` | 65, 76-78 | +4 -1 | dlmalloc and unaos-abi as dependencies on this target |
| `std/build.rs` | 61 | +1 -0 | names the target as one std supports |
| `std/src/env.rs` | 1162 | +1 -0 | the documented list of `env::consts::OS` values |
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
| std's `library/std/tests` | built for the target; `sync` needed one `#![feature]` line in my scratch copy. Run one at a time on the test kernel, plus `time` again after a fix |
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
