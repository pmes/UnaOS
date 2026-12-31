#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write llvm.patch again from an edited <out-dir> (see lay.sh): every line of the LLVM project's own files, outside
# libc/, that differs from the pinned source. Our added files are not in it: each one that is here is copied back from
# <out-dir>, and one that is only in <out-dir> is named, to be copied by hand. libc/ and compiler-rt/ belong to
# unaos/llvm-libc.
#
#   unaos/llvm/mkpatch.sh <llvm-project> <out-dir>    writes unaos/llvm/llvm.patch
#   unaos/llvm/mkpatch.sh --list                      one row per changed file: lines added, lines removed, name
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = --list ]; then
    awk '/^\+\+\+ /{f=$2; sub(/^b\//,"",f); o[++n]=f; next} /^--- /{next} f && /^\+/{a[f]++} f && /^-/{d[f]++}
         END{for(i=1;i<=n;i++){printf "+%d -%d %s\n", a[o[i]], d[o[i]], o[i]; A+=a[o[i]]; D+=d[o[i]]} printf "+%d -%d in %d files\n", A, D, n}' "$here/llvm.patch"
    exit
fi
[ "$#" -eq 2 ] && [ -d "$2/llvm" ] || { echo "usage: $0 <llvm-project> <out-dir made by lay.sh> | --list" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$(cd "$2" && pwd)"
w="$(mktemp -d "$out/../mkpatch.XXXXXX")"
trap 'rm -f "$w/a" "$w/b" "$w/patch" "$w/diff"; rmdir "$w"' EXIT
ln -s "$src" "$w/a"
ln -s "$out" "$w/b"
: > "$w/diff"
for d in clang libcxx libcxxabi libunwind lld llvm runtimes; do
    # diff ends 1 when it found differences.
    (cd "$w" && LC_ALL=C diff -r --no-dereference -U3 -x __pycache__ "a/$d" "b/$d" || [ $? -eq 1 ]) >> "$w/diff"
done
{
    echo "The lines of the LLVM project's own files, outside libc/, that name UnaOS. Written by mkpatch.sh; do not edit."
    echo "Against: src/llvm-project of rust $(cat "$src/../../git-commit-hash")"
    awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' "$w/diff"
} > "$w/patch"
cp "$w/patch" "$here/llvm.patch"
(cd "$here" && find clang -type f) | while read -r f; do cp "$out/$f" "$here/$f"; done
awk '/^Only in b\//{ d=$3; sub(/^b\//,"",d); sub(/:$/,"",d); print d "/" $4 }' "$w/diff" | while read -r f; do
    [ -e "$here/$f" ] || echo "only in $out, not taken: $f"
done
"$0" --list
