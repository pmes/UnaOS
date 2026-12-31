#!/bin/bash
# edit3.sh <glibc|musl> <lane options>: build; edit the library 3 s later, build; again. What does the program say each time?
. $(dirname $0)/env.sh; k=$1; shift; . $K/proj.sh; o=$S/runs/edit3-$k.out; s="$k ${*:-(answers of trunk)}:"
for i in 1 2 3; do [ $i = 1 ] || sleep 3; lib $i$i$i; build $o "$@"; s="$s  edit $i: exit $?, compiled $(grep -a -c Compiling $o), prints $(prog)"; done; echo "$s"
