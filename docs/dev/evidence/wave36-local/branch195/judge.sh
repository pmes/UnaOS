#!/bin/bash
# per work-commit line: own -> mapped...; print own, mapped, verdict (PATCHID | ADDED n/m), on-keeper?
S=/home/pmes/src/github.com/pmes/exec/scratch/branch195
pid(){ git diff-tree -p "$1" 2>/dev/null | git patch-id --stable | cut -d' ' -f1; }
added(){ git diff-tree -p --no-commit-id "$1" | awk '/^\+\+\+/{next} /^\+/{s=substr($0,2); gsub(/^[ \t]+|[ \t]+$/,"",s); if(length(s)>3) print s}' | sort -u; }
awk '/^    [0-9a-f]/{own=$1; m=""; for(i=3;i<=NF;i++){ if($i ~ /^\[/) break; m=m" "$i } print own m}' $S/list.txt | sort -u > $S/pairs.txt
while read own rest; do
  po=$(pid $own); best=""; 
  for k in $rest; do
    onk=no; git merge-base --is-ancestor $k origin/exec-keeper-trunk 2>/dev/null && onk=yes
    if [ "$(pid $k)" = "$po" ]; then v="PATCHID"; else
      added $own > $S/a.txt; added $k > $S/b.txt
      m=$(wc -l < $S/a.txt); n=$(comm -12 $S/a.txt $S/b.txt | wc -l); v="ADDED $n/$m"; fi
    echo "$own $k keeper=$onk $v"
  done
done < $S/pairs.txt > $S/judged.txt
