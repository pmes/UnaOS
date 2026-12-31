#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Write cargo.patch and vendor.patch again from an edited <out-dir> (see lay.sh). Our added files are not in them: each one
# that is here is copied back from <out-dir>, and one that is only in <out-dir> is named, to be copied by hand.
#
#   unaos/cargo/mkpatch.sh <rustc-src> <out-dir>
#   unaos/cargo/mkpatch.sh --list                   one row per changed file: lines added, lines removed, name
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" = --list ]; then
    for p in cargo vendor; do
        awk '/^\+\+\+ /{f=$2; sub(/^b\//,"",f); o[++n]=f; next} /^--- /{next} f && /^\+/{a[f]++} f && /^-/{d[f]++}
             END{for(i=1;i<=n;i++){printf "+%d -%d %s\n", a[o[i]], d[o[i]], o[i]; A+=a[o[i]]; D+=d[o[i]]} printf "'$p'.patch: +%d -%d in %d files\n", A, D, n}' "$here/$p.patch"
    done
    exit
fi
[ "$#" -eq 2 ] && [ -d "$2/src/tools/cargo" ] || { echo "usage: $0 <rustc-src> <out-dir made by lay.sh> | --list" >&2; exit 2; }
src="$(cd "$1" && pwd)"
out="$(cd "$2" && pwd)"
w="$(mktemp -d "$out/../mkpatch.XXXXXX")"
trap 'rm -rf "$w/a"; rm -f "$w/b" "$w/patch" "$w/cargo" "$w/vendor"; rmdir "$w"' EXIT
# Ours come on top of unaos/rustc's, which has lines in cargo's Cargo.lock too.
mkdir -p "$w/a/src/tools"
cp -r "$src/src/tools/cargo" "$w/a/src/tools/"
chmod -R u+w "$w/a"
awk '/^--- /{on = index($2, "a/src/tools/cargo/") == 1} on' "$here/../rustc/rustc.patch" |
    patch -d "$w/a" -p1 --fuzz=0 --no-backup-if-mismatch --quiet
ln -s "$src/vendor" "$w/a/vendor"
ln -s "$out" "$w/b"
crates=()
for c in "$here"/vendor/*/; do crates+=("vendor/$(basename "$c")"); done
compare() {
    local to="$1"; shift
    : > "$to"
    for d in "$@"; do
        # diff ends 1 when it found differences.
        (cd "$w" && LC_ALL=C diff -r --no-dereference -U2 -x .cargo-checksum.json "a/$d" "b/$d" || [ $? -eq 1 ]) >> "$to"
    done
}
compare "$w/cargo" src/tools/cargo
compare "$w/vendor" "${crates[@]}"
for p in cargo vendor; do
    {
        [ "$p" = vendor ] && whose="crates from crates.io" || whose="cargo's own files"
        echo "The lines of the $whose that name UnaOS or make room for it. Written by mkpatch.sh; do not edit."
        echo "Against: $(cat "$src/git-commit-hash") ($(cat "$src/version"))"
        awk '!/^Only in /&&!/^diff /{ if (/^(---|\+\+\+) /) sub(/\t.*/, ""); print }' "$w/$p"
    } > "$w/patch"
    cp "$w/patch" "$here/$p.patch"
done
(cd "$here" && find $(ls -d src vendor 2>/dev/null) -type f) | while read -r f; do cp "$out/$f" "$here/$f"; done
awk '/^Only in b\//{ d=$3; sub(/^b\//,"",d); sub(/:$/,"",d); print d "/" $4 }' "$w/cargo" "$w/vendor" | while read -r f; do
    [ -e "$here/$f" ] || echo "only in $out, not taken: $f"
done
"$0" --list
