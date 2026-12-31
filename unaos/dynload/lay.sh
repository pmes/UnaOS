#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# libloading as the Rust project's compiler has it, with UnaOS in it. Fetches nothing.
#
#   unaos/dynload/lay.sh <rustc-src> <out-dir>     # out-dir must not exist, and must not be inside the repo
#
#   <rustc-src>          the source of the pinned nightly's rustc, with its vendor/ folder
#   <out-dir>            vendor/libloading-0.9.0 + unaos/dynload/libloading/src (our file) + libloading.patch (its lines).
#                        Edit here; mkpatch.sh takes edits back.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <rustc-src> <out-dir>" >&2; exit 2; }
theirs="$1/vendor/libloading-0.9.0" out="$2"
[ -f "$theirs/src/lib.rs" ] || { echo "lay.sh: no libloading 0.9.0 in $1/vendor" >&2; exit 1; }
[ ! -e "$out" ] || { echo "lay.sh: $out exists; name a new folder" >&2; exit 1; }
cp -r "$theirs" "$out"
chmod -R u+w "$out"
cp -r "$here/libloading/src/." "$out/src/"
patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/libloading.patch"
echo "laid: libloading 0.9.0 with UnaOS, in $out"
