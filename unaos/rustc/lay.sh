#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The Rust project's whole source tree with UnaOS in it: the target built into rustc, UnaOS's part of std, and UnaOS's
# part of the crates from crates.io that rustc uses.
# Fetches nothing and does not write to the source it is given.
#
#   unaos/rustc/lay.sh <rustc-src> <out-dir>     # out-dir must not exist, and must not be inside the repo
#   unaos/rustc/lay.sh --no-std <rustc-src> <out-dir>    only the target, without UnaOS's std
#
#   <rustc-src>  the source of the pinned nightly (rustc-nightly-src, whose git-commit-hash is COMMIT below)
#   <out-dir>    a copy of it + compiler/ and src/ here (our files) + rustc.patch (their lines),
#                + unaos/std/library in library/ + unaos/std/std.patch,
#                + vendor/ here in vendor/ (our files in a crate's own folders) + vendor.patch (the crate's lines)
#
# Only the vendored crates that have a folder in vendor/ here are copies; the others and src/llvm-project are links to
# the source. Edit in <out-dir>; mkpatch.sh takes edits back. For another vendored crate: replace its link in <out-dir>
# by a copy, and give it a folder in vendor/ here.
set -euo pipefail
COMMIT=76456a688bc0ed897fa23a677d4ddb5b3fdb575a
here="$(cd "$(dirname "$0")" && pwd)"
std=1
[ "${1:-}" != --no-std ] || { std=; shift; }
[ "$#" -eq 2 ] || { echo "usage: $0 [--no-std] <rustc-src> <out-dir>" >&2; exit 2; }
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
for c in "$here"/vendor/*/; do
    c="$(basename "$c")"
    [ -d "$src/vendor/$c" ] || { echo "lay.sh: $src has no vendor/$c" >&2; exit 1; }
    rm "$out/vendor/$c"
    cp -r "$src/vendor/$c" "$out/vendor/$c"
    chmod -R u+w "$out/vendor/$c"
    # Cargo compares each file named here with its sum. The crate's own sum stays: Cargo.lock has it.
    sed -i 's/"files":{[^}]*}/"files":{}/' "$out/vendor/$c/.cargo-checksum.json"
done
cp -r "$here/vendor" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/vendor.patch"
ln -s "$src/src/llvm-project" "$out/src/llvm-project"

cp -r "$here/compiler" "$here/src" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/rustc.patch"
if [ -n "$std" ]; then
    cp -r "$here/../std/library/." "$out/library/"
    patch -d "$out/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/../std/std.patch"
fi
echo "laid: $(cat "$out/version"), with x86_64-unknown-unaos${std:+ and its std}, in $out"
