# BUILD-1: rustc with LLVM, on the bigger machine

For the kernel seat's machine (20 processors, 22 GB, clang 21, cmake 4.2.3, ninja), where `$V/unaos/llvm/build.sh` has finished ("step 0").
Four builds, in this order: std for both targets with a Linux rustc that has LLVM (1); a hello for each (2); LLVM as a library **for UnaOS** (3);
rustc as a UnaOS program (4). Each says what was seen to work here. The machine here has 4 processors and was not to build LLVM.

    U=<a checkout of exec-rmbp-rustctarget>       # has unaos/rustc and unaos/std, no unaos/llvm-libc. Absolute paths, all of them
    V=<a checkout of exec-rmbp-llvmlibc>          # has unaos/llvm and unaos/llvm-libc; the commit that step 0's clang is from: 2a3561b476
    S=<the pinned source>/rustc-nightly-src       # read only
    O=<bench root>/exec/scratch/llvmbuild         # step 0: has src, build, install
    T=<the pinned nightly>                        # .../toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu
    W=<a new folder on O's file system>           # its path must not contain "x86_64-unknown-linux-gnu"
    H=x86_64-unknown-linux-gnu
    C="$O/install/bin/llvm-config"

**Builds 1 and 2 are done there**, from this file at d6e6a272d3, first try, nothing changed and nothing downloaded (the kernel seat's report):

| | |
| --- | --- |
| build 1, `-j 6` | rc 0 in 10 min 16 s, 5.4 GB resident at most, 3.4 GB more on disk. Step 0's LLVM was taken; std for aarch64 was built |
| that rustc | `1.101.0-nightly (76456a688 2026-10-25) (built from a source tarball)`, LLVM 23.1.4, both targets in its list |
| hello, x86_64 | 210,264 bytes, first segment at 0x10000200000 |
| hello, aarch64 | 244,056 bytes, first segment at 0x7840200000 |
| both | static, no interpreter, no relocations, four segments, none writable and executable, stack 0x100000. Linked only; they boot next |

Their two questions. **The OS/ABI byte is 3 (GNU) in Rust programs and 0 in C ones.** It should be 0 in both. rustc's own object writer says 0 for UnaOS. LLVM
writes 3 when an object uses a GNU extension, and lld copies it from any input. The one in std is the `#[used]` in `sys/pal/unaos/eh_frame.rs`: it marks
the section "retain". `#[used(compiler)]` is enough, as linkers keep `.init_array` by themselves. Tried on both processors: the byte is 0, the entry is still there,
and on x86_64 the program still unwinds. The line is in `unaos/std`, so it is its builder's to make. A program that itself uses `#[used]` still gets 3, rightly; the kernel must
not refuse that byte, and does not look at it. **The warning about `-Z trim-paths`** is bootstrap's: `builder/cargo.rs` passes the flag, and the cargo of the same day no longer
needs it. Nothing to do.

## 1. std for both targets

**Their LLVM can be taken; nothing of LLVM is built again.** bootstrap's setting is `llvm-config` in `[target.x86_64-unknown-linux-gnu]`
(there is none under `[llvm]`). Its own test is only: version 22 or newer. What rustc needs beyond that, against step 0's cache file:

| Needed | Step 0 | Check |
| --- | --- | --- |
| the sources of the pinned rustc | yes: `lay.sh` copies `src/llvm-project` and adds UnaOS's lines | `$C --version` begins with `23.1.4` |
| X86 and AArch64 | yes | `$C --targets-built` |
| components ipo bitreader bitwriter linker asmparser lto coverage instrumentation | not limited | `$C --components` has each, and `x86`, `aarch64` |
| static libraries and headers | yes, no dylib asked for | `$C --shared-mode` prints `static`; the files of `$C --libfiles` are there |
| no assertions, as in the configuration below | yes, Release | `$C --assertion-mode` prints `OFF` |
| position-independent code: `librustc_driver.so` holds LLVM | LLVM's default | a failure is "recompile with -fPIC" when the compiler is linked |
| the C++ library that `c++` on that machine uses | clang's default there | `$C --cxxflags` has no `-stdlib=libc++` |
| zlib, zstd: not needed | both off; rustc then cannot compress debug sections, and bootstrap does not ask for it | `$C --system-libs` has neither `-lz` nor `-lzstd` |

If a check fails, take the two `llvm-` lines out of `[target.$H]` and write `targets = "X86;AArch64"` under `[llvm]`: x.py then builds LLVM alone from
`src/llvm-project`, 2836 steps, without clang. Step 0 was 3638 steps in 36 minutes, so somewhat less (estimate). That way was seen here as far as "configured, first objects compile".

**With an outside LLVM bootstrap refuses `rust.lld = true`**, so `rust-lld` is step 0's `lld`, found by name in PATH.

    "$U/unaos/rustc/lay.sh" "$S" "$W/laid"
    # Hard links: llvm-config finds its folders from its own path, and build 4 needs the triple in that path.
    mkdir -p "$W/llvm/$H" "$W/bin"
    cp -al "$O/install" "$W/llvm/$H/llvm"
    cp -L "$O/install/bin/lld" "$W/bin/rust-lld"
    cat > "$W/laid/bootstrap.toml" <<EOF
    change-id = "ignore"
    [build]
    build = "$H"
    host = ["$H"]
    target = ["$H", "x86_64-unknown-unaos", "aarch64-unknown-unaos"]
    rustc = "$T/bin/rustc"
    cargo = "$T/bin/cargo"
    vendor = true
    locked-deps = true
    submodules = false
    docs = false
    tools = ["rustdoc", "clippy", "rustfmt", "rust-analyzer-proc-macro-srv", "rust-src"]
    build-dir = "$W/build"
    optimized-compiler-builtins = false
    [llvm]
    download-ci-llvm = false
    [rust]
    download-rustc = false
    lld = false
    compress-debuginfo = "off"
    llvm-bitcode-linker = false
    llvm-tools = false
    incremental = false
    [target.$H]
    llvm-config = "$W/llvm/$H/llvm/bin/llvm-config"
    llvm-has-rust-patches = true
    [target.x86_64-unknown-unaos]
    cc = "$O/install/bin/clang"
    cxx = "$O/install/bin/clang++"
    ar = "$O/install/bin/llvm-ar"
    ranlib = "$O/install/bin/llvm-ranlib"
    [target.aarch64-unknown-unaos]
    cc = "$O/install/bin/clang"
    cxx = "$O/install/bin/clang++"
    ar = "$O/install/bin/llvm-ar"
    ranlib = "$O/install/bin/llvm-ranlib"
    EOF
    cd "$W/laid"
    unset RUSTC RUSTFLAGS CARGO_TARGET_DIR RUSTC_BOOTSTRAP RUSTUP_TOOLCHAIN RUST_TARGET_PATH
    export CARGO_NET_OFFLINE=true PATH="$W/bin:$PATH"
    python3 x.py build --stage 1 library --target $H,x86_64-unknown-unaos,aarch64-unknown-unaos -j 6

`optimized-compiler-builtins = false` matters. Without it bootstrap compiles compiler-rt's C files into Rust's `compiler_builtins`, for UnaOS with
whatever `cc` is: here that was Linux's, whose code has a red zone. The objects are in the build folder here.

`compress-debuginfo = "off"` too: the source is a tarball, so bootstrap takes its `dist` defaults and hands rust-lld
`--compress-debug-sections=zlib`, which an lld without zlib refuses.

`tools` too: the same `dist` defaults mean `extended = true`, and without a list bootstrap makes every tool. In build 4 it would then, after the hosted
rustc is linked, compile `wasm-component-ld` for UnaOS (`compile.rs:2585`), which only `wasm32-wasip2` needs and nobody has checked for UnaOS. The line
only says which tools exist; a build of `library` or `compiler` makes none of them.

`$H` stays in `--target`: proc macros and build scripts need the Linux std.

| Part | Seen here |
| --- | --- |
| the same steps with Cranelift in the place of LLVM, x86_64, `lld = false`, `rust-lld` from PATH | passes: a Linux rustc with both targets built in; std, test and proc_macro for UnaOS |
| `optimized-compiler-builtins = false` | no C object for UnaOS is made any more |
| an outside `llvm-config`, `compress-debuginfo = "off"`, aarch64 std | not here; there, see above. Read here in bootstrap's `llvm.rs` and `config.rs` and in `compiler/rustc_llvm/build.rs` |

## 2. A hello for each

No C in it, so nothing of step 0 but `rust-lld`:

    R="$W/build/$H/stage1/bin/rustc"
    printf 'fn main() { println!("hello from {}", std::env::consts::ARCH); }\n' > "$W/hello.rs"
    for a in x86_64 aarch64; do "$R" -O --target $a-unknown-unaos "$W/hello.rs" -o "$W/hello-$a.ELF"; done

Expected: static PIEs (`Type: DYN`, no interpreter, every relocation relative), which the kernel puts where it likes. NOT RUN here with this rustc.
For a kernel without that loader: `-C link-args="--no-pie --image-base=0x10000200000"` (aarch64: `0x7840200000`), with the same std.
Before the flip to static PIE the default was that fixed address.

With C or C++ in the program, step 0's libraries go on the line, **before Rust's** (section 4, "One definition of each C name"). `crt1.o` brings the C library's
`_start` over std's weak one, and it runs the C++ constructors:

    mkdir -p "$W/bin"
    for X in x86_64-unknown-unaos aarch64-unknown-unaos; do ln -sf "$U/unaos/rustc/unaos-ld" "$W/bin/$X-ld"; done
    export UNAOS_CLANG="$O/install/bin/clang"

Then `"$R" --target $X ... -C linker="$W/bin/$X-ld"`. The script reads the target from its name, which must end in `-ld`: rustc sees from it that it is a linker and not
a compiler. The C half of `$V/unaos/llvm-libc/check/trial/build.sh` ran on the test kernel. Not libunwind: Rust's unwinder is the only one in such a program.

## 3. LLVM for UnaOS

**Step 0 does not give this.** Its LLVM libraries are Linux code; only the C and C++ libraries in it are for UnaOS. A second configuration is
needed, with step 0's clang as the compiler. rustc does not need clang on UnaOS; it needs `lld`, as the program `rust-lld`.

Outside x.py on purpose: its LLVM settings are for all targets at once. It asks for zlib everywhere, and `CMAKE_MODULE_PATH`, without which CMake
does not know UnaOS, would go to the Linux build too.

    X=x86_64-unknown-unaos BUILD="$W/llvm-unaos-build"               # or: X=aarch64-unknown-unaos BUILD="$W/llvm-unaos-build-aarch64"
    cmake -G Ninja -S "$O/src/llvm" -B "$BUILD" \
        -DCMAKE_SYSTEM_NAME=UnaOS -DCMAKE_SYSTEM_PROCESSOR="${X%%-*}" -DCMAKE_MODULE_PATH="$V/unaos/llvm-libc/cmake" \
        -DCMAKE_C_COMPILER="$O/install/bin/clang" -DCMAKE_CXX_COMPILER="$O/install/bin/clang++" \
        -DCMAKE_C_COMPILER_TARGET=$X -DCMAKE_CXX_COMPILER_TARGET=$X -DCMAKE_ASM_COMPILER_TARGET=$X \
        -DCMAKE_AR="$O/install/bin/llvm-ar" -DCMAKE_RANLIB="$O/install/bin/llvm-ranlib" \
        -DLLVM_NATIVE_TOOL_DIR="$O/build/bin" \
        -DCMAKE_BUILD_TYPE=Release -DLLVM_TARGETS_TO_BUILD="X86;AArch64" -DLLVM_ENABLE_PROJECTS=lld \
        -DLLVM_HOST_TRIPLE=$X -DLLVM_DEFAULT_TARGET_TRIPLE=$X \
        -DLLVM_ENABLE_ZLIB=OFF -DLLVM_ENABLE_ZSTD=OFF -DLLVM_ENABLE_LIBXML2=OFF -DLLVM_ENABLE_LIBEDIT=OFF \
        -DLLVM_VERSION_SUFFIX=-rust-1.101.0-nightly \
        -DLLVM_TOOL_LTO_BUILD=OFF -DLLVM_TOOL_REMARKS_SHLIB_BUILD=OFF -DLLVM_ENABLE_PLUGINS=OFF \
        -DLLVM_BUILD_TOOLS=OFF -DLLVM_BUILD_UTILS=OFF -DLLVM_INCLUDE_TESTS=OFF -DLLVM_INCLUDE_BENCHMARKS=OFF \
        -DLLVM_INCLUDE_EXAMPLES=OFF -DLLVM_INCLUDE_DOCS=OFF -DLLVM_PARALLEL_LINK_JOBS=1 \
        -DCMAKE_INSTALL_PREFIX="$W/llvm/$X/llvm"
    ninja -k 0 -C "$BUILD" -j 6 install 2>&1 | tee "$BUILD.log"

**aarch64** is the same line with the other `X`. rustc takes it when it is built with `--host aarch64-unknown-unaos` and `[target.aarch64-unknown-unaos]` has section 4's three lines.
Both builds know both processors, so either rustc compiles for both. Seen here: the configuration, clean; 2545 steps. Not compiled for aarch64 anywhere yet.

**`install` cannot end while one program does not link**; it needs `lld` and some small test programs of LLVM's. The libraries, headers and CMake files alone, which is all that rustc needs:

    ninja -k 0 -C "$BUILD" -j 6 install-llvm-libraries install-llvm-headers install-cmake-exports

No step of these links a program (listed with `ninja -n`). `ninja -C "$BUILD" lld` makes the linker, `$BUILD/bin/lld.ELF`.

**`LLVM_VERSION_SUFFIX`** is for the next LLVM builds, and for the Linux LLVM of step 0 as well (it goes on that cmake line, in `$V/unaos/llvm/build.sh`). The released compiler's LLVM calls itself
`23.1.4-rust-1.101.0-nightly`, as bootstrap builds it so; ours without the suffix says `23.1.4`. The text is in every object, and its length changes the numbers at the
end of ThinLTO's `.llvm.<number>` names (the cargo builder, CARGO-2.md section 6). What counts is that both LLVMs have the same one. Today both have
none, which needs no new build. **Leave the line out as long as the Linux LLVM is without it.**

**Done there for x86_64** (the kernel seat's report, `-j 6`, 1,011 s, 2.3 GB at most): every source file compiles, all 127 static libraries are made and the 71 that rustc
names are installed. One thing is left: `lld.ELF` does not link, because the C library had no double `sinh`, `cosh`, `tanh` and `erf` (`ConstantFolding.cpp`). Its builder writes them. x.py has `-j 6` everywhere: build 1 took 5.4 GB with it there.

`$O/build/bin`, not `install`: LLVM's build tools (`llvm-min-tblgen`) are not all installed. No `CMAKE_TRY_COMPILE_TARGET_TYPE`: the C library is there
now, so CMake's checks link real programs and get true answers. `-k 0` goes on past an error, so one run lists all that is missing.

The first two of the `LTO` line are the only shared libraries in this build, and UnaOS's platform file says that there are none. LLVM asks CMake to refuse them then
(policy CMP0164, `cmake/Modules/CMakePolicy.cmake:51`). CMake knows that policy since 3.30 and stops, as it did on their machine (finding 12); 3.28 here warns
and makes static ones. rustc and lld use neither: their LTO is the static `libLLVMLTO.a`. Plugins are off as in rustc's own bootstrap. `LLVM_ENABLE_PIC` stays on.

**Seen here**: the configuration alone, against the UnaOS C library with a stand-in compiler (clang 18, no libc++, the C++ library checks answered by hand). It
finishes without a word about shared libraries, `install` is 2548 steps with no shared library or module among them, and it finds `posix_spawn`, `dlopen`, `sigaltstack`, `setenv`, and no `flock`, `getrusage`, `futimens`, `getauxval`. Nothing was compiled.

`llvm/lib/Support` was where I expected the first errors. It compiles, `raw_socket_stream.cpp` with it.

**Order.** The clang whose default is static PIE (`exec-rmbp-llvmlibc` 2a3561b476), then this section, then a tree laid with the flipped Rust targets
in a new build folder, stage 1 std, and section 4. Never std or rustc from before and after Rust's flip in one build folder. No line here or in section 4 needs the fixed
address. LLVM's objects are position-independent whatever clang's default is: `LLVM_ENABLE_PIC` is on and gives every file `-fPIC`, the earlier clang made such code
by itself, `rustc_llvm`'s C++ gets `-fPIC` from the `cc` crate, `crt1.o` and the C library are `-fPIE`. So LLVM's libraries from an earlier clang should
link too; only `lld.ELF` would be at the fixed address. That is read in the sources, not linked. The linker says `recompile with -fPIC` if it is wrong.

## 4. rustc as a UnaOS program

`rustc_llvm` asks the **Linux** `llvm-config` for flags also when it builds for UnaOS, and puts the target's triple in the place of the host's in the
`-I` and `-L` paths. Hence `$W/llvm/<triple>/llvm` for both. Two faults on this way are mended in b0514ff9a8, not yet
run: `rustc_llvm` asked for `stdc++` where UnaOS has `c++`, and bootstrap did not know that programs end in `.ELF`.

The C library's start file belongs in programs only. As `rustflags` it also reaches `libstd.so`, which then does not link (tried here).
So a linker script of our own, `unaos/rustc/unaos-ld` (section 2 puts it in place): a program gets `crt1.o`, `-lc++ -lc -lm`, then what rustc gives, then
clang's helpers, and its map in `<program>.map`; a shared object gets only what rustc gives.

**One definition of each C name.** Rust's `compiler_builtins` has C names of its own for UnaOS, all weak: `memcpy`, `memmove`, `memset`, `memcmp`, `bcmp`, `strlen` by our line in
its `build.rs`, and the mathematics of libm, `sinh`, `cosh`, `tanh` and `erf` among them, because the target is not of the `unix` family (`src/math/mod.rs`, `partial_availability`). So a
program of Rust alone needs no C library, on purpose. Where a C library is there too, no name is ever defined twice in the program and the linker reports nothing: it takes the first archive
on its line that has the name. Our earlier script had the C library last, so C++ code got Rust's mathematics and Rust's `memcpy`. With the C library first, as above, each name that it has
is its own, for C++ and Rust alike. Tried with one program on x86_64 and the linker's map:

| | `sin`, `pow`, `memcpy`, `strlen` | `sinh`, `tanh` (not yet in that C library) |
| --- | --- | --- |
| no C library | compiler_builtins | compiler_builtins |
| C library last | compiler_builtins | compiler_builtins |
| C library first | the C library | compiler_builtins |

All three ran on the test kernel. A name that the C library lacks still comes from `compiler_builtins`, and the linker does not say so. **`unaos/rustc/c-names.sh` does**: it
reads the map, names each such function and ends with 1, unless `unaos/rustc/c-names.allow` has it with a reason. On that list are only the functions for Rust's
`f16` and `f128`, which our C library does not have. With the script as linker it named `sinh` and `tanh` in this program on both processors, and with the C library last also
`sin`, `pow`, `strlen` and four `mem` functions.
What begins with `_` it leaves out: the compiler's own helpers (`__udivti3` and such) are in both too, and clang's are last, so Rust's are taken.

In `bootstrap.toml`, `[target.x86_64-unknown-unaos]` gets three lines more, with `$W` written out:

    linker = "$W/bin/x86_64-unknown-unaos-ld"
    llvm-config = "$W/llvm/x86_64-unknown-unaos/llvm/bin/llvm-config"    # never started; only its folder counts
    llvm-has-rust-patches = true

Then:

    export UNAOS_CLANG="$O/install/bin/clang"
    python3 x.py build --stage 2 compiler --host x86_64-unknown-unaos --target x86_64-unknown-unaos -j 6
    find "$W/build" -path '*x86_64-unknown-unaos*' -name 'rustc*main*.map' -exec "$U/unaos/rustc/c-names.sh" {} +

The last line is the check, and `find` must have found a map: without one it prints nothing. With a C library from before `sinh`, `cosh`, `tanh` and `erf` it names those that LLVM uses.
Then the C library needs them; the list is not the place.

**The script was tried here** with cargo, both processors, with an empty `libc++.a` and a helper that answers for clang where the files are: a program gets the C library's `_start`, runs on the test kernel (x86_64) and catches a panic;
a shared object links without the C library. It names the flavour because rustc leaves that out for a linker whose name ends in `-ld`.

**Seen here, with Cranelift in the place of LLVM and no backend in the hosted rustc**: bootstrap picks the static `rustc_driver` by itself and compiles all of the
compiler for UnaOS, in 16 minutes with 2 jobs. The same again at 04bd179ddb, with
the package `rustc_driver_rlib` and static PIE as the default: 13 minutes, the same end. The last link fails on two names of std, `sys::thread::unaos::run` and `sys::pal::unaos::start`, which std
gives to `asm!` as symbols; Cranelift does not carry that out yet. LLVM does: the `rustc-main` that cargo builds with the nightly links.

NOT RUN: what bootstrap does after that link, and all of it with LLVM. After LLVM itself I expect trouble in the last link, from names that the C
library lacks; and from the size, one program with all of LLVM in it, against the kernel's program window.
`rust-lld` for UnaOS is `$W/llvm-unaos-build/bin/lld.ELF`; it goes beside that rustc as `lib/rustlib/x86_64-unknown-unaos/bin/rust-lld.ELF`.

## 5. A compiler built without bootstrap: `survey/rustc-env.sh`

The compiler takes its settings from variables at compile time. Those that are read with `option_env!` go missing without a word. The rustc in
`keep/` up to 31 December, 16:32, was built by cargo with a list of mine that lacked several, and as a dev build. The cargo builder found it: that rustc
used the old trait solver. The file now holds the whole list, taken from what `x.py build -vv` prints for the UnaOS compiler.

| Variable or setting | bootstrap | mine before | now |
| --- | --- | --- | --- |
| `CFG_DEFAULT_NEXT_SOLVER_GLOBALLY`, `CFG_DEFAULT_POLONIUS_NEXT` | 1 | **missing** | 1 |
| `CFG_VER_HASH`, `CFG_VER_DATE` | the commit, 2026-10-25 | **missing**: `-vV` said unknown | the same |
| `CFG_VIRTUAL_RUST_SOURCE_BASE_DIR`, `CFG_VIRTUAL_RUSTC_DEV_SOURCE_BASE_DIR` | `/rustc/<commit>`, `/rustc-dev/<commit>` | **missing**: no way back from the paths in std's metadata to its sources | the same |
| `-Ztrim-paths` and its variable | on: no path of the build machine in the compiler | **missing** | on |
| debug assertions, overflow checks in rustc | off | **on**, as in every dev build | off |
| `max_level_info` | on: no debug log calls in the compiler | **missing** | on |
| `-Zon-broken-pipe=kill` | on | **missing** | on |
| `REAL_LIBRARY_PATH_VAR` | `LD_LIBRARY_PATH` | `PATH` | the same. Read by `rustc_llvm` only |
| `CFG_RELEASE`, `CFG_RELEASE_CHANNEL`, `CFG_LIBDIR_RELATIVE`, `CFG_COMPILER_HOST_TRIPLE`, `RUSTC_INSTALL_BINDIR` | 1.101.0-nightly, nightly, lib, the target, bin | the same | the same |

What still differs from bootstrap, and why:

| | |
| --- | --- |
| `CFG_VERSION` | bootstrap adds " (built from a source tarball)". Ours is the released nightly's text, as rustc loads only libraries whose text is its own. **So the rustc of sections 1 and 4 does not load libraries that the installed nightly made, nor the other way** |
| `llvm`, `LLVM_*` | no LLVM is in it |
| `CFG_DEFAULT_CODEGEN_BACKEND` | `llvm`, as bootstrap would for a full one; it is not there, so `-Zcodegen-backend=dummy` is needed |
| optimisation level | 1 in `keep/`, for time; bootstrap 3. Nightlies also use one unit, thin LTO and jemalloc. Speed only |
| std inside it | built with the target's JSON file and `-Zbuild-std`, not by x.py |
| `RUSTC_FORCE_UNSTABLE`, `RUSTC_TLS_MODEL_INITIAL_EXEC`, `-Zdual-proc-macros`, `-Zannotate-moves`, `--cfg=windows_raw_dylib`, `__CARGO_DEFAULT_LIB_METADATA`, `-Zembed-metadata=no`, lints | how the crates are marked, named and checked while they are built; not what the compiler does |
| `CFG_DEFAULT_LINKER_SELF_CONTAINED_LLD_CC` | the nightly **for Linux** has it, for its own Linux target. bootstrap does not set it for one that runs on UnaOS |
| `CFG_OMIT_GIT_HASH`, `CFG_DISABLE_UNSTABLE_FEATURES`, `CFG_DEFAULT_LINKER`, `CFG_WASM_PANIC_UNWIND_DEFAULT`, `RUSTC_VERIFY_LLVM_IR`, `JEMALLOC_*` | not set by bootstrap in this configuration |

Every `env!` and `option_env!` in `compiler/` is in these two tables; the rest that rustc's build scripts read are `rustc_llvm`'s.

## 6. The toolchain as files on a UnaOS volume

bootstrap's `install` runs `sh install.sh` for each component, on the building machine. UnaOS has no shell for that and needs none: `DESTDIR` puts the finished
tree into a folder on Linux, and that folder goes on the volume. `dist` makes the same components as archives, each with its `install.sh`; UnaOS has no use for those.

After section 4, in the same shell and build folder. In `bootstrap.toml`, a new section (the list `tools` is there since section 1):

    [install]
    prefix = "/rust"         # any absolute path; nothing in the tree remembers it
    sysconfdir = "etc"

Then:

    export DESTDIR="$W/volume"
    python3 x.py install --stage 2 --host x86_64-unknown-unaos --target x86_64-unknown-unaos,aarch64-unknown-unaos -j 6
    unset DESTDIR
    # By hand: with an outside LLVM bootstrap brings no linker.
    D="$W/volume/rust/lib/rustlib"
    mkdir -p "$D/x86_64-unknown-unaos/bin"
    cp "$W/llvm-unaos-build/bin/lld.ELF" "$D/x86_64-unknown-unaos/bin/rust-lld.ELF"
    # Shell scripts, and lists of the building machine's paths.
    rm -f "$W/volume/rust/bin/"{rust-gdb,rust-gdbgui,rust-lldb} "$D/"{install.log,uninstall.sh,components,rust-installer-version} "$D/"manifest-*

It builds rustdoc, clippy and rustfmt first; TOOLS-1.md says what is known of them. For rustc and std alone:
`python3 x.py install --stage 2 --host ... --target ... compiler/rustc library/std rust-src`. That still builds rustdoc and the proc-macro server, unless `tools` lists neither.

What it gives, under `rust/`:

| Path | What | Size |
| --- | --- | --- |
| `bin/rustc.ELF` | the compiler, one static program with LLVM in it | 94 MB without LLVM (level 1, not stripped, here). On Linux compiler and LLVM together are 165 MB |
| `bin/rustdoc.ELF`, `bin/clippy-driver.ELF`, `bin/rustfmt.ELF` | each with the whole compiler in it | about as rustc (expected) |
| `bin/cargo-clippy.ELF`, `bin/cargo-fmt.ELF` | small; they start the two above | 1 to 2 MB on Linux |
| `libexec/rust-analyzer-proc-macro-srv` | for rust-analyzer alone; no `.ELF` | 1.6 MB on Linux |
| `lib/rustlib/x86_64-unknown-unaos/bin/rust-lld.ELF` | the linker, by hand | 12 MB on Linux |
| `lib/rustlib/x86_64-unknown-unaos/lib/`, `lib/rustlib/aarch64-unknown-unaos/lib/` | std and its crates, `.rlib` and `.rmeta` | 129 MB for x86_64, 61 files (made with Cranelift, here); 170 MB on Linux |
| `lib/rustlib/src/rust/library/` | rust-src: std's source, UnaOS's files and `unaos-abi` in it, with the crates it needs in `vendor/` | 74 MB, 3840 files |
| `lib/rustlib/etc/`, `share/man/`, `etc/target-spec-json-schema.json` | scripts for debuggers, two manual pages, a schema | small |
| `share/doc/rust/` | README, licences, `COPYRIGHT.html`, `COPYRIGHT-library.html` | 16 MB on Linux |

No `lib/*.so`, `gcc-ld/`, `rust-objcopy`, `wasm-component-ld`. rust-src has no links and no two names that differ only in case.

**How rustc finds its files there.** Its sysroot is two folders above its own path, which std's `current_exe` asks of the kernel (call 117). From it come `lib/rustlib/<target>/lib` and the
folder of `rust-lld`, which rustc puts first in the PATH of the linker it starts; std adds `.ELF`. So the tree works in any folder. It needs only that the kernel tells the true path
however the program was started, and that `bin/` and `lib/` stay together: a copy of `rustc.ELF` alone in `/apps` finds no std. Put `/rust/bin` into PATH, or start it by its path.

**build-std.** The kernel's lists compile core and alloc from `lib/rustlib/src/rust/library` with rustc alone. Nothing there needs the network.

**cargo.** The same way, from a tree that `unaos/cargo/lay.sh` laid in place of `unaos/rustc/lay.sh` (it does both), with `"cargo"` added to `tools`. It gives `bin/cargo.ELF`. That builder's CARGO files say what is known of it.

| Part | Seen here |
| --- | --- |
| `x.py install rust-src` with `DESTDIR` and this `[install]` | passes, 74 MB of files in the folder |
| the whole `install` line with these `tools`, `--dry-run`, for both targets | passes; its steps are rustc with rustdoc and the proc-macro server, both std, rustfmt, clippy, rust-src |
| `COPYRIGHT.html`, made for the rustc component | 14,340,642 bytes; the released one has 14,339,826 |
| the real `install` of rustc, std, clippy, rustfmt; the linker by hand; any of it on UnaOS | NOT RUN |

Two faults were found on this path and are mended: `COPYRIGHT.html` made from a source tarball named none of the vendored crates (10 KB in place of 14 MB), and
rustdoc looked for `rustc` without `.ELF`.
