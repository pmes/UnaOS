# BRANCHREG (LEDGER SR1315) — design, at cut efc05d2e5 (exec-rmbp-branchreg)

## ALIGN
(a) CODEX handler: none. docs/dev/exec-branches.txt is the GATE-BRANCH registry, and
    unaos/scripts/ledger-check.sh + unaos/scripts/branch-census.sh are repo tooling in the host gate family that
    docs/dev/blueprint/gates.md owns (INDEX.md:76, "files it owns: `unaos/arroyo`, `unaos/scripts/` …"). No
    handler's capability is involved, nothing ships in an image, and no handler code is touched or created.
(b) BP-shape-2 / BP-handlers-4 / R104: not applicable, and checked rather than assumed. R104 (RULINGS.md:135)
    governs an OS capability: one no_std core under unaos/libs/ that the host handler and the ring-3 ELF both
    link. This arc adds no capability and touches no core, handler, ring-3 or kernel file. Every changed line is
    in a registry text file, two bash+python host gates, LEDGER.md and an evidence dir. No face exists, so there
    is no face-only code. handlers.md (960 KB in 119 lines) is too large to read whole in one context. I checked
    it by grep: none of its rows names exec-branches.txt, ledger-check.sh or branch-census.sh. ring3.md and
    shape.md were read whole; neither anchors a file this arc changes.
(c) BP-gates rows the diff touches, each checked against the diff:
    - BP-gates-1 (the pre-commit leg is `./arroyo gates` into a log, never a pipe): kept. Before every commit I
      run `./arroyo gates > gates.log 2>&1; echo rc=$?` and `ledger-check.sh > log; rc=$?`.
    - BP-gates-2 (every host gate carries a control; a broken pattern is exit 2): kept and extended. The new
      shallow posture gets a CONTROL that must pass and a PLANT that must red, both in ledger-check.sh's `_CTL`
      fixture block on its throwaway full and shallow clones. A misfire exits 2 before any verdict.
      branch-census.sh's own `_probe` gains the pure-function cases.
    - BP-gates-7 (one row per finding; 7 cells, no pipe, no scratch path; anchor ledger-check.sh:1-20): kept.
      The ledger-check.sh header lines 1-20 do not move (my edits are at the `_CTL` block and the
      fold-in tail). Row SR1315 has 7 cells, no `|`, no scratch path and no hex token.
    - BP-gates-10 (durable records under docs/dev/evidence): kept. The tables and the before/after lists go to
      docs/dev/evidence/wave36-seat/branchreg/.
    - BP-gates-12 (design before code): kept (this file goes in every commit body).
    - Not touched, checked: BP-gates-3/4/5/6/8/9/11/13/14/15. None of their scripts or anchors changes.
      gates.md is NOT edited: its §5 LEDGERFW line ("GATE-LEDGER … after the branch census) runs it too, its
      exit folded the same way") stays true.
    blueprint line at hand-back: `blueprint: gates kept=BP-gates-1,BP-gates-2,BP-gates-7,BP-gates-10,BP-gates-12 changed=none`.
(d) LAWS: §3 "An executor branch is closed only by a line in docs/dev/exec-branches.txt" (LAWS.md:82-90,
    GATE-BRANCH, per ref never per name); §5 "A check that cannot fire is an absent one" and "Wrong-strict is worse
    than wrong-lenient"; §5 "Verification comes from execution" (go-red by mutation); §5 "A pipe launders the
    verdict" and "A pipe also launders a POPULATION" (the `sort -u` instance, LAWS.md:431); §3 "Never trash
    code" (R20: no registry line is deleted without a verbatim copy in evidence); §3 "Nothing durable lives in
    a round's scratch" (R32); §0 "Write down what was said, invent nothing" (no state invented, item 2).

## MEASUREMENT AT THE CUT (efc05d2e5; shallow: 21 boundary commits, oldest visible history 2026-08-18,
## the newest boundary 19a45a86d 2026-09-24; main 131d89584 is ITSELF a boundary)
`bash unaos/scripts/branch-census.sh .` rc=1, 0.4 s:
`refs=889 reached=33 unreached=856 registered=46 (of them reached=1) owed=7 red=2441` (the brief's 2,439 was
taken earlier. The ref population lives in the shared object store and grows as sibling executors cut branches,
so every finding diff below is taken as two back-to-back runs over two registry versions, see TESTS).
Full ledger-check rc=1 (GATE-LEDGER RED 213, NO VERDICT 156+266). `./arroyo gates`: `GATES: 25 run 24 green ->
FAIL`; the one red row is `gate=deps rc=1 deps-audit --check (policy any): 90 crates, 25 failing`, already red
at the cut.

THE 2441, BY CAUSE (counts sum; list saved as red-cut.txt):
- 1595 MALFORMED registry lines (field count != 5): 343 one field `name|exec-rmbp-name|sha`, 34 two fields
  `name|branch|cut <sha>`, 27 three fields `name|branch|/home/user/exec/x|cut <sha>|wave36 cutNNh`, 367 four
  fields `exec-rmbp-x <sha> wave36 cutNNh`, 690 six fields (`refs/heads/x <sha> FOLDED-BY-HAND (this commit)
  <date>`, `exec-rmbp-f39x <sha> FOLDED (kernel batch B…)`), 27 seven, 8 eight, 43 nine, 38 ten (`exec-rmbp-x |
  /home/user/exec/x | cut <sha> | NAME | wave36`), 12 eleven, 6 with 15-23.
- 811 UNREGISTERED unreached refs (641 origin, 170 local).
- 22 FOLDED-BY-HAND/SUPERSEDED fold shas on no track ref (all September orin/rmbp lines, e.g. fec8acdc, 83dbb1e1).
- 12 IN-FLIGHT older than 14 days (rmbp September refs, "stopped on the credit pause 2026-09-23").
- 1 state `(PARKED` outside the enum (line 1668).
1595 + 811 + 22 + 12 + 1 = 2441.

THE REGISTRY (2052 lines: 34 comment lines, 1 blank line 1, 2017 data lines). Lines 1-1647 are in LOCALE sort order
(the comment header first, alphabetised: line 1 is the blank, then `#`, then the indented field lines), and
lines 1648-2052 are appended unsorted.
Per line → the refs it names (by full refname, or by bare name → refs/heads + refs/remotes/origin of that name):
- 422 five-field lines: 376 name a ref that is NOT in this clone (they only print the "no longer exists"
  note), 45 name an unreached ref, 1 names a reached ref.
- 1595 malformed lines: 1438 name refs that are not in this clone (the cloud container's local branches, gone
  since the 10-26 reset and the worktree removals; no origin copy), 157 name 261 unreached refs.

ITEM 1, THE SORT. `git log --follow` reaches back to 19a45a86d (2026-09-24, the shallow boundary). The file was
SEEDED 2026-09-22 in a commit beyond the cut, so its first version is not visible. All 1840 visible versions
before the sort carry the SAME 35-line top header (md5 identical across 400 sampled; 19a45a86d's equals
dc5f30e5d's byte for byte), plus a second 4-line block mid-file (`# IN FLIGHT — the 2026-09-22 rmbp rescue
round …`, dc5f30e5d lines 243-246, after a blank at 242).
THE COMMIT THAT SORTED IT: d9ec9b656 (2026-11-16 20:33:25, "fold nlestandinaudioeditor (SR713)", parents
dc5f30e5d 9bc345125, the seat's fold of exec-rmbp-nlestandinaudioeditor onto the cloud trunk). Evidence:
`sort -u <(git show dc5f30e5d:F) <(git show 9bc345125:F) | diff - <(git show d9ec9b656:F)` = exactly ONE line,
`> exec-rmbp-nle6utp1 9dbb320a8 wave36 cut78h`. The result is the locale-order `sort -u` union of both
parents plus one appended registration (the `LC_ALL=C` order does not match). The `sort -u` also collapsed the
header's five bare `#` lines into one. Every one of the 954 visible versions after it starts with the blank line.
THE TOOL: no script sorts it. Read-only greps over foldq.sh, foldh.sh, foldlib.sh, fold.sh, foldresumeh.sh,
the cut*.py writers and docs/dev/evidence/wave36-seat/*.sh|*.py find no `sort` on this path. fold.sh
leaves registry conflicts "for the seat's hand", and foldh.sh resolves only LEDGER.md and handlers.md (a
conflicted .txt reaches `STOP unresolved`). So the d9ec9b656 resolution was a hand command at the seat that took
`sort -u` of both sides. The diff proves the shape; no file names the command.

ITEM 5, THE WRITERS (read-only):
- foldlib.sh `foldcommit` (also docs/dev/evidence/wave36-seat/foldlib.sh:4) runs `sed -i
  "s|^refs/heads/exec-rmbp-$n .*|refs/heads/exec-rmbp-$n   $s FOLDED-BY-HAND (this commit) 2026-10-27|"`.
  That writes a SIX-field line (`(this commit)` is two words and there is no fold sha), the date is the literal
  2026-10-27 on every fold, and it rewrites only a line that starts with `refs/heads/exec-rmbp-$n `, so a
  bare-name line (`exec-rmbp-x …`, `x|exec-rmbp-x|…`) is never closed. The same function then runs `git add -A` in
  /home/user/UnaOS, which sweeps every uncommitted registry edit in the main checkout into the fold commit.
  That is why the 4-field, 1-field and 10-field lines first appear INSIDE fold commits (e.g. 173a4d5b3 "fold
  aetherfontdbcache (SR684)", e2ddb23f0, a5edc1d56, 3574a1c9c) and in no executor commit.
- The one-field `name|sha|…` shape: the seat's /root/unaos-bench/scratch/cloud/wave36/exec-branches-pending.txt
  holds exactly that shape today (`exec-rmbp-fatchainswap|99a98dab6|keeper-trunk`).
- No script writes the 4-field `exec-rmbp-x <sha> wave36 cutNNh` or the 10-field `| /home/user/exec/x |` lines.
  They were added by commands at the seat that the scratch scripts do not record.
- The sort: d9ec9b656, above.

THE REFS. Track refs in this clone: refs/heads/main = origin/main 131d89584 (09-17), origin/hw-jetson =
origin/hw-pi4 92f7778e5 (09-24), origin/hw-rmbp cfab79f04 (11-03). The cloud trunk
claude/optimistic-ramanujan-r3qyu5 (95fa1f0ac, local and origin) and the united line origin/exec-keeper-trunk
(99a98dab6; it contains the cloud trunk, 1974 commits ahead; my base contains it) are NOT track refs, and
origin/exec-keeper-trunk is itself in the census population (`exec-*`). The 856 unreached refs, per ref:
- 261 tips that are ANCESTORS of the cloud trunk (152 local, 109 origin) and 2 of the keeper line only:
  executor branches folded by `git merge` (fold.sh) onto a non-track line. 203 of the 263 have a tip subject
  `Merge … claude/optimistic-ramanujan… into exec-…` (the executor pulled trunk; the fold then merged that).
  All 261 are named ONLY by malformed lines.
- 274 bench branches (origin/exec-rmbp-*, 2026-11, /home/pmes paths in their rows) whose own last commit's
  subject sits on the keeper line as a NEW commit (273) or on the cloud trunk (1): applied as new commits, so
  the tip is not an ancestor. None is named by any line.
- 2 whose subject is on a track (both have valid five-field lines).
- 317 whose subject is on no line: 254 from September (189 rmbp, 64 orin, 1 other; 43 of them hold valid
  five-field lines, 211 are unregistered). These tips are at or before the shallow cut, and this clone cannot
  answer their ancestry. 63 more from Nov/Dec: 40 in flight NOW (exec-rmbp-branchreg, -ledgergate,
  -gateoneface, -fatchainswap, the stria face siblings, exec-apstack …) and 23 from November.
- Shallow honesty, measured: a negative ancestry answer here is provable only if the tip descends from
  every shallow boundary reachable from a track. 0 of 856 qualify (main itself is a boundary). So in THIS clone
  every UNREGISTERED / STALE / age / fold-off-track red is premised on an answer the history cannot give.
  /root/unaos-bench/scratch/cloud/wave36/branchreg/fxtry: a depth-1 clone reds a ref at c1 that IS an ancestor
  of main ("UNREGISTERED"), and the full clone does not.

THE 1438 + 157 MALFORMED LINES BY TRUTH (fold evidence = a commit on a track / cloud / keeper whose subject is
`fold <name> (` or whose body lists `<name> … folded by hand`):
- 470 name gone refs with a fold commit ON A TRACK (origin/hw-rmbp, the 10-19..10-27 folds), almost all
  `refs/heads/exec-rmbp-x <tip> FOLDED-BY-HAND (this commit) <date>`.
- 612 name gone refs whose fold commit is ONLY on the cloud trunk.
- 356 name gone refs with no fold by subject. Most are `(this commit)` / `(batch, legs at this commit)` /
  `FOLDED (kernel batch cutNN …)`, whose fold is the commit that WROTE the line. The build resolves each with
  `git log -S'<the exact line>' --reverse -1` and classes it track / cloud-only / not visible.
- 157 name the 261 unreached cloud-merged refs.

## STOP-AND-REPORT (item 2) — THE SEAT DECIDES BEFORE I CHOOSE A STATE FOR THESE
A fold that exists only on the cloud trunk (or the keeper line) is, by branch-census.sh:239-242, "a fold nobody
can fetch". FOLDED-BY-HAND/SUPERSEDED with such a sha REDs, so I will not write one. In that position now:
  REFS (judged by the gate):  261 refs whose tip IS on the cloud trunk + 2 on the keeper line (= 263), plus 274
                              bench refs whose content is on the keeper line as new commits (537 refs in all).
  LINES naming gone refs:     612 lines whose fold is only on the cloud trunk, plus the cloud-only share of the 356
                              (counted at build).
  ON A TRACK, acceptable:     470 lines (origin/hw-rmbp folds) + the track share of the 356.
The candidates the brief names, measured against these:
  (1) IN-FLIGHT owner rmbp with the cut date: every such cut is dated 2026-11-16 or earlier except the Dec
      ones, so about 500 of the 537 RED at once on the 14-day rule. It also says "in flight" of branches that
      are finished. Not truthful.
  (2) a new state (say `FOLDED-OFF-TRACK <sha-on-cloud-or-keeper>`: the fold sha must resolve and be an ancestor
      of origin/exec-keeper-trunk or the cloud trunk; printed every run like LOST, never silent; RED once a
      track reaches the tip, asking for FOLDED-BY-HAND). This is a branch-census.sh change plus a header line
      (the enum is written in both).
  (3) the track list gains the united line (refs/remotes/origin/exec-keeper-trunk; it contains the cloud trunk)
      — then the 263 are REACHED and need no line, every cloud fold sha becomes fetchable so FOLDED-BY-HAND is
      writable, and the 274 bench refs get FOLDED-BY-HAND <keeper commit> on evidence. It is a TRACKREFS change in
      branch-census.sh:81-83 and a LAWS.md:84 / header wording change ("main · hw-rmbp · hw-jetson · hw-pi4").
      The census would also have to stop judging the keeper ref itself (it is `exec-*`).
  My recommendation: (3), because it is the only one under which every line can be written TRUE with the existing
  states. It is the seat's word; I build the passed choice exactly. Until the answer, items 2-3 build only the
  state-independent lines (track folds, per-ref splitting, in-flight Dec lines, the gone-ref list).

## GRANT NEEDED (rule 3): unaos/scripts/branch-census.sh
The brief puts item 4's change in ledger-check.sh, but GATE-BRANCH's verdict code is not there. ledger-check.sh
only CALLS branch-census.sh (ledger-check.sh:1378) and folds its exit code in (:1379-1381). The shallow posture
has to live where `judge` runs (branch-census.sh:205-252 and the walk at :272-284). I ask for branch-census.sh to
be added to FILES for item 4 (and for option 2 or 3 above if chosen). Without it, item 4 cannot be built in
ledger-check.sh alone except by parsing the census's printed text, which would be a second copy of the verdict
(refused at the fold).

## THE MECHANISM I EXTEND, AND WHAT I WILL NOT DUPLICATE
- The registry stays the ONE file and the five-field shape the script parses (branch-census.sh:169-197). No
  second registry, no sidecar. Evidence tables go to docs/dev/evidence/wave36-seat/branchreg/.
- `judge` (branch-census.sh:205) stays the ONE per-ref verdict, unchanged. The shallow posture is a small pure
  function `posture(kind, is_reached, shallow)` applied to judge's result in the walk: in a shallow clone a
  `red` judged for a ref that is NOT reached becomes `nv`. Every red judge returns except "LOST but reached" is
  premised on `not is_reached` (judge's own structure: :209-218 return before any negative-ancestry red), and
  "LOST but reached" rests on a POSITIVE answer, which a shallow clone can prove, so it stays red. Registry
  SHAPE reds (field count, enum, date, duplicate, argument mismatch, :174-197) do not depend on history and stay red.
- SR1314's shape, copied exactly rather than reinvented: `SHALLOW = rev-parse --is-shallow-repository`
  (ledger-check.sh:204-209); NO VERDICT is a counted, printed line, exit 2 when nothing is red, never a pass
  (ledger-check.sh:1347-1350, :1363-1364); fixtures in `_CTL` reuse its A/B/C repos (ledger-check.sh:1067-1182).
- The fold-in at ledger-check.sh:1378-1381 today says `[ "$brc" = 2 ] && exit 2`: a census NO VERDICT exits at
  once, which hides a GATE-LEDGER red behind a 2 and skips the firmware census. Once shallow NV exists, that
  happens on every shallow run. The fold-in becomes "red wins, then no verdict": `[ "$brc" = 1 ] && rc=1;
  [ "$brc" = 2 ] && [ "$rc" = 0 ] && rc=2`. That is the same rule as the python's own "exit 2 when nothing is
  red". This is the only ledger-check.sh change outside `_CTL`.
- Not built (proposal only): the descent proof (a negative is provable when the tip descends from every track
  boundary). It buys 0 of 856 here, and SR1314 did not do it either.

## FILES AND THE SHAPE OF EACH CHANGE (one commit per item; MEASURE line in every body)
C1 RESTORE THE HEADER (docs/dev/exec-branches.txt only). The 35-line header from dc5f30e5d, verbatim, at the top;
   under it a blank and a dated note (`# BRANCHREG 2026-12-03 (LEDGER SR1315): …` — the sort's commit and
   what this arc rewrote, 3-4 lines). The data lines go back to the visible order: dc5f30e5d's order for the
   lines it had, with its blank + 4-line `# IN FLIGHT` block restored verbatim where it stood. Lines added
   after dc5f30e5d follow in the order of the first-parent commit that first carried them (dc5f30e5d..HEAD).
   No data line changes, so no verdict changes. Finding diff: only the `exec-branches.txt:<n>` line numbers
   in malformed-line messages move; content-keyed diff = 0. The blank line 1 goes.
C2 EVERY LINE FIVE FIELDS, TRUE (docs/dev/exec-branches.txt). Per REF, never per name:
   - a malformed line that names an existing ref is replaced by ONE line PER REF it names (local and origin
     are two lines), tip = `git rev-parse` of that ref now, and the state per the seat's STOP answer;
   - a gone-ref line with a fold on a track → `refs/heads/<name> <tip from the line> FOLDED-BY-HAND
     <the fold sha, on a track> <date of the fold>` (the `(this commit)` lines get the commit that wrote them,
     checked to be the fold of that branch);
   - a gone-ref line whose fold is cloud-only → per the STOP answer;
   - a line naming only reached refs → by the script's own stale check a non-LOST line on a reached ref is
     `ok` (:217-218) and a LOST one REDs (:214-216). The rule tolerates the line and the header says none is
     needed. I keep valid five-field ones; a MALFORMED one naming only reached refs is removed (0 at the cut);
   - two lines for one ref (a cut line and a later fold line) collapse into one, the evidence of both in the table;
   - a line whose ref is not in this clone and whose fold is not findable is REMOVED from the registry and listed
     verbatim in docs/dev/evidence/wave36-seat/branchreg/unresolved-lines.txt with the reason. Nothing is
     guessed, and nothing is lost (R20: the evidence file keeps every byte);
   - the `(PARKED` line: its ref per the same rules.
   Evidence: lines-table.tsv (old line → new line(s) or removal, the class, the commands' answers).
C3 THE UNREGISTERED REFS (docs/dev/exec-branches.txt + refs-table.tsv). Sorted by owner (exec-rmbp-* cloud seat
   = named by a cloud-trunk fold or merged into it; exec-rmbp-* bench = /home/pmes rows, keeper-line
   commits; exec-orin*, exec-pi*, others) and by fact (merged into a track / folded by hand with a findable
   fold sha / superseded by a named later ref / tip only). Registered: the ones whose truth this clone
   establishes, the same as C2, plus the 40 in flight now as `IN-FLIGHT rmbp <cut date>` with tip = the cut sha
   (for my own branch: efc05d2e5 2026-12-03). The rest are listed per owner in
   unregistered-by-owner.txt (the 211 September refs: ancestry not answerable here, listed for the bench's
   full clone).
   THE TRUNK-MERGE TIPS (item 3's question): an executor branch whose tip is `Merge <trunk> into exec-…` holds
   two kinds of commits: its own work (non-merge) and the trunk pull. The rule should judge the branch's OWN
   work: closed when `git rev-list --no-merges <tip> --not <tracks>` is empty AND every merge in
   `rev-list --merges <tip> --not <tracks>` has an empty combined diff (`git diff-tree --cc` = a clean merge
   carries no resolution; HEAD.md batch 3-4 has executors RESOLVE conflicts in that merge, which is work).
   I measure how many refs that rule would close (against the tracks, and against the keeper line for
   comparison) and report it. No special case goes into the script without the seat's word.
C4 SHALLOW HONESTY (unaos/scripts/ledger-check.sh + branch-census.sh if granted):
   branch-census.sh: `SHALLOW` computed once; `posture()` as above; the walk sends `nv` to `nvs` (counted by
   kind: UNREGISTERED · STALE · IN-FLIGHT-age · fold-off-track); the census line gains `shallow=yes nv=N`; one
   line `GATE-BRANCH: NO VERDICT — N finding(s) rest on "not an ancestor" in a shallow clone (UNREGISTERED a ·
   STALE b · IN-FLIGHT-age c · fold-off-track d): not judged, so this run cannot pass`; exit 1 if red, else 2 if
   nv, else 0; `_probe` gains posture("red", False, True) == "nv", posture("red", True, True) == "red",
   posture("red", False, False) == "red"; the CONTRACT comment gains one bullet; the GO-RED tail gains the cut.
   ledger-check.sh: the fold-in above; `_CTL` gains the GATE-BRANCH fixtures (below); the GO-RED FOURTH CUT
   block gains the new lines.
C5 LEDGER (docs/dev/LEDGER.md row SR1315 after SR1314 at :2192, 7 cells, owner `rmbp (repo gates)`, status
   `fixed-unflown — …`, no `|`, no scratch path, no hex token; evidence cites
   docs/dev/evidence/wave36-seat/branchreg/design.md) + the evidence dir (design.md, before.txt, after-C1..C4.txt,
   the tables, unresolved-lines.txt, unregistered-by-owner.txt). The row may ride in C4 instead if the seat
   prefers four commits.

## TESTS
- C4 fixtures in `_CTL` (every run, the existing A/B/C under unaos/target/gates-tmp; misfire = exit 2). A gains
  `exec-x` = c3 (on no track) and `exec-y` = c1 (an ancestor of main). B and C get a docs/dev/exec-branches.txt
  written into their work tree per case, and `branch-census.sh <B|C>` runs as a subprocess, so THE SAME
  script is judged:
  CONTROL  shallow C, empty registry → rc 2, `shallow=yes`, nv counts origin/exec-x and origin/exec-y, red=0.
  PLANT    full B, empty registry → rc 1, RED UNREGISTERED for origin/exec-x only (exec-y reached): the full
           clone still reds, and NV is the posture, not a broken judge.
  PLANT    shallow C, one four-field line → rc 1: a registry SHAPE red is not excused by shallowness.
  CONTROL  shallow C, `refs/remotes/origin/exec-x <c3> FOLDED-BY-HAND <c3> 2026-12-03` → nv (fold-off-track),
           rc 2; PLANT the same line in B → rc 1, "a fold nobody can fetch".
  PLANT    shallow C, a LOST line on origin/exec-main-copy (a ref AT c2) → rc 1: a positive answer still reds.
- Go-red by mutation on SCRATCH COPIES of each script (one mutation at a time): posture() returning `red`
  always → CONTROL fires; posture() returning `nv` for reached refs → the LOST plant fires; the fold-in
  reverted → a red GATE-LEDGER plus a census NV exits 2 (shown on a scratch root).
- The real tree: C4's after-run in this clone. The 811 UNREGISTERED + 22 fold-off-track + 12 age reds (whatever
  is left of them after C2/C3) move to the NO VERDICT line, and the shape reds stay red.
- Finding diffs, C1-C3: a scratch copy of branch-census.sh whose REGISTRY path comes from an env var is run back
  to back over the parent's and the commit's registry (the ref count printed must match both runs, else
  re-run). The diff is keyed on message content without line numbers and must be exactly the commit's class.
  C4: the old and new scripts back to back on the same tree. Any other line moving is a STOP.
- Before every commit: `./arroyo gates > gates.log 2>&1; echo rc=$?` (expect `GATES: 25 run 24 green`, deps red
  at the cut) and `bash unaos/scripts/ledger-check.sh > lc.log 2>&1; echo rc=$?` (GATE-LEDGER RED 213 before
  and after: my row adds none). `./arroyo gates --selftest` is quoted (ledger-check is not a GATES_SET row).

## PREDICTED FINDING DIFF (pre-C4 script)
C1: 0 by content. C2: −(the malformed lines rewritten or removed); + any red the rewritten five-field lines
honestly carry (e.g. a September IN-FLIGHT); exact numbers once the STOP is answered. C3: −(the refs
registered). C4 (this clone): every remaining red premised on "not an ancestor" → NO VERDICT; exit 2 if no shape
red remains, else 1. In a FULL clone C4 changes nothing (posture() is the identity when not shallow).

## HEAD.md PARAGRAPH (item 5; hand-back text, HEAD.md not edited) — draft
"exec-branches.txt is written in ONE shape, one line per REF: `<full refname> <tip-sha> <STATE> <arg> <YYYY-MM-DD>`,
STATE one of IN-FLIGHT · FOLDED-BY-HAND · SUPERSEDED · WIP-SURVIVOR · LOST. The seat writes an executor's line
when it CUTS it (`refs/heads/exec-rmbp-<n> <cut-sha> IN-FLIGHT rmbp <cut date>`, and the origin ref's own line once
pushed), and the commit right after a fold REWRITES that same line in place (`… <tip> FOLDED-BY-HAND <fold sha>
<fold date>`, the fold sha being the fold merge itself, which must be on a ref the gate counts as a track; the
f2be9bc32-after-78e783040 pair is the shape: a commit cannot name its own sha). It is never `sort`ed, never unioned by `sort -u` and never resolved by
`git checkout --theirs`. A conflict in it is resolved by taking BOTH sides' lines in file order (HEAD's, then the
branch's new lines), then running `branch-census.sh` before the commit. No other file feeds it (no pending-list
paste, no `git add -A` sweep of a hand edit)."

## THE SEAT'S MEASURE (2026-12-03)
MEASURE: PASS — SR1315 restores the registry's header and order from dc5f30e5d, rewrites every malformed line as
one true five-field line per ref, registers the refs whose facts this clone establishes, and gives GATE-BRANCH the
shallow NO VERDICT posture where its verdict is made, with the sort traced to the seat's hand at d9ec9b656 and the
malformed writers to foldlib.sh's sed and the seat's pastes.
STOP answer: option (2), FOLDED-OFF-TRACK <fold-sha> <date>, accepted lines as data (origin/exec-keeper-trunk, the
cloud trunk, their local names), one-line debt summary, red when the fold is on neither line, red-stale once a track
reaches it; bench refs only where one-to-one with the same files. GRANT: branch-census.sh for the shallow posture
and the new state only; the ledger-check.sh fold-in accepted. Conditions (a)-(e): removed lines verbatim with reasons
summing to the delta; the trunk-merge rule measured only; header enum and contract comment name the state,
LAWS.md not edited; rule 20 for the row; final red / NO VERDICT / debt counts and the full-clone expectation.

## AS BUILT — where the build differs from the text above (each named in its commit)
- C2 lands before C4, so between them the pre-C4 script reds every FOLDED-OFF-TRACK line as outside the enum (838
  after C2, 941 after C3); C4 accepts them. Each commit's finding diff is exactly that class.
- The GATE-BRANCH fixtures use a SECOND throwaway repo (A2 -> B2 full, C2 depth 1) built with the same `_g` helpers
  and clone commands as SR1314's, not SR1314's own A/B/C: a ref at its c1 fetched c1 into the depth-1 clone and broke
  its RULE 2 and RULE 3 controls (measured: two "control failed" lines).
- The bench one-to-one test (C3) sets aside commits whose every file is under docs/dev/arcs/ (the bench seat's arc
  file, which the keeper line does not carry); every other commit of the branch must map one-to-one with the same
  files. Each such set-aside commit is named per ref in c3-refs-table.tsv.
- IN-FLIGHT tip field = the merge-base with the keeper line (an ancestor of the cut, so the forward-only rule holds),
  not the exact cut sha (for this branch efc05d2e5 descends from it).
