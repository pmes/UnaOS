#!/bin/bash
# sec.sh <lane options>: five times: at the start of a second write and build, then write again and build in that same second
S=/root/unaos-bench/scratch/cloud/wave36/lanebench; H=$S/w/home/una; export TD=$H/tproj; stale=0; same=0
for i in 1 2 3 4 5 6 7 8; do
 python3 -c "import time;t=time.time();time.sleep(1.01-t%1)"
 echo "pub fn n() -> u32 { ${i}1 }" > $H/proj/src/lib.rs; $S/lane.sh sec1 $H/proj "$@" -- cargo build --offline; a=$(date +%s)
 echo "pub fn n() -> u32 { ${i}2 }" > $H/proj/src/lib.rs; b=$(stat -c %Y $H/proj/src/lib.rs); c=$(find $TD -name 'dep-lib-proj' -printf '%T@\n' | sort -n | tail -1)
 $S/lane.sh sec2 $H/proj "$@" -- cargo build --offline; cp $TD/debug/proj $H/tmp/pr; chmod +x $H/tmp/pr; r=$($H/tmp/pr)
 [ "${c%.*}" = "$b" ] && same=$((same+1)); [ "$r" = "n=${i}2" ] || stale=$((stale+1)); done
echo "edited in the build's own second: $same of 8; old program kept: $stale"
