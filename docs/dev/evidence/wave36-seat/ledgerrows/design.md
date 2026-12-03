LEDGERROWS — design (executor ledgerrows, worktree /home/user/exec/ledgerowner, branch exec-rmbp-ledgerowner @ 7e0b1d78d on exec-keeper-trunk 99a98dab6)

ALIGN:
(a) CODEX handler: none. This arc builds no capability; it repairs tracker rows. The owner of the files is the gates
    sheet (docs/dev/blueprint/gates.md: "ledgers, queues, STATUS, evidence"; files `docs/dev/LEDGER.md`, the track
    ledgers in `docs/dev/OS/`, `unaos/scripts/`). The rule is unaos/scripts/ledger-check.sh (header :1-140, the field
    count :381-393, the duplicate id :394, the status head :405-409, RULINGS :529-549, the SR11 escape :112-148).
(b) BP-shape-2 / BP-handlers-4 / R104: not engaged. No capability, no code, no core, no face: zero lines under
    unaos/libs, handlers, vessels, tools, unaos/crates. Every changed line is a markdown ledger or rulings cell, plus
    four helper scripts filed as evidence under docs/dev/evidence/wave36-seat/ledgerrows/ (the shape of the seat's
    ledger-owner.py / ledger-scratch.py before me). Nothing is face-only because nothing is built.
(c) BP rows kept, each checked against the diff: BP-gates-7 (one row per finding, 7 cells, no literal pipe, ids
    unique per file) is what the diff restores: the simulation shows 0 duplicate-id and 0 field-count findings
    after it. BP-gates-6 (a status word cites an ST row): no claim word is added; the only word prefixed is the
    enum head, which tools/status-check.py strips (`ENUM_HEAD`, :54) before T5 reads; checked by the `status` row
    of `./arroyo gates` before each commit. BP-gates-10 (durable records in docs/dev/evidence/, none in scratch):
    the helper scripts go there as .py and the logs stay in scratch (a *.log under docs/dev/evidence/ without a
    boot anchor is itself a GATE-LEDGER red, so none is added). BP-gates-1 (gates scored by exit code into a log).
    Changed: none.
(d) LAWS: §3 Ledgers (R13-R15: ids unique, every finding on one list), §3 Folds (union by row id: every id keeps
    its row, a removed line is named), §0 + §8 (a quote is never edited: RULINGS quote cells asserted byte-equal),
    §5 "A pipe launders the verdict" and "scope, time" (every count below is at 7e0b1d78d, scored from a log),
    §8 R131 (this design before the first edit), §4 executor rules (no stash/checkout/push; heredoc + commit -F).

MEASUREMENT at 7e0b1d78d. `bash unaos/scripts/ledger-check.sh` = GATE-LEDGER RED 632 (the brief's list, line for
line). The clone is shallow (`git rev-parse --is-shallow-repository` = true; root commit 2026-09-24); the gate
already reports 219 shas absent as SHALLOW (no verdict). Track heads present: main 131d89584, origin/main,
origin/hw-rmbp cfab79f04, origin/hw-jetson and origin/hw-pi4 92f7778e5. I measure every edit first in a scratch
copy of docs/ run with GIT_DIR pointed at this worktree (it reproduces 632 exactly; log
/root/unaos-bench/scratch/cloud/wave36/ledgerrows/sim-base.log).

SORT (632):
(A) a docs edit by this seat clears truthfully, built here (four classes, 121 findings + 2 the repair surfaces):
    duplicate id 27 (LEDGER.md); field count 24 (LEDGER.md 8, rmbp-ledger 15, zenbook-ledger 1); status 50
    (LEDGER.md); RULINGS status 19.
(A, not in this arc's four classes, NOT built, listed): LEDGER.md absence-without-enumeration 7 (SR33 SR111 SR124
    SR403 SR573 SR613 SR9856: each needs the enumerating command run and quoted, or "not found in <scope>" with a
    scope someone searched; I will not write a scope I did not search); LEDGER.md missing evidence 2 (SR37
    docs/dev/evidence/host-1004/DOCSYNC.md, SR133 docs/dev/evidence/aethermedia/AETHERMEDIA.md: neither file is on
    any ref in this clone, `git log --all -- <path>` empty: the authors' files or a reworded cell are owed).
(B) clone-dependent, NO edit: 266 findings `is <status> but sha X is not an ancestor of any track head` (LEDGER.md
    66, orin-ledger 50, rmbp-ledger 150), 165 distinct shas. Each sha EXISTS as an object here and is an ancestor
    of none of HEAD / main / origin/hw-* (`git merge-base --is-ancestor` false for all 165), which in a clone whose
    history stops at 2026-09-24 is no verdict, not a finding. Lists: ledgerrows/classB-rows.txt (file, id, sha)
    and classB-shas.txt. The question for the bench's full clone: run `bash unaos/scripts/ledger-check.sh` there
    (unshallow, with hw-rmbp, hw-jetson, hw-pi4, main and their origin refs), or for each sha in classB-shas.txt
    `for h in hw-rmbp hw-jetson hw-pi4 main origin/hw-rmbp origin/hw-jetson origin/hw-pi4 origin/main; do git
    merge-base --is-ancestor <sha> $h && echo <sha> $h; done`, and report which shas are an ancestor of NO head:
    those rows are the real findings (a fix nobody can fetch).
(C) another lane, NO edit, listed per owner with the gate's words in the hand-back:
    rmbp track (docs/dev/OS/rmbp-ledger.md): status 143 (+1 surfaced by the field-count repair, B391
      `done-unflown — SMALLFIX2 ...`), owner 45 (B346 B530 B531 B647-B694 B700 B714: `shared (<files>)`; B952 and
      B1107 hold item text in the owner cell, a shifted row), absence 3 (B864 B1146 B1155).
    orin (orin-ledger.md): owner 1 (A107 `shared (...)`). pi (pi-ledger.md): owner 1 (PI9 `shared (...)`).
    rmbp queue (rmbp-queue.md): 3 citations to ids in no ledger (B643 at :26; A097 at :82 and :113).
    evidence boot anchors 41: rmbp flight evidence under docs/dev/evidence/rmbp-0915/flight21..39 (31 logs) and
      10 host/build logs (aethera11y, aetherdevtools, aetherdevtools2, armvirt-1013, foldbuild, h264core,
      pikernel8test-1013 x3, vp9core): a host build log has no boot, so no truthful anchor exists; renaming
      moves cited paths. Gate question for the seat, not an edit.
    The bench seat's RULINGS rows: see class 4: I propose to repair their SHAPE (mechanical, nothing lost) and
      set `live`; the seat rules (Q3 below).

MECHANISM I EXTEND (no new checker, ledger-check.sh unchanged): the gate's own contract; its declared pipe escape
`¦` (SR11 NOTATION, ledger-check.sh:136-145: "a pipe as `¦`"); the seat's docs/dev/evidence/wave36-seat/ledger-
owner.py, re-run as the brief says. NOT duplicated: no second owner or scratch-path rewriter; every script below
is keyed on row CONTENT (id + a phrase), never on line numbers, and asserts what it matches.

FILES AND SHAPE, one commit per class, in this order, predicted RED after each (all measured in the simulation):
1. docs/dev/LEDGER.md: DUPLICATE IDS. 632 -> 605.
   Free range: the highest SR id in the file is SR10248; on the refs, `git show <ref>:docs/dev/LEDGER.md` over all
   892 local and origin refs gives SR10249 and SR10250 (origin/exec-unafsreplace holds SR10250), so the first free
   id is SR10251 (`git grep SR10251` = 0 hits).
   - SR118 = two arcs. SUITES minted by fbafac134 (2026-10-13) keeps SR118; AETHERPERF minted later by 0e5b0ebaa
     (same day) becomes `SR10251` and its item cell opens `was SR118 (duplicate of SUITES, which keeps SR118).`.
     Citations of SR118 found by `git grep -n -w SR118`: meaning AETHERPERF: LEDGER SR130 (2 forms) and SR132
     -> repointed to SR10251 ("AETHERPERF (SR10251, was SR118)", "SR10251 (AETHERPERF, was SR118)"); code
     comments NOT edited: unaos/libs/web/js_core/src/string.rs:3, src/vm/ic.rs:1, src/vm/mod.rs:169 and :171,
     src/vm/propmap.rs:4, tests/perf.rs:1 (a reader lands on the row by its `was SR118`); docs/dev/OS/rmbp-queue.md:94
     "AETHERPERF (SR118: ...)" not edited (not this arc's file; listed); meaning SUITES:
     docs/dev/evidence/suites-1013/eyes.md:32 (unchanged, still right); historical evidence notes that name the
     duplicate (fold3-r9/NOTES.md:25, wave36-local/l1-recheck.txt:122, wave36-seat/fold-notes.txt:52) unchanged.
   - 25 ids = one arc repeated (each copy minted by one arc commit, per `git log -S'| SR<n> |'`; the second copy
     entered at a fold merge). 20 groups are byte-identical (SR822 SR833 SR811 SR815 SR823x3 SR831 SR842 SR1000
     SR843 SR1026 SR1036 SR1021 SR1077 SR1058 SR1069 SR1075 SR1163 SR1171 SR1090 SR1291): the first line is kept,
     the identical repeat line(s) removed (21 lines). 5 differ only in the evidence cell: the fuller copy is kept
     and the other's unique fact folded in first: SR699 keeps the post-merge copy and gains "before the trunk merge
     the same run counted 79 tests in 11 targets and `cargo build -p nle` was rc 101 on that stale sibling (stria
     saw 15 Config fields, the tree has 17)"; SR1089 keeps the after-disk-freed copy and gains "an earlier run of
     that loop went no further than row 1 (under 1 GB free, the later RExt zips unfetched)"; SR865 keeps the
     post-merge copy and gains "before that merge `cargo test -p stria --lib striaaudioscrub` 3 passed, the
     `nleplayaudio_` and `nle2c_` tests unchanged"; SR838 and SR857 keep the copy that is a strict superset.
     26 lines leave the file (2238 -> 2212); every id keeps exactly one row and no fact is lost.
     The full per-id table (id, minting commit, kept copy, removed copy, folded text) goes in the commit body.
2. docs/dev/LEDGER.md + docs/dev/OS/rmbp-ledger.md + docs/dev/OS/zenbook-ledger.md: FIELD COUNT (24 rows).
   605 -> 583. Inside every backtick span a `|` becomes `¦` (the declared escape; wire grammar such as
   `repeat=ok|bad|no-tracker` reads `repeat=ok¦bad¦no-tracker`); three prose pipes by an explicit table: FONTHINT
   SR62 "mean |Δ| 2.2" -> "mean abs(Δ) 2.2"; SMALLFIX2 B391's quoted diff3 marker "||||||| 3506cc47" -> "¦¦¦¦¦¦¦
   3506cc47"; KEYMAPS B704 (an odd backtick count, so only the table applies) "compose=<0|1>" -> "compose=<0¦1>".
   Each row is written only if it then has the header's 7 cells (all 24 do). No word is dropped. The rmbp and
   zenbook rows are another lane's: the edit is purely mechanical (one glyph for one glyph, plus abs(Δ)) and loses
   nothing. Then docs/dev/evidence/wave36-seat/ledger-owner.py is re-run on LEDGER.md: {'rmbp': 6} (SR62
   `cloud session`, SR9118 SR9835 SR10080 `Stria`, SR9821 `host gates`, SR9860 `Kernel`, each kept in parentheses
   after `rmbp`), same commit. Surfaced, both existing status class: SR62 (cleared in commit 3) and B391 (C, listed).
3. docs/dev/LEDGER.md: STATUS ENUM (50 + SR62 = 51 rows). 583 -> 532. The word is prefixed and the old cell kept
   after ` — `:
   - fixed-unflown, 26 rows SR24 SR27 SR28 SR38-SR42 SR45-SR50 SR52-SR57 SR59 SR61-SR65: each says the arc is
     built and host-tested on an executor branch (`done — X on exec-... @sha (merge ... pending)`, `landed on
     exec-... (merge pending)`, `fixed (host)`, `INTER DONE`); no flight, no track sha, so nothing stronger.
   - fixed-unflown, 23 rows whose author wrote `fixed-unflown` in a neighbouring cell (columns shifted): SR1182
     SR1189 SR1203 SR1207 (in evidence), SR873 SR945 SR987 SR9055 SR9061 SR9087 SR9105 (in owner `rmbp
     (fixed-unflown)`), SR9095 SR9133 SR9144 SR9174 SR9196 SR9269 SR9364 SR9376 SR9397 SR9936 SR9947 SR10133 (in
     flies-on). I prefix, I do not reorder their cells (a reorder is a content call on 23 rows; the prefix is
     the minimum that is true).
   - open, 2 rows: SR9837 FOLD2REPAIR and SR10073 FOLD3: each names failing tests (21/71/18 failed; rc=101 x4).
   No flown, no landed anywhere. Per-row table in the commit body.
4. docs/dev/RULINGS.md: STATUS (19 rows). 532 -> 513. Quote cells asserted byte-equal before and after.
   - standing -> live: R87 R95 R98 R99 R100 (rulings in force, nothing amends them); R97 and R101 also live:
     R101 and R102 AMEND them (the cap; R102 keeps R101's GPU slots), and the file keeps an amended ruling live
     (R77 amended by R100 is live; R89 amended by R95 is live).
   - R102: heard-by `cloud seat` sat in column 5: row shape restored (date | cloud seat | quote | applies to + "
     (rmbp-ledger B428–B440 cut the same hour)" | live | —).
   - R109 (6 cells): the missing applies-to cell takes the status cell's tail "SHELLTRUST (B527), HOMEPRIV
     (B528)"; status live. R110: "— WIFI8 (B529)" moves to the end of applies to; status live.
   - R114 R115 R116 R117 R118 R127 (8 cells, `bench seat` + a source cell): both folded into applies to
     " (bench seat; <source>)"; status live (no row amends them); superseded-by —.
   - R131 (4 cells) gains `| — | live | — |`; R132, R133 (5 cells) gain `| live | — |`.
   No status here is undeterminable from the file, so none is left; if the seat rules otherwise on a row it stays.
NOT touched: docs/dev/QUEUE.md, any code, rmbp-queue.md, orin/pi ledgers, the (B) shas. No ledger row is
appended: this arc mints no id (said in each commit body).
EVIDENCE in the commits: the four scripts (dedup.py, pipefix.py, statusfix.py, rulingsfix.py) copied to
docs/dev/evidence/wave36-seat/ledgerrows/ with the commit that uses each; ledger-owner.py's result in commit 2's
body; the gate logs stay in scratch (after-<n>.log).

TESTS (the gate is the test): after each commit `bash unaos/scripts/ledger-check.sh > <scratch>/after-<n>.log;
echo rc=$?` and the RED count, which must equal the prediction above, with a diff of the finding set against the
previous log showing no new class (the simulated final set differs from the base by -120 lines and +1, B391).
`./arroyo gates > <scratch>/gates.log 2>&1; echo rc=$?` before each commit (rule 19), its GATES line quoted, every
red row named. Baseline at 7e0b1d78d (gates-base.log, rc=1): `GATES: 25 run 24 green -> FAIL`; the one red
row is `deps` ("deps-audit --check (policy any): 90 crates, 25 failing"), red at my cut and not mine; `status`
rc=0 claiming-uncited=0 (the row that would catch a claim word). Known effect to name: the 51 rows that become
fixed-unflown are now ancestry-checked; here their shas are no-verdict (shallow), and in the bench's full clone a
sha that is on no track head will red there: a true finding in class (B), added to the bench's question.

QUESTIONS FOR THE MEASURE (I build the design as written unless the seat says otherwise):
Q1 class 1 removes 26 repeat LINES. The brief says "keep the fuller one" and also "NEVER delete a row". I read a
   repeat as the same row printed twice, so every id keeps its one row and no fact goes. If the seat reads it
   differently, I stop class 1 at SR118 and list the rest.
Q2 class 2 edits 16 rows in rmbp-ledger and zenbook-ledger (C lane) because the brief counts all 24 in (A); purely
   mechanical. If not, those 16 move to the (C) list (commit 2 then reads 598, and B391 is not surfaced).
Q3 class 4 edits the bench seat's rows (R114-R118, R127, R132, R133) because item 4 names the `bench seat` shift
   explicitly; shape-only plus `live`. If not, they move to (C) and 513 becomes 521.
