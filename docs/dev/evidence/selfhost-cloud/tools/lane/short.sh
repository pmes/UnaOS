#!/bin/bash
# short.sh <name>: the program's own words, then the names of a report, then the last line
S=/root/unaos-bench/scratch/cloud/wave36/selflane; n=$1
grep -av '^una-lane' $S/runs/$n.out | sed '/^ANSWERED AS UNAOS/,$d' | grep -av '^$' | tail -${2:-12} | cut -c1-300
awk '/^ANSWERED/{t="given "}/^WAIVED|^SHAPING/{t="waived"}/^PROCESSES/{t=""}t!=""&&/^  [^ ]/{print t,$0}' $S/runs/$n.report | cut -c1-170
grep -A6 '^PROCESSES' $S/runs/$n.report | cut -c1-150; grep '^RUN' $S/runs/$n.report; tail -1 $S/runs/$n.report
