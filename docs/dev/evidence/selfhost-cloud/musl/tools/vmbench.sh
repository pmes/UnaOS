#!/bin/bash
# vmbench.sh <stream of maps.py, .xz or plain>: build vmbench.rs over this tree's vm.rs and run it
. $(dirname $0)/env.sh; d=$S/vmbench; mkdir -p $d; cp $K/vmbench.rs $d/main.rs
awk '/^\/\/\/ One mapped range/{p=1}/^\/\/ The user frame pool/{exit}p' $R/unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | grep -v '^// ----' > $d/vm_part.rs
rustc +nightly-2026-10-26 --edition 2024 -O $d/main.rs -o $d/vmbench 2>&1 | grep -E '^error' -A6; x=$1; case $1 in *.xz) x=$d/stream; xz -dc $1 > $x;; esac; $K/gate.sh $d/vmbench $x
