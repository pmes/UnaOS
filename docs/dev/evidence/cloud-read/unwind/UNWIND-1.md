PANICS UNWIND ON THE UnaOS TARGET BY: the Rust project's own `unwinding` crate, as on Xous, with a finder in std that reads the object's own ELF headers; WRITTEN: the finder, 5 cfg and dependency edits in their files, the target's panic strategy, a test program; RAN: the test program (12 checks) and a panicking proc macro in a loaded object, both on a Linux test kernel, not on UnaOS; NOT WRITTEN: backtraces, aarch64 (std itself does not build there yet), the line in rustc's built-in target, rustc linked with LLVM; UNKNOWN WITHOUT A BOOT: whether all this holds on UnaOS's own kernel and loader.

# UNWIND-1

Branch `exec-rmbp-unwind`, with `exec-rmbp-native` 0f95f8b687 merged. Why this unwinder: `DESIGN.md`.

## What ran, and where

Built by the pinned nightly with our std, linked by its `rust-lld`. Run on the std builder's **test kernel (`tk2.py`), a Linux
program that answers UnaOS's calls. It is not UnaOS.** Nothing here has run on UnaOS.

`unaos/crates/user-std-unwind`: 12 of 12 pass.

- A panic in main is caught with its text, and with a value; `resume_unwind` carries the same one on; destructors run in order.
- 1,001 frames deep; 1,000 times through a frame described by a DWARF expression.
- A panic in a thread comes out of `join`; a lock it held is poisoned; 8 threads at once, 200 panics each.
- A panic does not leave `extern "C"`; a second panic while unwinding ends the program; one out of `main` runs destructors and
  gives exit code 101.

Two controls, so that the checks are known to be able to fail: without the finder the first panic ends the program ("failed to
initiate panic, error 5"); without the crate's `dwarf-expr` feature the expression frame does (error 3).

**A proc macro that panics is an error and the compiler goes on.** A copy of the dynload builder's check program, with two macros
added, built with the target lines below: a panicking macro gives `Err` with its text, its destructors run, and it can be
called again; on the caller's thread and on another; the program that loaded it still catches its own panics. The compiler's side
is that check program's small one, **not rustc's**. The changes to that
program are in `macro-panic-check.diff`, against `exec-rmbp-dynload` 933a63e993.

`scripts/elf-entry-check.sh`: PASS for std-unwind.ELF.

## Size

| Program | Bytes |
| --- | --- |
| std-check, `panic=abort`, before | 199,768 |
| std-check, `panic=abort`, now | 200,024 |
| std-check, `panic=unwind` with its std | 331,488 |

A program that aborts pays 256 bytes. Of the unwinding cost, `dwarf-expr` is about 31 KB (203,144 against 171,752 for std-unwind). It is one
word in `unwind/Cargo.toml`; without it a panic through C code with such a frame ends the program.

## For the built-in target (`rustc_target`)

`spec/base/unaos.rs`, one line: `panic_strategy: PanicStrategy::Unwind,`. It may as well be deleted, with the import: it is the default.
Nothing else:

- `eh_frame_header` is `true` by default (`spec/mod.rs:2839`), and rustc then passes `--eh-frame-hdr` (`back/link.rs:3236`), which
  makes `.eh_frame_hdr` and the `PT_GNU_EH_FRAME` header. No linker script, no symbol argument.
- `.eh_frame` is kept by lld for the code that is kept; no `--gc-sections` exception is needed.
- `default_uwtable` stays off. `panic=unwind` turns tables on by itself (`rustc_session/src/session.rs:1149`). On would add tables to
  `panic=abort` programs, which only a backtrace could use.
- bootstrap: leave `llvm-libunwind` at its default, which is off for us (`src/bootstrap/src/core/config/config.rs:1958`).

The two JSON files, `unaos/x86_64-unknown-unaos.json` and `unaos/static-pie/`, have the line.

## For the loader's builder

An object finds its own tables with no help: `__ehdr_start`, which lld defines hidden in every object, leads to its own program
headers, and `PT_GNU_EH_FRAME` there to its own `.eh_frame_hdr`. No `dl_iterate_phdr`, no registration call. The panic is raised,
unwound and caught inside the object, by the bridge's `catch_unwind` (`library/proc_macro/src/bridge/client.rs`). **The loader needs no
change.** What it does today and must keep doing:

1. Map the first segment, which holds the ELF header and the program headers, at its place and readable for good. Do not alter them.
2. Run `DT_INIT_ARRAY` once before anything else of the object. The finder is set there.
3. Keep the read-only segment with `.eh_frame_hdr`, `.eh_frame` and `.gcc_except_table`.
4. Never bind an object's `_Unwind_*` to the program's. Today the proc macro neither exports nor asks for one; its undefined symbols are
   `__tls_get_addr` and three weak ones.

A panic must not cross from one object into another. The finder answers nothing for code outside its own object, so such a panic
ends the program with a message. The objects must be built with `panic=unwind`, std included.

## For rustc with LLVM, and the C++ runtimes' builder

One program, one provider of `_Unwind_*`: the crate in Rust's std.

- **Do not link libunwind into rustc.** Tried with a stand-in library that defines two of the same names: placed after Rust's
  libraries and not otherwise needed, it is ignored; placed before them, or needed for a name only it has, the link fails with
  "duplicate symbol".
- Every `_Unwind_*` function that libc++abi's sources and LLVM's `Signals.inc` call is in the crate, but `_Unwind_SjLj_RaiseException`,
  which belongs to 32-bit ARM. Compared by name; **no C++ was compiled or linked against it**.
- Keep `LIBCXXABI_ENABLE_STATIC_UNWINDER` off (its default). On, it puts libunwind's objects inside `libc++abi.a`, and the
  collision comes back without `-lunwind` being written anywhere.
- clang's driver for UnaOS adds `-lunwind`. That is right for a C++ program without Rust. rustc links with `rust-lld` and gets no such
  argument. If clang is ever the linker for a mixed program, give it `--unwindlib=none`.
- A program that uses libunwind's own `unw_*` functions together with Rust's std will not link.

## The lines of theirs that changed

`std.patch` is written by `mkpatch.sh`; a fresh lay gives the same bytes.

| File in `library/` | Change | Why |
| --- | --- | --- |
| `unwind/Cargo.toml` | +3 -0 | the crate, for this target, with `dwarf-expr` |
| `unwind/src/lib.rs` | +1 -0 | the target has an unwinder |
| `unwind/src/libunwind.rs` | +2 -2 | the finder's types, as for Xous |
| `panic_unwind/src/lib.rs` | +1 -0 | `gcc.rs`, the ordinary implementation |
| `std/src/sys/personality/mod.rs` | +1 -0 | the ordinary `gcc.rs` personality; it fits as it is |

Ours in the std layer: new `sys/pal/unaos/eh_frame.rs`; two lines in `sys/pal/unaos/mod.rs`; three lines of
`unaos/std/doc/x86_64-unknown-unaos.md`. `unwinding` and `gimli` are already in rust-src's `library/vendor`, and std's `Cargo.lock` already names them.

BUILD-1.md's own table and its "unwinding: UNSUPPORTED" row are the std builder's and are not changed here.

## Limits

- **Backtraces**: `RUST_BACKTRACE` still shows nothing. The unwinder has `_Unwind_Backtrace`; the `backtrace` crate needs a cfg line, and names
  need the program's own symbols. rustc's crash reports would want it.
- **aarch64**: the crate supports it and the finder has nothing of x86 in it, but std for UnaOS refuses to compile there. Not tried. The
  crate does not know the register of signed return addresses, so C code built with pointer authentication could not be unwound.
- A panic in a constructor numbered below 00099 comes before the finder is set and ends the program.
- std's own tests that need unwinding, libtest and rustc's `catch_unwind` around queries were not run.
