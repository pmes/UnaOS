#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The Rust project's source tree with UnaOS in it, as unaos/rustc/lay.sh lays it, and UnaOS's part of cargo on top: of
# cargo itself (src/tools/cargo) and of the crates from crates.io that only cargo uses.
# Those that rustc uses too are unaos/rustc's, for the versions that both have.
# Fetches nothing and does not write to the source it is given.
#
#   unaos/cargo/lay.sh <rustc-src> <out-dir>     # out-dir must not exist, and must not be inside the repo
#
#   vendor/ here   our files, in a crate's own folders
#   src/ here      our files in cargo's own folders
#   cargo.patch    the lines of cargo, with its Cargo.lock
#   vendor.patch   the lines of the crates
#   ../libc-crate, ../socket2   the libc crate and socket2
#
# Edit in <out-dir>; mkpatch.sh takes edits back. For another vendored crate: give it a folder in vendor/ here and lay again.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <rustc-src> <out-dir>" >&2; exit 2; }
"$here/../rustc/lay.sh" "$1" "$2"
src="$(cd "$1" && pwd)"
out="$(cd "$2" && pwd)"
for d in "$here"/vendor/*/; do
    c="$(basename "$d")"
    [ -L "$out/vendor/$c" ] || { echo "lay.sh: vendor/$c is not in the source, or unaos/rustc has it already" >&2; exit 1; }
    rm "$out/vendor/$c"
    cp -r "$src/vendor/$c" "$out/vendor/$c"
    chmod -R u+w "$out/vendor/$c"
    # Cargo compares each file named here with its sum. The crate's own sum stays: Cargo.lock has it.
    sed -i 's/"files":{[^}]*}/"files":{}/' "$out/vendor/$c/.cargo-checksum.json"
done
# The crates that have UnaOS from a folder of their own, because more than cargo uses them.
for c in libc-0.2.186 socket2-0.6.4; do
    from="$here/../${c%%-*}"
    [ -d "$from" ] || from="$from-crate"
    rm "$out/vendor/$c"
    "$from/lay.sh" "$src/vendor/$c" "$out/vendor/$c" > /dev/null
    sed -i 's/"files":{[^}]*}/"files":{}/' "$out/vendor/$c/.cargo-checksum.json"
done
for d in vendor src; do [ ! -d "$here/$d" ] || cp -r "$here/$d" "$out/"; done
for p in vendor cargo; do patch -d "$out" -p1 --fuzz=0 --no-backup-if-mismatch --quiet < "$here/$p.patch"; done
echo "laid: cargo's part of UnaOS, in $out"
