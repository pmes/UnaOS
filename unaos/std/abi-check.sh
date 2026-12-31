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
# The prints are x86_64's. aarch64 has a few values of its own (cfg in both crates), and its programs do not run here:
# there the compiler compares everything that both sides have, for that target. A difference is a compile error that
# names it, and exit 1.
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
said=0
awk -v side=std -f "$here/abi-diff.awk" "$w/kernel_side.txt" "$w/std_side.txt" || said=$?
[ "$said" -eq 0 ] || [ "$said" -eq 3 ] || exit "$said"

# aarch64. Only metadata is made: nothing is linked, so of compiler_builtins the compiler wants no more than the name.
a="$w/aarch64"
mkdir "$a"
arm() { rustc --edition "$1" --crate-name "$2" --crate-type rlib --emit metadata --cap-lints allow -Zunstable-options \
    -Cpanic=abort --target "$here/../aarch64-unknown-unaos.json" -L "$a" -o "$a/lib$2.rmeta" "$3"; }
core="$(rustc --print sysroot)/lib/rustlib/src/rust/library/core/src/lib.rs"
arm 2024 core "$core"
printf '#![feature(compiler_builtins)]\n#![compiler_builtins]\n#![no_std]\n' > "$a/builtins.rs"
arm 2024 compiler_builtins "$a/builtins.rs"
arm 2024 std_side "$ours"
arm 2021 kernel_side "$una"
awk 'BEGIN {
        print "// Made by abi-check.sh.\n#![no_std]\nextern crate kernel_side;\nextern crate std_side;"
        print "const fn size<S, F>(_: fn(&S) -> &F) -> usize {\n    size_of::<F>()\n}"
    }
    function same(what, name) {
        gsub(/@/, "std_side::", what)
        other = what
        gsub(/std_side::/, "kernel_side::", other)
        printf "const _: () = assert!(%s == %s, \"abi-check: %s differs on aarch64\");\n", what, other, name
    }
    NR == FNR { kernel[$1, $2] = 1; next }
    !(($1, $2) in kernel) || ($1, $2) in done { next }
    { done[$1, $2] = 1 }
    $1 == "const" { same("@" $2 " as u64", $2) }
    $1 == "struct" { same("size_of::<@" $2 ">()", "size of " $2) }
    $1 == "field" {
        split($2, f, ".")
        same("core::mem::offset_of!(@" f[1] ", " f[2] ")", "place of " $2)
        same("size(|s: &@" f[1] "| &s." f[2] ")", "size of " $2)
    }' "$w/kernel_side.txt" "$w/std_side.txt" > "$a/same.rs"
arm 2024 same "$a/same.rs"
echo "abi-check: aarch64: $(grep -c '^const _' "$a/same.rs") comparisons, none different"
exit "$said"
