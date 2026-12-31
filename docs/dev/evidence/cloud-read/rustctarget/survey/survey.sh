#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# cargo check of the Rust compiler's own crates for x86_64-unknown-unaos, against unaos/std. Fetches nothing.
# With --bare the first missing things show as errors; without it stubs.patch stands in for them, and any error is a
# NEW missing thing. Nothing here may be run or shipped: the stubs do nothing.
#
#   survey.sh [--bare] <rustc-src> <work-dir>      # work-dir must not exist; it takes about 4 GB
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
unaos="$(cd "$here/../../../../../../unaos" && pwd)"
bare=
[ "${1:-}" != --bare ] || { bare=1; shift; }
[ "$#" -eq 2 ] && [ ! -e "$2" ] || { echo "usage: $0 [--bare] <rustc-src> <new work-dir>" >&2; exit 2; }
src="$(cd "$1" && pwd)"
mkdir -p "$2"
w="$(cd "$2" && pwd)"
"$unaos/rustc/lay.sh" "$src" "$w/src"
"$unaos/std/lay.sh" "$w/std" > "$w/std.log" 2>&1 || { cat "$w/std.log" >&2; exit 1; }
if [ -f "$here/std-wanted.patch" ]; then
    # What the crates call and unaos/std does not have yet. Delete the file when it does.
    patch -d "$w/src/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/std-wanted.patch"
    patch -d "$w/std/toolchain/lib/rustlib/src/rust/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/std-wanted.patch"
fi
if [ -z "$bare" ]; then
    for c in ctrlc-3.5.1 libloading-0.9.0; do
        rm "$w/src/vendor/$c"
        cp -r "$src/vendor/$c" "$w/src/vendor/$c"
        chmod -R u+w "$w/src/vendor/$c"
        sed -i 's/"files":{[^}]*}/"files":{}/' "$w/src/vendor/$c/.cargo-checksum.json"
    done
    patch -d "$w/src" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/stubs.patch"
fi
# What bootstrap sets for these crates (src/bootstrap/src/core/build_steps/compile.rs, rustc_cargo_env). RUST_CHECK is
# its own way to check rustc_llvm without an LLVM.
export RUSTC="$w/std/toolchain/bin/rustc" CARGO_TARGET_DIR="$w/target" RUSTC_BOOTSTRAP=1 RUST_CHECK=1
export CFG_RELEASE=1.101.0-nightly CFG_RELEASE_CHANNEL=nightly CFG_VERSION="$(cat "$src/version")"
export CFG_COMPILER_HOST_TRIPLE=x86_64-unknown-unaos CFG_LIBDIR_RELATIVE=lib CFG_DEFAULT_CODEGEN_BACKEND=llvm
export RUSTC_INSTALL_BINDIR=bin REAL_LIBRARY_PATH_VAR=PATH DOC_RUST_LANG_ORG_CHANNEL=https://doc.rust-lang.org/nightly
cd "$w/src"
"$w/std/toolchain/bin/cargo" check --offline -j "${JOBS:-2}" --keep-going -Zjson-target-spec \
    -Zbuild-std=std,panic_abort --target "$unaos/x86_64-unknown-unaos.json" --features check_only,llvm -p rustc-main
