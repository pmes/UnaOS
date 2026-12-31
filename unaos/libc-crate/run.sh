#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build run.rs with the libc crate and the C library: a program for UnaOS that says what works. Fetches nothing.
#
#   unaos/libc-crate/run.sh <libc made by lay.sh> <sysroot> <x86_64|aarch64> <work-dir>
#
#   <sysroot>    made by unaos/llvm-libc/build.sh for that processor
#
# crt1.o is the C library's start: it takes the place of std's, and without it the library has no environment.
#
# CARGO and RUSTC: those of unaos/std/lay.sh. CC: the clang.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 4 ] || { echo "usage: $0 <libc made by lay.sh> <sysroot> <x86_64|aarch64> <work-dir>" >&2; exit 2; }
crate="$(cd "$1" && pwd)"
sysroot="$(cd "$2" && pwd)"
triple="$3-unknown-unaos"
lib="$sysroot/lib/$triple"
[ -f "$crate/src/new/unaos/mod.rs" ] || { echo "run.sh: $1 has no UnaOS in it" >&2; exit 1; }
mkdir -p "$4/libc-run"
cd "$4/libc-run"
"${CC:-clang}" --target="$triple" -D__unaos__ -std=c11 -O2 -Wall -fPIE -nostdlibinc -isystem "$sysroot/include/$triple" \
    -c "$here/run.c" -o "$3.o"
cat > Cargo.toml <<TOML
[package]
name = "libc-run"
version = "0.0.0"
edition = "2024"
[workspace]
[[bin]]
name = "libc-run"
path = "$here/run.rs"
[dependencies]
libc = { path = "$crate", default-features = false }
TOML
CARGO_TARGET_DIR=target "${CARGO:-cargo}" rustc --release --offline -Zbuild-std=std,panic_abort -Zjson-target-spec \
    --target "$here/../$triple.json" -- "-Clink-arg=$lib/crt1.o" "-Clink-arg=$PWD/$3.o" "-Clink-arg=$lib/libc.a"
ls "$PWD/target/$triple/release/"libc-run*
