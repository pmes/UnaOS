# BUILD-1: rustc with LLVM, on the bigger machine

For the kernel seat's machine (20 processors, 22 GB, clang 21, cmake 4.2.3, ninja), where `unaos/llvm/build.sh` has finished ("step 0").
Four builds, in this order: std for both targets with a Linux rustc that has LLVM (1); a hello for each (2); LLVM as a library **for UnaOS** (3);
rustc as a UnaOS program (4). Each says what was seen to work here. The machine here has 4 processors and was not to build LLVM.

    U=<this repo>                                 # with unaos/rustc and unaos/llvm-libc; absolute paths, all of them
    S=<the pinned source>/rustc-nightly-src       # read only
    O=<bench root>/exec/scratch/llvmbuild         # step 0: has src, build, install
    T=<the pinned nightly>                        # .../toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu
    W=<a new folder on O's file system>           # its path must not contain "x86_64-unknown-linux-gnu"
    H=x86_64-unknown-linux-gnu
    C="$O/install/bin/llvm-config"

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
    build-dir = "$W/build"
    optimized-compiler-builtins = false
    [llvm]
    download-ci-llvm = false
    [rust]
    download-rustc = false
    lld = false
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
    python3 x.py build --stage 1 library --target $H,x86_64-unknown-unaos,aarch64-unknown-unaos -j 16

`optimized-compiler-builtins = false` matters. Without it bootstrap compiles compiler-rt's C files into Rust's `compiler_builtins`, for UnaOS with
whatever `cc` is: here that was Linux's, whose code has a red zone. The objects are in the build folder here.

`$H` stays in `--target`: proc macros and build scripts need the Linux std.

| Part | Seen here |
| --- | --- |
| the same steps with Cranelift in the place of LLVM, x86_64, `lld = false`, `rust-lld` from PATH | passes: a Linux rustc with both targets built in; std, test and proc_macro for UnaOS |
| an outside `llvm-config`, `cc = clang` for UnaOS, `optimized-compiler-builtins = false` | NOT RUN: read in bootstrap's `llvm.rs` and `config.rs` and in `compiler/rustc_llvm/build.rs` |
| aarch64 std from x.py | NOT RUN (dry run only); `cargo check` of the whole compiler for it passes |

## 2. A hello for each

No C in it, so nothing of step 0 but `rust-lld`:

    R="$W/build/$H/stage1/bin/rustc"
    printf 'fn main() { println!("hello from {}", std::env::consts::ARCH); }\n' > "$W/hello.rs"
    for a in x86_64 aarch64; do "$R" -O --target $a-unknown-unaos "$W/hello.rs" -o "$W/hello-$a.ELF"; done

Expected: static, no interpreter, at 0x10000200000 and 0x7840200000. NOT RUN here with this rustc.

With C or C++ in the program, step 0's libraries go on the line, as in `unaos/llvm-libc/check/trial/build.sh`, whose C half ran on the test kernel.
`crt1.o` brings the C library's `_start` over std's weak one, and it runs the C++ constructors:

    X=x86_64-unknown-unaos
    CRT="$("$O/install/bin/clang" --target=$X -print-file-name=crt1.o)"; L="$(dirname "$CRT")"
    B="$("$O/install/bin/clang" --target=$X -print-libgcc-file-name)"
    "$R" ... -Clink-arg="$CRT" -Clink-arg=-L"$L" -Clink-arg=-lc++ -Clink-arg=-lc -Clink-arg=-lm -Clink-arg="$B"

Both prints must be files that exist. Not libunwind: Rust's unwinder is the only one in such a program.

## 3. LLVM for UnaOS

**Step 0 does not give this.** Its LLVM libraries are Linux code; only the C and C++ libraries in it are for UnaOS. A second configuration is
needed, with step 0's clang as the compiler. rustc does not need clang on UnaOS; it needs `lld`, as the program `rust-lld`.

Outside x.py on purpose: its LLVM settings are for all targets at once. It asks for zlib everywhere, and `CMAKE_MODULE_PATH`, without which CMake
does not know UnaOS, would go to the Linux build too.

    cmake -G Ninja -S "$O/src/llvm" -B "$W/llvm-unaos-build" \
        -DCMAKE_SYSTEM_NAME=UnaOS -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_MODULE_PATH="$U/unaos/llvm-libc/cmake" \
        -DCMAKE_C_COMPILER="$O/install/bin/clang" -DCMAKE_CXX_COMPILER="$O/install/bin/clang++" \
        -DCMAKE_C_COMPILER_TARGET=$X -DCMAKE_CXX_COMPILER_TARGET=$X -DCMAKE_ASM_COMPILER_TARGET=$X \
        -DCMAKE_AR="$O/install/bin/llvm-ar" -DCMAKE_RANLIB="$O/install/bin/llvm-ranlib" \
        -DLLVM_NATIVE_TOOL_DIR="$O/build/bin" \
        -DCMAKE_BUILD_TYPE=Release -DLLVM_TARGETS_TO_BUILD="X86;AArch64" -DLLVM_ENABLE_PROJECTS=lld \
        -DLLVM_HOST_TRIPLE=$X -DLLVM_DEFAULT_TARGET_TRIPLE=$X \
        -DLLVM_ENABLE_ZLIB=OFF -DLLVM_ENABLE_ZSTD=OFF -DLLVM_ENABLE_LIBXML2=OFF -DLLVM_ENABLE_LIBEDIT=OFF \
        -DLLVM_BUILD_TOOLS=OFF -DLLVM_BUILD_UTILS=OFF -DLLVM_INCLUDE_TESTS=OFF -DLLVM_INCLUDE_BENCHMARKS=OFF \
        -DLLVM_INCLUDE_EXAMPLES=OFF -DLLVM_INCLUDE_DOCS=OFF -DLLVM_PARALLEL_LINK_JOBS=2 \
        -DCMAKE_INSTALL_PREFIX="$W/llvm/$X/llvm"
    ninja -k 0 -C "$W/llvm-unaos-build" -j 14 install 2>&1 | tee "$W/llvm-unaos.log"

`$O/build/bin`, not `install`: LLVM's build tools (`llvm-min-tblgen`) are not all installed. No `CMAKE_TRY_COMPILE_TARGET_TYPE`: the C library is there
now, so CMake's checks link real programs and get true answers. `-k 0` goes on past an error, so one run lists all that is missing.

**Seen here**: the configuration alone, against the UnaOS C library with a stand-in compiler (clang 18, no libc++, the C++ library checks answered by hand). It
finishes, `install` is 2551 steps, and it finds `posix_spawn`, `dlopen`, `sigaltstack`, `setenv`, and no `flock`, `getrusage`, `futimens`, `getauxval`. Nothing was compiled.

**What I expect to fail first: `llvm/lib/Support`.** Its names compared with the headers and the `libc.a` built here from `exec-rmbp-llvmlibc`. LLVM uses these without asking:

| Missing in our C library | Used in |
| --- | --- |
| `pwd.h`, `getpwnam_r`, `getpwuid_r` | `Unix/Path.inc`: `~user` in paths; the home folder |
| `sys/statvfs.h`, `statvfs`, `fstatvfs` | `Unix/Path.inc`: free space, "is this a local disk" |
| `struct flock` for `F_SETLK`, `F_SETLKW` | `Unix/Path.inc`: `tryLockFile`, `lockFile`, `unlockFile`. LLVM locks whole files only, which the kernel can (call 118) |
| `umask` | `Unix/Path.inc`: `getUmask` |
| `sys/un.h` | `raw_socket_stream.cpp`, always compiled |
| `O_NONBLOCK` | `Unix/Jobserver.inc` |
| `environ` as a variable | `Unix/Path.inc`, `Unix/Program.inc` |

The list is from names; the compiler may find more.

## 4. rustc as a UnaOS program

`rustc_llvm` asks the **Linux** `llvm-config` for flags also when it builds for UnaOS, and puts the target's triple in the place of the host's in the
`-I` and `-L` paths. Hence `$W/llvm/<triple>/llvm` for both. Two faults on this way are mended in b0514ff9a8, not yet
run: `rustc_llvm` asked for `stdc++` where UnaOS has `c++`, and bootstrap did not know that programs end in `.ELF`.

In `bootstrap.toml`, `[target.x86_64-unknown-unaos]` gets these lines more, with `$W`, `$CRT`, `$L` and `$B` written out:

    llvm-config = "$W/llvm/x86_64-unknown-unaos/llvm/bin/llvm-config"    # never started; only its folder counts
    llvm-has-rust-patches = true
    rustflags = ["-Clink-arg=$CRT", "-Clink-arg=-L$L", "-Clink-arg=-lc", "-Clink-arg=-lm", "-Clink-arg=$B"]

    python3 x.py build --stage 2 compiler --host x86_64-unknown-unaos --target x86_64-unknown-unaos -j 16

NOT RUN with LLVM. Expected after LLVM itself: `rustflags` also reach the links of `libstd.so` and of proc macros for UnaOS, where `crt1.o` may not
belong; names that the C library lacks, at the last link; and the size: one static program with LLVM in it, against the kernel's program window.
`rust-lld` for UnaOS is `$W/llvm-unaos-build/bin/lld.ELF`; it goes beside rustc in `lib/rustlib/x86_64-unknown-unaos/bin/rust-lld.ELF`.
