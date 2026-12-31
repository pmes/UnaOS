#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# TOOLS-1.md: does each Rust tool compile as a UnaOS program? cargo check, on Linux, without bootstrap and LLVM.
#
#   tools.sh <laid> <std> <work> <x86_64|aarch64> [rustdoc rustfmt clippy srv rust-analyzer]
#
#   <laid>  from unaos/rustc/lay.sh. rust-analyzer also needs the crates of unaos/cargo in it
#   <std>   from unaos/std/lay.sh
#   <work>  a new folder, 3 GB
#   LIBC_HEADERS=<include/<arch>-unknown-unaos of unaos/llvm-libc>  only for aarch64: blake3's C includes them
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
unaos="$(cd "$here" && git rev-parse --show-toplevel)/unaos"
export src="$(cd "$1" && pwd)" arch="$4"
std="$(cd "$2" && pwd)"; mkdir -p "$3"; work="$(cd "$3" && pwd)"; shift 4
[ "$#" -gt 0 ] || set -- rustdoc rustfmt clippy srv
. "$here/rustc-env.sh"
target="$arch-unknown-unaos"
export RUSTC="$std/toolchain/bin/rustc" DOC_RUST_LANG_ORG_CHANNEL=https://doc.rust-lang.org/nightly
export "CC_${target//-/_}=clang" "AR_${target//-/_}=llvm-ar" \
    "CFLAGS_${target//-/_}=--target=$arch-unknown-none-elf ${LIBC_HEADERS:+-isystem $LIBC_HEADERS}"
check() {
    "$std/toolchain/bin/cargo" check --offline -j "${JOBS:-2}" -Zjson-target-spec \
        -Zbuild-std=std,panic_unwind,panic_abort,proc_macro,test --target "$unaos/$target.json" "$@"
}

cd "$src"
RUST_CHECK=1 check --target-dir "$work/rustc" --features check_only,llvm,max_level_info,driver_rlib -p rustc-main
# What a sysroot with rustc-dev has: the compiler's crates, found by name. Not std's, which each check makes itself.
crates="$work/crates-$arch"
rm -rf "$crates"; mkdir "$crates"
ln "$work/rustc/$target"/debug/build/*/*/out/lib*.rmeta "$crates/"
find "$work/rustc/debug/build" -path '*/out/lib*.so' -exec ln -f {} "$crates/" \;
for c in core alloc std proc_macro test std_detect panic_unwind panic_abort unwind compiler_builtins sysroot \
    rustc_std_workspace_core rustc_std_workspace_alloc rustc_std_workspace_std; do rm -f "$crates/lib$c"-*.rmeta; done
cat > "$work/rustc.sh" <<EOF
#!/bin/bash
case " \$* " in
    *" --target "*) case "\${CARGO_MANIFEST_DIR:-}" in "$src"/src/librustdoc|"$src"/src/tools/*) set -- "\$@" -L "$crates" ;; esac ;;
esac
exec "$std/toolchain/bin/rustc" "\$@"
EOF
chmod +x "$work/rustc.sh"
export RUSTC="$work/rustc.sh"
# rust-analyzer's workspace has another profile, and rustc refuses crates whose dependencies differ.
ra=(--config profile.dev.debug=2 --config profile.dev.package.miniz_oxide.opt-level=0)
for t in "$@"; do
    case "$t" in
        rustdoc) cd "$src"; check --target-dir "$work/tools" -p rustdoc-tool ;;
        rustfmt) cd "$src"; check --target-dir "$work/tools" -p rustfmt-nightly ;;
        clippy) cd "$src"; check --target-dir "$work/tools" -p clippy ;;
        srv) cd "$src/src/tools/rust-analyzer"; check --target-dir "$work/tools" "${ra[@]}" -p proc-macro-srv-cli --features in-rust-tree ;;
        rust-analyzer) cd "$src/src/tools/rust-analyzer"; check --target-dir "$work/tools" "${ra[@]}" -p rust-analyzer ;;
    esac
    echo "$t for $target: passes"
done
