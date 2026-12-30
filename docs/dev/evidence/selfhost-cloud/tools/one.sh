#!/bin/bash
# one.sh <name> <cwd> <cmd...>: fresh target dir, traced run, then an untraced sampled run, then a preload-counted run
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; n=$1; d=$2; shift 2
export TD=$S/td-$n
for mode in trace sample preload; do
  rm -rf "$TD"; mkdir -p "$TD"; cd "$d"; t0=$(date +%s.%N)
  case $mode in
   trace) $S/envrun.sh strace -f -qq -v -y -s 4096 -ttt -T -o $S/tr/$n.trace "$@" > $S/tr/$n.trace.log 2>&1;;
   sample) $S/envrun.sh python3 -I $S/sample.py $S/tr/$n.sample "$@" > $S/tr/$n.sample.log 2>&1;;
   preload) rm -f $S/tr/$n.pre; EXTRA="LD_PRELOAD=$S/pre.so PRE_LOG=$S/tr/$n.pre" $S/envrun.sh "$@" > $S/tr/$n.pre.log 2>&1;;
  esac
  echo "$n $mode rc=$? s=$(echo "$(date +%s.%N)-$t0"|bc) td=$(du -sm $TD|cut -f1)M"
done
rm -rf "$TD"
