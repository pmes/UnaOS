#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build LLVM's C library and compiler-rt's builtins for x86_64-unknown-unaos, and check/hello.c with them; with --cxx
# libunwind, libc++abi and libc++ too, and check/hello.cpp. Fetches nothing. Needs clang 18 or later, cmake, ninja and
# python3 with yaml, 1 GB of disk, and a few minutes.
#
#   unaos/llvm-libc/build.sh [--cxx] <llvm-project> <out-dir>     # out-dir must not be inside the repo
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source; read only
#   <out-dir>/sysroot/include/x86_64-unknown-unaos, <out-dir>/sysroot/lib/x86_64-unknown-unaos/{crt1.o,libc.a,libm.a,libclang_rt.builtins.a}
#   <out-dir>/hello.ELF, <out-dir>/hello-cxx.ELF
#
# LLD=<file>: another linker than the nightly's rust-lld. Not LLD 18: it breaks static programs above 2 GiB.
# JOBS=<n>: compilers at once, 2 without it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cxx=
[ "${1:-}" != --cxx ] || { cxx=1; shift; }
[ "$#" -eq 2 ] || { echo "usage: $0 [--cxx] <llvm-project> <out-dir>" >&2; exit 2; }
mkdir -p "$2"
out="$(cd "$2" && pwd)"
lld="${LLD:-$(cd "$here/.." && rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld}"
[ -x "$lld" ] || { echo "build.sh: no linker at $lld; name one in LLD" >&2; exit 1; }
triple=x86_64-unknown-unaos
include="$out/sysroot/include/$triple" lib="$out/sysroot/lib/$triple"
[ -d "$out/src" ] || "$here/lay.sh" ${cxx:+--cxx} "$1" "$out/src"

# An installed clang does not know the name unaos and takes the target for a machine without a system. These are what
# clang's target for UnaOS does by itself (unaos/llvm): the macro, code for any address, calls that reach an absent weak
# function, and no red zone.
flags="-D__unaos__ -fPIE -fno-plt -mno-red-zone"
# The same bytes from any folder.
flags="$flags -ffile-prefix-map=$out/=/unaos/ -ffile-prefix-map=$here/=/unaos/"
triples="-DCMAKE_C_COMPILER_TARGET=$triple -DCMAKE_CXX_COMPILER_TARGET=$triple -DCMAKE_ASM_COMPILER_TARGET=$triple"
common=(-G Ninja -DCMAKE_INSTALL_PREFIX="$out/sysroot"
    -DCMAKE_SYSTEM_NAME=UnaOS -DCMAKE_MODULE_PATH="$here/cmake" -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY
    -DCMAKE_C_COMPILER="${CC:-clang}" -DCMAKE_CXX_COMPILER="${CXX:-clang++}"
    -DCMAKE_AR="$(command -v llvm-ar || echo /usr/lib/llvm-18/bin/llvm-ar)"
    -DCMAKE_RANLIB="$(command -v llvm-ranlib || echo /usr/lib/llvm-18/bin/llvm-ranlib)"
    $triples -DCOMPILER_RT_DEFAULT_TARGET_ONLY=ON -DLLVM_ENABLE_PER_TARGET_RUNTIME_DIR=ON)
run() { # <log> <command...>
    local log="$out/$1.log"
    shift
    "$@" >> "$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
}
rm -f "$out"/{cmake,ninja,builtins}.log

run cmake cmake "${common[@]}" -S "$out/src/runtimes" -B "$out/build" -DCMAKE_BUILD_TYPE=MinSizeRel \
    -DLLVM_ENABLE_RUNTIMES="libc;compiler-rt${cxx:+;libunwind;libcxxabi;libcxx}" \
    -DCMAKE_C_FLAGS="$flags -idirafter $here/kernel-headers" -DCMAKE_ASM_FLAGS="$flags" \
    -DCMAKE_CXX_FLAGS="$flags -idirafter $here/kernel-headers" \
    -DLLVM_DEFAULT_TARGET_TRIPLE=$triple -DLIBC_TARGET_TRIPLE=$triple -DLIBC_KERNEL_HEADERS="$here/kernel-headers" \
    -DLLVM_LIBC_FULL_BUILD=ON -DLLVM_INCLUDE_TESTS=OFF -DLIBC_INCLUDE_DOCS=OFF \
    -DLLVM_LIBC_INCLUDE_SCUDO=ON -DCOMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC=ON \
    -DCOMPILER_RT_SANITIZERS_TO_BUILD=scudo_standalone -DCOMPILER_RT_SCUDO_STANDALONE_BUILD_SHARED=OFF \
    -DCOMPILER_RT_BUILD_{BUILTINS,GWP_ASAN,XRAY,LIBFUZZER,PROFILE,MEMPROF,ORC,CTX_PROFILE}=OFF \
    -DRUNTIMES_USE_LIBC=llvm-libc \
    -DLIBUNWIND_ENABLE_SHARED=OFF -DLIBUNWIND_USE_COMPILER_RT=ON \
    -DLIBCXXABI_ENABLE_SHARED=OFF -DLIBCXXABI_USE_COMPILER_RT=ON -DLIBCXXABI_USE_LLVM_UNWINDER=ON \
    -DLIBCXXABI_ENABLE_STATIC_UNWINDER=OFF \
    -DLIBCXX_ENABLE_SHARED=OFF -DLIBCXX_USE_COMPILER_RT=ON -DLIBCXX_CXX_ABI=libcxxabi \
    -DLIBCXX_ENABLE_STATIC_ABI_LIBRARY=OFF -DLIBCXX_INCLUDE_BENCHMARKS=OFF -DLIBCXX_ENABLE_TIME_ZONE_DATABASE=OFF
run ninja ninja -C "$out/build" -j "${JOBS:-2}" libc libm libc-startup
run ninja ninja -C "$out/build" install-libc
cp -r "$here/kernel-headers/." "$include/"

# The builtins have a build of their own, as in every LLVM toolchain. The installed clang would look for headers in this
# machine's /usr/include, so they come after the C library's.
bflags="$flags -nostdlibinc -isystem $include"
run builtins cmake "${common[@]}" -S "$out/src/compiler-rt/lib/builtins" -B "$out/build-builtins" \
    -DCMAKE_BUILD_TYPE=Release -DCOMPILER_RT_BAREMETAL_BUILD=ON -DLLVM_CMAKE_DIR="$out/src/llvm/cmake/modules" \
    -DCMAKE_C_FLAGS="$bflags" -DCMAKE_CXX_FLAGS="$bflags" -DCMAKE_ASM_FLAGS="$bflags"
run builtins ninja -C "$out/build-builtins" -j "${JOBS:-2}" install

if [ -n "$cxx" ]; then
    run ninja ninja -C "$out/build" -j "${JOBS:-2}" install-unwind install-cxxabi install-cxx
fi

# shellcheck disable=SC2086
"${CC:-clang}" --target=$triple $flags -O2 -Wall -nostdlibinc -isystem "$include" -c "$here/check/hello.c" -o "$out/hello.o"
"$lld" -flavor gnu -static --image-base=0x10000200000 -z max-page-size=0x1000 -z stack-size=0x100000 --gc-sections \
    --strip-all "$lib/crt1.o" "$out/hello.o" -L"$lib" -lc -lm -lclang_rt.builtins -o "$out/hello.ELF"
echo "$out/hello.ELF"
