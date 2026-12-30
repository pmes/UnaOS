#!/bin/bash
# ref.sh <label> <specs...> : hello and the vertex build with the refusals on
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; l=$1; shift
export TD=$S/td-ref
rm -rf $TD; mkdir -p $TD; cd $S/hello
$S/envrun.sh $S/refuse "$@" -- rustc hello.rs --out-dir $TD > $S/tr/ref-$l-hello.log 2>&1; a=$?; [ $a = 0 ] && a="0 runs=$($TD/hello)"
rm -rf $TD; mkdir -p $TD; cd /home/user/exec/selfsurf
$S/envrun.sh $S/refuse "$@" -- cargo build --offline --locked -p elf_core > $S/tr/ref-$l-elf.log 2>&1; b=$?
$S/envrun.sh $S/refuse "$@" -- cargo build --offline --locked -p elf_core > $S/tr/ref-$l-elf2.log 2>&1; f=$(grep -c Compiling $S/tr/ref-$l-elf2.log)
$S/envrun.sh $S/refuse "$@" -- cargo build --offline --locked -p quote > $S/tr/ref-$l-quote.log 2>&1; c=$?
echo "$l | hello rc=$a | elf_core rc=$b, second build recompiles=$f | quote (build scripts) rc=$c"
rm -rf $TD
