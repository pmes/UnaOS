#!/bin/bash
# what git does cloning a detached repository over smart http, protocol v2
# run sealed: sealed.sh bash THIS <empty dir> <git_core>/tests/http_server.py
W=$1; rm -rf $W; mkdir -p $W; cd $W
export HOME=$W GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@b GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@b
git init -q -b main work; cd work
for i in 1 2 3 4; do echo $i > f; git add f; git commit -qm c$i; done
git tag -a -m t v1; git checkout -q --detach; for i in 5 6; do echo $i > f; git commit -qam c$i; done
cd ..
git clone -q --bare work A.git            # detached, main behind HEAD
git -C A.git show-ref --head; cat A.git/HEAD
cp -r A.git B.git; git -C B.git update-ref -d refs/heads/main; git -C B.git tag -d v1 >/dev/null   # detached, no branch at all
python3 $2 $W smart > port & P=$!; sleep 1; U=http://127.0.0.1:$(cat port)
for r in A B; do for m in "" "--bare" "--depth 1" "--bare --depth 1" "--bare --single-branch" "--mirror"; do
 d=out-$r-$(echo $m|tr -d ' -'); echo "=== $r clone $m"
 GIT_TRACE_PACKET=1 git clone $m $U/$r.git $d 2>&1 | grep -E 'fetch> (want|have|deepen|include|ref-pref|done|thin|ofs)|clone> (want|deepen|include|ref-pref|done)|clone< .*HEAD|^(Note|warning|fatal|error)' | sed 's/^.*packet: *//'
 g=$d; [ -d $d/.git ] && g=$d/.git
 echo "HEAD: $(cat $g/HEAD)"; echo "-- packed-refs"; cat $g/packed-refs 2>/dev/null; echo "-- loose refs"; (cd $g; find refs -type f -exec sh -c 'echo "$1 $(cat $1)"' _ {} \;)
 echo "-- config"; tail -n +5 $g/config; [ -f $g/shallow ] && echo "shallow $(cat $g/shallow)"; [ -f $g/logs/HEAD ] && cat $g/logs/HEAD; echo "objects $(git -C $d rev-list --objects --all HEAD | wc -l)"
 [ $g != $d ] && echo "status: $(git -C $d status | head -2)"
done; done
kill $P
