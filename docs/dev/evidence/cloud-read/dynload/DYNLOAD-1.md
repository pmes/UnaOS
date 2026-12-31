A PROC MACRO ON UnaOS NEEDS: kernel calls 95-97 with PROT_NONE and PROT_EXEC, thread pointers (90), four lines in the target spec, three in std, libloading with UnaOS in it; WRITTEN: the ELF core, the loader, the libloading part, a check program; NOT WRITTEN: unwinding out of a loaded object; NOT APPLIED HERE: std's lines for thread ends (`std-thread-end.patch`); UNKNOWN WITHOUT A BOOT: whether UnaOS's own calls 90 and 95-97 behave as the loader needs, and rustc itself loading one.

# DYNLOAD-1: loading a proc macro

Branch `exec-rmbp-dynload`, code at `ceee0dec16`, with `exec-rmbp-native` 214c63f09a merged. Why this shape: `DESIGN.md`.

## What was seen

Built for `x86_64-unknown-unaos` by the pinned nightly with our std, linked by its `rust-lld`, and run on a **test kernel: a Linux
program (`tk2.py`) that answers UnaOS's calls with Linux's. It is not UnaOS. Nothing here has run on UnaOS.**

The check program passes 17 of 17, and 21 of 21 with four bad objects added (the message of ceee0dec16 says 18: it counted the last line, ALL PASS):
- plain object: symbols, initialiser run once, relocated pointers, thread variables (first thread, four others, one the object
  starts itself), reopening gives the same object, a missing symbol is an error;
- proc-macro object with three macros (function-like, derive, attribute): found by its `__rustc_proc_macro_decls_` symbol and
  expanded over the real `proc_macro` bridge, on the caller's thread and on another. The compiler's side of the bridge is a
  small one in the check program, **not rustc's**;
- refused with a reason: a program, an undefined symbol, an object that needs a library, a file cut short.

The first run had one FAIL, a wrong expected number in the check (3 is right, 4 was written); corrected.
The core alone: 7 host tests against `readelf`, with Linux-built objects as input. UnaOS will never load those; they only test the parser.

## Does rust-lld emit such an object?

| spec | result |
|---|---|
| ours as it is | `warning: dropping unsupported crate type 'proc-macro'` (same for `cdylib`) |
| + dynamic-linking, still `pie` | `rust-lld: error: relocation R_X86_64_TPOFF32 ... cannot be used with -shared` |
| + dynamic-linking and `pic` | yes: proc-macro, cdylib and dylib link. The dylib was only linked, not loaded |

The proc macro is 160 KB, needs no library, and has relocations RELATIVE, 64, JUMP_SLOT and DTPMOD64 only.
Programs built with the new spec are still static, with no interpreter.

## Lines others must add

**Target spec** (`unaos/x86_64-unknown-unaos.json`, later the Rust file in `rustc_target`):

    "dynamic-linking": true,
    "dll-prefix": "lib",          these two are also the defaults
    "dll-suffix": ".so",
    "relocation-model": "pic",    now "pie"

std must be rebuilt with it. No linker argument and no TLS model setting is needed. The spec's `--image-base` applies to
shared objects too; the loader allows for it.
With `dynamic-linking` on, cargo also builds `crate-type = ["dylib"]` crates as dylibs, `rustc_driver` among them. A rustc linked
that way needs a full dynamic linker, which this is not. The rustc port must keep `rustc_driver` static, or that is the next piece.

**std** (`unaos/std/library/std/src/sys/pal/unaos/mod.rs`): `_start` is in every shared object, which has no `main`. Without this the
object has an undefined strong `main`, and the loader refuses it:

    #[linkage = "extern_weak"]
    static main: Option<unsafe extern "C" fn(isize, *const *const u8) -> i32>;
    ...
    linked(&raw const main).map_or(1, |f| f(argc, argv))

**std, a rule**: the word at `fs:8` belongs to the loader and must start as zero, as `tls::init` leaves it now. A C library must keep to it.

**unaos-abi**: `PROT_EXEC = 4`. The loader has its own copy until then.

**Kernel**: MAP with PROT_NONE only takes addresses; PROTECT opens parts of that range, and gives read+execute to pages written before.
No page is ever writable and executable. Call 98 (map a file) is not used: it chooses its own address, and segments need fixed ones.

**rustc**: `host_dylib.rs` needs no change. `tidy`'s list of permitted crates (`src/tools/tidy/src/deps.rs`, where `windows-link` is) needs
`unaos-dl`, `dynobj_core` and `unaos-abi`, and the three must be on crates.io or be patched in.

## Limits

- **A macro that panics ends the compiler**: the target is `panic=abort`. rustc warns of this at each proc-macro build. It needs unwinding, and
  the unwinder must then find a loaded object's tables.
- Thread ends: done since, see the last section; std's lines for it are not applied yet.
- Each object has its own std: own heap, own copy of the environment as the program started.
- Nothing is unloaded; `close` succeeds and does nothing, as in musl. No library search: a path must contain `/`.
- On this branch x86-64 only. The aarch64 part is on `exec-rmbp-arm64` as a patch, and applied on `exec-rmbp-rustctarget`.

## Files

| what | where | licence |
|---|---|---|
| ELF core (`no_std`, no allocation, no unsafe) | `unaos/libs/sys/dynobj_core/` | MIT OR Apache-2.0 |
| loader | `unaos/dynload/unaos-dl/` | MIT OR Apache-2.0 |
| libloading: one new file, and a patch of 28 added lines | `unaos/dynload/libloading/`, `libloading.patch` | ISC, as libloading |
| lay / write the patch again | `unaos/dynload/lay.sh`, `mkpatch.sh` | GPL-3.0-or-later |
| check program and its two objects | `unaos/dynload/check/` | MIT OR Apache-2.0 |

Outside these folders: one member line in the root `Cargo.toml`, one entry in `Cargo.lock`.
`ldso_core` still has its own ELF constants and symbol hash, which could come from `dynobj_core`.

## Second round: rows from the kernel, and thread ends

**The core** (`7971099c76`, `51d1690c75`). Nothing was taken away or renamed. New public items, all of them:

    pub const PT_LOAD, PT_DYNAMIC, PT_INTERP, PT_TLS, PT_GNU_RELRO: u32     values of Segment::kind
    pub const PF_X, PF_W, PF_R: u32                                        bits of Segment::flags
    Error::RelativeSymbol(u32)     a RELATIVE entry that names a symbol: its number
    Error::ReadOnlyTarget(u64)     relocate_program: the target is in a segment that is not writable
    Error::PutRefused(u64)         relocate_program: the caller's `put` answered false
    Memory::write_error(&self, at: u64) -> Error      has a default, so an existing `impl Memory` stays as it is

What an existing caller sees differently, and nothing else: the first error was `Relocation(8)` or `Relocation(1027)`, the other two were
`Memory(at)`. `Memory(at)` still means an address in no segment. `Error` was `#[non_exhaustive]` already. `value()` gives the number in each.
The `DT_` constants stay private: no public item of the core has such a number in it.
7 of 7 host tests pass, the 24,000 damaged files included. The new errors are tested on a static PIE for each processor.

**Destructors at a thread's end** (`unaos-dl/src/tls.rs`, `5c33e31a27`). An object asks for them with `__cxa_thread_atexit_impl`, as on
Linux; the loader gives that symbol. What the loader's word of a thread points to now begins with a function. std calls it at the thread's end, until the
word is zero: it runs the destructors, the last one first, and unmaps the thread's blocks. Any thread can end so, one that an object started too.

std's part is `unaos/dynload/std-thread-end.patch`: a new `guard/unaos.rs`, `tls::end_loaded`, and a few lines to call them. It applies to
the std of this branch and to that of `exec-rmbp-rustctarget`. **Take the patch and this loader together**: a std with it calls into the first
word of a block, which an older `unaos-dl` fills with something else. Without the patch all is as before.

The check program has 3 more checks and passes 24 of 24 on the test kernel, still not UnaOS: destructors at the end of 50 threads, at
the end of one the object started, and none too early. Those 50 threads had the variable at one and the same address, so the memory came back.

**With `exec-rmbp-rustctarget`** (tried in scratch, nothing committed there): the merge has one conflict, in the first comment of
`unaos-dl/src/lib.rs`; the sentence should say both things, that an object finds two symbols here and that on aarch64 it has no use for `__tls_get_addr`. Merged and
with the std patch, the check program builds for x86-64 and aarch64. The x86-64 one passes on the test kernel (21 checks, one bad object); the aarch64 one
was only built.

**Still not written: unwinding.** What is needed: the `unwind` strategy, which that branch has, and the unwinder of an object must find the object's own tables, since each has its
own std. That is its program headers and `PT_GNU_EH_FRAME`, from the object's own `__ehdr_start`, or a function of the loader (`dl_iterate_phdr`). `proc_macro` catches the panic
inside the object, so no unwinding has to cross from an object into the compiler. Not tried.
