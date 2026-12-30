#!/bin/bash
# hello.sh <name> <lane options...>
n=$1; shift; rm -f /root/unaos-bench/scratch/cloud/wave36/selflane/w/home/una/hello; /root/unaos-bench/scratch/cloud/wave36/selflane/lane.sh $n /root/unaos-bench/scratch/cloud/wave36/selflane/w/home/una "$@" -- rustc hello.rs -Clinker=/root/unaos-bench/scratch/cloud/wave36/selflane/hostld -Zunstable-options -Clinker-flavor=gnu-lld; echo "$n rc=$? built=$(test -x /root/unaos-bench/scratch/cloud/wave36/selflane/w/home/una/hello && /root/unaos-bench/scratch/cloud/wave36/selflane/w/home/una/hello)"
