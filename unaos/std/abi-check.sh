#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# std carries its own table of UnaOS calls (library/unaos-abi); the kernel is built from una-abi. Prove them the same.
# Each is compiled and prints itself: every constant's value, every struct's size with the place and size of each
# field, every call's arguments. abi-diff.awk compares the prints and says what its lines and this exit code mean.
#
#   unaos/std/abi-check.sh [una-abi's lib.rs [work folder]]
#
# Without arguments: this tree's una-abi, and target/abi-check. The folder is made anew; the prints stay in it.
#
# A call's arguments come from `CALLS` in each crate: the number, the name, the arguments' names in their order. For a
# call that is not in una-abi's, only how many there are, from its comment there: `SYS_X(a, b) -> `.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -le 2 ] || { echo "usage: $0 [una-abi lib.rs [work folder]]" >&2; exit 2; }
una="$(realpath "${1:-$here/../crates/una-abi/src/lib.rs}")"
ours="$here/library/unaos-abi/src/lib.rs"
w="${2:-$here/../target/abi-check}"
rm -rf "$w"
mkdir -p "$w"
w="$(cd "$w" && pwd)"
cd "$here"

# facts <crate> <edition> <lib.rs> [the names that are wanted besides SYS_]: $w/<crate>.txt
facts() {
    awk -v crate="$1" -v wanted="${4:-}" '
        function want(n) { return wanted == "" || index(wanted, " " n " ") || n ~ /^SYS_/ }
        BEGIN {
            print "// Made by abi-check.sh.\n#![allow(unused, clippy::all)]"
            print "fn field<S, F>(s: &S, f: &F, name: &str) {"
            print "    let at = (f as *const F as usize) - (s as *const S as usize);"
            print "    println!(\"field {name} offset {at} size {}\", size_of::<F>());\n}\nfn main() {"
        }
        /^#\[repr\(C\)\]/ { c = 1 }
        /^pub const [A-Z0-9_]+:/ {
            n = $3
            sub(/:.*/, "", n)
            if (n == "CALLS") calls = 1
            else if (want(n)) printf "    println!(\"const %s {}\", %s::%s as u64);\n", n, crate, n
        }
        /^pub struct [A-Za-z0-9]+ \{/ && want($3) {
            s = $3
            all = ""
            k = 0
            if (!c) { print "abi-check: " crate "::" s " is not repr(C)" > "/dev/stderr"; bad = 1 }
        }
        s && /^    [a-z_ ()]+[a-z0-9_]*: / {
            f = $0
            sub(/: .*/, "", f)
            sub(/.* /, "", f)
            name[k++] = f
            all = all f ", "
        }
        s && /^}/ {
            printf "    println!(\"struct %s size {}\", size_of::<%s::%s>());\n", s, crate, s
            printf "    let s: %s::%s = unsafe { std::mem::zeroed() };\n", crate, s
            # Does not compile if a field was not read above.
            printf "    let %s::%s { %s} = &s;\n", crate, s, all
            for (i = 0; i < k; i++) printf "    field(&s, %s, \"%s.%s\");\n", name[i], s, name[i]
            s = ""
        }
        /^}/ || /^pub (const|fn)/ { c = 0 }
        END {
            if (calls) {
                printf "    for (number, name, args) in %s::CALLS {\n", crate
                print "        println!(\"{}\", format!(\"call {number} {name} args {} {}\", args.len(), args.join(\",\")).trim_end());\n    }"
            }
            print "}"
            exit bad
        }' "$3" > "$w/$1.rs"
    rustc --edition "$2" --crate-type rlib --crate-name "$1" --cap-lints allow -o "$w/lib$1.rlib" "$3"
    rustc --edition 2024 --crate-name "print_$1" --extern "$1=$w/lib$1.rlib" -o "$w/print-$1" "$w/$1.rs"
    "$w/print-$1" > "$w/$1.txt"
}
facts std_side 2024 "$ours"
# All but CALLS.
[ "$(grep -c '^pub const [A-Z]' "$ours")" -eq "$(($(grep -c '^const ' "$w/std_side.txt") + 1))" ] ||
    { echo "abi-check: a constant of unaos-abi was not read" >&2; exit 2; }
facts kernel_side 2021 "$una" "$(awk '$1 == "const" || $1 == "struct" { printf " %s ", $2 }' "$w/std_side.txt")"
awk 'NR == FNR { if ($1 == "call") seen[$3] = 1; next }
    match($0, /^\/\/.*SYS_[A-Z0-9_]+\([^)]*\)`? *(->|—|:)/) {
            t = substr($0, RSTART, RLENGTH)
            sub(/^.*SYS_/, "SYS_", t)
            n = t
            sub(/\(.*/, "", n)
            sub(/^[^(]*\(/, "", t)
            sub(/\).*/, "", t)
            if (!(n in seen)) print "count", n, t == "" ? 0 : split(t, a, ",")
            seen[n] = 1
        }' "$w/kernel_side.txt" "$una" > "$w/counts"
cat "$w/counts" >> "$w/kernel_side.txt"
for f in "$w"/*_side.txt; do LC_ALL=C sort -u -o "$f" "$f"; done
awk -v side=std -f "$here/abi-diff.awk" "$w/kernel_side.txt" "$w/std_side.txt"
