#!/bin/bash
# arcpatch2.sh <base> <arc>: every UU non-doc file := HEAD's, then the diff base..arc applied with patch -F3. Does not git add.
base=$1; arc=$2; cd /home/user/UnaOS || exit 9
uu=$(git diff --name-only --diff-filter=U | grep -v '^docs/')
for f in $uu; do git show HEAD:$f > $f; done
for f in $(git diff --name-only $base $arc | grep -v '^docs/'); do
  echo "$uu" | grep -qxF "$f" || continue
  git diff $base $arc -- $f | patch -p1 --no-backup-if-mismatch -F3 2>&1 | grep -v '^patching\|succeeded'
done
find . -name '*.rej' -not -path './target/*' | head
