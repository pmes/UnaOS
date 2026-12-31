#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write std.patch again from an edited <out-dir>/library (see lay.sh): every line of the Rust project's own files that
# differs from the pinned nightly's rust-src. Our added files are not in it; copy those back to unaos/std/library.
#
#   unaos/std/mkpatch.sh <out-dir>            writes unaos/std/std.patch
#   unaos/std/mkpatch.sh --list               one row per changed file of std.patch: lines added, lines removed, name
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = --list ]; then
    awk '/^\+\+\+ /{f=$2; sub(/^b\//,"",f); o[++n]=f; next} /^--- /{next} f && /^\+/{a[f]++} f && /^-/{d[f]++}
         END{for(i=1;i<=n;i++){printf "+%d -%d %s\n", a[o[i]], d[o[i]], o[i]; A+=a[o[i]]; D+=d[o[i]]} printf "+%d -%d in %d files\n", A, D, n}' "$here/std.patch"
    exit
fi
[ "$#" -eq 1 ] && [ -d "$1/library" ] || { echo "usage: $0 <out-dir made by lay.sh> | --list" >&2; exit 2; }
out="$(cd "$1" && pwd)"
sys="$(cd "$here" && rustc --print sysroot)"
w="$(mktemp -d "$out/mkpatch.XXXXXX")"
ln -s "$sys/lib/rustlib/src/rust/library" "$w/a"
ln -s "$out/library" "$w/b"
{
    echo "The lines of the Rust project's own files that name UnaOS. Written by mkpatch.sh; do not edit."
    echo "Against: $(cd "$here" && rustc --version)"
    # Without -N, a file only one side has is an "Only in" line, dropped here. diff ends 1 when it found differences.
    (cd "$w" && LC_ALL=C diff -r -U2 a/ b/ || [ $? -eq 1 ]) | awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' | sed -E 's#^(---|\+\+\+) ([ab])//#\1 \2/#'
} > "$w/std.patch"
mv "$w/std.patch" "$here/std.patch"
rm "$w/a" "$w/b"
rmdir "$w"
"$0" --list
