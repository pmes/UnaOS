#!/bin/bash
# relro.sh <date>: which pages of the musl libc.so, the driver and libgcc_s are read-only while rustc runs (it waits for its source on stdin)
. $(dirname $0)/env.sh; T=$S/t/$1; f=$S/ff.$$; mkfifo $f; $T/sys/bin/rustc - --emit=metadata -o $S/w/relro.rmeta --crate-type lib < $f & p=$!; exec 9> $f; sleep 1.5
awk '/dyn\/libc.so|librustc_driver|dyn\/libgcc_s/{print $1,$2,$3,$6}' /proc/$p/maps | sed 's#/root.*/##'; echo 'pub fn f(){}' >&9; exec 9>&-; wait $p; echo "rustc rc=$?"; rm -f $f
readelf -lW $T/dyn/libc.so | awk '/GNU_RELRO/{print "libc.so",$1,$3,$6}'
