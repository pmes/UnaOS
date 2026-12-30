#!/bin/bash
# keepdate.sh: a source edited <wait> after a build on another volume and brought in with its own, true, date (cp -p, tar, under the lane). Is it built? 4 rounds each
. $(dirname $0)/env.sh; echo '| toolchain | build outputs | brought in by | edited after the build | the volume was ahead by, at most | not built, of 4 |'; echo '|---|---|---|---|---|---|'
one() { c=$1; t=$2; w=$3; miss=0; lead=0; for i in 1 2 3 4; do . $K/proj.sh; o=$S/runs/keep-$k.out; A=(--set stamps-ns --waive clock); [ "$c" = "with room" ] || A+=(--no-room '*/tproj/*'); lib 1; build $o "${A[@]}"; y=$(grep -a -o 'by at most [0-9]* ms' $o | awk '{print $4}'); [ ${y:-0} -gt $lead ] && lead=$y
sleep $w; rm -rf $S/w/other; mkdir -p $S/w/other/src; echo 'pub fn n() -> u32 { 2 }' > $S/w/other/src/lib.rs; if [ $t = tar ]; then tar -C $S/w/other -cf $S/w/o.tar --format=posix src/lib.rs; x=(/usr/bin/tar -C $P -xf $S/w/o.tar); else x=(/usr/bin/cp -p $S/w/other/src/lib.rs $P/src/lib.rs); fi
$K/sealed.sh $S/bin/una-lane run --home $H "${A[@]}" --waive path./dev/null -- "${x[@]}" > $S/runs/cp.out 2>&1 || echo "$t failed"; build $o "${A[@]}"; [ $(prog) = n=2 ] || miss=$((miss+1)); done; echo "| $k | $c | $t | $w s | $lead ms | $miss |"; }
for k in glibc musl; do for t in cp tar; do one "with room" $t 0; one "with room" $t 2; for w in 0 1 2; do one "without room" $t $w; done; done; done
