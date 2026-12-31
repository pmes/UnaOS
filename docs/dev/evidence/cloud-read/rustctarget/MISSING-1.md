TO COMPILE rustc's OWN CRATES FOR UnaOS, 8 THINGS ARE MISSING: file memory maps (memmap2), dynamic loading (libloading), random numbers (getrandom), Ctrl-C (ctrlc), a static rustc_driver; 0 VENDORED CRATES NEED A libc MODULE FOR THE TARGET.

# MISSING-1: what stands between rustc and UnaOS

With those eight stood in for in a scratch copy, **`cargo check` of the whole compiler passes** for
`x86_64-unknown-unaos`: 83 crates of rustc's own, LLVM's binding (`rustc_llvm`, `rustc_codegen_llvm`) included, and 172
third-party ones, against UnaOS's std at `67f1a0f1a7`. So std itself lacks nothing that rustc needs to *type-check*. A
check generates no code and links nothing: BUILT, LINKED and RUN are NOT RUN. The second table is what I read in the
code about running.

Again, from nothing: `survey/survey.sh <rustc-src> <new dir>`; with `--bare`, without the stand-ins.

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
The third-party crates' code is read for the versions that rustc's lock file pins. The stand-ins are in
`survey/stubs.patch`; they do nothing and are not a start for the real parts. Build scripts and proc macros ran on Linux:
building rustc **on** UnaOS also needs section 1's libloading, and cargo.
