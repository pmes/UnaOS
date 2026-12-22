#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# SHELLPLAT "Elessar" (LEDGER SR10297): does this image carry the desktop program its kernel is pinned to?
#   elessar-pin.sh <kernel artifact> <staged APPS/ELESSAR.ELF> <feature list>
# Run after the last staging step of every recipe (kernel8, esp-arm, esp-jetson, the x86 builder). A desktop build
# (`desktop_firmware` on aarch64, `wc` on x86) must have the file, and the file's digest must be in the kernel; any other
# build must not have it. Exit 0 = it holds.
set -u
kernel="${1:?kernel}"; app="${2:?app}"; feats=",${3-},"
say() { echo "ELESSAR pin: $*"; }
case "$feats" in
    *,desktop_firmware,*|*,wc,*) ;;
    *)
        [ ! -e "$app" ] && { say "off (no desktop in this kernel, no program staged)"; exit 0; }
        say "RED: ${app} is staged beside a kernel with no desktop"; exit 1 ;;
esac
[ -s "$app" ] || { say "RED: a desktop kernel and no ${app}"; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then d="$(sha256sum "$app" | awk '{print $1}')"; else d="$(shasum -a 256 "$app" | awk '{print $1}')"; fi
[ "${#d}" -eq 64 ] || { say "RED: no digest for ${app} (no sha256 tool?)"; exit 1; }
n="$(LC_ALL=C grep -a -c -F "elessar ${d}" "$kernel" || true)"
[ "${n:-0}" -ge 1 ] || { say "RED: ELESSAR pin missing or stale in ${kernel} (staged ${d})"; exit 1; }
say "ok sha256=${d}"
