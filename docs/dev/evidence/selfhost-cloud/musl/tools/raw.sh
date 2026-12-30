#!/bin/bash
# raw.sh <date>: the register of every call that names a folder or a file by number, unread: is AT_FDCWD 64 bits of -100, or 32? mmap's fd likewise
. $(dirname $0)/env.sh; D=$1; w=$S/w/$D; export TD=$S/td-raw JOBS=2
RAW=openat,newfstatat,statx,unlinkat,mkdirat,renameat,renameat2,linkat,readlinkat,faccessat,faccessat2,utimensat,fchmodat,fchownat,execveat,symlinkat,openat2,mmap,read,write,close,fcntl,ioctl,fstat,lseek
run() { rm -rf $TD; mkdir -p $TD; n=$1; d=$2; shift 2; WRAP="/usr/bin/strace -f -qq -e trace=$RAW,execve,arch_prctl -e raw=$RAW -o $S/tr/raw-$D-$n" $K/mrun.sh $D $d "$@" > $S/out/raw.log 2>&1; }
run hello $w rustc hello.rs -o hs -Clinker=rust-lld -Clinker-flavor=gnu-lld -Zunstable-options -Clink-self-contained=yes
run core $R cargo build --offline --locked -p elf_core
run quote $R cargo build --offline --locked -p quote
python3 -I $K/raw.py $S/tr/raw-$D-*; rm -rf $TD
