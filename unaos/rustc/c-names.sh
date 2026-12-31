#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Names each C function that a program with a C library has from Rust's compiler_builtins all the same: the C library lacks it, or
# did not stand first on the linker's line. The linker says nothing of either. Exits with 1 unless c-names.allow has every one.
#
#   unaos/rustc/c-names.sh <program.map>...        the maps of rust-lld (-Map); unaos-ld writes them
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -gt 0 ] || { echo "usage: $0 <program.map>..." >&2; exit 2; }
bad=0
for map in "$@"; do
    awk -v allow="$here/c-names.allow" -v map="$map" '
        BEGIN {
            while ((got = (getline line < allow)) > 0) if (line !~ /^(#|$)/) { split(line, w, " "); allowed[w[1]] = 1 }
            if (got < 0) { print "c-names: no " allow; broken = 1; exit }
        }
        NR == 1 { if ($0 !~ /VMA +LMA +Size +Align +Out +In +Symbol/) { print "c-names: " map " is no map of lld"; broken = 1; exit } next }
        # <address> <address> <size> <align> <file>:(<section>), then the names in it. A path may have spaces.
        /:\(/ { rust = /\/libcompiler_builtins-[^\/]*\.rlib\(/; if (rust) has_rust = 1; if (/\/lib(c|m)\.a\(/) has_c = 1; next }
        # The compiler'"'"'s own helpers begin with _; what is not plain C has other characters in it.
        rust && NF == 5 && $5 ~ /^[a-z][a-z0-9_]*$/ { name[$5] = 1 }
        END {
            if (broken) exit 2
            if (!NR) { print "c-names: " map " is empty"; exit 2 }
            if (!has_c) { print "c-names: " map ": no C library in it, nothing to check"; exit 0 }
            if (!has_rust) { print "c-names: " map ": nothing from compiler_builtins"; exit 0 }
            for (n in name) {
                ok = n in allowed
                for (p in allowed) if (!ok && p ~ /^\*/) { t = substr(p, 2); ok = length(n) > length(t) && substr(n, length(n) - length(t) + 1) == t }
                if (ok) known++; else { bad++; print "c-names: " map ": " n " is from compiler_builtins, not from the C library" | "sort" }
            }
            close("sort")
            printf "c-names: %s: %d not from the C library, %d allowed\n", map, bad, known
            exit bad > 0
        }' "$map" || bad=1
done
exit "$bad"
