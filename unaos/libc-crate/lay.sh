#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The libc crate with UnaOS in it. Fetches nothing.
#
#   unaos/libc-crate/lay.sh <crate> <out-dir>      # out-dir must not exist, and must not be inside the repo
#
#   <crate>      a folder with the libc crate as published: vendor/libc-0.2.186 (cargo's) or vendor/libc-0.2.191 (the
#                compiler's) of the pinned nightly's rustc source. One patch fits both.
#   <out-dir>    <crate> + unaos/libc-crate/libc/src (our files) + libc.patch (its lines). Edit here; mkpatch.sh takes
#                edits back.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <crate> <out-dir>" >&2; exit 2; }
[ -f "$1/src/new/mod.rs" ] || { echo "lay.sh: no libc crate in $1" >&2; exit 1; }
[ ! -e "$2" ] || { echo "lay.sh: $2 exists; name a new folder" >&2; exit 1; }
cp -r "$1" "$2"
chmod -R u+w "$2"
cp -r "$here/libc/src/." "$2/src/"
patch -d "$2" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/libc.patch"
echo "laid: $(awk '/^version = /{gsub(/"/,"",$3); print "libc " $3; exit}' "$2/Cargo.toml") with UnaOS, in $2"
