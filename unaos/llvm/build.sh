#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build the toolchain: clang and lld for this machine from the tree with UnaOS in it, and with that clang, for
# x86_64-unknown-unaos and aarch64-unknown-unaos, compiler-rt's builtins, the C library, libunwind, libc++abi and
# libc++; then both hellos with nothing but `clang --target=<arch>-unknown-unaos`. Fetches nothing.
#
#   unaos/llvm/build.sh <llvm-project> <out-dir>     # out-dir must not be inside the repo; a second run goes on
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source; read only
#   <out-dir>/install/bin/clang, <out-dir>/<arch>/*.ELF
#
# Needs cmake 3.20, ninja, python3 with yaml, and a C++ compiler: GCC 7.4 or clang 5 at the least.
# CC=, CXX=      the first compiler; cc and c++ without them
# JOBS=<n>       compilers at once: one for each 1.5 GB of memory, no more than there are processors
# LINKS=<n>      links at once, 2 without it
#
# Measured, clang and lld alone: 3,638 steps, 36 minutes with JOBS=6 LINKS=1 on a machine that was building six other
# things, at most 4.0 GB of memory; the build folder takes 4.1 GB. The libraries then take under two minutes for each
# processor, and the installed toolchain 323 MB.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
libc="$here/../llvm-libc"
[ "$#" -eq 2 ] || { echo "usage: $0 <llvm-project> <out-dir>" >&2; exit 2; }
mkdir -p "$2"
out="$(cd "$2" && pwd)"
[ -d "$out/src" ] || "$here/lay.sh" "$1" "$out/src"
jobs="${JOBS:-$(awk -v n="$(nproc)" '/^MemTotal/{m = int($2 / 1572864); print m < 1 ? 1 : m < n ? m : n}' /proc/meminfo)}"
# The libraries are builds inside this one, which do not see its -j.
export CMAKE_BUILD_PARALLEL_LEVEL="$jobs"

lld=()
command -v ld.lld > /dev/null && lld=(-DLLVM_USE_LINKER=lld)
# The two folders come before -C: CMake reads its arguments in order.
cmake -G Ninja -S "$out/src/llvm" -B "$out/build" \
    -DUNAOS_KERNEL_HEADERS="$(cd "$libc/kernel-headers" && pwd)" -DUNAOS_CMAKE_MODULES="$(cd "$libc/cmake" && pwd)" \
    -C "$out/src/clang/cmake/caches/UnaOS.cmake" \
    -DCMAKE_C_COMPILER="${CC:-cc}" -DCMAKE_CXX_COMPILER="${CXX:-c++}" "${lld[@]}" \
    -DLLVM_PARALLEL_LINK_JOBS="${LINKS:-2}" -DCMAKE_INSTALL_PREFIX="$out/install"
ninja -C "$out/build" -j "$jobs"
ninja -C "$out/build" -j "$jobs" install

for arch in x86_64 aarch64; do
    mkdir -p "$out/$arch"
    triple="$arch-unknown-unaos"
    cp -r "$libc/kernel-headers/." "$out/install/include/$triple/"
    clang=("$out/install/bin/clang" "--target=$triple" -O2 -Wall)
    "${clang[@]}" "$libc/check/hello.c" -o "$out/$arch/hello.ELF"
    "${clang[@]}" "$libc/check/files.c" -o "$out/$arch/files.ELF"
    "${clang[@]}" "$libc/check/system.c" -o "$out/$arch/system.ELF"
    "${clang[@]}" "$libc/check/unwind.c" -o "$out/$arch/unwind.ELF"
    "${clang[@]}" -static-pie "$libc/check/hello.c" -o "$out/$arch/hello-pie.ELF"
    "${clang[@]}" -static-pie "$libc/check/unwind.c" -o "$out/$arch/unwind-pie.ELF"
    "$out/install/bin/clang++" "--target=$triple" -O2 -Wall -std=c++20 "$libc/check/hello.cpp" -o "$out/$arch/hello-cxx.ELF"
    # The only check of a C++ exception in a position-independent program.
    "$out/install/bin/clang++" "--target=$triple" -static-pie -O2 -Wall -std=c++20 "$libc/check/hello.cpp" \
        -o "$out/$arch/hello-cxx-pie.ELF"
    ls "$out/$arch"/*.ELF
done
