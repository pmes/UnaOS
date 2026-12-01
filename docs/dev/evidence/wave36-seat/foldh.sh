#!/bin/bash
# foldh <name> <SRid> "<title>" "<test command>" ["<handlers.md row prefix>"] : fold one host branch end to end (handlers.md sheet); stop on any conflict or red.
n=$1; id=$2; title=$3; tcmd=$4; row=$5
W=/root/unaos-bench/scratch/cloud/wave36
cd /home/user/UnaOS || exit 9
source $W/foldlib.sh
foldone $n 2>&1 | tail -1
for f in $(git status --short | grep '^UU' | awk '{print $2}'); do
  case $f in docs/dev/LEDGER.md) python3 -I $W/keepboth.py $f; git add $f;;
    docs/dev/blueprint/handlers.md) [ -n "$row" ] && { base=$(git merge-base HEAD exec-rmbp-$n); git show HEAD:$f > $f; python3 -I $W/rowsplice2.py $f exec-rmbp-$n "$row" $base 2>&1 | tail -1 | grep -q '^spliced' && [ "$(wc -l < $f)" = 119 ] && python3 unaos/scripts/blueprint-check.py 2>&1 | tail -1 | grep -q PASS && git add $f || { git checkout -m $f 2>/dev/null; echo "autosplice failed for $row"; }; };;
  esac
done
python3 -I $W/ledgerdedup.py && git add docs/dev/LEDGER.md 2>/dev/null
if [ -f $W/arcs/$n ] && git status --short | grep -q '^UU'; then   # AUTOCOMPOSE (seat, 2026-11-30): HEAD's row + the arc's own span; HEAD's file + the arc's own diff
  read -r abase aarc < $W/arcs/$n
  if git status --short | grep -q '^UU docs/dev/blueprint/handlers.md'; then
    { python3 -I $W/rowarc.py "$abase" "$aarc" || python3 -I $W/rowclause.py "$abase" "$aarc" "$id" || python3 -I $W/rowins2.py "$abase" "$aarc"; } > $W/$n-auto.log 2>&1 && [ "$(wc -l < docs/dev/blueprint/handlers.md)" = 119 ] && python3 -c "import sys;l=open('docs/dev/blueprint/handlers.md').read().split(chr(10))[89];sys.exit(0 if l.count('(')-l.count(')')==2 else 1)" && git add docs/dev/blueprint/handlers.md || { git checkout -m docs/dev/blueprint/handlers.md 2>/dev/null; echo "autocompose row failed"; }
  fi
  bash $W/arcpatch2.sh "$abase" "$aarc" >> $W/$n-auto.log 2>&1
  if [ -z "$(find . \( -name '*.rej' -o -name '*.orig' \) -not -path './target/*' | head -1)" ]; then for f in $(git diff --name-only --diff-filter=U | grep -v '^docs/'); do grep -q '^<<<<<<<\|^>>>>>>>' $f || git add $f; done; else echo "autocompose rej: $(find . -name '*.rej' -not -path './target/*' | tr '\n' ' ')"; fi
  echo "autocomposed $abase..$aarc"
fi
uu=$(git status --short | grep '^UU' | awk '{print $2}')
for f in $uu; do c=$(grep -c '^<<<<<<<' "$f"); [ "$c" != 0 ] && { echo "STOP markers in $f"; exit 2; }; done
[ -z "$uu" ] || { echo "STOP unresolved: $uu"; exit 2; }
[ "$(grep -c "$id" docs/dev/LEDGER.md)" -ge 1 ] || { echo "STOP no $id ledger row"; exit 3; }
[ -f /root/unaos-bench/scratch/cloud/wave36/noclause-$id ] || [ "$(grep -c "$id" docs/dev/blueprint/handlers.md)" -ge 1 ] || { echo "STOP no $id clause in handlers.md"; exit 3; }
python3 unaos/scripts/blueprint-check.py 2>&1 | tail -1 | grep -q PASS || { python3 unaos/scripts/blueprint-check.py 2>&1 | tail -3; echo "STOP blueprint"; exit 4; }
cargo metadata --locked --offline >/dev/null 2>&1 || { echo "STOP lockfile"; exit 5; }
export PKG_CONFIG_PATH=$W/nle1/alsa/pc CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 TMPDIR=$W/tmp
for c in $(git diff --cached --name-only | grep "/src/\|/tests/" | sed "s#/\(src\|tests\)/.*##" | sort -u); do [ -f "$c/src/lib.rs" ] && touch "$c/src/lib.rs"; [ -f "$c/src/main.rs" ] && touch "$c/src/main.rs"; [ -d "$c/tests" ] && find "$c/tests" -name "*.rs" -exec touch {} +; done # stale shared-target rlibs and test binaries
bash -c "$tcmd" > $W/$n-fold.log 2>&1; rc=$?
grep -E '^test result|^error|panicked|Finished' $W/$n-fold.log | sort | uniq -c | head -12
[ $rc = 0 ] || { echo "STOP red rc=$rc"; exit 6; }
foldcommit $n $id "$title" 2>&1 | tail -1
git worktree remove --force /home/user/exec/$n 2>/dev/null; git worktree prune
. /root/unaos-bench/scratch/cloud/wave36/proxy.env 2>/dev/null; git push -u origin claude/optimistic-ramanujan-r3qyu5 2>&1 | tail -1
git log --oneline -1 | cut -c1-60
