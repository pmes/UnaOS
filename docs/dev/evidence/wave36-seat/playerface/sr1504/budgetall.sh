#!/bin/bash
# The cumulative PLAYERFACE budget (SR1504's method): the tree at 1e535c03d (the Player before any cut) built and run in
# its OWN directory and its OWN target dir; the worktree in the brief's target dir; alternated, two rounds per profile.
# budgettable.py refuses to print a ratio unless each pair of runs came from different trees AND target dirs.
S=/root/unaos-bench/scratch/cloud/wave36/striahostroads
W=/home/user/exec/striahostroads
export HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 CARGO_NET_OFFLINE=true
profs=${PROFS:-release dev}
for prof in $profs; do
  fl=""; [ $prof = release ] && fl="--release"
  for round in 1 2; do
    CARGO_DIR=$S/oldtree CARGO_TGT=$S/tgt-old $S/tools/cargorun.sh $S/logs/ALL-old-$prof-$round.log test $fl -p stria --test playerface_sound --test playerface_seek --test playerface_live_profile -- --ignored --nocapture profile
    CARGO_DIR=$W $S/tools/cargorun.sh $S/logs/ALL-new-$prof-$round.log test $fl -p stria --test playerface_sound --test playerface_seek --test playerface_live_profile -- --ignored --nocapture profile
  done
done
echo BUDGETDONE
