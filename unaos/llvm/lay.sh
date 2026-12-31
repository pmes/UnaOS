#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The LLVM project's source tree with UnaOS in it: the triple, clang's driver, the C++ runtimes, and LLVM's C library.
# Fetches nothing, builds nothing, and does not write to the source it is given.
#
#   unaos/llvm/lay.sh <llvm-project> <out-dir>              # out-dir must not exist, and must not be inside the repo
#   unaos/llvm/lay.sh --no-libc <llvm-project> <out-dir>    without UnaOS's part of llvm-libc
#
#   <llvm-project>  src/llvm-project of the Rust project's pinned source (its git-commit-hash is COMMIT below)
#   <out-dir>       a copy of it + clang/ here (our files) + llvm.patch (their lines),
#                   + libc/ and compiler-rt/ of unaos/llvm-libc + its llvm-libc.patch
#
# Edit in <out-dir>; mkpatch.sh takes edits back.
set -euo pipefail
COMMIT=76456a688bc0ed897fa23a677d4ddb5b3fdb575a
here="$(cd "$(dirname "$0")" && pwd)"
libc=1
[ "${1:-}" != --no-libc ] || { libc=; shift; }
[ "$#" -eq 2 ] || { echo "usage: $0 [--no-libc] <llvm-project> <out-dir>" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$2"
[ ! -e "$out" ] || { echo "lay.sh: $out exists; name a new folder" >&2; exit 1; }
[ "$(cat "$src/../../git-commit-hash")" = "$COMMIT" ] || { echo "lay.sh: $src is not from $COMMIT" >&2; exit 1; }
mkdir -p "$out"
out="$(cd "$out" && pwd)"

(cd "$src" && tar cf - .) | tar xf - -C "$out"
chmod -R u+w "$out"

cp -r "$here/clang" "$out/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/llvm.patch"
if [ -n "$libc" ]; then
    cp -r "$here/../llvm-libc/libc" "$here/../llvm-libc/compiler-rt" "$out/"
    patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/../llvm-libc/llvm-libc.patch"
fi
echo "laid: LLVM with UnaOS${libc:+ and its C library}, in $out"
