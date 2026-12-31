# UnaOS in LLVM, clang, lld and the C++ runtimes

`lay.sh <llvm-project> <out-dir>` makes a tree to build; `clang/cmake/caches/UnaOS.cmake` in it is the configuration.
`mkpatch.sh --list` prints the numbers. Written like Serenity, Fuchsia and Managarm, the nearest systems in the tree.

## Every line of theirs that changed (+59 -8, 12 files)

| File | Lines | Why |
|---|---|---|
| `llvm/include/llvm/TargetParser/TripleName.def` | +1 | The name `unaos`, both read and printed from this table. |
| `llvm/include/llvm/TargetParser/Triple.h` | +5 -1 | `Triple::UnaOS`, last in the enum; `isOSUnaOS()`. |
| `llvm/unittests/TargetParser/TripleTest.cpp` | +16 | Both triples parse, and are ELF. |
| `clang/lib/Basic/Targets/OSTargets.h` | +18 | `UnaOSTargetInfo`: `__unaos__`, `_REENTRANT` with `-pthread`, `wint_t` unsigned as on Linux. |
| `clang/lib/Basic/Targets.cpp` | +5 | x86_64 and aarch64 use it. |
| `clang/lib/Lex/InitHeaderSearch.cpp` | +1 | The driver gives the include folders, not cc1's old `/usr/include`. |
| `clang/lib/Driver/CMakeLists.txt` | +1 | `ToolChains/UnaOS.cpp`. |
| `clang/lib/Driver/Driver.cpp` | +4 | The triple picks the toolchain. |
| `clang/lib/Driver/ToolChain.cpp` | +1 -1 | compiler-rt comes with LLVM's libunwind, as on Serenity. |
| `libcxx/include/__config` | +3 -2 | Threads are pthreads; `random_device` uses `getentropy` (there is no `/dev/urandom`). |
| `libcxxabi/include/cxxabi.h`, `libcxxabi/src/cxa_thread_atexit.cpp` | +4 -4 | `__cxa_thread_atexit`, for destructors of `thread_local`, on llvm-libc's `__cxa_thread_atexit_impl`. |

## What the driver does

- Always static, at the address where the kernel puts a program: 0x10000200000 on x86_64, as in the Rust target;
  0x7840200000 on aarch64 (`USER_XWIN_VA_ARM`; there is no Rust target for it yet to agree with). 4 KiB pages, a
  1 MiB first stack in `PT_GNU_STACK`, `--eh-frame-hdr` for libunwind.
- Code is position independent by default, for the same reason as in the Rust target: the program is above 4 GiB.
  It is linked for its one address all the same, so `-pie`, `-static-pie` and `-shared` are errors.
- No red zone on x86_64, as in the Rust target.
- `-fno-plt` on x86_64: a call to a weak function that is not in the program loads its address, null, from the GOT. A
  direct call cannot reach address 0 from where programs are, and the link would fail.
- `crt1.o` and `-lc` from llvm-libc, `-lc++ -lm` for C++, the builtins, `-lunwind`. No `crtbegin.o`/`crtend.o`:
  llvm-libc's start code runs the constructors.
- Headers and libraries from `<sysroot>/include` and `<sysroot>/lib`; without a sysroot from
  `<clang>/../include/<triple>` and `<clang>/../lib/<triple>`, where the runtimes build puts them.

## What needs no line

- **lld**: nothing. The driver passes ordinary ELF options, and the ELF OSABI is 0 as for Linux. It has to be this
  tree's: LLD 18 cuts addresses short when it relaxes a GOT load in a static program above 2 GiB, and says nothing.
- **LLVM's code generators**: nothing. Thread-local storage is the ordinary ELF form. The stack guard is the global
  `__stack_chk_guard`, not a slot at `%fs:0x28`; that choice is LLVM's default for an OS that it is not told more
  about, and it needs nothing from std on threads that std starts.
- **`__unix__`**: not defined. UnaOS is not in Rust's `unix` family either.
- **libunwind**: no line, but it needs `dl_iterate_phdr` and `dladdr` (`<link.h>`, `<dlfcn.h>`) from llvm-libc, or
  `-D_LIBUNWIND_USE_DLADDR=0` for the second.
- **libc++, the rest**: locale, `errno` strings and character tables follow `__LLVM_LIBC__`, not the OS.

llvm-libc's lines, its OS detection from the triple among them, are in `../llvm-libc`.

## Checked, and not

Checked on a machine without a clang new enough to build this tree: the patch applies with no fuzz to a fresh copy;
`Triple.cpp` and `ToolChains/UnaOS.cpp` type-check with clang 18 (option and diagnostic names taken from the tree's
own tables); the new files are clang-format clean.

Not checked: no clang was built. `Driver.cpp`, `ToolChain.cpp`, `Targets.cpp` and `InitHeaderSearch.cpp` were only
read. No test was run, `TripleTest` and the two new files under `clang/test` included, so an argument order in
`clang/test/Driver/unaos.cpp` may be wrong. `UnaOS.cmake` was never configured. The aarch64 half has no program behind
it.

From reading `lld/ELF/LTO.cpp`, `-flto` will not work: lld compiles bitcode for the static model when it links a static program, and that model
cannot reach data above 4 GiB. The link then fails, with relocations out of range.

libc++'s time zone database (`-fexperimental-library`) has no folder on UnaOS and stops with its own `#error`.
