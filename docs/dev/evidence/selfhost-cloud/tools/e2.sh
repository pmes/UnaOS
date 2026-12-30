#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; export TD=$S/td-e2; A=/home/user/exec/selfsurf/unaos/crates/user-abiprobe; rm -rf $TD; mkdir -p $TD; cd $A
EXTRA="LD_PRELOAD=$S/big.so BIG_LOG=$S/tr/big.log" $S/envrun.sh env "RUSTFLAGS=-C link-arg=-T$A/user-abiprobe-x86.ld -C link-arg=-z -C link-arg=max-page-size=0x1000" cargo build --offline --locked --release -Z json-target-spec --target /home/user/exec/selfsurf/unaos/x86_64-unknown-none.json > $S/tr/big.out 2>&1; echo "argv cap 256: rc=$?"; cat $S/tr/big.log; tail -n 3 $S/tr/big.out | cut -c1-300; rm -rf $TD
