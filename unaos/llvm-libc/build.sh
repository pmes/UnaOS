#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build LLVM's C library for x86_64-unknown-unaos, and check/hello.c with it. Fetches nothing. Needs clang 18 or later
# with its cmake, ninja and python3 with yaml, 1 GB of disk, and a few minutes.
#
#   unaos/llvm-libc/build.sh <llvm-project> <out-dir>     # out-dir must not be inside the repo
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source; read only
#   <out-dir>/sysroot/include, <out-dir>/sysroot/lib/x86_64-unknown-unaos/{crt1.o,libc.a,libm.a}
#   <out-dir>/hello.ELF
#
# LLD=<file>: another linker than the nightly's rust-lld. Not LLD 18: it breaks static programs above 2 GiB.
# JOBS=<n>: compilers at once, 2 without it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <llvm-project> <out-dir>" >&2; exit 2; }
mkdir -p "$2"
out="$(cd "$2" && pwd)"
lld="${LLD:-$(cd "$here/.." && rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld}"
[ -x "$lld" ] || { echo "build.sh: no linker at $lld; name one in LLD" >&2; exit 1; }
triple=x86_64-unknown-unaos
[ -d "$out/src" ] || "$here/lay.sh" "$1" "$out/src"

# An installed clang does not know the name unaos and takes the target for a machine without a system. These are what
# clang's target for UnaOS does by itself (unaos/llvm): the macro, code for any address, calls that reach an absent weak
# function, and no red zone.
flags="-D__unaos__ -fPIE -fno-plt -mno-red-zone"
# The same bytes from any folder.
flags="$flags -ffile-prefix-map=$out/=/unaos/ -ffile-prefix-map=$here/=/unaos/"
cmake -G Ninja -S "$out/src/runtimes" -B "$out/build" -DCMAKE_BUILD_TYPE=MinSizeRel \
    -DLLVM_ENABLE_RUNTIMES="libc;compiler-rt" -DCMAKE_INSTALL_PREFIX="$out/sysroot" \
    -DCMAKE_SYSTEM_NAME=UnaOS -DCMAKE_MODULE_PATH="$here/cmake" -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY \
    -DCMAKE_C_COMPILER="${CC:-clang}" -DCMAKE_CXX_COMPILER="${CXX:-clang++}" \
    -DCMAKE_AR="$(command -v llvm-ar || echo /usr/lib/llvm-18/bin/llvm-ar)" \
    -DCMAKE_RANLIB="$(command -v llvm-ranlib || echo /usr/lib/llvm-18/bin/llvm-ranlib)" \
    -DCMAKE_C_COMPILER_TARGET=$triple -DCMAKE_CXX_COMPILER_TARGET=$triple -DCMAKE_ASM_COMPILER_TARGET=$triple \
    -DCMAKE_C_FLAGS="$flags -idirafter $here/kernel-headers" -DCMAKE_ASM_FLAGS="$flags" \
    -DCMAKE_CXX_FLAGS="$flags -idirafter $here/kernel-headers" \
    -DLLVM_DEFAULT_TARGET_TRIPLE=$triple -DLIBC_TARGET_TRIPLE=$triple -DLIBC_KERNEL_HEADERS="$here/kernel-headers" \
    -DLLVM_LIBC_FULL_BUILD=ON -DLLVM_INCLUDE_TESTS=OFF -DLIBC_INCLUDE_DOCS=OFF \
    -DLLVM_LIBC_INCLUDE_SCUDO=ON -DCOMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC=ON \
    -DCOMPILER_RT_SANITIZERS_TO_BUILD=scudo_standalone -DCOMPILER_RT_SCUDO_STANDALONE_BUILD_SHARED=OFF \
    -DCOMPILER_RT_DEFAULT_TARGET_ONLY=ON -DCOMPILER_RT_BUILD_{GWP_ASAN,XRAY,LIBFUZZER,PROFILE,MEMPROF,ORC,CTX_PROFILE}=OFF \
    > "$out/cmake.log" 2>&1 || { tail -30 "$out/cmake.log" >&2; exit 1; }
ninja -C "$out/build" -j "${JOBS:-2}" libc libm libc-startup > "$out/ninja.log" || { tail -30 "$out/ninja.log" >&2; exit 1; }
ninja -C "$out/build" install-libc >> "$out/ninja.log" || { tail -30 "$out/ninja.log" >&2; exit 1; }
cp -r "$here/kernel-headers/." "$out/sysroot/include/"

root="$out/sysroot" lib="$out/sysroot/lib/$triple"
# shellcheck disable=SC2086
"${CC:-clang}" --target=$triple $flags -O2 -Wall -nostdlibinc -isystem "$root/include" -c "$here/check/hello.c" -o "$out/hello.o"
"$lld" -flavor gnu -static --image-base=0x10000200000 -z max-page-size=0x1000 -z stack-size=0x100000 --gc-sections \
    --strip-all "$lib/crt1.o" "$out/hello.o" -L"$lib" -lc -lm -o "$out/hello.ELF"
echo "$out/hello.ELF"
