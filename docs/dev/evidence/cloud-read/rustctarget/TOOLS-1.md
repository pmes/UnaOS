# TOOLS-1: rustdoc, rustfmt, clippy and the proc-macro server as UnaOS programs

For `x86_64-unknown-unaos` and `aarch64-unknown-unaos`, in `unaos/rustc`, laid by its `lay.sh`. **cargo check passes for all of them on both processors.
None has been linked for UnaOS or run.**

| Program | Is | Check, both processors |
| --- | --- | --- |
| rustdoc | `src/tools/rustdoc`, `src/librustdoc` | passes |
| rustfmt, cargo-fmt | `src/tools/rustfmt` | passes |
| clippy-driver, cargo-clippy | `src/tools/clippy` | passes |
| rust-analyzer-proc-macro-srv | started by rust-analyzer; loads proc macros | passes |
| rust-analyzer | needs url's part from `unaos/cargo` in the same tree | passes with it |

## What had to be written

| Where | What |
| --- | --- |
| `compiler/rustc_driver_rlib` (new), `rustc-main`, bootstrap `compile.rs`, `check.rs` | On UnaOS `rustc_driver` is no shared library, and these tools say `extern crate rustc_driver`. The same source as an rlib of that name, built only for such a host |
| `rustc_interface`: `rustc_path` | rustdoc finds `rustc.ELF`, for the examples in documentation |
| clippy `main.rs`, `cargo-fmt/main.rs` | cargo-clippy and cargo-fmt start `clippy-driver.ELF` and `rustfmt.ELF` from their own folder |
| rust-analyzer: `proc-macro-srv/src/dylib.rs` | the loader's part on every system but Windows, not Unix alone |
| rust-analyzer: `stdx/src/process.rs` | reads a child's two pipes at once by std's non-blocking handles: the cargo builder's text for cargo's `read2` |
| `vendor/dirs-sys-0.5.0` | the home folder is std's; the user's folders as on Linux |
| `vendor/num_cpus-1.17.0` | std's `available_parallelism` |

## The crates they add to rustc's graph

73 packages beyond MISSING-1.md. These could have needed something:

| Crate | Used by | State |
| --- | --- | --- |
| dirs-sys, num_cpus | rustfmt, rustdoc | written, above |
| url 2.5.8, same-file 1.0.6 | rust-analyzer | the cargo builder's, in `unaos/cargo/vendor`; not repeated here |
| stacker 0.1.21, psm 0.1.26 | rustdoc | nothing of their own; stacker through the `libc` crate, psm has assembly and needs clang. The size of a stack is not known to it, so it takes a new piece once per thread at first |
| term 1.2.1 | rustfmt, test | colours if `TERM` names an ANSI terminal; without `TERM` none |
| ignore 0.4.25 | rustfmt | only its matching of names; the part that walks folders with same-file is not reached |
| url 2.5.7 | clippy | only reads addresses |
| notify, process-wrap | rust-analyzer | notify looks again at intervals. process-wrap has no groups: a check that is stopped ends cargo, not the rustc under it |
| anstream, clap, camino, walkdir, globset, glob, threadpool | several | nothing |
| std's `File::lock` | rustdoc | on a volume without locks rustdoc says so and stops |

**The `libc` crate**: stacker alone uses it, and only `mmap`, `mprotect`, `munmap`, `sysconf`, `_SC_PAGE_SIZE`, `PROT_NONE`, `PROT_READ`, `PROT_WRITE`,
`MAP_PRIVATE`, `MAP_ANON`, `MAP_FAILED`. All are in `unaos/libc-crate`, which `lay.sh` lays as `vendor/libc-0.2.191`. rustdoc and num_cpus name `libc` and use nothing of it.

## Size

Each of rustdoc, clippy-driver and rustfmt contains the whole compiler, LLVM with it, because `rustc_driver` is not a shared library. On Linux they share one file
of 165 MB. So count each of them about as big as rustc (expected, not measured). A `rustc_driver` that `unaos-dl` loads would end that; it is not begun.

## How it was checked

`survey/tools.sh <laid tree> <std toolchain> <work folder> <arch>` checks the compiler as metadata, then each tool against it. No bootstrap, no LLVM. It needs clang for psm and blake3.
For rust-analyzer the 12 parts of `unaos/cargo/vendor` were in the tree too.

bootstrap's own way, `x.py check --stage 2 --host x86_64-unknown-unaos ... src/tools/rustdoc src/tools/clippy src/tools/rustfmt`: NOT RUN. It first builds a second compiler for Linux.
The compiler itself went bootstrap's way here, with Cranelift: every crate compiles, `rustc_driver_rlib` too, and only the last link stops (BUILD-1.md section 4).
