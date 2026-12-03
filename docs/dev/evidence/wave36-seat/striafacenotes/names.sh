#!/bin/bash
# names.sh <tag>: the sorted "result name" set of every test line across the four suite logs
S=/root/unaos-bench/scratch/cloud/wave36/striafacenotes
for p in timeline_core stria stria-view nle; do
  awk -v p=$p '/^     Running /{bin=$2} /^test .* \.\.\. (ok|FAILED|ignored)$/{print p"|"bin"|"$2"|"$NF}' $S/suite-$1-$p.log
done | sort
