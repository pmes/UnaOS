#!/bin/bash
# clockback.sh: build; the volume's clock is set back; edit, build; 3 s later edit, build; build with nothing changed. 4 rounds each. (The clock the program reads is not moved.)
. $(dirname $0)/env.sh; echo '| toolchain | clock set back by | kind of clock | first edit not built, of 4 | second, 3 s later, not built, of 4 | compiled with nothing changed |'; echo '|---|---|---|---|---|---|'
for k in glibc musl; do for d in 1 10 7200 90000; do for u in "" --clock-unsure; do a=0; b=0; c=0; for i in 1 2 3 4; do . $K/proj.sh; o=$S/runs/back-$k.out; A=(--set stamps-ns --waive clock); lib 1; build $o "${A[@]}"; A+=(--clock-shift -$d $u)
lib 2; build $o "${A[@]}"; [ $(prog) = n=2 ] || a=$((a+1)); sleep 3; lib 3; build $o "${A[@]}"; [ $(prog) = n=3 ] || b=$((b+1)); build $o "${A[@]}"; c=$((c+$(sed '/^ANSWERED/,$d' $o | grep -a -c Compiling))); done; [ -z "$u" ] && w="somebody set it" || w="nobody set it"; echo "| $k | $d s | $w | $a | $b | $c |"; done; done; done
