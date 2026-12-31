#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write socket2.patch again from an edited <out-dir> (see lay.sh): every line of the crate's own files that differs from the
# published ones. Our added files are not in it; copy those back to unaos/socket2/socket2.
#
#   unaos/socket2/mkpatch.sh <crate> <out-dir>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] && [ -d "$2/src" ] || { echo "usage: $0 <crate> <out-dir made by lay.sh>" >&2; exit 2; }
w="$(mktemp -d)"
trap 'rm "$w/a" "$w/b"; rmdir "$w"' EXIT
ln -s "$(cd "$1" && pwd)" "$w/a"
ln -s "$(cd "$2" && pwd)" "$w/b"
{
    echo "The lines of the socket2 crate's own files that name UnaOS. Written by mkpatch.sh; do not edit."
    # Without -N, a file only one side has is an "Only in" line, dropped here. diff ends 1 when it found differences.
    (cd "$w" && LC_ALL=C diff -r -U2 a/ b/ || [ $? -eq 1 ]) | awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' | sed -E 's#^(---|\+\+\+) ([ab])//#\1 \2/#'
} > "$here/socket2.patch"
awk '/^\+\+\+ /{f=$2;next} /^--- /{next} /^\+/{a[f]++} /^-/{d[f]++; a[f]+=0} END{for(f in a) printf "+%d -%d %s\n", a[f], d[f], f}' "$here/socket2.patch" | sort -k2
