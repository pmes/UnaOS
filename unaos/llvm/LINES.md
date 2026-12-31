# UnaOS in LLVM, clang, lld and the C++ runtimes

`build.sh <llvm-project> <out-dir>` builds the toolchain. `lay.sh` makes only its tree; `clang/cmake/caches/UnaOS.cmake` in it is the configuration.
`mkpatch.sh --list` prints the numbers. Written like Serenity, Fuchsia and Managarm, the nearest systems in the tree.

## Every line of theirs that changed (+124 -15, 21 files)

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
| `llvm/include/llvm/ADT/bit.h` | +2 -1 | `<endian.h>`, as on Linux. |
| `llvm/lib/Support/Unix/Process.inc` | +7 | `SafelyCloseFileDescriptor` masks every signal first, and when that fails it returns **without closing**: each output file would have been an error. There are no signals; it closes. |
| `llvm/lib/Support/Unix/Program.inc` | +18 | A wait with a time limit is ended by `SIGALRM` elsewhere. Without this a child that hangs is waited for without end. |
| `llvm/lib/Support/{ProgramStack.cpp,Threading.cpp}` | +4 -1 | 8 MB, for the main thread and for LLVM's own. The first asked `getrlimit` and did not look whether it answered; ours does not. |
| `llvm/lib/Support/Unix/Threading.inc` | +5 -2 | `pthread_t` is a struct in LLVM's C library on every system, so `get_threadid` asks for the number, as the function beside it does. A thread's name has 16 bytes, as on Linux. |
| `llvm/lib/Support/raw_socket_stream.cpp` | +23 -1 | There are no UNIX domain sockets: "address family not supported". LLVM takes every system but Windows to have them, with no check; in this tree only its own test uses the file. |
| `llvm/lib/Support/Unix/Path.inc` | +3 | No file is on another machine, as on Emscripten. |
| `libcxx/include/__config`, `libcxx/include/__cxx03/__config` | +6 -4 | Threads are pthreads; `random_device` uses `getentropy` (there is no `/dev/urandom`). `condition_variable::wait_for` uses `pthread_cond_clockwait` and the steady clock, as with glibc: the time of day may not be set. |
| `libcxxabi/include/cxxabi.h`, `libcxxabi/src/cxa_thread_atexit.cpp` | +4 -4 | `__cxa_thread_atexit`, for destructors of `thread_local`, on llvm-libc's `__cxa_thread_atexit_impl`. |

## What the driver does

- Always static, and a static PIE: `-static -pie --no-dynamic-linker -z text`. The kernel chooses the address and
  applies the relocations, all of them `R_*_RELATIVE`, so there is no `rcrt1.o`, which is a start file that relocates
  itself. `-static-pie` asks for the same. `-static` changes nothing: it is what every program is. 4 KiB pages, a 1 MiB first stack in `PT_GNU_STACK`, `--eh-frame-hdr`
  for libunwind.
- `-no-pie` links for a fixed address, and is the only word for it: 0x10000200000 on x86_64 and 0x7840200000 on aarch64,
  as in the Rust targets. The `crt1.o` is the same. This was the default until the kernel's loader passed its test on
  both processors; `StaticPIEDefault` in `UnaOS.cpp` is the one word that says it.
- Code is position independent by default, for the same reason as in the Rust target: the program is above 4 GiB.
- `-shared` and a dynamic `-pie` are errors: a program has no dynamic linker. rustc calls the linker itself for proc
  macros.
- No red zone on x86_64, as in the Rust target.
- `-fno-plt` on x86_64: a call to a weak function that is not in the program loads its address, null, from the GOT. A
  direct call cannot reach address 0 from where programs are, and the link would fail.
- No `--gc-sections`: of LLVM's drivers only those of two microcontrollers pass it. rustc does by itself, and a C
  program can say `-Wl,--gc-sections`: LLVM's build gives the libraries a section for each function.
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

LLVMSupport and LLVMDemangle, for a clang that runs on UnaOS, compile for x86_64 with clang 18 against `../llvm-libc`,
every file. Nothing of it was linked or run, and aarch64 was not tried.

The kernel seat's machine built clang and lld from this tree, and with them the libraries and the hellos for both
processors, with `--target=<arch>-unknown-unaos` and no flag for UnaOS; no warning in `UnaOS.cpp`. The programs were
linked and not run.

Checked before, on a machine without a clang new enough to build this tree: the patch applies with no fuzz to a fresh copy;
`Triple.cpp` and `ToolChains/UnaOS.cpp` type-check with clang 18 (option and diagnostic names taken from the tree's
own tables); the new files are clang-format clean.

Not checked: no test was run, `TripleTest` and the two new files under `clang/test` included, so an argument order in
`clang/test/Driver/unaos.cpp` may be wrong.

From reading `lld/ELF/LTO.cpp`, `-flto` will not work: lld compiles bitcode for the static model when it links a static program, and that model
cannot reach data above 4 GiB. The link then fails, with relocations out of range.

`UnaOS.cmake` builds libc++ with everything but the time zone database: threads, files and `std::filesystem`, locale,
wide characters, `random_device`, exceptions, RTTI. libc++ 23 needs clang 21: in clang 18 the pragma that ends its ABI
annotations is an error in every header. A program with Rust in it has Rust's unwinder and must not link libunwind too.

The builtins are built with `-ffreestanding` and `COMPILER_RT_BAREMETAL_BUILD`, as in
`hexagon-unknown-linux-musl-clang-dist.cmake`, because they come before the C library. `../llvm-libc/build.sh` does the
same.

A program's symbol table may have `__tls_get_addr`, undefined, with no call to it. An object compiled with `-fPIC`
names it, and the linker of a static program, or a static PIE, puts the thread pointer in place of each call.

libc++'s time zone database (`-fexperimental-library`) has no folder on UnaOS and stops with its own `#error`.
