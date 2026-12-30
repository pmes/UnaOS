#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf
mount --make-rprivate /
[ -d /dev/fd ] && echo "devfd -> $(readlink /dev/fd)"
( "$S/ref.sh" onecpu_fd256_base 334:38 ) 
( ulimit -n 256; taskset -c 0 $S/ref.sh onecpu_fd256 334:38 )
unshare -m bash -c "mount -t tmpfs none /sys; $S/ref.sh nosys 334:38"
unshare -m bash -c "mount -t tmpfs none /mnt; touch /mnt/null; mount --bind /dev/null /mnt/null; mount --move /mnt /dev; $S/ref.sh devnullonly 334:38"
unshare -m bash -c "mount -t tmpfs none /proc; $S/ref.sh noproc 334:38"
unshare -m bash -c "mount -t tmpfs none /proc; mkdir /proc/self; ln -s /root/.rustup/toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu/bin/rustc /proc/self/exe;  $S/ref.sh noproc_but_exe 334:38"
