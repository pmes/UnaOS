#!/usr/bin/env bash
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# kernelhost-check — GATE-KERNELHOST (LEDGER SR10644): no build of the kernel turns on a feature that is a host's alone.
#   kernelhost-check.sh [<repo root>]
#
# pixel_core's `host` has the names that take a host's room unasked, for a machine with a person's memory and speed; the kernel
# states its own (SR10620). It is on by default, and the kernel turns defaults off. Cargo joins the features of one crate over everything a build
# resolves, so one dependency line, however far from the kernel, could turn it on in ring 0, and nothing would fail.
#
# Read from cargo's own resolution, offline, in two selections: the kernel alone (`-p unaos-kernel`, as arroyo builds it), and
# every member of its workspace in one build. Both with all features and for every target, so no knob is left out.
#
# ldso_core's `host` is on by default (the kernel turns defaults off): the loader's own process, `std`. pixel_core's `svg-std`
# draws an SVG's text with the system's fonts, `std` too.
#
# RED (rc 1): `RED [host] <selection>: <crate> <features>`. NO VERDICT (rc 2): cargo failed, or the kernel or a crate of the
# list is not in the resolution, or the crate has no feature of that name (C61, a rename): a list that names nothing would be
# green for ever.
set -u
R="$(cd "${1:-$(dirname "$0")/../..}" && pwd)" || exit 2
HOST_ONLY="pixel_core:host ldso_core:host pixel_core:svg-std" # <crate>:<feature>, one a word
bad=0; seen=0
for sel in "-p unaos-kernel" "--workspace"; do
    # shellcheck disable=SC2086
    if ! t="$(cd "$R/unaos" && cargo tree --offline --locked $sel --all-features --target all -e normal,build --prefix none -f '{p}|{f}' 2>&1)"; then
        echo "$t" | tail -5; echo "KERNELHOST: NO VERDICT — cargo tree $sel failed"; exit 2
    fi
    case "$t" in *"unaos-kernel v"*) ;; *) echo "KERNELHOST: NO VERDICT — no unaos-kernel in the resolution of $sel"; exit 2 ;; esac
    for row in $HOST_ONLY; do
        c="${row%%:*}"; f="${row#*:}"
        has="$(printf '%s\n' "$t" | awk -F'|' -v c="$c" 'index($1, c " v") == 1 { sub(/ \(\*\)$/, "", $2); print $2 }' | sort -u)"
        if [ -z "$has" ] && ! printf '%s\n' "$t" | awk -v c="$c" 'index($0, c " v") == 1 { f = 1 } END { exit !f }'; then
            echo "KERNELHOST: NO VERDICT — $c is not in the resolution of $sel"; exit 2
        fi
        # a feature that was renamed is not one that is off
        d="$(printf '%s\n' "$t" | awk -v c="$c" 'index($0, c " v") == 1 { sub(/^[^(]*\(/, ""); sub(/\).*/, ""); print; exit }')"
        if ! awk -v f="$f" '/^\[/ { on = ($0 ~ /^\[features\]/); next } on { k = $0; sub(/[ \t]*=.*/, "", k); gsub(/"/, "", k); if (k == f) { y = 1 } } END { exit !y }' "$d/Cargo.toml" 2>/dev/null; then
            echo "KERNELHOST: NO VERDICT — $c has no feature \`$f\` any more ($d/Cargo.toml): name the one that took its place in HOST_ONLY"; exit 2
        fi
        seen=$((seen + 1))
        case ",$(printf '%s' "$has" | tr '\n' ',')," in
            *",$f,"*) echo "RED [host] $sel: $c is built with \`$f\` (features: $(printf '%s' "$has" | tr '\n' ' ')) — a host's feature in ring 0"; bad=$((bad + 1)) ;;
        esac
    done
done
[ "$bad" -eq 0 ] || { echo "KERNELHOST: ${bad} of ${seen} resolutions turn a host's feature on -> FAIL"; exit 1; }
echo "KERNELHOST: ${seen} resolutions read, none turns a host's feature on -> PASS"
