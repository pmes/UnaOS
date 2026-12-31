# DESIGN: loading a proc macro on UnaOS

Paths without a root are in the Rust project's source, `rustc-nightly-src` of 2026-10-26.

## 1. What rustc needs

**Calls.** Open one library by path, look up ONE symbol (a data symbol, `__rustc_proc_macro_decls_<id>__`), never
unload: `compiler/rustc_metadata/src/host_dylib.rs`, `load_symbol_from_dylib` ("Intentionally leak the dynamic library"),
through `libloading::Library::new` and `get`, version 0.9.0.

**From the compiler that opens it: no symbols.** The Rust project's own design makes the object carry its own std:

- `compiler/rustc_metadata/src/dependency_format.rs`, `calculate_type`: `CrateType::ProcMacro => Linkage::Static`, and
  not a choice: `-C prefer-dynamic` is asked only for `dylib` and `cdylib`.
- `compiler/rustc_codegen_ssa/src/back/linker.rs:1740`: such an object exports that one symbol and nothing else.
- `library/proc_macro/src/bridge/client.rs:227`: "the server can't do this because it may use a different std".
  `Client` is one `extern "C" fn` (:219), `Buffer`, `Closure` and `BridgeConfig` are `repr(C)` and carry their own
  functions, so memory is freed by the side that made it.
- `compiler/rustc_proc_macro/Cargo.toml`: the compiler's copy of `proc_macro` is another crate than the macro's, so the
  two never share a static.

**So the answer is (a), a self-contained object, and it does not matter whether rustc itself is linked statically.** It is
not a special case for us: it is what is built on Linux today.

**From the system it needs two things**, as on every ELF system:

- Its relocations applied: RELATIVE, and symbol relocations against itself.
- **Thread variables.** The bridge keeps its state in one (`client.rs:162`), and so does std. An object loaded late is
  compiled with the general-dynamic model, which asks for `__tls_get_addr` (x86_64) or TLS descriptors (aarch64). By the
  ELF rules that function belongs to the loader. It is the only undefined symbol.

(b), a real `ld.so`, is needed only if rustc itself is to be `librustc_driver.so` + `libstd.so`, which is how the Rust
project ships it (`compiler/rustc_driver/Cargo.toml`: `crate-type = ["dylib"]`). That is a question about rustc, not
about proc macros. The core below takes its symbols from its caller, so (b) can stand on it.

**libloading.** It has two backends, `os/unix` (dlopen from a C library) and `os/windows` (the system's own calls, from the
crate `windows-link`). Any other target gets no `Library` at all (`src/lib.rs`, `cfg(any(unix, windows))`). No target
without a C library loads anything in the tree today; Motor OS turns native thread variables off because "the compiler
assumes we handle TLS at the ELF loading level, which we don't" (`rustc_target/src/spec/base/motor.rs`). UnaOS follows
the Windows shape: `src/os/unaos/mod.rs`, over a small crate that is the system's loader.

## 2. Where the code lives

| Piece | Place | Licence |
| --- | --- | --- |
| The ELF core: headers, mapping plan, relocation, lookup, initialisers. x86_64 and aarch64, no allocator, no `unsafe` | `unaos/libs/sys/dynobj_core` | MIT OR Apache-2.0 |
| The loader over calls 95 to 108, with `__tls_get_addr` | `unaos/dynload/unaos-dl` | MIT OR Apache-2.0 |
| libloading's backend, and the lines of its own files that change | `unaos/dynload/libloading` + `libloading.patch` | ISC, as libloading is |

The core reads and writes memory through its caller, so the kernel can apply a static PIE's relocations with the same
code. `ldso_core` stays: it is the `ld.so` of Linux programs (musl and glibc, versions, search paths). It is GPL and
allocates, so it cannot go upstream. Its ELF reading (`elf.rs`) should come from the new core.

## 3. Thread variables

- **The module number in a DTPMOD64 relocation is the address of the loader's record of the object.** Nothing is
  numbered, so two copies of the loader in one process cannot clash.
- **Word 1 at the thread pointer** (`fs:8`) is the head of that thread's list of blocks. The x86-64 ELF rules put the
  DTV there; std's layout keeps it zero for every thread, whichever std started it.
- `__tls_get_addr` finds the record in the list. The first time in each thread it maps a block and copies the initial
  data. It uses no thread variable and no allocator of std's.

## 4. Order of loading

Reserve one range without access; open the segments' pages for writing; read; make code and constants final; relocate
the rest; seal RELRO; run `DT_INIT` and `DT_INIT_ARRAY`. No page is ever writable and executable. Refused by name: libraries
it needs (`DT_NEEDED`), relocations in code, initial-exec thread variables, indirect functions, a symbol nobody has.
