#!/usr/bin/env python3
# classify.py — judge each class-B sha (gate: "sha not an ancestor of any track head") in a FULL clone.
# Usage (from the worktree root): python3 classify.py <classB-shas.txt> <classB-rows.txt> <scratchdir> > table.tsv
# scratchdir must hold track-subjects.tsv (git log --no-merges --format='%H%x09%s' <tracks>) and
# track-patchids.txt (git log --no-merges -p <tracks> | git patch-id --stable).
# Classes:
#   ON-TRACK-HERE        ancestor of a ref the gate reads as a track head (refs/heads/hw-*, main, origin/hw-*, origin/main)
#   REBASED-AS <sha>     not on a track, but a track commit carries the same stable patch-id (or, failing that,
#                        the identical subject AND the same patch-id is absent only because the diff differs: reported
#                        as SUBJECT-ONLY in the evidence and NOT used to rewrite a row)
#   ONLY-ON <ref> NEVER LANDED   on no track, no same-patch-id commit on a track
#   OBJECT MISSING       not a commit in this clone
import subprocess, sys, collections

def git(*a):
    return subprocess.run(["git", *a], capture_output=True, text=True)

shas = [l.strip() for l in open(sys.argv[1]) if l.strip()]
rows = collections.defaultdict(list)
for l in open(sys.argv[2]):
    p = l.split()
    if len(p) >= 3:
        rows[p[2]].append(f"{p[0].split('/')[-1]}:{p[1]}")
scratch = sys.argv[3]
heads = git("for-each-ref", "--format=%(refname:short)", "refs/heads/hw-*", "refs/heads/main",
            "refs/remotes/origin/hw-*", "refs/remotes/origin/main").stdout.split()
extra = ["origin/exec-keeper-trunk", "origin/claude/optimistic-ramanujan-r3qyu5"]
subj = collections.defaultdict(list)
for l in open(f"{scratch}/track-subjects.tsv"):
    h, _, s = l.rstrip("\n").partition("\t")
    subj[s].append(h)
pid = collections.defaultdict(list)
for l in open(f"{scratch}/track-patchids.txt"):
    p, h = l.split()
    pid[p].append(h)

def anc(a, b):
    return git("merge-base", "--is-ancestor", a, b).returncode == 0

def oldest_on_track(cands):
    # choose the candidate reachable from main if any, else first; report short 9
    for c in cands:
        if anc(c, "main"):
            return c
    return cands[0]

print("sha\trows\tclass\tevidence")
for s in shas:
    r = rows.get(s, [])
    rs = ",".join(r)
    full = git("rev-parse", "--verify", "-q", s + "^{commit}").stdout.strip()
    if not full:
        amb = git("rev-parse", "--disambiguate=" + s).stdout.split()
        print(f"{s}\t{rs}\tOBJECT MISSING\tcat-file fails; disambiguate gives {len(amb)} object(s)")
        continue
    on = [h for h in heads if anc(full, h)]
    if on:
        print(f"{s}\t{rs}\tON-TRACK-HERE\tancestor of {' '.join(on)}")
        continue
    ex = [h for h in extra if anc(full, h)]
    cont = git("for-each-ref", "--contains", full, "--format=%(refname:short)").stdout.split()
    cont = [c for c in cont if c != "origin/HEAD"]
    subject = git("log", "-1", "--format=%s", full).stdout.strip()
    date = git("log", "-1", "--format=%cs", full).stdout.strip()
    ismerge = len(git("log", "-1", "--format=%P", full).stdout.split()) > 1
    p = subprocess.run(["git", "patch-id", "--stable"], input=git("show", full).stdout,
                       capture_output=True, text=True).stdout.split()
    same_pid = pid.get(p[0], []) if p else []
    same_subj = subj.get(subject, [])
    exs = (" ; also ancestor of " + " ".join(ex)) if ex else ""
    contained = f"contained by {len(cont)} ref(s): {' '.join(cont[:6])}{' ...' if len(cont) > 6 else ''}"
    if same_pid:
        t = oldest_on_track(same_pid)
        print(f"{s}\t{rs}\tREBASED-AS {t[:8]}\tsame patch-id {p[0][:12]} on track as {t[:12]} ({len(same_pid)} copy); "
              f"subject \"{subject}\" {date}; {contained}{exs}")
        continue
    br = ex[0] if ex else (cont[0] if cont else "(no ref)")
    note = ""
    if same_subj:
        note = f"; SUBJECT-ONLY match on track {' '.join(x[:12] for x in same_subj[:3])} (diff differs, row not rewritten)"
    if ismerge:
        note += "; is a merge commit (no patch-id)"
    print(f"{s}\t{rs}\tONLY-ON {br} NEVER LANDED\tsubject \"{subject}\" {date}; {contained}{exs}{note}")
