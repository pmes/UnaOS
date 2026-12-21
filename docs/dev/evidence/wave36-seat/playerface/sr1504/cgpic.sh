#!/bin/bash
# SR1504: callgrind the Player's per-picture work, old (1e535c03d, its own target dir) vs new; refuses to compare unless
# the two executables come from different trees and target dirs.
S=/root/unaos-bench/scratch/cloud/wave36/striahostroads
export CARGO_NET_OFFLINE=true HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9
CARGO_DIR=$S/oldtree CARGO_TGT=$S/tgt-old $S/tools/cargorun.sh $S/logs/cgp-old-build.log test -p stria --test playerface_pic_cost --no-run
CARGO_DIR=/home/user/exec/striahostroads $S/tools/cargorun.sh $S/logs/cgp-new-build.log test -p stria --test playerface_pic_cost --no-run
BO=$(grep -o "Executable tests/playerface_pic_cost.rs ([^)]*" $S/logs/cgp-old-build.log | sed 's/.*(//')
BN=$(grep -o "Executable tests/playerface_pic_cost.rs ([^)]*" $S/logs/cgp-new-build.log | sed 's/.*(//')
CO=$(grep -o 'Compiling stria v[^ ]* ([^)]*' $S/logs/cgp-old-build.log | sed 's/.*(//')
echo "old binary: $BO (stria compiled from: $CO)"; echo "new binary: $BN"
case "$BO" in $S/tgt-old/*) ;; *) echo "REFUSED: the old binary is not from the old target dir"; exit 1;; esac
case "$CO" in $S/oldtree/*) ;; *) echo "REFUSED: old stria not compiled from the old tree"; exit 1;; esac
[ "$BO" != "$BN" ] || { echo "REFUSED: same binary"; exit 1; }
for t in old new; do
  B=$BO; [ $t = new ] && B=$BN
  for c in pattern_720p h264_720p; do
    PICCOST_FILE=$S/cg2/h264-720p.mp4 valgrind --tool=callgrind --callgrind-out-file=$S/cg2/$t-$c.out $B --ignored --exact playerface_pic_cost_$c > $S/cg2/$t-$c.txt 2>&1
  done
done
echo CGDONE
