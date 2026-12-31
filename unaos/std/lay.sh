#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Rust's own library/ tree with UnaOS in it, and a toolchain that builds programs from that tree (-Zbuild-std).
# Fetches nothing and leaves the installed toolchain as it was.
#
#   unaos/std/lay.sh <out-dir>            # out-dir must not exist, and must not be inside the repo
#
#   <out-dir>/library     the pinned nightly's library/ + unaos/std/library (our files) + std.patch (their lines).
#                         This is the tree as the Rust project would have it. Edit here; mkpatch.sh takes edits back.
#   <out-dir>/toolchain   bin/ and lib/ as hard links to the installed files (a copy if out-dir is on another disk),
#                         and its own rust-src made from the tree above.
#
# Build a program from its own folder with the lines printed at the end.
# The build stops if std's table of numbers differs from una-abi's (abi-check.sh). UNA_ABI=<file> compares with the
# una-abi lib.rs of another tree than this one.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 1 ] || { echo "usage: $0 <out-dir>" >&2; exit 2; }
out="$1"
[ ! -e "$out" ] || { echo "lay.sh: $out exists; name a new folder" >&2; exit 1; }
abi="${UNA_ABI:-$here/../crates/una-abi/src/lib.rs}"
[ -f "$abi" ] || { echo "lay.sh: no una-abi at $abi" >&2; exit 1; }
sys="$(cd "$here" && rustc --print sysroot)"
src=lib/rustlib/src/rust/library
[ -f "$sys/$src/std/src/lib.rs" ] || { echo "lay.sh: $sys has no rust-src" >&2; exit 1; }
mkdir -p "$out"
out="$(cd "$out" && pwd)"

# 1. The library tree.
cp -r "$sys/$src" "$out/library"
cp -r "$here/library/." "$out/library/"
# 3: the two agree, but the kernel does not have all of it yet.
"$here/abi-check.sh" "$abi" "$out/abi-check" || [ $? -eq 3 ]
patch -d "$out/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/std.patch"

# 2. A toolchain that has it.
t="$out/toolchain"
mkdir "$t"
for d in bin lib; do
    cp -al "$sys/$d" "$t/$d" 2>/dev/null || { rm -rf "${t:?}/$d"; cp -a "$sys/$d" "$t/$d"; }
done
rm -rf "${t:?}/$src"
cp -r "$out/library" "$t/$src"

# 3. Only in the toolchain's copy: std's outside crates come from library/vendor, where rust-src carries them. Cargo
#    would otherwise look in the user's registry and then on the network. The ones left out are used by std's own tests
#    and by nothing that is built here. Of the others cargo warns about each that a build does not use: three are for
#    std's feature `profiler`, five for its feature `backtrace`.
unused=" rand rand_core rand_xorshift "
lib="$t/$src"
names=" "
: > "$out/vendor.toml"
for c in "$lib"/vendor/*/Cargo.toml; do
    name="$(awk '/^\[package\]/{p=1;next} /^\[/{p=0} p && $1=="name"{gsub(/"/,"",$3); print $3; exit}' "$c")"
    case "$unused" in *" $name "*) continue ;; esac
    names="$names$name "
    echo "$name = { path = \"vendor/$(basename "$(dirname "$c")")\" }" >> "$out/vendor.toml"
done
grep -q '^\[patch.crates-io\]$' "$lib/Cargo.toml" || { echo "lay.sh: std's Cargo.toml has no [patch.crates-io]" >&2; exit 1; }
sed -i -e "/^\[patch.crates-io\]\$/r $out/vendor.toml" -e 's/^exclude = \[$/exclude = [\n  "vendor",/' "$lib/Cargo.toml"
awk -v names="$names" '
    /^\[\[package\]\]/ { ours = 0 }
    /^name = / { n = $3; gsub(/"/, "", n); ours = index(names, " " n " ") > 0 }
    ours && /^(source|checksum) = / { next }
    { print }' "$out/library/Cargo.lock" > "$lib/Cargo.lock"

echo "laid: $("$t/bin/rustc" --version) with std for unaos, in $t"
echo "build a program from its own folder with:"
echo "  export RUSTC=$t/bin/rustc CARGO_TARGET_DIR=<a folder outside the repo>"
# As the Rust project's own builds name std's files in what they produce, so that no build folder is in a program.
echo "  export RUSTFLAGS=--remap-path-prefix=$t/lib/rustlib/src/rust=/rustc/$("$t/bin/rustc" -vV | awk '/^commit-hash/{print $2}')"
echo "  $t/bin/cargo build --release --offline"
