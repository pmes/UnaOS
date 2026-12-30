#!/bin/sh
# LDSOGNU (SR2145): the host's own static glibc relinked as libc.so.6, as arroyo relinks musl's libc.a: a libc this loader can start, for the
# host's real rustc and cargo. The libraries that glibc 2.34 folded into libc.so.6 become empty ones.
#   build.sh <out dir>      exit 3 and a reason on stdout: this host has not what it takes
set -eu
OUT=$1; HERE=$(cd "$(dirname "$0")" && pwd)
no() { echo "$1"; exit 3; }
for t in gcc ld.lld llvm-objcopy ar python3; do command -v $t >/dev/null || no "$t absent"; done
A=$(gcc -print-file-name=libc.a); [ -f "$A" ] || no "libc.a absent"
D=$(dirname "$A"); G=$(gcc -print-file-name=libgcc.a); H=$(gcc -print-file-name=libgcc_eh.a)
M=$(ls "$D"/libm-*.a 2>/dev/null | head -1); [ -n "$M" ] || no "libm-<version>.a absent (not a glibc)"
S=$(gcc -print-file-name=libgcc_s.so.1); Z=$(gcc -print-file-name=libz.so.1)
[ -f "$S" ] || no "libgcc_s.so.1 absent"
[ -f "$Z" ] || no "libz.so.1 absent"
mkdir -p "$OUT/o"; cd "$OUT/o"
ar t "$A" > members
for m in malloc.o cxa_thread_atexit_impl.o inet_ntoa.o dl-reloc-static-pie.o dl-find_object.o dl-iteratephdr.o; do
    grep -qx $m members || no "libc.a has no $m (another glibc than this was written for)"
done
cp "$A" c.a
ar d c.a malloc.o cxa_thread_atexit_impl.o inet_ntoa.o dl-reloc-static-pie.o
ar x "$A" dl-find_object.o dl-iteratephdr.o
llvm-objcopy --redefine-sym _dl_find_object=static_find_object dl-find_object.o
llvm-objcopy --redefine-sym dl_iterate_phdr=static_iterate_phdr dl-iteratephdr.o       # the loader's own answers instead
ar r c.a dl-find_object.o dl-iteratephdr.o
python3 "$HERE/unhide.py" c.a c2.a
python3 "$HERE/unhide.py" "$M" m2.a
gcc -O2 -fPIC -ftls-model=initial-exec -fno-builtin -w -c "$HERE/shim.c" -o shim.o
# The program may bring its own malloc (rustc does): libc's own calls must reach that one.
echo '{ malloc; free; calloc; realloc; memalign; aligned_alloc; posix_memalign; valloc; pvalloc; malloc_usable_size; };' > malloc.list
ld.lld -shared -Bsymbolic --dynamic-list=malloc.list --eh-frame-hdr -z now -z norelro -soname libc.so.6 -o "$OUT/libc.so.6" \
    "$D/crti.o" --whole-archive c2.a m2.a --no-whole-archive shim.o "$G" "$H" "$D/crtn.o"
echo 'int empty_;' > empty.c; gcc -fPIC -c empty.c -o empty.o
for n in libm.so.6 libdl.so.2 librt.so.1 libpthread.so.0 ld-linux-x86-64.so.2; do ld.lld -shared -soname $n -o "$OUT/$n" empty.o; done
cp "$S" "$Z" "$OUT/"
