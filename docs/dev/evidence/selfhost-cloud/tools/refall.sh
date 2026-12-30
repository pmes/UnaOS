#!/bin/bash
R=/root/unaos-bench/scratch/cloud/wave36/selfsurf/ref.sh
cat <<L | while read l s; do $R $l $s; done
none 334:38
statfs 137:38
linkat 265:38
utimensat 280:38
faccessat2 439:38
FIONBIO 16:1:21537:25
TCGETS 16:1:21505:25
F_SETLK 72:1:6:22
clone3 435:38
trunk_table table:/root/unaos-bench/scratch/cloud/wave36/selfsurf/table.txt
trunk_table+args 16:1:21537:25 72:1:6:22 334:38 table:/root/unaos-bench/scratch/cloud/wave36/selfsurf/table.txt
L
