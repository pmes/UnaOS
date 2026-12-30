#!/bin/bash
# times.sh: how cargo and rustc read and set file times, in each toolchain: strace, no lane, one build of the small project
. $(dirname $0)/env.sh; C=stat,lstat,fstat,newfstatat,statx,utimensat,utime,utimes,futimesat,execve
for k in glibc musl; do . $K/proj.sh; lib 1; echo "== $k"; tr=$S/tr/times.$k
if [ $k = musl ]; then WRAP="/usr/bin/strace -f -qq -y -v -e trace=$C -o $tr" $K/mrun.sh 2026-10-26 $P cargo build --offline > $S/out/t 2>&1; else cd $P; $K/sealed.sh env -i PATH=$TC/bin:/usr/bin:/bin HOME=$H CARGO_HOME=$H/.cargo CARGO_TARGET_DIR=$TD CARGO_UNSTABLE_HOST_CONFIG=true CARGO_UNSTABLE_TARGET_APPLIES_TO_HOST=true CARGO_TARGET_APPLIES_TO_HOST=false strace -f -qq -y -v -e trace=$C -o $tr cargo build --offline > $S/out/t 2>&1; fi
python3 -I $K/times.py $tr; done
