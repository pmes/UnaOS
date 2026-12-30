#!/bin/bash
# chain.sh [t] [r]: the ordered stages to the kernel crate: t = this trunk's answers, r = rung 7's; the three answers that stop a build are waived in both
. $(dirname $0)/env.sh; w=path./dev/null,ioctl.FIONBIO,mkdir.write
for n in ${*:-t r}; do o="--waive $w"; [ $n = r ] && o="--set rung7 $o"; rm -rf $S/lh; for s in hello pm core vertex builder boot kernel; do $K/mstage.sh $s $s-$n $o; done; sha256sum $S/lh/home/una/target/x86_64-unaos/release/unaos-kernel; done
