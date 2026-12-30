#!/bin/bash
# guard.sh <stage args>: the stage, stopped above 8 GB of memory in the session or 10 GB of target; waits for a free machine first
S=/root/unaos-bench/scratch/cloud/wave36/lanebench
until awk '{exit !($1<6)}' /proc/loadavg && [ $(free -m | awk 'NR==2{print $7}') -ge 6000 ]; do sleep 10; done
echo "start $(date +%T) load $(cut -d' ' -f1-3 /proc/loadavg)"
$S/stage.sh "$@" & p=$!
while kill -0 $p 2>/dev/null; do sleep 5
 a=$(free -m | awk 'NR==2{print $7}'); t=$(du -sm $S/w/home/una/target 2>/dev/null | cut -f1)
 if [ $a -lt 1500 ] || [ ${t:-0} -gt 10000 ]; then echo "STOP avail=$a target=$t"; L=$(ps -eo pid,args | awk -v r="$S/una-lane run" 'index($0,r)&&!/unshare|bash|env/{print $1}'); for x in $L; do [ "$(readlink /proc/$x/exe)" = $S/una-lane ] && kill $x; done; break; fi
done; wait $p; echo "end $(date +%T)"
