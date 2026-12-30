#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; export TD=$S/td-z; cd /home/user/exec/selfsurf
for spec in 334:38 234:0 334:38 234:0; do rm -rf $TD; mkdir -p $TD; t=$(date +%s.%N); timeout 200 $S/envrun.sh $S/refuse $spec -- cargo build --offline --locked -p quote > $S/tr/z2.log 2>&1; echo "$spec quote rc=$? s=$(echo "$(date +%s.%N)-$t"|bc)"; done; rm -rf $TD
