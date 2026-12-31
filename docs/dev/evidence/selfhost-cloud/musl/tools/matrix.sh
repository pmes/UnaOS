#!/bin/bash
# matrix.sh: sec3.sh over every set of file times and both toolchains
. $(dirname $0)/env.sh; echo '| toolchain | file times | rounds | edited in the second its build ended | edits MISSED | needless compiles | answers ahead of the clock | at most | words of cargo or rustc on it | builds that failed |'; echo '|---|---|---|---|---|---|---|---|---|---|'
for k in glibc musl; do
 $K/sec3.sh $k today 8; $K/sec3.sh $k stamps-ns 8 --set stamps-ns --waive clock; $K/sec3.sh $k stamps-fat 8 --set stamps-fat
 for c in "no-room:source */src/lib.rs" "no-room:outputs */tproj/*" "no-room:dep-info */dep-*,*.d" "no-room:rlib,rmeta *.rlib,*.rmeta" "no-room:both */src/lib.rs,*/tproj/*"; do $K/sec3.sh $k ${c%% *} 6 --set stamps-ns --waive clock --no-room "${c#* }"; done
 $K/sec3.sh $k no-room:every-3rd 6 --set stamps-ns --waive clock --no-room-every 3
done
