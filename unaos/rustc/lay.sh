#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The Rust project's whole source tree with UnaOS in it: its two targets built into rustc, UnaOS's part of std, and UnaOS's
# part of the crates from crates.io that rustc, rustdoc, rustfmt, clippy and the proc-macro server use. Three of these
# walk folders with same-file, whose part is in unaos/cargo: to build the tools, lay with unaos/cargo/lay.sh.
# Fetches nothing and does not write to the source it is given.
#
#   unaos/rustc/lay.sh <rustc-src> <out-dir>     # out-dir must not exist, and must not be inside the repo
#   unaos/rustc/lay.sh --no-std <rustc-src> <out-dir>    only the targets, without UnaOS's std
#   unaos/rustc/lay.sh --static-pie <rustc-src> <out-dir>    with static-pie.patch: the targets as they will be when the
#                                kernel relocates programs. Not a tree for mkpatch.sh
#
#   <rustc-src>  the source of the pinned nightly (rustc-nightly-src, whose git-commit-hash is COMMIT below)
#   <out-dir>    a copy of it + compiler/ and src/ here (our files) + rustc.patch (their lines),
#                + unaos/std/library in library/ + unaos/std/std.patch,
#                + vendor/ here in vendor/ (our files in a crate's own folders) + vendor.patch (the crate's lines),
#                + libloading's from unaos/dynload, + libc's from unaos/libc-crate (the C library's names, for stacker in rustdoc),
#                + the three UnaOS crates that these use, in vendor/ as if crates.io had them (it does not yet): unaos-abi
#                from unaos/std/library, unaos-dl from unaos/dynload, dynobj_core from unaos/libs/sys
#
# Only the vendored crates that have UnaOS in them are copies; the others and src/llvm-project are links to the source.
# To build LLVM as a UnaOS program, replace that last link by one to a tree that unaos/llvm/lay.sh lays.
# Edit in <out-dir>; mkpatch.sh takes edits back. For another vendored crate: give it a folder in vendor/ here and lay again.
set -euo pipefail
COMMIT=76456a688bc0ed897fa23a677d4ddb5b3fdb575a
here="$(cd "$(dirname "$0")" && pwd)"
std=1
pie=
case "${1:-}" in
    --no-std) std=; shift ;;
    --static-pie) pie=1; shift ;;
esac
[ "$#" -eq 2 ] || { echo "usage: $0 [--no-std | --static-pie] <rustc-src> <out-dir>" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$2"
[ ! -e "$out" ] || { echo "lay.sh: $out exists; name a new folder" >&2; exit 1; }
[ "$(cat "$src/git-commit-hash")" = "$COMMIT" ] || { echo "lay.sh: $src is not $COMMIT" >&2; exit 1; }
mkdir -p "$out"
out="$(cd "$out" && pwd)"

(cd "$src" && tar cf - --exclude=./vendor --exclude=./src/llvm-project .) | tar xf - -C "$out"
chmod -R u+w "$out"
mkdir "$out/vendor"
ln -s "$src"/vendor/* "$out/vendor/"
ln -s "$src/src/llvm-project" "$out/src/llvm-project"
own() {
    [ -d "$src/vendor/$1" ] || { echo "lay.sh: $src has no vendor/$1" >&2; exit 1; }
    rm "$out/vendor/$1"
    cp -r "$src/vendor/$1" "$out/vendor/$1"
    chmod -R u+w "$out/vendor/$1"
    # Cargo compares each file named here with its sum. The crate's own sum stays: Cargo.lock has it.
    sed -i 's/"files":{[^}]*}/"files":{}/' "$out/vendor/$1/.cargo-checksum.json"
}
for c in "$here"/vendor/*/; do own "$(basename "$c")"; done
cp -r "$here/vendor" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/vendor.patch"
own libloading-0.9.0
cp -r "$here/../dynload/libloading/src" "$out/vendor/libloading-0.9.0/"
patch -d "$out/vendor/libloading-0.9.0" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/../dynload/libloading.patch"
rm "$out/vendor/libc-0.2.191"
"$here/../libc-crate/lay.sh" "$src/vendor/libc-0.2.191" "$out/vendor/libc-0.2.191" > /dev/null
sed -i 's/"files":{[^}]*}/"files":{}/' "$out/vendor/libc-0.2.191/.cargo-checksum.json"
for c in std/library/unaos-abi dynload/unaos-dl libs/sys/dynobj_core; do
    v="$out/vendor/$(basename "$c")-0.1.0"
    mkdir "$v"
    cp -r "$here/../$c/src" "$v/"
    sed -E 's/^([a-z_-]+) = \{ path = "[^"]*" \}$/\1 = "0.1"/' "$here/../$c/Cargo.toml" > "$v/Cargo.toml"
    echo '{"files":{}}' > "$v/.cargo-checksum.json"
done

cp -r "$here/compiler" "$here/src" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/rustc.patch"
[ -z "$pie" ] || patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/static-pie.patch"
if [ -n "$std" ]; then
    cp -r "$here/../std/library/." "$out/library/"
    patch -d "$out/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/../std/std.patch"
fi
echo "laid: $(cat "$out/version"), with the UnaOS targets${std:+ and their std}, in $out"
