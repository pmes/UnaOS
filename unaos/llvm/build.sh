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

asked=(-DUNAOS_KERNEL_HEADERS="$(cd "$libc/kernel-headers" && pwd)" -DUNAOS_CMAKE_MODULES="$(cd "$libc/cmake" && pwd)"
    -DCMAKE_C_COMPILER="$(command -v "${CC:-cc}")" -DCMAKE_CXX_COMPILER="$(command -v "${CXX:-c++}")"
    -DCMAKE_INSTALL_PREFIX="$out/install")
command -v ld.lld > /dev/null && asked+=(-DLLVM_USE_LINKER=lld)
cache="$out/src/clang/cmake/caches/UnaOS.cmake"
# CMake keeps a value that is in its cache, whatever a cache file says now, and one that the cache file no longer has. So
# LLVM's build is configured without the old cache each time. That compiles nothing again.
rm -rf "$out/build/CMakeCache.txt" "$out/build/CMakeFiles"
# The libraries are builds inside it, with a cache each, the results of checks, and files about the compiler, and none of
# it is looked at again because a header or clang itself changed. They are made anew if anything differs.
settings="$out/build/unaos-settings"
want="$("$libc/source.sh" --hash) ${asked[*]}"
if [ -e "$out/build/runtimes" ] && [ "$(cat "$settings" 2> /dev/null)" = "$want" ]; then
    echo "libraries: same source and settings as in the last run; going on in their build folders"
else
    echo "libraries: another source or other settings than in the last run, or no last run; making their build folders anew"
    rm -rf "$out/build/runtimes" "$out/build"/{include,lib}/{x86_64,aarch64}-unknown-unaos \
        "$out/build"/lib/clang/*/lib/{x86_64,aarch64}-unknown-unaos
fi
mkdir -p "$out/build"
echo "$want" > "$settings"
# Stops the run if a build folder has another value than this run asked for.
readback() {
    (cd "$out/build" && cmake "${asked[@]}" -DFILE="$cache" -DPART="$1" -P "$here/readback.cmake") && return
    rm -f "$settings"
    exit 1
}
# The settings come before -C: CMake reads its arguments in order.
cmake -G Ninja -S "$out/src/llvm" -B "$out/build" "${asked[@]}" -C "$cache" -DLLVM_PARALLEL_LINK_JOBS="${LINKS:-2}"
readback top
# This builds clang first, if it is not there.
for part in builtins runtimes; do
    ninja -C "$out/build" -j "$jobs" $part-{x86_64,aarch64}-unknown-unaos-configure
    readback ${part^^}
done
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
    clangxx=("$out/install/bin/clang++" "--target=$triple" -O2 -Wall -std=c++20)
    # Each both ways, whatever the default is: for a fixed address, and as a static PIE.
    for name in hello files system net unwind; do
        "${clang[@]}" -no-pie "$libc/check/$name.c" -o "$out/$arch/$name.ELF"
        "${clang[@]}" -static-pie "$libc/check/$name.c" -o "$out/$arch/$name-pie.ELF"
    done
    "${clangxx[@]}" -no-pie "$libc/check/hello.cpp" -o "$out/$arch/hello-cxx.ELF"
    # The only check of a C++ exception in a position-independent program.
    "${clangxx[@]}" -static-pie "$libc/check/hello.cpp" -o "$out/$arch/hello-cxx-pie.ELF"
    # The default is the static PIE.
    "${clang[@]}" "$libc/check/hello.c" -o "$out/$arch/default"
    cmp "$out/$arch/default" "$out/$arch/hello-pie.ELF"
    rm "$out/$arch/default"
    # To compare with another machine. The libraries know the names of their source files, so <out-dir> must be the same.
    (cd "$out/$arch" && sha256sum -- *.ELF | tee SHA256SUMS)
done
echo "The programs in $out/{x86_64,aarch64} have their symbols, which a backtrace needs. -s leaves them out."
