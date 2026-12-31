#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# std carries its own small table of UnaOS numbers (library/unaos-abi). Prove every constant and every layout in it
# equal to una-abi's, the table the kernel is built from. The compiler does the comparing; nothing runs.
#
#   unaos/std/abi-check.sh <una-abi lib.rs> <empty work dir>
#
# SYS_WAIT_PID and its names may be missing from una-abi (the kernel half is being built): said, not hidden. Any other
# missing name fails.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <una-abi lib.rs> <empty work dir>" >&2; exit 2; }
una="$1" w="$2" ours="$here/library/unaos-abi/src/lib.rs"
pending=" SYS_WAIT_PID WAIT_NOHANG WAIT_EXITED WAIT_KILLED WAIT_FAULTED WaitStatus "
{
    echo '#![allow(clippy::all)]'
    # Constants: same type (the array) and same value.
    awk -v pending="$pending" '
        NR == FNR { if ($1 == "pub" && ($2 == "const" || $2 == "struct")) { n = $3; sub(/[:<].*/, "", n); has[n] = 1 } next }
        $1 == "pub" && ($2 == "const" || $2 == "struct") {
            n = $3; sub(/[:<].*/, "", n)
            if (!has[n]) {
                if (index(pending, " " n " ")) { print "abi-check: una-abi does not have " n " yet" > "/dev/stderr"; next }
                print "abi-check: una-abi has no " n > "/dev/stderr"; bad = 1; next
            }
            if ($2 == "const") printf "const _: () = { let a = [ours::%s, una::%s]; assert!(a[0] == a[1], \"%s\") };\n", n, n, n
            else s = n
        }
        s && /^    pub [a-z]+: / {
            f = $2; sub(/:/, "", f)
            printf "const _: () = assert!(std::mem::offset_of!(ours::%s, %s) == std::mem::offset_of!(una::%s, %s), \"%s.%s\");\n", s, f, s, f, s, f
        }
        s && /^}/ {
            printf "const _: () = assert!(size_of::<ours::%s>() == size_of::<una::%s>(), \"%s\");\n", s, s, s; s = ""
        }
        END { exit bad }' "$una" "$ours"
} > "$w/check.rs"
cd "$here"
rustc --edition 2021 --crate-type rlib --crate-name una --cap-lints allow --emit metadata -o "$w/libuna.rmeta" "$una"
rustc --edition 2024 --crate-type rlib --crate-name ours --emit metadata -o "$w/libours.rmeta" "$ours"
rustc --edition 2024 --crate-type lib --crate-name check --emit metadata -o "$w/libcheck.rmeta" \
    --extern ours="$w/libours.rmeta" --extern una="$w/libuna.rmeta" "$w/check.rs"
echo "abi-check: $(grep -c assert "$w/check.rs") comparisons with una-abi hold"
