#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Build mymacros.rs and threadend.rs as proc macros for x86_64-unknown-unaos and let a rustc that is a UnaOS program expand it, on the
# std builder's test kernel (Linux, not UnaOS). No code is generated. The macros and std are recorded for the target's
# name and not for the JSON file, as the target built into rustc has it: a rustc refuses crates of another target.
#
#   run.sh <std work dir of unaos/std/lay.sh> <rustc-main.ELF> <tk2.py with call 98> <new dir>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
unaos="$(cd "$here/../../../../../../unaos" && pwd)"
[ "$#" -eq 4 ] && [ ! -e "$4" ] || { echo "usage: $0 <std> <rustc-main.ELF> <tk2.py> <new dir>" >&2; exit 2; }
std="$(cd "$1" && pwd)"; rustc="$(realpath "$2")"; tk="$(realpath "$3")"
mkdir -p "$4"; w="$(cd "$4" && pwd)"
export RUSTC="$std/toolchain/bin/rustc" RUSTC_BOOTSTRAP=1 RUST_TARGET_PATH="$unaos"
unset RUSTUP_TOOLCHAIN
mkdir -p "$w/empty/src" "$w/root/sysroot/bin" "$w/root/m/deps"
printf '[package]\nname="empty"\nversion="0.0.0"\nedition="2024"\n[workspace]\n' > "$w/empty/Cargo.toml"
echo '#![no_std]' > "$w/empty/src/lib.rs"
(cd "$w/empty" && RUSTFLAGS=-Zunstable-options CARGO_TARGET_DIR="$w/target" "$std/toolchain/bin/cargo" build --release \
    --offline -j "${JOBS:-2}" -Zbuild-std=std,proc_macro,panic_unwind,panic_abort --target x86_64-unknown-unaos)
find "$w/target/x86_64-unknown-unaos/release/build" -name 'lib*.r*' ! -name 'libempty*' -exec cp {} "$w/root/m/deps/" \;
cp "$rustc" "$w/root/sysroot/bin/rustc"
cp "$here"/*.rs "$w/root/m/"
cd "$w/root/m"
with=()
for c in proc_macro std core alloc compiler_builtins panic_unwind; do
    with+=(--extern "noprelude:$c=$(ls deps/lib"$c"-*.rmeta)" --extern "noprelude:$c=$(ls deps/lib"$c"-*.rlib)")
done
for m in mymacros threadend; do
    "$RUSTC" --edition 2024 --crate-type proc-macro --crate-name "$m" -O --target x86_64-unknown-unaos \
        -Zunstable-options -L dependency=deps "${with[@]}" "$m.rs"
done
libstd="$(ls deps/libstd-*.rmeta)"
for s in usesmacro macropanics macrotype usesthreadend; do
    echo "== $s"
    LIMIT=250 python3 "$tk" "$w/root" /sysroot/bin/rustc -Zunstable-options -Zcodegen-backend=dummy --edition 2024 \
        --target x86_64-unknown-unaos --emit=metadata -L dependency=/m/deps --extern "std=/m/$libstd" \
        --extern mymacros=/m/libmymacros.so --extern threadend=/m/libthreadend.so \
        -C incremental=/m/inc --out-dir /m "/m/$s.rs"
done
