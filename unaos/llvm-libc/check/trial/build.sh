#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Link Rust's std and LLVM's C library into one static program. The linker takes the C library's _start, which is
# strong, over std's, which is weak; std finds the C library's __cxa_thread_finalize and exit the same way.
#
#   check/trial/build.sh <std> <target.json> <crt1.o> <libc build> <work folder>
#
#   <std>         what unaos/std/lay.sh laid
#   <libc build>  has include/ and lib/libc.a, libm.a
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 5 ] || { echo "usage: $0 <std> <target.json> <crt1.o> <libc build> <work folder>" >&2; exit 2; }
std="$(realpath "$1")" target="$(realpath "$2")" crt1="$(realpath "$3")" libc="$(realpath "$4")"
mkdir -p "$5"
w="$(realpath "$5")"
# -D__unaos__, -fPIE, -fno-plt and -mno-red-zone are what clang's own target line for UnaOS says (unaos/llvm).
clang --target=x86_64-unknown-unaos -D__unaos__ -fPIE -fno-plt -mno-red-zone -O2 -Wall -nostdlibinc \
    -isystem "$libc/include" -c "$here/trial.c" -o "$w/trial.o"
cd "$here"
export RUSTC="$std/toolchain/bin/rustc" CARGO_TARGET_DIR="$w/target"
# Cargo does not see that the C library changed.
"$std/toolchain/bin/cargo" clean --quiet --offline --release --package trial --target "$target"
args="$crt1 $w/trial.o -L$libc/lib -lc -lm"
RUSTFLAGS="$(for a in $args; do printf -- '-Clink-arg=%s ' "$a"; done)" \
    "$std/toolchain/bin/cargo" build --release --offline --target "$target"
cp "$w/target/$(basename "$target" .json)/release/trial.ELF" "$w/trial.ELF"
echo "$w/trial.ELF"
