#!/bin/bash
# run sealed: sealed.sh bash THIS <empty dir> <git_core>/tests/http_server.py
W=$1; rm -rf $W; mkdir -p $W; cd $W
export HOME=$W GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@b GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@b
git init -q -b main work; cd work
for i in 1 2 3 4; do echo $i > f; git add f; git commit -qm c$i; done
git branch zed; git branch abc; git branch old HEAD~2; git checkout -q --detach; cd ..
mk(){ git clone -q --bare work $1.git; }
det(){ git -C $1.git update-ref --no-deref HEAD $TIP; git -C $1.git update-server-info; }
TIP=$(git -C work rev-parse HEAD)
mk C                                   # detached at main = abc = zed
mk D; git -C D.git update-ref -d refs/heads/main; git -C D.git update-server-info     # = abc = zed, no main
mk M; git -C M.git update-ref -d refs/heads/main;  git -C M.git branch master abc; git -C M.git update-server-info   # abc master zed
mk N; git -C N.git update-ref -d refs/heads/zed;  git -C N.git update-ref -d refs/heads/main; git -C N.git update-ref -d refs/heads/abc; git -C N.git tag light HEAD; git -C N.git update-server-info   # tag only at HEAD, 'old' behind
for x in C D M N; do det $x; done; rm N.git/info/refs; git -C N.git update-server-info; echo N HEAD: $(cat N.git/HEAD)
git init -q --bare -b trunk E.git; git -C E.git update-server-info # empty
for md in smart dumb; do
python3 $2 $W $md > port & P=$!; sleep 1; U=http://127.0.0.1:$(cat port)
for r in C M N; do for m in "" "--bare" "--depth 1"; do
 [ $md = dumb ] && [ "$m" = "--depth 1" ] && continue
 d=out-$md-$r-$(echo $m|tr -d ' -'); echo "=== $md $r clone $m"
 GIT_TRACE_PACKET=1 git clone $m $U/$r.git $d 2>&1 | grep -E 'clone> (want|deepen|include)|clone< .*HEAD|^(Note|warning|fatal|error)' | sed 's/^.*packet: *//'
 g=$d; [ -d $d/.git ] && g=$d/.git
 echo "HEAD: $(cat $g/HEAD)"; cat $g/packed-refs 2>/dev/null; (cd $g; find refs -type f -exec sh -c 'echo "loose $1 $(cat $1)"' _ {} \;)
 echo "-- config"; tail -n +5 $g/config;
done; done
kill $P; done
