# LEDGERCLASSB — class-B rows whose work reached no track

Measured 2026-12-02 in the full clone (`/home/pmes/src/github.com/pmes/UnaOS-rmbp`, not shallow), worktree
`exec-ledgerclassb` at f5548c11c. Input: `docs/dev/evidence/wave36-seat/ledgerrows/classB-shas.txt` (165 shas)
and `classB-rows.txt` (266 rows). Script: `classify.py` here; table: `classB-table.tsv` here.

## Result: none

All 165 shas exist as commit objects here, and every one is an ancestor of at least one ref the gate reads as a
track head (`git for-each-ref refs/heads/hw-* refs/heads/main refs/remotes/origin/hw-* refs/remotes/origin/main`):

| reached by | shas |
|---|---|
| hw-rmbp, hw-jetson, hw-pi4 and their origin refs, not main | 87 |
| every track head including main | 75 |
| every track head including main and hw-pi4-v3d-ct1 | 3 |

So 266 of 266 class-B rows are fine in the full clone; 0 had a stale sha (no REBASED-AS); 0 name work that
reached no track; 0 objects missing. The full-clone gate run (`gate-before.txt`) prints zero findings of the
form `is <status> but sha X is not an ancestor of any track head`. The class was a property of the other seat's
shallow clone, which held only main and the origin/hw-* refs and history from 2026-09-24.

No row was changed for this task.

## Not class B, surfaced by the full clone (listed, not changed)

The shallow clone skipped 219 missing shas as no verdict. In the full clone the gate reports 125 findings
`names sha X which is not a commit in this repo` (93 distinct tokens; table: `sha-missing-fullclone.tsv`):

* 61 tokens are all decimal digits (`1115012`, `9999989`, ...): numbers the bare-hex regex reads as short shas.
  A gate question (or an author's label such as `n:`), not a lost commit.
* 32 tokens are hex and `git rev-parse --disambiguate` finds no object of any kind on any of the clone's
  3385 refs. These rows cite a commit nobody can fetch from this machine either. Most cited: `280080d2`
  (rmbp-ledger B460-B48x, many rows), `da1f6d20` (LEDGER SR63 SR81 SR87 SR144 SR145), `SR228` (five shas),
  `B1010` (four shas). Owner of each row decides: find the sha on another machine, or reword.

## SR37's DOCSYNC.md (lookup for the seat, after merging 8b405f261)

`git log --all --oneline -- docs/dev/evidence/host-1004/DOCSYNC.md` over all 3385 refs: 0 lines. No ref name
contains `docsync`. `15ccbcc1` is no object here (`git rev-parse --disambiguate` empty; 0 hits in
`git cat-file --batch-all-objects`). The only commits that mention DOCSYNC are ledger edits: 97641097a (2026-10-05,
"LEDGER SR37 DOCSYNC", touches only docs/dev/LEDGER.md), c485afc6f and dcdc316dc. `docs/dev/evidence/host-1004/` on
other refs holds AMBER1.md DEPS.md FACET.md HOLOCRON1.md PRINCIPIA2.md VEINTLS.md, never DOCSYNC.md. The file
exists nowhere in this clone; nothing was added.
