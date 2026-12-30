#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; mkdir -p $S/ll; cd $S/ll; printf 'void _start(void){__asm__("mov $60,%%eax;xor %%edi,%%edi;syscall");}' > a.c; gcc -c -O1 a.c
export TD=$S/ll; $S/envrun.sh strace -f -qq -v -y -s 4096 -ttt -T -o $S/tr/lldsys.trace /usr/bin/ld.lld a.o -o a1; ./a1; echo "ld.lld out rc=$?"
$S/envrun.sh strace -f -qq -v -y -s 4096 -ttt -T -o $S/tr/lldrust.trace /root/.rustup/toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld -flavor gnu a.o -o a2; ./a2; echo "rust-lld out rc=$?"
