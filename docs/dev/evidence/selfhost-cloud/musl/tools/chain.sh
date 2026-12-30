#!/bin/bash
# chain.sh: the ordered stages to the kernel crate, twice: this trunk's answers, and rung 7's; the three answers that stop a build are waived in both
. $(dirname $0)/env.sh; w=path./dev/null,ioctl.FIONBIO,mkdir.write
for c in "t --waive $w" "r --set rung7 --waive $w"; do set -- $c; n=$1; shift; rm -rf $S/lh; for s in hello pm core vertex builder boot kernel; do $K/mstage.sh $s $s-$n "$@"; done; sha256sum $S/lh/home/una/target/x86_64-unaos/release/* 2>/dev/null | grep -v '\.d$'; done
