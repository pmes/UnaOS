#!/bin/bash
# SR1504: the per-picture steady state, old (1e535c03d in its own target dir) vs new, each fixture in its own process,
# alternated, five runs each; refuses unless the two binaries come from different trees and target dirs.
S=/root/unaos-bench/scratch/cloud/wave36/striahostroads
export CARGO_NET_OFFLINE=true HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9
for prof in release dev; do
  fl=""; [ $prof = release ] && fl="--release"
  CARGO_DIR=$S/oldtree CARGO_TGT=$S/tgt-old $S/tools/cargorun.sh $S/logs/ps-old-$prof.log test $fl -p stria --test playerface_pic_cost --no-run
  CARGO_DIR=/home/user/exec/striahostroads $S/tools/cargorun.sh $S/logs/ps-new-$prof.log test $fl -p stria --test playerface_pic_cost --no-run
  BO=$(grep -o "Executable tests/playerface_pic_cost.rs ([^)]*" $S/logs/ps-old-$prof.log | sed 's/.*(//')
  BN=$(grep -o "Executable tests/playerface_pic_cost.rs ([^)]*" $S/logs/ps-new-$prof.log | sed 's/.*(//')
  CO=$(grep -o 'Compiling stria v[^ ]* ([^)]*' $S/logs/ps-old-$prof.log | sed 's/.*(//')
  echo "$prof old: $BO (from $CO)"; echo "$prof new: $BN"
  case "$BO" in $S/tgt-old/*) ;; *) echo "REFUSED: old binary not from tgt-old"; exit 1;; esac
  case "$BN" in $S/tgt-old/*) echo "REFUSED: new binary from tgt-old"; exit 1;; esac
  case "$CO" in $S/oldtree/*|"") ;; *) echo "REFUSED: old stria not from the old tree"; exit 1;; esac
  for c in pattern-720p pattern-1080p h264-720p h264-1080p; do
    for r in 1 2 3 4 5; do
      for t in old new; do
        B=$BO; [ $t = new ] && B=$BN
        v=$(PICCOST_CASE=$c PICCOST_DIR=$S/cg2 $B --ignored --exact playerface_pic_cost_steady --nocapture 2>/dev/null | awk '/PICSTEADY/{print $2}')
        echo "$prof $c $t $r $v"
      done
    done
  done
done
echo PSDONE
