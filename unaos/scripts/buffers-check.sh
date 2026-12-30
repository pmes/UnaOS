#!/usr/bin/env bash
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# GATE-BUFFERS (SR10648): in every crate that links budget_core, a line that makes or grows a buffer asks the meter or
# says its bound (`// bounded: <by what>`), and a crate with lines still to do says exactly how many in its Cargo.toml
# (`# budget_core: open N`): one more is red, one fewer is red until N is lowered in the same commit.
#
#   unaos/scripts/buffers-check.sh [repo root]
#
# The rule is budget_core's own test, `buffers_beside_the_meter_say_their_bound`, and its list is held by a second,
# `the_gate_reads_all_that_ships`. This builds that one file with rustc (no cargo, no other crate, no network, ~2 s)
# into the tree's target/ and runs the two. rc 0 green, 1 red, 2 NO VERDICT (it did not build, or the two did not run).
set -uo pipefail
R="$(cd "${1:-$(dirname "$0")/../..}" && pwd)" || exit 2
C="$R/unaos/libs/sys/budget_core"; O="$R/unaos/target/buffers"; T="$O/budget_core-tests"
mkdir -p "$O" && rm -f "$T" || { echo "BUFFERS: NO VERDICT — cannot write $O"; exit 2; }
if ! out="$(cd "$C" && CARGO_MANIFEST_DIR="$C" TMPDIR="$O" rustc --edition 2024 --test --cfg 'feature="std"' --crate-name budget_core src/lib.rs -o "$T" 2>&1)"; then
    echo "$out" | tail -20; echo "BUFFERS: NO VERDICT — budget_core's tests did not build"; exit 2
fi
rc=0
out="$("$T" --exact --nocapture --test-threads=1 tests::the_gate_reads_all_that_ships tests::buffers_beside_the_meter_say_their_bound 2>&1)" || rc=$?
printf '%s\n' "$out"
case "$out" in *"running 2 tests"*) ;; *) echo "BUFFERS: NO VERDICT — the gate's two tests are not in budget_core"; exit 2 ;; esac
n="$(printf '%s\n' "$out" | awk '/ lines without a bound$/ { sub(/^.*\.\.\. /, ""); printf "%s%s", s, $0; s = "; " }')"
[ "$rc" -eq 0 ] || { echo "BUFFERS: ${n:-no crate read} -> FAIL"; exit 1; }
echo "BUFFERS: $n -> PASS"
