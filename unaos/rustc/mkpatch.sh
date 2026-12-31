#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write rustc.patch and vendor.patch again from an edited <out-dir> (see lay.sh; libloading has its own in unaos/dynload): every line of the Rust project's own
# files, outside library/, and of the vendored crates that differs from the pinned source. Our added files are not in it: each one that is here is copied back
# from <out-dir>, and one that is only in <out-dir> is named, to be copied by hand. library/ belongs to unaos/std.
#
#   unaos/rustc/mkpatch.sh <rustc-src> <out-dir>    writes unaos/rustc/rustc.patch and vendor.patch
#   unaos/rustc/mkpatch.sh --list                   one row per changed file: lines added, lines removed, name
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = --list ]; then
    for p in rustc vendor; do
        awk '/^\+\+\+ /{f=$2; sub(/^b\//,"",f); o[++n]=f; next} /^--- /{next} f && /^\+/{a[f]++} f && /^-/{d[f]++}
             END{for(i=1;i<=n;i++){printf "+%d -%d %s\n", a[o[i]], d[o[i]], o[i]; A+=a[o[i]]; D+=d[o[i]]} printf "'$p'.patch: +%d -%d in %d files\n", A, D, n}' "$here/$p.patch"
    done
    exit
fi
[ "$#" -eq 2 ] && [ -d "$2/compiler" ] || { echo "usage: $0 <rustc-src> <out-dir made by lay.sh> | --list" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$(cd "$2" && pwd)"
w="$(mktemp -d "$out/../mkpatch.XXXXXX")"
trap 'rm -f "$w/a" "$w/b" "$w/patch" "$w/rustc" "$w/vendor"; rmdir "$w"' EXIT
ln -s "$src" "$w/a"
ln -s "$out" "$w/b"
# compare <file> <a file or folder of both trees>...
compare() {
    local to="$1"; shift
    : > "$to"
    for d in "$@"; do
        # diff ends 1 when it found differences.
        (cd "$w" && LC_ALL=C diff -r --no-dereference -U2 -x llvm-project -x __pycache__ -x .cargo-checksum.json "a/$d" "b/$d" || [ $? -eq 1 ]) >> "$to"
    done
}
compare "$w/rustc" Cargo.lock Cargo.toml compiler src tests
crates=()
for c in "$here"/vendor/*/; do crates+=("vendor/$(basename "$c")"); done
compare "$w/vendor" "${crates[@]}"
for p in rustc vendor; do
    {
        [ "$p" = vendor ] && whose="crates from crates.io" || whose="Rust project's own files, outside library/,"
        echo "The lines of the $whose that name UnaOS or make room for it. Written by mkpatch.sh; do not edit."
        echo "Against: $(cat "$src/git-commit-hash") ($(cat "$src/version"))"
        awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' "$w/$p"
    } > "$w/patch"
    cp "$w/patch" "$here/$p.patch"
done
(cd "$here" && find compiler src vendor -type f) | while read -r f; do cp "$out/$f" "$here/$f"; done
awk '/^Only in b\//{ d=$3; sub(/^b\//,"",d); sub(/:$/,"",d); print d "/" $4 }' "$w/rustc" "$w/vendor" | while read -r f; do
    [ -e "$here/$f" ] || echo "only in $out, not taken: $f"
done
"$0" --list
