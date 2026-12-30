#!/usr/bin/env bash
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# GATE-BUFFERS (SR10648): in every crate under unaos/libs that links budget_core, a line that makes or grows a buffer asks
# the meter or says its bound (`// bounded: <by what>`), and a crate with lines still to do says exactly how many in its
# Cargo.toml (`# budget_core: open N`): one more is red, one fewer is red until N is lowered in the same commit. A higher N,
# in the working tree or in any commit of the file, is red unless a line `# raise: <reason>` came into the file with it or
# after it; the gate prints those lines. The crates outside unaos/libs, and those in it that link a decoder and not
# budget_core, are NOT read: the gate names them.
#
#   unaos/scripts/buffers-check.sh [repo root]
#
# The rule is a test of budget_core, tests/buffers.rs `buffers_beside_the_meter_say_their_bound`, and its list is held by a
# second, `the_gate_reads_all_that_ships`. This builds that one file with rustc (no cargo, no other crate, no network, ~2 s)
# into the tree's target/ and runs the two; the rises are read from git. rc 0 green, 1 red, 2 NO VERDICT (it did not build,
# the two did not run, or there is no whole git history here to read the rises from).
set -uo pipefail
R="$(cd "${1:-$(dirname "$0")/../..}" && pwd -P)" || exit 2
C="$R/unaos/libs/sys/budget_core"; O="$R/unaos/target/buffers"; T="$O/budget_core-buffers"
mkdir -p "$O" && rm -f "$T" || { echo "BUFFERS: NO VERDICT — cannot write $O"; exit 2; }
if ! out="$(cd "$C" && CARGO_MANIFEST_DIR="$C" TMPDIR="$O" rustc --edition 2024 --test --crate-name buffers tests/buffers.rs -o "$T" 2>&1)"; then
    echo "$out" | tail -20; echo "BUFFERS: NO VERDICT — budget_core's tests/buffers.rs did not build"; exit 2
fi
rc=0
out="$("$T" --exact --nocapture --test-threads=1 the_gate_reads_all_that_ships buffers_beside_the_meter_say_their_bound 2>&1)" || rc=$?
printf '%s\n' "$out"
case "$out" in *"running 2 tests"*) ;; *) echo "BUFFERS: NO VERDICT — the gate's two tests are not in budget_core"; exit 2 ;; esac
n="$(printf '%s\n' "$out" | awk '/ lines without a bound$/ { sub(/^.*\.\.\. /, ""); printf "%s%s", s, $0; s = "; " }')"
[ "$rc" -eq 0 ] || { echo "BUFFERS: ${n:-no crate read} -> FAIL"; exit 1; }

# The rises.
top="$(git -C "$R" rev-parse --show-toplevel 2>/dev/null)" || top=""
if [ -z "$top" ] || [ "$(cd "$top" && pwd -P)" != "$R" ] || [ "$(git -C "$R" rev-parse --is-shallow-repository)" != false ]; then
    echo "BUFFERS: NO VERDICT — $n; no whole git history here, so a raised number cannot be told"; exit 2
fi
open() { awk '/^# budget_core: open [0-9]+/ { print $4; f = 1; exit } END { if (!f) print 0 }'; }
raises() { awk '/^# raise: .*[[:alnum:]]/'; }
at() { git -C "$R" show "$1:$2" 2>/dev/null; }
# $1 file, $2 what rose, $3 its number, $4.. the commits before it: the highest number of those stands
rose() {
    local f="$1" what="$2" new="$3" was=-1 p k old=""; shift 3
    for p in "$@"; do k="$(at "$p" "$f" | open)"; [ "$k" -gt "$was" ] && was="$k"; old="$old$(at "$p" "$f" | raises)"$'\n'; done
    [ "$was" -ge 0 ] && [ "$new" -gt "$was" ] || return 0
    if [ -n "$(raises < "$R/$f" | grep -vxF -f <(printf '%s' "$old" | awk 'NF'))" ]; then return 0; fi
    echo "$f: $what raises the number from $was to $new and no line \`# raise: <reason>\` came with it"; bad=1
}
bad=0
while IFS= read -r f; do
    rose "$f" "the working tree" "$(open < "$R/$f")" HEAD
    while read -r c parents; do
        # shellcheck disable=SC2086 # the parents are words
        rose "$f" "${c:0:9}" "$(at "$c" "$f" | open)" $parents
    done < <(git -C "$R" log --full-history -m --format='%H %P' -- "$f" | sort -u)
    raises < "$R/$f" | awk -v f="$f" '{ print f ": " substr($0, 3) }'
done < <(cd "$R" && find unaos/libs -name target -prune -o -name Cargo.toml -exec grep -lE '^# (budget_core: open|raise:) ' {} +)
[ "$bad" -eq 0 ] || { echo "BUFFERS: $n; a number was raised -> FAIL"; exit 1; }
echo "BUFFERS: $n -> PASS"
