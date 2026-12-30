#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf
export TD=/root/unaos-bench/scratch/cloud/wave36/tgt-selfsurf CH=$S/chome; cd /home/user/exec/selfsurf
t=$(date +%s); n=$1; shift
$S/envrun.sh strace -f -qq --seccomp-bpf -e trace=execve -s 400 -o $S/tr/$n.exec cargo build --offline --locked --workspace --keep-going "$@" > $S/bb/$n.log 2>&1
echo "$n rc=$? s=$(($(date +%s)-t)) compiled=$(grep -c '^ *Compiling' $S/bb/$n.log) $(grep -c '^error' $S/bb/$n.log)"
