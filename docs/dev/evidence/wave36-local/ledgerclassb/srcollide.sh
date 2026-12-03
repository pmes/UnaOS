#!/usr/bin/env bash
# srcollide.sh — every SR id that carries two different names across the named refs (LEDGERCLASSB task 5).
# The name is the first all-caps word (3+ chars) after the first `**` of the item cell, else its first 40 chars.
# Output: id, then each name with the refs that carry it; an id with two names on ONE ref (a duplicate) shows that ref twice.
# Reads docs/dev/LEDGER.md at each ref with `git show`; changes nothing.
refs="exec-ledgerclassb origin/exec-keeper-trunk exec-pathauth origin/exec-pathauth exec-readside origin/exec-readside
origin/exec-unafsreplace origin/exec-fatreplace origin/exec-aetherfaces origin/exec-stor1mv origin/exec-exitstack
origin/exec-onekeys-kernel2 main origin/hw-rmbp"
for r in $refs; do
  git show "$r:docs/dev/LEDGER.md" 2>/dev/null | awk -v r="$r" -F'|' '
    $2 ~ /^ *SR[0-9]+ *$/ { id=$2; gsub(/ /,"",id); it=$3;
      b=it; if (match(b, /\*\*/)) b=substr(b, RSTART+2);
      if (match(b, /[A-Z][A-Z0-9_]*[A-Z0-9]/) && RLENGTH>=3) nm=substr(b,RSTART,RLENGTH); else nm=substr(b,1,40);
      print id "\t" nm "\t" r }'
done | sort -t$'\t' -k1,1V -k2,2 | awk -F'\t' '
  { key=$1; names[key][$2]=names[key][$2] " " $3 }
  END { for (k in names) { c=0; for (n in names[k]) c++; if (c>1) { printf "%s", k; for (n in names[k]) printf "\t%s =%s", n, names[k][n]; print "" } } }' | sort -V
