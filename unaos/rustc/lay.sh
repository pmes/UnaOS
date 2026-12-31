#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The Rust project's whole source tree with UnaOS in it: the target built into rustc, and UnaOS's part of std.
# Fetches nothing and does not write to the source it is given.
#
#   unaos/rustc/lay.sh <rustc-src> <out-dir>     # out-dir must not exist, and must not be inside the repo
#   unaos/rustc/lay.sh --no-std <rustc-src> <out-dir>    only the target, without UnaOS's std
#
#   <rustc-src>  the source of the pinned nightly (rustc-nightly-src, whose git-commit-hash is COMMIT below)
#   <out-dir>    a copy of it + compiler/ and src/ here (our files) + rustc.patch (their lines),
#                + unaos/std/library in library/ + unaos/std/std.patch
#
# vendor/ and src/llvm-project are links to the source, not copies: nothing of ours is in them, and they are most of it.
# Edit the target in <out-dir>; mkpatch.sh takes edits back.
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
ln -s "$src/vendor" "$out/vendor"
ln -s "$src/src/llvm-project" "$out/src/llvm-project"

cp -r "$here/compiler" "$here/src" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/rustc.patch"
if [ -n "$std" ]; then
    cp -r "$here/../std/library/." "$out/library/"
    patch -d "$out/library" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/../std/std.patch"
fi
echo "laid: $(cat "$out/version"), with x86_64-unknown-unaos${std:+ and its std}, in $out"
