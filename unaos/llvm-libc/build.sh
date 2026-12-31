#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build LLVM's C library and compiler-rt's builtins for UnaOS, and check/hello.c with them; with --cxx libunwind,
# libc++abi and libc++ too, and check/hello.cpp. Fetches nothing. Needs clang 18 or later, cmake 3.20, ninja and python3
# with yaml, 1 GB of disk, and a few minutes. --cxx needs clang 21 or later: libc++'s headers are an error in clang 18.
#
#   unaos/llvm-libc/build.sh [--arch aarch64] [--cxx] <llvm-project> <out-dir>     # out-dir must not be inside the repo
#
#   --arch          x86_64 without it
#   <llvm-project>  src/llvm-project of the Rust project's pinned source; read only
#   <out-dir>/sysroot/include/<arch>-unknown-unaos, <out-dir>/sysroot/lib/<arch>-unknown-unaos/{crt1.o,libc.a,libm.a,libclang_rt.builtins.a}
#   <out-dir>/{hello,files,system,net,unwind}{,-pie}.ELF (for a fixed address, and as static PIEs), <out-dir>/hello-cxx{,-pie}.ELF
#
# It is for a check without a toolchain of our own. A toolchain gets its C library from unaos/llvm/build.sh alone. A second
# run into the same <out-dir> takes the source of this checkout and builds what changed.
#
# CC=, CXX=: another clang than the one in PATH.
# LLD=<file>: another linker than the nightly's rust-lld. Not LLD 18: it breaks static programs above 2 GiB.
# JOBS=<n>: compilers at once, 2 without it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cxx= arch=x86_64
while :; do
    case "${1:-}" in
        --cxx) cxx=1; shift ;;
        --arch) arch="${2:-}"; shift 2 ;;
        *) break ;;
    esac
done
[ "$#" -eq 2 ] || { echo "usage: $0 [--arch x86_64|aarch64] [--cxx] <llvm-project> <out-dir>" >&2; exit 2; }
cc="${CC:-clang}" cxxc="${CXX:-clang++}"
command -v "$cc" > /dev/null || { echo "build.sh: no $cc; name a clang in CC" >&2; exit 1; }
cc="$(command -v "$cc")" cxxc="$(command -v "$cxxc" || echo "$cxxc")"
if [ -n "$cxx" ] && [ "$("$cxxc" -dumpversion | cut -d. -f1)" -lt 21 ]; then
    echo "build.sh: libc++ needs clang 21 or later, and $cxxc is $("$cxxc" -dumpversion); name one in CC and CXX" >&2
    exit 1
fi
mkdir -p "$2"
out="$(cd "$2" && pwd)"
lld="${LLD:-$(cd "$here/.." && rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld}"
[ -x "$lld" ] || { echo "build.sh: no linker at $lld; name one in LLD" >&2; exit 1; }
triple=$arch-unknown-unaos
include="$out/sysroot/include/$triple" lib="$out/sysroot/lib/$triple"
"$here/source.sh" "$here/lay.sh" ${cxx:+--cxx} "$1" "$out/src"

# An installed clang does not know the name unaos and takes the target for a machine without a system. These are what
# clang's target for UnaOS does by itself (unaos/llvm): the macro, code for any address, calls that reach an absent weak
# function, and no red zone (which aarch64 never has).
flags="-D__unaos__ -fPIE -fno-plt"
case "$arch" in
    x86_64) flags="$flags -mno-red-zone" fixed="--image-base=0x10000200000" link= ;;
    aarch64) flags="$flags -mno-outline-atomics" fixed="--image-base=0x7840200000" link="--fix-cortex-a53-843419" ;;
    *) echo "build.sh: no UnaOS on $arch" >&2; exit 2 ;;
esac
# The tree's own clang does know it.
if "$cc" --target=$triple -dM -E -x c /dev/null | awk '/ __unaos__ /{f=1} END{exit !f}'; then
    flags=
fi
# The same bytes from any folder.
flags="$flags -ffile-prefix-map=$out/=/unaos/ -ffile-prefix-map=$here/=/unaos/"
# The clang's own, else this machine's: either makes an archive of objects.
tool() { command -v "$("$cc" -print-prog-name="llvm-$1")" || command -v "llvm-$1" || command -v "$1"; }
triples="-DCMAKE_C_COMPILER_TARGET=$triple -DCMAKE_CXX_COMPILER_TARGET=$triple -DCMAKE_ASM_COMPILER_TARGET=$triple"
# compiler-rt looks for an LLVM with find_package. The machine's own is another version, and not for this target.
common=(-DCMAKE_INSTALL_PREFIX="$out/sysroot" -DCMAKE_DISABLE_FIND_PACKAGE_LLVM=ON
    -DCMAKE_SYSTEM_NAME=UnaOS -DCMAKE_MODULE_PATH="$here/cmake" -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY
    -DCMAKE_C_COMPILER="$cc" -DCMAKE_CXX_COMPILER="$cxxc"
    -DCMAKE_AR="$(tool ar)" -DCMAKE_RANLIB="$(tool ranlib)"
    $triples -DCOMPILER_RT_DEFAULT_TARGET_ONLY=ON -DLLVM_ENABLE_PER_TARGET_RUNTIME_DIR=ON)
run() { # <log> <command...>
    local log="$out/$1.log"
    shift
    "$@" >> "$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
}
rm -f "$out"/{cmake,ninja,builtins}.log
# An install removes nothing: what an earlier source had stays without this.
rm -rf "$out/sysroot"

# A check for a library only makes an archive here, so it finds every library. What it would have found:
absent=(-DLIBCXX_HAS_{PTHREAD,RT,ATOMIC,GCC,GCC_S}_LIB=OFF -DLIBCXXABI_HAS_{PTHREAD,DL,GCC,GCC_S}_LIB=OFF
    -DLIBUNWIND_HAS_{PTHREAD,DL,GCC,GCC_S}_LIB=OFF -DCOMPILER_RT_HAS_{GCC,GCC_S}_LIB=OFF
    -DCOMPILER_RT_HAS_LIB{ATOMIC,DL,RT,PTHREAD,EXECINFO,CXX,STDCXX,UNWIND}=OFF)
present=(-DLIBCXXABI_HAS_C_LIB=ON -DLIBCXXABI_HAS_CXA_THREAD_ATEXIT_IMPL=ON -DLIBUNWIND_HAS_C_LIB=ON
    -DCOMPILER_RT_HAS_LIB{C,M}=ON)

library=("${common[@]}" "${absent[@]}" "${present[@]}" -DCMAKE_BUILD_TYPE=MinSizeRel
    -DLLVM_ENABLE_RUNTIMES="libc;compiler-rt${cxx:+;libunwind;libcxxabi;libcxx}"
    -DCMAKE_C_FLAGS="$flags -idirafter $here/kernel-headers" -DCMAKE_ASM_FLAGS="$flags"
    -DCMAKE_CXX_FLAGS="$flags -idirafter $here/kernel-headers"
    -DLLVM_DEFAULT_TARGET_TRIPLE=$triple -DLIBC_TARGET_TRIPLE=$triple -DLIBC_KERNEL_HEADERS="$here/kernel-headers"
    -DLLVM_LIBC_FULL_BUILD=ON -DLLVM_INCLUDE_TESTS=OFF -DLIBC_INCLUDE_DOCS=OFF
    -DLLVM_LIBC_INCLUDE_SCUDO=ON -DCOMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC=ON
    -DCOMPILER_RT_SANITIZERS_TO_BUILD=scudo_standalone -DCOMPILER_RT_SCUDO_STANDALONE_BUILD_SHARED=OFF
    -DCOMPILER_RT_BUILD_{BUILTINS,GWP_ASAN,XRAY,LIBFUZZER,PROFILE,MEMPROF,ORC,CTX_PROFILE}=OFF
    -DRUNTIMES_USE_LIBC=llvm-libc
    -DLIBUNWIND_ENABLE_SHARED=OFF -DLIBUNWIND_USE_COMPILER_RT=ON
    -DLIBCXXABI_ENABLE_SHARED=OFF -DLIBCXXABI_USE_COMPILER_RT=ON -DLIBCXXABI_USE_LLVM_UNWINDER=ON
    -DLIBCXXABI_ENABLE_STATIC_UNWINDER=OFF
    -DLIBCXX_ENABLE_SHARED=OFF -DLIBCXX_USE_COMPILER_RT=ON -DLIBCXX_CXX_ABI=libcxxabi
    -DLIBCXX_ENABLE_STATIC_ABI_LIBRARY=ON -DLIBCXX_INCLUDE_BENCHMARKS=OFF -DLIBCXX_ENABLE_TIME_ZONE_DATABASE=OFF)
# The builtins have a build of their own, as in every LLVM toolchain, and take nothing from a C library. The installed
# clang would look for headers in this machine's /usr/include, so it is told to look nowhere. Function multi-versioning reads the processor's registers,
# which the kernel does not let a program do.
bflags="$flags -nostdlibinc -ffreestanding"
builtins=("${common[@]}" -DCMAKE_BUILD_TYPE=Release -DCOMPILER_RT_BAREMETAL_BUILD=ON -DCOMPILER_RT_DISABLE_AARCH64_FMV=ON
    -DLLVM_CMAKE_DIR="$out/src/llvm/cmake/modules"
    -DCMAKE_C_FLAGS="$bflags" -DCMAKE_CXX_FLAGS="$bflags" -DCMAKE_ASM_FLAGS="$bflags")

# CMake keeps what it once found out: values, the results of checks, files about the compiler. So a build folder is only
# used again by a run with the same source and the same settings.
settings="$out/unaos-settings"
want="$("$here/source.sh" --hash) $("$cc" --version | head -1) ${library[*]} ${builtins[*]}"
if [ "$(cat "$settings" 2> /dev/null)" = "$want" ]; then
    echo "same source and settings as in the last run; going on in $out/build and $out/build-builtins"
else
    echo "another source or other settings than in the last run, or no last run; making $out/build and $out/build-builtins anew"
    rm -rf "$out/build" "$out/build-builtins"
fi
echo "$want" > "$settings"
# <log> <source> <build folder> <the values asked for...>; stops if the folder has another one afterwards.
configure() {
    run "$1" cmake -G Ninja -S "$2" -B "$3" "${@:4}"
    (cd "$3" && cmake "${@:4}" -DPART=top -P "$here/../llvm/readback.cmake") || { rm -f "$settings"; exit 1; }
}
configure cmake "$out/src/runtimes" "$out/build" "${library[@]}"
run ninja ninja -C "$out/build" -j "${JOBS:-2}" libc libm libc-startup
run ninja ninja -C "$out/build" -j "${JOBS:-2}" install-libc
cp -r "$here/kernel-headers/." "$include/"

configure builtins "$out/src/compiler-rt/lib/builtins" "$out/build-builtins" "${builtins[@]}"
run builtins ninja -C "$out/build-builtins" -j "${JOBS:-2}" install

if [ -n "$cxx" ]; then
    run ninja ninja -C "$out/build" -j "${JOBS:-2}" install-unwind
    run ninja ninja -C "$out/build" -j "${JOBS:-2}" install-cxxabi install-cxx
fi

for name in hello files system net unwind; do
    # shellcheck disable=SC2086
    "$cc" --target=$triple $flags -O2 -Wall -nostdlibinc -isystem "$include" -c "$here/check/$name.c" -o "$out/$name.o"
done
link="-flavor gnu -static --eh-frame-hdr $link -z max-page-size=0x1000 -z stack-size=0x100000"
for name in hello files system net unwind; do
    # shellcheck disable=SC2086
    "$lld" $link $fixed "$lib/crt1.o" "$out/$name.o" -L"$lib" -lc -lm -lclang_rt.builtins -o "$out/$name.ELF"
    echo "$out/$name.ELF"
done
# The kernel relocates it, so its start code is the same.
for name in hello files system net unwind; do
    # shellcheck disable=SC2086
    "$lld" $link -pie --no-dynamic-linker -z text "$lib/crt1.o" "$out/$name.o" -L"$lib" -lc -lm -lclang_rt.builtins \
        -o "$out/$name-pie.ELF"
    echo "$out/$name-pie.ELF"
done
if [ -n "$cxx" ]; then
    # shellcheck disable=SC2086
    "$cxxc" --target=$triple $flags -O2 -Wall -std=c++20 -nostdinc++ -nostdlibinc \
        -isystem "$include/c++/v1" -isystem "$out/sysroot/include/c++/v1" -isystem "$include" \
        -c "$here/check/hello.cpp" -o "$out/hello-cxx.o"
    # shellcheck disable=SC2086
    "$lld" $link $fixed "$lib/crt1.o" "$out/hello-cxx.o" -L"$lib" -lc++ -lunwind -lc -lm \
        -lclang_rt.builtins -o "$out/hello-cxx.ELF"
    echo "$out/hello-cxx.ELF"
    # The only check of a C++ exception in a position-independent program.
    # shellcheck disable=SC2086
    "$lld" $link -pie --no-dynamic-linker -z text "$lib/crt1.o" "$out/hello-cxx.o" -L"$lib" -lc++ -lunwind -lc -lm \
        -lclang_rt.builtins -o "$out/hello-cxx-pie.ELF"
    echo "$out/hello-cxx-pie.ELF"
fi
