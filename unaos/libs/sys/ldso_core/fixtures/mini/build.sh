#!/bin/sh
# LDSOMINI (SR2137): build the loader's own probe with clang + ld.lld and nothing else (no musl, no gcc, no headers).
# Objects are left in <out dir>/o.
#   build.sh <out dir>
set -eu
OUT=$1; HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT/o"
CF="--target=x86_64-unknown-linux-gnu -nostdinc -ffreestanding -fno-builtin -fno-stack-protector -O1 -c"
so() { # so <name> <source> "<cc flags>" <what else to link...>: one shared object
    n=$1; c=$2; f=$3; shift 3
    clang $CF -fPIC $f "$HERE/$c.c" -o "$OUT/o/$n.o"
    ld.lld -shared --eh-frame-hdr -soname "$n.so" -o "$OUT/$n.so" "$OUT/o/$n.o" "$@"
}
so libmini libmini "" -z now
L="$OUT/libmini.so"
so plug plug "" -z now "$L"                             # full RELRO: its .got.plt too
so plug2 plug "" -z now "$L"
so plug_lazy plug "" -z lazy "$L"                       # partial RELRO: .got.plt stays writable
so plug_ie plug '-DMODEL="initial-exec"' -z now "$L"    # initial-exec TLS with an initial image
so plug_big plug "-DBIG=16000" -z now "$L"              # its TLS image is most of the 16 KiB surplus
so plug_odd plug "-DBIG=13" -z now "$L"                 # an image that is not whole words
so plug_huge plug "-DBIG=17000" -z now "$L"             # ... and more than it
so plug_wide plug "-DALIGN=128" -z now "$L"             # an alignment the thread pointer does not have
so ifn ifn "" -z now "$L"                               # indirect functions
printf "VER_1 { global: ver; ver_inside; local: *; };\nVER_2 { global: ver; } VER_1;\n" > "$OUT/o/ver.map"
so ver ver "" -z now --version-script "$OUT/o/ver.map" "$L"   # one name, two versions
so relr relr "" -z now -Bsymbolic --pack-dyn-relocs=relr "$L" # its RELATIVE relocations are packed
clang $CF -fPIE "$HERE/mini.c" -o "$OUT/o/mini.o"
ld.lld -pie --eh-frame-hdr -z now --dynamic-linker /lib/none -rpath '$ORIGIN' -o "$OUT/mini" "$OUT/o/mini.o" "$L" "$OUT/ifn.so" "$OUT/ver.so"
