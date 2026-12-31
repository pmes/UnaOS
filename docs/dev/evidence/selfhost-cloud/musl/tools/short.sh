#!/bin/bash
# short.sh <name> [lines]: the program's own last words, the names of the lane's report, its processes and its last line
. $(dirname $0)/env.sh; n=$1; sed '/^ANSWERED AS UNAOS/,$d' $S/runs/$n.out | grep -av '^una-lane\|^$' | tail -${2:-6} | cut -c1-250
awk '/^ANSWERED/{t="given "}/^WAIVED|^SHAPING/{t="waived"}/^PROCESSES/{t=""}t!=""&&/^  [^ ]/{print t,$0}' $S/runs/$n.report | cut -c1-150; grep -A6 '^PROCESSES' $S/runs/$n.report | cut -c1-150; grep '^RUN' $S/runs/$n.report; tail -1 $S/runs/$n.report
