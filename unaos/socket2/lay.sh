#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The socket2 crate with UnaOS in it. Fetches nothing.
#
#   unaos/socket2/lay.sh <crate> <out-dir>      # out-dir must not exist, and must not be inside the repo
#
#   <crate>      a folder with the socket2 crate as published: vendor/socket2-0.6.4 (cargo's) or vendor/socket2-0.6.5 (the
#                compiler's) of the pinned nightly's rustc source. One patch fits both.
#   <out-dir>    <crate> + unaos/socket2/socket2/src (our files) + socket2.patch (its lines). Edit here; mkpatch.sh takes
#                edits back.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <crate> <out-dir>" >&2; exit 2; }
[ -f "$1/src/sockref.rs" ] || { echo "lay.sh: no socket2 crate in $1" >&2; exit 1; }
[ ! -e "$2" ] || { echo "lay.sh: $2 exists; name a new folder" >&2; exit 1; }
cp -r "$1" "$2"
chmod -R u+w "$2"
cp -r "$here/socket2/src/." "$2/src/"
patch -d "$2" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/socket2.patch"
echo "laid: $(awk '/^version = /{gsub(/"/,"",$3); print "socket2 " $3; exit}' "$2/Cargo.toml") with UnaOS, in $2"
