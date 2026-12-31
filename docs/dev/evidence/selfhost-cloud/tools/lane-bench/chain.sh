#!/bin/bash
# the ordered list, nothing waived; every stage's report is committed when it is there
S=/root/unaos-bench/scratch/cloud/wave36/lanebench; R=/home/user/exec/lanebench; E=$R/docs/dev/evidence/selfhost-cloud/lane-bench
exec < $S/brief.txt
keep(){ { echo "# $1: una-lane at $(cd $R; git rev-parse --short HEAD), the layer read at e565e58a3, --set stamps-ns"; grep -av '^una-lane' $S/runs/$1.out | sed '/^ANSWERED AS UNAOS/,$d' | grep -av '^$' | tail -12 | cut -c1-300; cat $S/runs/$1.report; } | sed "s#$S/##g" > $E/$1.txt
 cd $R && git add $E/$1.txt && git commit -q -m "lane-bench evidence: the $1 run under the bench's answers at e565e58a3

Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_015XT1DePsqSJavM8SkkPbX3" -- $E/$1.txt; }
for s in hello core builder boot kernel; do $S/guard.sh $s $s-e; keep $s-e; grep -q "exit=0 NOT" $S/runs/$s-e.report || { echo "FIRST FAILURE in $s"; break; }; done
sha256sum $S/w/home/una/target/x86_64-unaos/release/unaos-kernel; cp $S/w/home/una/target/x86_64-unaos/release/unaos-kernel $S/kernel-lane.elf; echo CHAIN-END
