#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; export TD=$S/td-z; cd $S/hello
$S/envrun.sh $S/refuse 16:1:21537:25 -- rustc --version; echo "FIONBIO refused, --version rc=$?"
for i in 1 2 3; do t=$(date +%s.%N); timeout 30 $S/envrun.sh $S/refuse 234:0 -- rustc hello.rs --out-dir $TD; echo "tgkill answers 0 and sends nothing: rc=$? s=$(echo "$(date +%s.%N)-$t"|bc)"; done
