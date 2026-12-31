TO COMPILE rustc's OWN CRATES FOR UnaOS, 8 THINGS ARE MISSING: file memory maps (memmap2), dynamic loading (libloading), random numbers (getrandom), Ctrl-C (ctrlc), a static rustc_driver; 0 VENDORED CRATES NEED A libc MODULE FOR THE TARGET.

# MISSING-1: what stands between rustc and UnaOS

With those eight stood in for in a scratch copy, **`cargo check` of the whole compiler passes** for
`x86_64-unknown-unaos`: 83 crates of rustc's own, LLVM's binding (`rustc_llvm`, `rustc_codegen_llvm`) included, and 172
third-party ones, against UnaOS's std at `67f1a0f1a7`. So std itself lacks nothing that rustc needs to *type-check*. A
check generates no code and links nothing: BUILT, LINKED and RUN are NOT RUN. The second table is what I read in the
code about running.

**Since then all eight are written, the whole compiler passes the check with nothing stood in for, and without LLVM it links and runs on
a test kernel (a Linux program, not UnaOS): section 5.** Sections 1 to 4 are the list as it was found. Again, from nothing: `survey/survey.sh <rustc-src> <new dir>`.

## 1. Stops the compile

"Blocks" is how many of rustc's 83 crates depend on it.

| # | Missing | Blocks | Who uses it, for what | The real way |
| --- | --- | --- | --- | --- |
| 1 | **memmap2 0.2.3**: no part for the system; its own fallback file no longer compiles (six functions lack an argument) | 60 | `rustc_data_structures::memmap`: every `.rlib`, `.rmeta`, incremental file and LTO input is read through `map_copy_read_only`; metadata is written with `map_anon`, `make_read_only`, `flush` | a `unaos.rs` of about 200 lines on the kernel's map calls. Needs a **file** mapping from the kernel; calls 96 to 98 give anonymous memory only |
| 2 | **getrandom 0.3.3**: stops with "target is not supported" | 49 | `rand`: names of incremental session folders (`rustc_incremental`, `rustc_interface`); `rustc_abi` for `-Zrandomize-layout` | one backend file, about 50 lines, on SYS_GETRANDOM |
| 3 | **`dll_path`** in `rustc_session/src/filesearch.rs:152`: exists for Unix, Windows and WASI | 41 | finds the sysroot from the place of `librustc_driver`; `rustc_codegen_llvm` uses it to find LLVM's library | where rustc is one static file, that file is the answer: `std::env::current_exe` |
| 4 | **libloading 0.9.0**: `Library` and `Symbol` do not exist for the system | 8 | `rustc_metadata/src/host_dylib.rs`: **proc macros**, and codegen backends in their own file; `rustc_codegen_llvm` only for Enzyme and offload | a loader for shared objects. The largest single piece; being written on `exec-rmbp-dynload` |
| 5 | **C names from the `libc` crate** | 7 | three of rustc's own crates: `rustc_llvm`, `rustc_sanitizers`, `rustc_codegen_llvm`: `size_t`, `c_char`, `c_int`, `c_uint`, `c_uchar`, `c_longlong`, `c_ulonglong`, `c_void`, and one function, `free`, for a text that LLVM allocated | `core::ffi` has all the types; `free` is the C library's that LLVM is linked with |
| 6 | **ctrlc 3.5.1**: no part for the system | 3 | `rustc_driver_impl::install_ctrlc_handler`, called first thing in `main` | a kernel way to ask a program to stop; open. rustc already leaves the call out on wasm |
| 7 | **`path_to_c_string`** in `rustc_fs_util/src/lib.rs:87`: exists for Unix, WASI and Windows | 1 | `rustc_codegen_llvm`: file names handed to LLVM | one arm; UnaOS paths are plain bytes |
| 8 | **`rustc_driver`** is `crate-type = ["dylib"]` and nothing else. A target without dynamic libraries gets no crate at all, then "can't find crate" | 1 | the `rustc` program itself | the target decides: static program where `dynamic_linking` is false |

## 2. Compiles, and would fail or be wrong when run

None of these gives an error at compile time. Order: what stops a first `rustc hello.rs`, then the rest.

| # | What | Today on UnaOS | Effect | The real way |
| --- | --- | --- | --- | --- |
| 1 | **LLVM and `rust-lld` are C++** | no C library, no C++ library | no machine code and no linking | a C library and C++ runtime for the target, **for them and not for any Rust crate** |
| 2 | **The kernel's calls 83 to 110** | std is written for them; the kernel is growing them | threads, pipes, files | in work |
| 3 | **Threads with big stacks** | std asks the kernel for any size | rustc runs its work on a thread of 17 MiB (`DEFAULT_STACK_SIZE`), more with `-j`. **It no longer grows stacks**: `stacker` is not in its graph | room for it; the program window is 64 MiB today (platform page) |
| 4 | **Ctrl-C answered with an error** | not decided | `install_ctrlc_handler` ends in `.expect(...)`: a stand-in that says "unsupported" stops rustc before it does anything | left out, or real |
| 5 | **Starting the linker** | std: both pipes and variables are written (`0b87ce349c`) | `link.rs:2130`: spawn, stdout and stderr piped apart, `wait_with_output` | calls 83 and 84. Also: when the words are too long, rustc retries through a file only if it knows the error (`command_line_too_big`, Unix and Windows). UnaOS answers E2BIG, which std gives as `ErrorKind::ArgumentListTooLong`; without an arm for it a long link line fails |
| 6 | **File locks** | std: `lock`, `try_lock` and the shared ones Unsupported | `-C incremental` is a **fatal error** (`rustc_incremental/src/persist/fs.rs:432`), and cargo turns that on for every debug build | a lock on an open file in the kernel, released when the file is closed or the program ends |
| 7 | **Panics end the program** | target is `panic=abort`; no unwinder | rustc raises its own fatal errors as an unwind (`rustc_span/src/fatal_error.rs`) and catches it in `main` for exit code 1. With abort the message is still printed, then the program aborts: temporary folders stay, and the exit is not 1. A correct program compiles without it | the `unwinding` crate, all Rust, as std does for Xous (`library/unwind/Cargo.toml:19`): an unwinder without C |
| 8 | **Locks that spin** | parking_lot_core 0.9.12 has a fallback without an operating system: waiting is `spin_loop()` | right answers, but every waiting thread burns a processor. It carries rustc's locks (`rustc_data_structures::sync`), jobserver proxy and `rustc_middle` | a `unaos.rs` thread parker on SYS_FUTEX_WAIT and WAKE, about 150 lines |
| 9 | **The jobserver** | jobserver 0.1.34 takes its wasm part: works inside one program, cannot join another's | each rustc under cargo believes it has all processors | two inherited pipe handles; `SYS_SPAWN_REQ` gives a child only three. A design question |
| 10 | **Hard links** | std: Unsupported | falls back to copying (`rustc_fs_util/src/lib.rs:71`): slower incremental builds | works as it is |
| 11 | **tempfile 3.23.0** | temporary **folders** work through std (`create_dir`, `/var/tmp`). Its **files** part answers "not supported" | rustc's own use is folders; files only for macOS archives and tests | its generic part would do, one line; not needed for rustc |
| 12 | `is_terminal` | std says no, always | no colours, no pager | an answer from `SYS_HSTAT`'s console kind; std |
| 13 | Memory use in `-Ztime-passes`; processor counters | none | shows nothing | works as it is |

`rename` over an existing file, which `rustc_metadata::fs` needs for every output, is written in std since `0b87ce349c`.

## 3. The C library question

**No vendored crate needs a `libc` module for UnaOS.** `libc` is not in the graph of the compiler without LLVM at all. On
Linux six third-party crates use it: jobserver, memmap2, nix (for ctrlc), parking_lot_core, perf-event-open-sys and
termize. Each takes it only under `cfg(unix)` or `cfg(target_os = "linux")`, and UnaOS is
neither. This is a result of the target having no `unix` family. **If UnaOS ever sets `target_family = "unix"`, all of
them ask for a full `libc` module at once.**

What needs a C library is LLVM, with `rust-lld`. rustc's second backend, Cranelift, is all Rust and has no `libc` in its
graph either, but `rust-lld` would still be needed to link. NOT BUILT: its crate `target-lexicon` 0.13.5 stops
on a system name it does not know, one line in a list.

**cargo is another matter.** Its graph has 11 crates that depend on `libc`: curl, curl-sys, git2, libgit2-sys,
libssh2-sys, libnghttp2-sys, libz-sys, gix-config-value, gix-sec, gix-tempfile, anstyle-hyperlink. SQLite
(`libsqlite3-sys`) is C as well. Read from the graph only; not compiled.

## 4. Uses of std in rustc's own crates, against what std has

At `67f1a0f1a7`. "Written" means std calls the kernel for it; it is not a claim that the kernel answers yet.

| Part | Where in rustc | std |
| --- | --- | --- |
| `thread::Builder`, `scope`, names, stack size, `available_parallelism` | `rustc_interface/src/util.rs:188-269`, `rustc_thread_pool`, `rustc_codegen_ssa/src/back/write.rs:1783-1961` | written |
| `thread_local!`, `Condvar`, `Mutex`, `OnceLock` | everywhere | written |
| `Command` with `output`, piped output, `wait_with_output`, variables | `back/link.rs`, `back/archive.rs:236`, `rustc_metadata/src/locator.rs:854` | written |
| `File::try_lock`, `try_lock_shared` | `rustc_data_structures/src/flock.rs` | **Unsupported** |
| `fs::hard_link` | `rustc_fs_util/src/lib.rs:71` | **Unsupported**; rustc copies |
| `fs::read_link` | `rustc_session` | an error for every name, as UnaOS has no links; rustc takes that as "not a link" |
| `fs::canonicalize` | through `try_canonicalize` | rustc has a second way |
| `Metadata::accessed`, `created`, `set_times` | not used for a compile | Unsupported |
| `env::vars`, `var_os`, `current_dir`, `current_exe`, `temp_dir` | everywhere | written |
| `panic::catch_unwind`, `resume_unwind` | named in 26 files; see 2.7 | aborts |
| `IsTerminal` | `rustc_errors`, `rustc_driver_impl` | always no |
| signals | `rustc_driver_impl/src/signal_handler.rs`: Linux and macOS only | not needed |

## How it was measured

rustc's crates at `76456a688bc0`, checked by the matching installed nightly with `-Zbuild-std`, the target file at
`67f1a0f1a7`, and the variables bootstrap sets. `RUST_CHECK=1` is bootstrap's own way to check `rustc_llvm` without an LLVM.
The third-party crates' code is read for the versions that rustc's lock file pins. The stand-ins of that first run are in
`survey/stubs.patch` at `e0ce50b417`; they are gone from the tree. Build scripts and proc macros ran on Linux:
building rustc **on** UnaOS also needs section 1's libloading, and cargo.

## 5. Written since

In `unaos/rustc/`, each in its owner's own structure: new files in `vendor/<crate>/`, the crate's lines in `vendor.patch`, rustc's in
`rustc.patch`. **Nothing here has run on UnaOS.** What was checked, linked, and run on the test kernel is at the end.

| # | Written | What it does, and what to know |
| --- | --- | --- |
| 1 | `memmap2`: `src/unaos.rs` | Files read-only or private through call 98, anonymous memory through 95, `unmap`, `protect`. Shared writable maps and executable maps are refused by name. `flush` has nothing to do, as no map is both writable and shared |
| 2 | `getrandom`: `src/backends/unaos.rs` | SYS_GETRANDOM, 256 bytes a call |
| 3 | `dll_path` | the running executable. `$sysroot/bin/rustc` is as deep as `$sysroot/lib/librustc_driver.so`, so the sysroot comes out right |
| 4 | `libloading` | not ours: `lay.sh` takes the file and the patch from `unaos/dynload` |
| 5 | C names | `std::ffi` in the three crates, `c_size_t` for `size_t`, and `free` declared where it is called. `libc` is out of their `Cargo.toml` |
| 6 | `ctrlc`: `src/platform/unaos/mod.rs`, `src/error.rs` | call 85: opens the handle, and its thread waits on it. On a kernel without 85 `rustc_driver` goes on with no handler: below |
| 7 | `path_to_c_string` | takes the Windows arm, as UnaOS paths are UTF-8 |
| 8 | a static `rustc_driver` | below |
| 9 | `parking_lot_core`: `src/thread_parker/unaos.rs` | a parker on call 92, woken by 26, shaped as its `linux.rs`. Written by the cargo builder (`exec-rmbp-cargo` 1fc5e55a2a); kept here because rustc needs it too |
| 10 | `command_line_too_big` in `rustc_codegen_ssa/src/back/link.rs` | below |

`unaos-abi`, `unaos-dl` and `dynobj_core` are laid into `vendor/` as if crates.io had them. **It does not**: before upstream can take any
of this, those three have to be published. Their names are in tidy's lists and in the lock files of rustc, cargo, rustc-perf and
the GCC and Cranelift backends.

### No Ctrl-C handler, and a linker line that is too long

**Ctrl-C.** The place is `install_ctrlc_handler` in `rustc_driver_impl`, not `ctrlc`. `ctrlc::set_handler` says `Ok` when a handler is
installed; to say it without one would be untrue to every other user. To stop or to go on is rustc's choice, and rustc makes it there already:
the handler is left out on wasm. It now goes on if the error's kind is `Unsupported`, and stops on any other as before. No system is
named. For that `ctrlc`'s `error.rs` passes the system's error on as it is; it used to hide it in one of kind `Other`.

**The linker.** `exec_linker` first asks `very_likely_to_exceed_some_spawn_limit`, a guess, `false` outside Unix and Windows; then it
starts the linker, and **`Err(ref e) if command_line_too_big(e)` decides** whether to go on with an `@` file. That was `false` outside Unix and Windows,
so a change was needed: it now asks for `ErrorKind::ArgumentListTooLong`, for all other systems. The guess needs no change: std refuses
above 2 MiB before it starts anything.

### The static `rustc_driver`

`rustc-main` gets an optional feature, `driver_dylib`. With it nothing changes: the compiler is in `librustc_driver.so`. Without it
`rustc-main` uses `rustc_driver_impl` itself, and everything is in the executable. Bootstrap turns the feature on unless the target
has no dynamic libraries, or links programs statically by default (`--print=supported-crate-types --print=cfg`). No target is named.

| Target | Answer |
| --- | --- |
| x86_64-unknown-linux-gnu, x86_64-pc-windows-msvc, aarch64-apple-darwin | dylib, as today |
| x86_64-unknown-linux-musl with `crt-static = false`, as their own builds set it | dylib, as today |
| x86_64-unknown-linux-musl otherwise | static. Today that build fails |
| x86_64-unknown-unaos | static |

Why not `crate-type = ["dylib", "rlib"]`, which std has: tried on three small crates of the same shape, and Linux's `rustc` then takes the
rlib and becomes static without a word. With `-Cprefer-dynamic` it does not, but that flag is ignored where the C runtime is static, as
their MSVC builds have it.

No host in their tree is built this way, so there is no precedent. `x.py build` has since chosen dylib for
Linux and static for UnaOS (BUILD-1.md). UNPROVEN: tools such as clippy and miri, which link `librustc_driver` and
would have to link the rlibs that bootstrap now keeps for such a target; LLVM linked statically into it, which is bootstrap's
default (`llvm.link-shared = false`).

### Checks

| Check | Result |
| --- | --- |
| `cargo check` of the whole compiler with LLVM's binding, for UnaOS, on std at `exec-rmbp-native` 1425371933 | PASS, nothing stood in for |
| the same for Linux with `driver_dylib`, before ctrlc, libloading and the unwinding line were added | PASS |
| three crates in the compiler's shape, for UnaOS and for Linux | UnaOS: one static program. Linux: needs `libdriver.so`, as before |
| `cargo build -p rustc-main` for UnaOS, everything but LLVM, unoptimised, with unwinding | links in 6 minutes: one static file, 353 MB, no interpreter, no relocations, `elf-entry-check.sh` PASS |
| `cargo check` of the whole compiler with LLVM's binding for **aarch64-unknown-unaos**, on std at 887a9e940d | PASS, with a C compiler and headers for blake3: below |
| that rustc on UnaOS, or with LLVM; anything for aarch64 | NOT RUN |

**What differs on aarch64**: one thing. The crates are the same 262. `blake3`, which `rustc_span` uses, compiles `c/blake3_neon.c` there, so
an aarch64 rustc needs a C compiler for the target and a C library's `assert.h` and `string.h` even without LLVM. Checked with clang 18 and the
headers of `exec-rmbp-llvmlibc`. On x86_64 the same crate only assembles files, which need no headers.

### That rustc on the test kernel

The test kernel is the std builder's `tk2.py`, **a Linux program that answers UnaOS's calls**, not in the repo
(`/root/unaos-bench/scratch/cloud/wave36/native/testkernel/`); call 98 is added by `survey/tk2-98.diff`, and nothing ever
asks the program to stop there. The codegen backend is rustc's own `dummy`, which makes no code; the sysroot's std is given by `--extern`.

| Command | Result |
| --- | --- |
| `--version --verbose` | the version, `host: x86_64-unknown-unaos`, then "failed to find a `codegen-backends` folder": LLVM is not in it. Exit 1 |
| `--print sysroot`, `--print target-list` | `/sysroot`, found from its own path; the list has `x86_64-unknown-unaos` |
| a program with a derive, closures, iterators and `println!`, `--emit=metadata`, against our std | checked in 0.75 s, with the right warning (a field never read). Exit 0 |
| the same with two type errors | both found, E0277 and E0609, with their help. Exit 1, by unwinding |
| a generic library to `.rmeta`, then a program that uses it | both pass |
| with `-C incremental`, twice, with the std and test kernel that have file locks (978fd27b2c) | both pass |
| the kernel made to lack call 85 (`--without 85`), `--version --verbose` | as above. Before, it stopped at its start |
| **a proc macro**: `procmacro/run.sh` | below |

So threads, unwinding, file maps, random names, renames and the sysroot search work together there. NOT TRIED: a linker, more than one job.

**rustc loads and expands a proc macro.** `procmacro/mymacros.rs` is built for the target (a shared object of 321,552 bytes with its own
std in it); rustc finds it as a crate, `libloading` maps it through `unaos-dl`, and rustc runs it:

| Program | Result |
| --- | --- |
| a function-like macro, a derive and an attribute, and a constant that checks what the derive counted | Exit 0. `-Zunpretty=expanded` shows the right expansion. With a wrong count: E0080 |
| a macro that panics | "proc macro panicked ... help: message: this macro panics on purpose", exit 1. The panic is caught inside the object, by its own unwinder |
| a type error in what a macro made | E0308 at the right place, exit 1 |

It worked at the first try with nothing changed. Two things to know. The macro and std must be recorded for the target's name, not for the JSON file,
which `run.sh` does with `RUST_TARGET_PATH`; a rustc with the target built in does it by itself. And `--image-base` goes to shared
objects too: harmless, the loader puts them where it likes.

**A lock that is waited for** (`lock/main.rs`, calls counted with `survey/tk2-count.diff`): four threads against a mutex held for 1 s, a condition
with a limit of 300 ms, 80,000 writes under a reader-writer lock. All results are right with both parkers.

| | processor time of the program | futex waits, wakes | reads of the clock |
| --- | --- | --- | --- |
| the crate's fallback for unknown systems | 2.08 s | 7, 5: all of them std's own | 4,060 |
| the parker for UnaOS | 0.00 s | 10, 7 | 22 |

The same program starts a child with 3 MiB of arguments: the error's kind is `ArgumentListTooLong`.

## 6. Still open

The jobserver: shaped by the std and cargo builders. File locks are in std since 978fd27b2c. LLVM, and rustc with it: `BUILD-1.md`.
Lock files not looked at: priroda's and css-bench's; tidy does not check them offline.
