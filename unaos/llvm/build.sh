#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build the toolchain: clang and lld for this machine from the tree with UnaOS in it, and with that clang, for
# x86_64-unknown-unaos and aarch64-unknown-unaos, compiler-rt's builtins, the C library, libunwind, libc++abi and
# libc++; then both hellos with nothing but `clang --target=<arch>-unknown-unaos`. Fetches nothing.
#
#   unaos/llvm/build.sh <llvm-project> <out-dir>     # out-dir must not be inside the repo; a second run goes on
#   unaos/llvm/build.sh --runtimes-only <llvm-project> <out-dir>
#
# The second is THE way to bring a changed C library into the toolchain: it builds the builtins, the C library and the
# C++ libraries again where their source changed, and puts them into <out-dir>/install in place of the old ones. It
# stops if the compiler's own source changed too: then the first is needed. Either way the source is this checkout's.
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source; read only
#   <out-dir>/install/bin/clang, <out-dir>/<arch>/*.ELF
#
# Needs cmake 3.20, ninja, python3 with yaml, and a C++ compiler: GCC 7.4 or clang 5 at the least.
# CC=, CXX=      the first compiler; cc and c++ without them
# JOBS=<n>       compilers at once: one for each 1.5 GB of memory, no more than there are processors
# LINKS=<n>      links at once, 2 without it
#
# Measured, all of it from an empty folder: 2,346 seconds with JOBS=6 LINKS=1 on a machine that was building other things
# too, at most 3.8 GB of memory. The build folder takes 4.0 GB, the source 1.3 GB and the installed toolchain 2.8 GB.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
libc="$here/../llvm-libc"
runtimes_only=
[ "${1:-}" != --runtimes-only ] || { runtimes_only=1; shift; }
[ "$#" -eq 2 ] || { echo "usage: $0 [--runtimes-only] <llvm-project> <out-dir>" >&2; exit 2; }
mkdir -p "$2"
out="$(cd "$2" && pwd)"
# What the installed clang and lld were built from.
built="$out/install/unaos-compiler"
compiler="$("$libc/source.sh" --hash-compiler)"
if [ -n "$runtimes_only" ] && [ "$(cat "$built" 2> /dev/null)" != "$compiler" ]; then
    echo "build.sh: $out/install has no clang from this checkout's source; run it without --runtimes-only" >&2
    exit 1
fi
"$libc/source.sh" "$here/lay.sh" "$1" "$out/src"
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
# An install removes nothing: what an earlier source had stays without this.
fresh() { rm -rf "$out/install"/{include,lib}/{x86_64,aarch64}-unknown-unaos; }
if [ -n "$runtimes_only" ]; then
    ninja -C "$out/build" -j "$jobs" builtins runtimes
    fresh
    ninja -C "$out/build" -j "$jobs" install-builtins install-runtimes
else
    ninja -C "$out/build" -j "$jobs"
    fresh
    rm -f "$built"
    ninja -C "$out/build" -j "$jobs" install
    echo "$compiler" > "$built"
fi
# Which source the libraries are from: unaos/llvm-libc/source.sh --hash says the same in the checkout they came from.
"$libc/source.sh" --hash > "$out/install/unaos-source"

for arch in x86_64 aarch64; do
    mkdir -p "$out/$arch"
    triple="$arch-unknown-unaos"
    cp -r "$libc/kernel-headers/." "$out/install/include/$triple/"
    clang=("$out/install/bin/clang" "--target=$triple" -O2 -Wall)
    "${clang[@]}" "$libc/check/hello.c" -o "$out/$arch/hello.ELF"
    "${clang[@]}" "$libc/check/files.c" -o "$out/$arch/files.ELF"
    "${clang[@]}" "$libc/check/system.c" -o "$out/$arch/system.ELF"
    "${clang[@]}" "$libc/check/net.c" -o "$out/$arch/net.ELF"
    "${clang[@]}" "$libc/check/unwind.c" -o "$out/$arch/unwind.ELF"
    "${clang[@]}" -static-pie "$libc/check/hello.c" -o "$out/$arch/hello-pie.ELF"
    "${clang[@]}" -static-pie "$libc/check/unwind.c" -o "$out/$arch/unwind-pie.ELF"
    "$out/install/bin/clang++" "--target=$triple" -O2 -Wall -std=c++20 "$libc/check/hello.cpp" -o "$out/$arch/hello-cxx.ELF"
    # The only check of a C++ exception in a position-independent program.
    "$out/install/bin/clang++" "--target=$triple" -static-pie -O2 -Wall -std=c++20 "$libc/check/hello.cpp" \
        -o "$out/$arch/hello-cxx-pie.ELF"
    ls "$out/$arch"/*.ELF
done
