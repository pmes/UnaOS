#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# cargo check of the Rust compiler's own crates for a UnaOS target, against unaos/std. Fetches nothing.
# Nothing is stood in for: an error is a missing thing. A check generates no code and links nothing.
#
#   survey.sh <rustc-src> <work-dir> [x86_64 | aarch64]    # work-dir must not exist; it takes about 4 GB
#
# On aarch64 blake3 compiles a C file: name a C compiler for the target and a C library's headers, as
# CC_aarch64_unknown_unaos=clang CFLAGS_aarch64_unknown_unaos="--target=aarch64-unknown-none-elf -isystem <include>"
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
unaos="$(cd "$here/../../../../../../unaos" && pwd)"
[ "$#" -ge 2 ] && [ ! -e "$2" ] || { echo "usage: $0 <rustc-src> <new work-dir> [x86_64 | aarch64]" >&2; exit 2; }
arch="${3:-x86_64}"
src="$(cd "$1" && pwd)"
mkdir -p "$2"
w="$(cd "$2" && pwd)"
"$unaos/rustc/lay.sh" "$src" "$w/src"
"$unaos/std/lay.sh" "$w/std" > "$w/std.log" 2>&1 || { cat "$w/std.log" >&2; exit 1; }
# What bootstrap sets for these crates (src/bootstrap/src/core/build_steps/compile.rs, rustc_cargo_env). RUST_CHECK is
# its own way to check rustc_llvm without an LLVM.
export RUSTC="$w/std/toolchain/bin/rustc" CARGO_TARGET_DIR="$w/target" RUSTC_BOOTSTRAP=1 RUST_CHECK=1
export CFG_RELEASE=1.101.0-nightly CFG_RELEASE_CHANNEL=nightly CFG_VERSION="$(cat "$src/version")"
export CFG_COMPILER_HOST_TRIPLE="$arch-unknown-unaos" CFG_LIBDIR_RELATIVE=lib CFG_DEFAULT_CODEGEN_BACKEND=llvm
export RUSTC_INSTALL_BINDIR=bin REAL_LIBRARY_PATH_VAR=PATH DOC_RUST_LANG_ORG_CHANNEL=https://doc.rust-lang.org/nightly
cd "$w/src"
"$w/std/toolchain/bin/cargo" check --offline -j "${JOBS:-2}" --keep-going -Zjson-target-spec \
    -Zbuild-std=std,panic_unwind,panic_abort --target "$unaos/$arch-unknown-unaos.json" --features check_only,llvm -p rustc-main
