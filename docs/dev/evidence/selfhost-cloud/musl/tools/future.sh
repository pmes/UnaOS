#!/bin/bash
# future.sh: a source dated one hour ahead of the clock, Linux's own answers (--off): does cargo or rustc say so, does it act on it?
. $(dirname $0)/env.sh; for k in glibc musl; do . $K/proj.sh; o=$S/runs/future-$k.out; lib 7; touch -d '+1 hour' $P/src/lib.rs; s="$k, the source an hour ahead:"
for i in 1 2 3; do build $o --off; s="$s build $i compiled $(sed '/^ANSWERED/,$d' $o | grep -a -c Compiling), words about it $(sed '/^ANSWERED/,$d' $o | grep -a -i -c 'future\|clock skew');"; done; echo "$s prints $(prog)"
touch $P/src/lib.rs; build $o --off; s="$k, dated now again: compiled $(sed '/^ANSWERED/,$d' $o | grep -a -c Compiling)"; touch -d '+1 hour' $(find $TD -name 'dep-*' -path '*fingerprint*'); lib 8; build $o --off; echo "$s; then the dep-info files an hour ahead and the source edited: compiled $(sed '/^ANSWERED/,$d' $o | grep -a -c Compiling), prints $(prog)"; done
