#!/bin/bash
# The cumulative PLAYERFACE budget: the tree at 1e535c03d (the Player before any cut) and the worktree, alternated, two
# rounds per profile, every profile test in one run. ONE target dir (the brief's) holds both trees' artifacts at the same
# paths and cargo's dep-info names the other tree's files: before EACH run both trees' sources are touched (mtimes only),
# so the run rebuilds from its own tree; the log's "Compiling stria (path)" is checked after.
S=/root/unaos-bench/scratch/cloud/wave36/striahostroads
W=/home/user/exec/striahostroads
export HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 CARGO_NET_OFFLINE=true
fresh() { local x; for x in $S/oldtree $W; do find $x -path '*/target' -prune -o \( -name '*.rs' -o -name 'Cargo.toml' \) -type f -print0 | xargs -0 touch; done; }
for prof in release dev; do
  fl=""; [ $prof = release ] && fl="--release"
  for round in 1 2; do
    for t in old new; do
      d=$W; [ $t = old ] && d=$S/oldtree
      fresh
      CARGO_DIR=$d $S/tools/cargorun.sh $S/logs/ALL-$t-$prof-$round.log test $fl -p stria --test playerface --test playerface_sound --test playerface_seek --test playerface_live_profile -- --ignored --nocapture profile
      echo "$t $prof $round built from: $(grep -o 'Compiling stria v[^ ]* ([^)]*' $S/logs/ALL-$t-$prof-$round.log | sed 's/.*(//')"
    done
  done
done
echo BUDGETDONE
