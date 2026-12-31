#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write libloading.patch again from an edited <out-dir> (see lay.sh): every line of libloading's own files that differs
# from the pinned nightly's vendor/libloading-0.9.0. Our added file is not in it; copy that back to unaos/dynload/libloading.
#
#   unaos/dynload/mkpatch.sh <rustc-src> <out-dir>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] && [ -d "$2/src" ] || { echo "usage: $0 <rustc-src> <out-dir made by lay.sh>" >&2; exit 2; }
w="$(mktemp -d)"
trap 'rm "$w/a" "$w/b"; rmdir "$w"' EXIT
ln -s "$(cd "$1/vendor/libloading-0.9.0" && pwd)" "$w/a"
ln -s "$(cd "$2" && pwd)" "$w/b"
{
    echo "The lines of libloading's own files that name UnaOS. Written by mkpatch.sh; do not edit."
    # Without -N, a file only one side has is an "Only in" line, dropped here. diff ends 1 when it found differences.
    (cd "$w" && LC_ALL=C diff -r -U2 a/ b/ || [ $? -eq 1 ]) | awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' | sed -E 's#^(---|\+\+\+) ([ab])//#\1 \2/#'
} > "$here/libloading.patch"
awk '/^\+\+\+ /{f=$2;next} /^--- /{next} /^\+/{a[f]++} /^-/{d[f]++; a[f]+=0} END{for(f in a) printf "+%d -%d %s\n", a[f], d[f], f}' "$here/libloading.patch" | sort -k3
