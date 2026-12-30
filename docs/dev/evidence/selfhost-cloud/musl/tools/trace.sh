#!/bin/bash
# trace.sh <date>: hello, elf_core, vertex, abiprobe under strace, a fresh target each, two jobs (as syscalls.md did for glibc); the summary of maps.py beside each
. $(dirname $0)/env.sh; D=$1; A=$R/unaos/crates/user-abiprobe; w=$S/w/$D; export TD=$S/td-$D JOBS=2 EXTRA=CARGO_PROFILE_DEV_DEBUG=0
one() { n=$1; dir=$2; shift 2; rm -rf $TD; mkdir -p $TD; t=$(date +%s); WRAP="/usr/bin/strace -f -qq -v -y -s 4096 -ttt -T -o $S/tr/$D-$n.trace" $K/gate.sh $K/mrun.sh $D $dir "$@" > $S/tr/$D-$n.log 2>&1; echo "$D $n rc=$? s=$(($(date +%s)-t)) refused by the loader: $(grep -a -c 'ldrun: ' $S/tr/$D-$n.log)"; }
one hello $w rustc hello.rs -o hs -Clinker=rust-lld -Clinker-flavor=gnu-lld -Zunstable-options -Clink-self-contained=yes
one elf_core $R cargo build --offline --locked -p elf_core
one vertex $R cargo build --offline --locked -p vertex
[ $D = 2026-10-26 ] && RFL="RUSTFLAGS=-C link-arg=-T$A/user-abiprobe-x86.ld -C link-arg=-z -C link-arg=max-page-size=0x1000" one abiprobe $A cargo build --offline --locked --release -Z json-target-spec --target $R/unaos/x86_64-unknown-none.json
rm -rf $TD
