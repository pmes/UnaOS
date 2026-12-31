# DESIGN: which unwinder

Paths are in the Rust project's source, `rustc-nightly-src` of 2026-10-26.

**Chosen: (a), the Rust project's own `unwinding` crate, wired as it is for Xous.**

1. It is already in their tree for a system without a C library: `library/unwind/Cargo.toml` (Xous: `rustc-dep-of-std`,
   `unwinder`, `fde-custom`), `library/unwind/src/libunwind.rs:5-9`, `library/std/src/sys/pal/xous/mod.rs` (the finder).
2. It needs no allocator, no lock, no thread variable and no C function (`unwinding/src/unwinder/mod.rs`, `frame.rs`). The panic
   itself is boxed with std's allocator (`panic_unwind/src/gcc.rs`), as everywhere.
3. LLVM's libunwind wants a C library, `dl_iterate_phdr` and a C++ compiler for the target. That would make every Rust
   program on UnaOS depend on C. `library/unwind/src/lib.rs` links it only for targets that have a C library.
4. The crate's ready-made static finders do **not** link with our linker: they want `__etext` and `__GNU_EH_FRAME_HDR`
   (`find_fde/gnu_eh_frame_hdr.rs:14`), and lld defines neither (`lld/ELF/Writer.cpp:200-236`). So `fde-custom`, as Xous.
5. Our finder: lld always defines `__ehdr_start`, hidden, in a program and in a shared object alike (`Writer.cpp:204`). std
   reads its own ELF headers there and takes the `PT_GNU_EH_FRAME` segment. No linker script, no system call, no state.
6. It is registered from `.init_array`, not from `_start`: a loaded object has no `_start`, and a C library may bring its own.
   std does the same for `args` on glibc (`std/src/sys/args/unix.rs:117`).
7. One feature more than Xous: `dwarf-expr`. Frames whose rules are DWARF expressions (C code with a realigned stack) would
   otherwise stop the unwinding; libgcc and libunwind both read them.
8. **rustc with LLVM needs ONE provider of `_Unwind_*`, and it is this crate.** LLVM throws nothing (`LLVM_ENABLE_EH` is OFF,
   `llvm/cmake/modules/HandleLLVMOptions.cmake:1207`, so `-fno-exceptions`, `AddLLVM.cmake:38`), and no Rust panic crosses
   LLVM's frames. But LLVM's crash backtrace (`llvm/lib/Support/Unix/Signals.inc`) and libc++abi call `_Unwind_*` by name.
   The crate defines every one of those that they use, with the same Itanium C ABI.
9. So the mixed program links libc++ and libc++abi **without libunwind** (no `-lunwind`). Linking both can end in
   "duplicate symbol", because both define the same names.
10. A loaded proc macro carries its own std, crate and finder; its `__ehdr_start` is its own. The loader has nothing to add.
