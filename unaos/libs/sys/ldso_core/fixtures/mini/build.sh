#!/bin/sh
# LDSOMINI (SR2137): build the loader's own probe with clang + ld.lld and nothing else (no musl, no gcc, no headers).
# Objects are left in <out dir>/o.
#   build.sh <out dir>
set -eu
OUT=$1; HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT/o"
CF="--target=x86_64-unknown-linux-gnu -nostdinc -ffreestanding -fno-builtin -fno-stack-protector -O1 -c"
so() { # so <name> <what else to link...>: one shared object from <name>.c
    n=$1; shift
    clang $CF -fPIC "$HERE/$n.c" -o "$OUT/o/$n.o"
    ld.lld -shared --eh-frame-hdr -z now -soname "$n.so" -o "$OUT/$n.so" "$OUT/o/$n.o" "$@"
}
so libmini
clang $CF -fPIE "$HERE/mini.c" -o "$OUT/o/mini.o"
ld.lld -pie --eh-frame-hdr -z now --dynamic-linker /lib/none -rpath '$ORIGIN' -o "$OUT/mini" "$OUT/o/mini.o" "$OUT/libmini.so"
