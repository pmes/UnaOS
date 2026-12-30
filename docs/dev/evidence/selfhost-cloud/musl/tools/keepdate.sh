#!/bin/bash
# keepdate.sh: on a volume whose last stamp ran ahead (its build outputs keep no nanoseconds), a source edited AFTER the build is brought in from another volume by `cp -p`,
# which gives the copy its own, true, date. Is it built?
. $(dirname $0)/env.sh; for k in glibc musl; do for c in "all with room" "outputs without room"; do . $K/proj.sh; o=$S/runs/keep-$k.out; A=(--set stamps-ns --waive clock); [ "$c" = "all with room" ] || A+=(--no-room '*/tproj/*')
lib 1; build $o "${A[@]}"; lead=$(grep -a -o 'by at most [0-9]* ms' $o); sleep 2; mkdir -p $S/w/other; echo 'pub fn n() -> u32 { 2 }' > $S/w/other/lib.rs
$K/sealed.sh $S/bin/una-lane run --home $H "${A[@]}" -- /usr/bin/cp -p $S/w/other/lib.rs $P/src/lib.rs > $S/runs/cp.out 2>&1; c1=$?; build $o "${A[@]}"; echo "$k, $c (answers ahead of the clock $lead): cp -p exit $c1, of a source edited 2 s after the build: compiled $(sed '/^ANSWERED/,$d' $o | grep -a -c Compiling), prints $(prog)"; done; done
