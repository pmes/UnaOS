#!/bin/bash
# edit.sh <tag> <lane options>: build, run; build again; edit the library 2 s later, build, run; edit within the same second, build, run
S=/root/unaos-bench/scratch/cloud/wave36/lanebench; H=$S/w/home/una; g=$1; shift; export TD=$H/tproj; rm -rf $TD
b(){ $S/lane.sh edit-$g-$1 $H/proj "${@:2}" -- cargo build --offline; echo "$1 rc=$? $(grep -a -o 'Compiling proj' $S/runs/edit-$g-$1.out | sort | uniq -c | tr -s ' ' | tr '\n' ';') -> $(cp $TD/debug/proj $H/tmp/pr; chmod +x $H/tmp/pr; $H/tmp/pr 2>&1)"; }
echo 'pub fn n() -> u32 { 1 }' > $H/proj/src/lib.rs; b first "$@"; b again "$@"; sleep 3
echo 'pub fn n() -> u32 { 2 }' > $H/proj/src/lib.rs; b edited "$@"
echo 'pub fn n() -> u32 { 3 }' > $H/proj/src/lib.rs; b samesec "$@"; b samesec2 "$@"
