#!/bin/bash
# speed.sh: tools/vertex by both toolchains of the pin, no lane, one job, a fresh target: wall, processor time, the largest process
. $(dirname $0)/env.sh; export TD=$S/td-speed; tm=$E/tools/lane/tm.py
for r in 1 2; do for k in glibc musl; do rm -rf $TD; export HM=$S/h/speed-$k; mkdir -p $HM; $K/gate.sh true
if [ $k = musl ]; then WRAP="/usr/bin/python3 -I $tm $S/out/speed" $K/mrun.sh 2026-10-26 $R cargo build --offline --locked -p vertex > $S/out/sp.log 2>&1
else sed "s#\$S/bin/una-lane run --home \$H#/usr/bin/python3 -I $tm $S/out/speed#; s#\$(dirname \$0)#$K#" $K/glane.sh > $S/out/gplain.sh; bash $S/out/gplain.sh $HM $R cargo build --offline --locked -p vertex > $S/out/sp.log 2>&1; fi; echo "$k: $(cat $S/out/speed)"; done; done; rm -rf $TD
