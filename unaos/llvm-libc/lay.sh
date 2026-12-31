#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The parts of the LLVM project's source tree that build its C library, with UnaOS in them. Fetches nothing, builds
# nothing, and does not write to the source it is given. unaos/llvm/lay.sh lays the whole tree, this and clang.
#
#   unaos/llvm-libc/lay.sh <llvm-project> <out-dir>       # out-dir must not exist, and must not be inside the repo
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source (its git-commit-hash is COMMIT below)
#   <out-dir>       a copy of what the build reads + libc/ and compiler-rt/ here (our files) + llvm-libc.patch (theirs)
#
# Edit in <out-dir>; mkpatch.sh takes edits back.
set -euo pipefail
COMMIT=76456a688bc0ed897fa23a677d4ddb5b3fdb575a
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <llvm-project> <out-dir>" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$2"
[ ! -e "$out" ] || { echo "lay.sh: $out exists; name a new folder" >&2; exit 1; }
[ "$(cat "$src/../../git-commit-hash")" = "$COMMIT" ] || { echo "lay.sh: $src is not from $COMMIT" >&2; exit 1; }
mkdir -p "$out"
out="$(cd "$out" && pwd)"

(cd "$src" && tar cf - libc compiler-rt cmake runtimes third-party llvm/cmake llvm/utils/llvm-lit) | tar xf - -C "$out"
chmod -R u+w "$out"
cp -r "$here/libc" "$here/compiler-rt" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/llvm-libc.patch"
echo "laid: LLVM's C library with UnaOS, in $out"
