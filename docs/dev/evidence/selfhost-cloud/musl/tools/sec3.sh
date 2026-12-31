#!/bin/bash
# sec3.sh <glibc|musl> <tag> <rounds> <lane options>: the same-second test. Each round: at the start of a second write 1 and build;
# write 2 at once and build (missed = the program still prints 1); build again, nothing changed (needless = crates it compiled)
. $(dirname $0)/env.sh; k=$1; g=$2; N=$3; shift 3; . $K/proj.sh; o=$S/runs/sec-$k-$g
missed=0; same=0; needless=0; ahead=0; lead=0; bad=0; warn=0
for i in $(seq $N); do
 python3 -c "import time;t=time.time();time.sleep(1.01-t%1)"
 lib ${i}1; build $o-a.out "$@" || bad=$((bad+1)); a=$(date +%s); lib ${i}2; b=$(date +%s); build $o-b.out "$@" || bad=$((bad+1))
 [ "$a" = "$b" ] && same=$((same+1)); [ "$(prog)" = "n=${i}2" ] || missed=$((missed+1))
 build $o-c.out "$@" || bad=$((bad+1)); needless=$((needless+$(grep -a -c '^ *Compiling' $o-c.out)))
 for x in a b c; do z=$(grep -a -o '[0-9]* answers lay ahead of the clock, by at most [0-9]* ms' $o-$x.out); set -- "$@"; y=$(echo "$z" | awk '{print $11}'); z=$(echo "$z" | awk '{print $1}'); ahead=$((ahead+${z:-0})); [ ${y:-0} -gt $lead ] && lead=$y; done
 warn=$((warn+$(cat $o-[abc].out | grep -a -i 'future\|clock skew\|modified in' | grep -a -v 'FILE TIMES\|futures' | wc -l)))
done
echo "| $k | $g | $N | $same | $missed | $needless | $ahead | $lead ms | $warn | $bad |"
