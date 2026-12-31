#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Link Rust's std and LLVM's C library into one static program. The linker takes the C library's _start, which is
# strong, over std's, which is weak; std finds the C library's __cxa_thread_finalize and exit the same way.
#
# compiler-rt's builtins are last on the line: the linker takes from them only what neither Rust's compiler_builtins nor
# the C library defined.
#
#   check/trial/build.sh <std> <target.json> <sysroot> <work folder>
#
#   <std>      what unaos/std/lay.sh laid
#   <sysroot>  <out-dir>/sysroot of build.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 4 ] || { echo "usage: $0 <std> <target.json> <sysroot> <work folder>" >&2; exit 2; }
std="$(realpath "$1")" target="$(realpath "$2")" sysroot="$(realpath "$3")"
mkdir -p "$4"
w="$(realpath "$4")"
triple=x86_64-unknown-unaos
lib="$sysroot/lib/$triple"
# -D__unaos__, -fPIE, -fno-plt and -mno-red-zone are what clang's own target line for UnaOS says (unaos/llvm).
clang --target=$triple -D__unaos__ -fPIE -fno-plt -mno-red-zone -O2 -Wall -nostdlibinc \
    -isystem "$sysroot/include/$triple" -c "$here/trial.c" -o "$w/trial.o"
cd "$here"
export RUSTC="$std/toolchain/bin/rustc" CARGO_TARGET_DIR="$w/target"
# Cargo does not see that the C library changed.
"$std/toolchain/bin/cargo" clean --quiet --offline --release --package trial --target "$target"
args="$lib/crt1.o $w/trial.o -L$lib -lc -lm -lclang_rt.builtins"
RUSTFLAGS="$(for a in $args; do printf -- '-Clink-arg=%s ' "$a"; done)" \
    "$std/toolchain/bin/cargo" build --release --offline --target "$target"
cp "$w/target/$(basename "$target" .json)/release/trial.ELF" "$w/trial.ELF"
echo "$w/trial.ELF"
