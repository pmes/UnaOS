LEDGERABSENCE — design (executor ledgerabsence, worktree /home/user/exec/ledgerowner, branch exec-rmbp-ledgerowner @ f5548c11c, base exec-keeper-trunk)

ALIGN:
(a) CODEX handler: none. This arc builds no capability; it repairs nine tracker rows. The files' owner is the gates
    sheet (docs/dev/blueprint/gates.md §1 "Records: ledgers ..."; INDEX row gates: `docs/dev/LEDGER.md`). The rule is
    unaos/scripts/ledger-check.sh: the ABSENCE FORM block (:64-98, `ABSENCE_PHRASE` :91-93, `ABSENCE_ENUM` :95-97: a
    backticked command containing grep / git log / git grep / git cat-file / git rev-list / ls / find / for / awk, or
    the words "not found in"), the per-row test (:396-403), the evidence-path test (:487-489: every `docs/...md` in a
    row must exist), the sha test (:340, :507: only 7-8 hex tokens are judged).
(b) BP-shape-2 / BP-handlers-4 / R104: not engaged. No capability, no core, no face, no code: zero lines under
    unaos/libs, unaos/crates, handlers, libs, vessels, tools. Every changed line is a cell of docs/dev/LEDGER.md, plus
    this file copied to docs/dev/evidence/wave36-seat/ledgerabsence/design.md. Nothing is face-only because nothing is
    built. (handlers.md is 960 KB on 119 lines and could not be read whole; I read its §2 invariant rows' openings:
    none is touched by a ledger-cell edit.)
(c) BP rows kept, each checked against the diff: BP-gates-7 (one row per finding, 7 cells, no literal pipe, no
    scratch path, ids unique; checked: no new cell, no `|` in any new text, every command below is pipe-free, no
    scratch path in a row, no id added or removed); BP-gates-6 (a status word cites an ST row: no status cell
    changes and no claim word is added; the words used are "exists now", "built", "searched", "found", "walked";
    checked by the `status` row of `./arroyo gates` before the commit); BP-gates-10 (durable records under
    docs/dev/evidence/: this design is copied there; no log is added there); BP-gates-1 (gates scored by exit code
    into a log). Changed: none.
(d) LAWS: §5 "Scope, time, observability" (a claim names its population and moment; "scope the search to a file and
    you may only claim about that file"; a count carries the sha it was taken at), §5 "A check that cannot fire is an
    absent one" (each hits=0 below carries a control that hits), §5 "A pipe launders the verdict" (gate scored from a
    log), §3 Ledgers (R13-R15: a row is repaired in place, never deleted; no new id), §0 "Invent nothing", §8 R131
    (this design before the first edit), §4 executor rules (no stash / checkout / push; heredoc + commit -F).

MEASUREMENT at f5548c11c (clean worktree, `git status --short` 0 lines; the clone is shallow, root 3d41de0d2
2026-09-13). `bash unaos/scripts/ledger-check.sh > before.log 2>&1` rc=1: `GATE-LEDGER: RED — 528 finding(s) across 5
file(s), 3708 rows` (the brief's 528). My nine findings in it, verbatim heads:
  LEDGER.md:149 SR33 'no bus verb' · :227 SR111 'no Run verb' · :241 SR124 'no bandy verb' · :448 SR403 'no open verb'
  · :613 SR573 'no bus verb' · :655 SR613 'no console verb' · :1794 SR9856 'no export verb' (each "asserts an absence
  ... and names no ENUMERATION"); :153 SR37 and :250 SR133 "evidence path ... does not exist in the tree".
`./arroyo gates > gates-base.log 2>&1` from unaos/ rc=1: `GATES: 25 run 24 green -> FAIL`; the one red row `deps`
("deps-audit --check (policy any): 90 crates, 25 failing"), red at my cut and not mine; `status` rc=0
claiming-uncited=0; `blueprint` rc=0 findings=0.
Each row's minting commit, by `git log --reverse -S'<phrase>' -- docs/dev/LEDGER.md` (first line):
  SR33 58b3b3d05 (2026-10-04, the ledger cut of HOLOCRON1, before its branch) · SR111 ada4b6e4a (UNAIDE2's last commit)
  · SR124 d83f566a0 (A11YFACE) · SR403 88eeb65f3 (SAVERECENTOPEN) · SR573 20ebe80f8 (VUGCOMSCANJOG) · SR613 8dc44237f
  (VUGCOMSCANMACHINEDECLARE) · SR9856 a5b90557f (STRIAEXPORTLONEAUDIO).
The commit that built each thing now found (`git log -S'<symbol>' -- <file>`, last line): SecretGet const 6eda77e37
  (HOLOCRON1 M1, after the row's cut) · UNA `fn run` 327a9af33 (UNAIDE2 M, before the row's last commit) ·
  `BrowserA11y(A11yVerb)` c9895948a (A11YFACE) · `fn open_key` 88eeb65f3 (the row's own commit) · `PumpJog`
  20ebe80f8 (the row's own commit).

PER-ROW TABLE (commands run at f5548c11c; "hits" = output lines; each hits=0 has a control that hits):
| id | claim (what, where) | command | hits | outcome |
| SR33 | no bus verb to ask Holocron for a secret (bus verbs: una-abi / holocron_core wire) | `git grep -n -e 'VERB_SECRET_GET: u8 = 144' -- unaos/libs/sys/holocron_core/src/wire.rs` | 1 (wire.rs:36; una-abi `BUS_VERB_HOLOCRON_FIRST`/`_LAST` 144/151 at unaos/crates/una-abi/src/lib.rs:1732-1733) | (b) absent at the row's cut 58b3b3d05, present now |
| SR111 | UNA.ELF's console had no Run verb (unaos/crates/user-una) | `git grep -n -e 'fn run(&mut self)' -- unaos/crates/user-una/src/main.rs` | 1 (main.rs:429, Ctrl+R, doc line :428) | (b) absent before the row's own arc; built by its commit 327a9af33 |
| SR124 | Aether's nav reading verbs bound to no bandy verb (libs/bandy SMessage) | `git grep -n -e 'BrowserA11y(A11yVerb)' -- libs/bandy/src/signals.rs` | 1 (signals.rs:298) | (b) absent before the row's arc; built by c9895948a |
| SR403 | Aether had no open verb (the chrome host) | `git grep -n -e 'pub fn open_key' -e 'pub fn open_panel' -- handlers/aether/src/chrome/host.rs` | 2 (host.rs:1075, :1090) | (b) absent before the row's arc; built by its commit 88eeb65f3 |
| SR573 | a lost pump had no bus verb to home or jog (bandy PumpEvent) | `git grep -n -e 'PumpHome {' -e 'PumpJog {' -- libs/bandy/src/signals.rs` | 3 (signals.rs:1241, :1244 the variants; :1279 the is_request arm) | (b) absent before the row's arc; built by its commit 20ebe80f8 |
| SR613 | no console verb table exists (handlers/comscan) | `git grep -c -e VERBS -e 'const TABLE' -e 'verb table' -- handlers/comscan` | 0; control `git grep -c -e VERBS -- handlers/stria/src` = 175 (nle_face.rs); every one of comscan's 49 `verb` hits (`git grep -c -i -e verb -- handlers/comscan`: pump.rs 31, tests 18, lib.rs 0) read: each is a controller-dialect verb or a bus verb, none a console table. Since the row, SR624 added ONE typed line, `PumpCard::declare` (handlers/comscan/src/lib.rs:330), one parser, not a verb table | (a) still absent |
| SR9856 | the Player has no export verb (the kernel Player: key_route unaos/crates/kernel/src/video/player.rs:684-701 = Space / Left / Right, then `edit_post` into EDIT_KEYS unaos/crates/kernel/src/video/vplay.rs:1993-2042, 75 rows, walked by reading) | `git grep -n -F '"export"' -- unaos/crates/kernel/src/video/vplay.rs` | 0; control `git grep -c -F '"split"' -- unaos/crates/kernel/src/video/vplay.rs` = 1 (EDIT_KEYS' first row). player.rs's one `"export"` (:2200) is a fixture's error string, not a verb | (a) still absent |
| SR37 | cites docs/dev/evidence/host-1004/DOCSYNC.md | `git log --all --oneline -- docs/dev/evidence/host-1004/DOCSYNC.md` ; `git log --all --diff-filter=D --name-only --format=%h -- 'docs/dev/evidence/host-1004/*'` ; ls-tree of every local and origin ref for *docsync* ; `git grep -l DOCSYNC -- docs/dev/evidence` | 0 ; 0 ; 0 ; 1 (wave36-seat/ledgerrows/design.md, a list naming it, not the evidence). The branch tip 15ccbcc1 is not an object here (`git cat-file -t` fatal). host-1004 holds AMBER1 DEPS FACET HOLOCRON1 PRINCIPIA2 VEINTLS only | never committed to any ref in this clone; no sibling holds it; the cell says so; the finding STAYS RED (the gate reds any `docs/...md` path that is absent, and the path is the arc's own deliverable named in the item cell) |
| SR133 | cites docs/dev/evidence/aethermedia/AETHERMEDIA.md for "`<video>` H.264 played the labelled stand-in" | `git log --all --oneline -- docs/dev/evidence/aethermedia/AETHERMEDIA.md` ; the same --diff-filter=D over 'docs/dev/evidence/aethermedia/*' ; ls-tree all refs | 0 ; 0 ; 0. The sibling docs/dev/evidence/aethermedia/ELEMENTS.md ("AETHERMEDIA (SR107) — the element table", filed by 2fc39b1f2, last changed bc50a9f01, both 2026-10-13) holds the fact at :12: "`<video>` VP9 / H.264 / HEVC \| the labelled stand-in (canPlayType says yes so the box is not empty) \| no owned decoder" | sibling holds the content: cite ELEMENTS.md :12; finding clears |

OLD -> NEW TEXT (exact substrings; every other word of each row kept; one replacement per row, LEDGER.md only):
SR33 old: `there is no bus verb to ask for a secret, no per-user keyring`
     new: `there was no bus verb to ask for a secret at this row's cut 58b3b3d05 (the verbs exist now, built on the HOLOCRON1 branch from 6eda77e37: holocron_core VERB_SECRET_GET = 144 at unaos/libs/sys/holocron_core/src/wire.rs:36, una-abi BUS_VERB_HOLOCRON_FIRST..BUS_VERB_HOLOCRON_LAST 144..151 at unaos/crates/una-abi/src/lib.rs:1732-1733; found by `git grep -n -e 'VERB_SECRET_GET: u8 = 144' -- unaos/libs/sys/holocron_core/src/wire.rs`, 1 hit at f5548c11c), no per-user keyring`
SR111 old: `a console with no Run verb, no repository state`
     new: `a console with no Run verb before this arc (built by its commit 327a9af33; at f5548c11c `git grep -n -e 'fn run(&mut self)' -- unaos/crates/user-una/src/main.rs` finds it at main.rs:429, Ctrl+R, 1 hit), no repository state`
SR124 old: `were bound to no key and no bandy verb;`
     new: `were bound to no key and no bandy verb before this arc (built by its commit c9895948a; at f5548c11c `git grep -n -e 'BrowserA11y(A11yVerb)' -- libs/bandy/src/signals.rs` finds the verb at signals.rs:298, 1 hit);`
SR403 old: `SAVERECENTOPEN — Aether had no open verb:`
     new: `SAVERECENTOPEN — Aether had no open verb before this arc (built by this row's commit 88eeb65f3; at f5548c11c `git grep -n -e 'pub fn open_key' -e 'pub fn open_panel' -- handlers/aether/src/chrome/host.rs` finds it at host.rs:1075 and :1090, 2 hits):`
SR573 old: `without a start (no bus verb, no dialect line)`
     new: `without a start (no bus verb, no dialect line, before this arc; built by this row's commit 20ebe80f8: at f5548c11c `git grep -n -e 'PumpHome {' -e 'PumpJog {' -- libs/bandy/src/signals.rs` finds PumpHome at signals.rs:1241 and PumpJog at :1244, 3 hits with the is_request arm :1279)`
SR613 old: `and no console verb table exists;`
     new: `and no console verb table exists (population=`git grep -c -e VERBS -e 'const TABLE' -e 'verb table' -- handlers/comscan`, hits=0 (at f5548c11c); control `git grep -c -e VERBS -- handlers/stria/src` 175; SR624 later gave the Console one typed `machine declare` line, `PumpCard::declare` at handlers/comscan/src/lib.rs:330, not a verb table);`
SR9856 old: `(the Player has no export verb)`
     new: `(the Player has no export verb: population=`git grep -n -F '"export"' -- unaos/crates/kernel/src/video/vplay.rs`, hits=0 (at f5548c11c), its key table EDIT_KEYS at vplay.rs:1993-2042 walked by reading (75 rows) with key_route at unaos/crates/kernel/src/video/player.rs:684-701 (Space, Left, Right); control `git grep -c -F '"split"' -- unaos/crates/kernel/src/video/vplay.rs` 1)`
SR37 old: `91 claims cited in docs/dev/evidence/host-1004/DOCSYNC.md with 11 ledger/doc contradictions listed, unresolved)`
     new: `91 claims cited in docs/dev/evidence/host-1004/DOCSYNC.md with 11 ledger/doc contradictions listed, unresolved; evidence file docs/dev/evidence/host-1004/DOCSYNC.md was never committed to any ref in this clone: `git log --all --oneline -- docs/dev/evidence/host-1004/DOCSYNC.md` 0 lines and no deletion under host-1004 at f5548c11c, and the branch tip 15ccbcc1 is not an object here)`
     (the item cell's "leave `docs/dev/evidence/host-1004/DOCSYNC.md` listing ..." is the arc's spec and stays.)
SR133 old: `(docs/dev/evidence/aethermedia/AETHERMEDIA.md)`
     new: `(docs/dev/evidence/aethermedia/ELEMENTS.md :12, the `<video>` VP9 / H.264 / HEVC row; the row first cited AETHERMEDIA.md in that folder, a file no ref in this clone holds: `git log --all --oneline -- '*/aethermedia/AETHERMEDIA.md'` 0 lines at f5548c11c, the same glob on ELEMENTS.md 3)`
     (the glob pathspec, not the full path: the gate reds any absent `docs/...md` token in a row, including one inside a
     command; measured: the glob gives 0 lines, its control `git log --all --oneline -- '*/aethermedia/ELEMENTS.md'` 3.)

MECHANISM EXTENDED: the gate's own declared absence form (`population=<command>, hits=0` or "not found in <scope>",
ledger-check.sh :69-71) and its `ABSENCE_ENUM` test; ledger-check.sh is unchanged. NOT duplicated: no checker, no
registration in `ABSENCE_REG` (it stays empty). The nine edits are applied to the worktree's LEDGER.md by the SAME
apply.py the simulation ran (keyed on the exact old substring, asserting it occurs once, in its id's row, and that the
row's pipe count is unchanged), so what is built is what was measured; apply.py is filed beside this design as
docs/dev/evidence/wave36-seat/ledgerabsence/apply.py (a one-shot record, not a tool).

FILES AND SHAPE, ONE commit:
1. docs/dev/LEDGER.md: the nine substring replacements above; the field count of each row unchanged (7); no `|` in any
   new text; no row added, removed or reordered; no ledger id minted (said in the commit body).
2. docs/dev/evidence/wave36-seat/ledgerabsence/design.md: this file, copied; apply.py beside it.
NOT touched: code, docs/dev/QUEUE.md, any track ledger, RULINGS.md, ledger-check.sh.

TESTS (the gate is the test):
- `bash unaos/scripts/ledger-check.sh > after.log 2>&1; echo rc=$?`: predicted RED 528 -> 520 (seven absence findings
  and SR133's evidence finding clear; SR37's stays, listed), and `diff` of the finding lines before/after shows only
  those eight removed and none added (no new class).
- `./arroyo gates > gates.log 2>&1; echo rc=$?` from unaos/ before the commit (rule 19): `deps` the one known red;
  `status` must stay rc=0 (no claim word added), `blueprint` unaffected.
- Mutation control for the absence test: in a scratch copy, delete the backticked command from one new text and the
  gate must red that row again (proves the new text is what clears it, not a pattern accident).

SIMULATED BEFORE SENDING (no edit in the worktree): docs/ and unaos/scripts/ copied to scratch sim/, the nine
replacements applied there by apply.py (asserts: each old substring once, in the row of its id, pipe count unchanged,
no `|` in new text), the gate run with GIT_DIR on this worktree: `GATE-LEDGER: RED — 520 finding(s) across 5 file(s),
3708 rows`. Finding diff vs before.log: exactly the 8 predicted lines removed (SR33 SR111 SR124 SR403 SR573 SR613
SR9856 absence, SR133 evidence), 0 GATE-LEDGER lines added; SR37 still listed. (The sim's rc=2 is its own FIRMWARE
control, `unaos/firmware missing`, a directory the sim did not copy; its GATE-BRANCH lines differ only by refs other
executors moved during the run.) Mutation control on the gate's own ABSENCE_PHRASE / ABSENCE_ENUM regexes (read out of
the script): every one of the seven new rows is green with its backticked command and RED with the backticked spans
stripped.

POINTS FOR THE MEASURE (I build as written unless the seat says otherwise):
P1 Outcome (b) wording. Four of the five no-longer-absent rows (SR111, SR124, SR403, SR573) describe the defect their
   OWN arc fixed, so "absent at the row's own commit" would be false (at that commit the verb existed). I write "before
   this arc (built by <sha>)" instead, naming the building commit found by `git log -S`. SR33's row was cut before its
   arc (58b3b3d05), so there "absent at this row's cut 58b3b3d05" is literal.
P2 Shas are written 9 hex (as the existing rows: 2f4c28e12, 305cc3050). The gate judges only 7-8 hex tokens; four of
   the shas I cite (20ebe80f8, 8dc44237f, a5b90557f, f5548c11c) are ancestors of HEAD but of no track head (the
   others, 58b3b3d05 ada4b6e4a d83f566a0 88eeb65f3 6eda77e37 327a9af33 c9895948a, are ancestors of origin/hw-rmbp),
   so an 8-hex spelling in a fixed-unflown row would add ancestry findings that this shallow, unmerged base cannot
   settle (the class (B) of ledgerrows' design).
P3 SR37 stays red by design: the only truthful cell names the missing path, and the gate reds any absent `docs/...md`.
   The alternative (strip the path from the cell) would hide the defect; I do not take it.
P4 SR613 is kept as "still absent" though SR624 later gave the Console one typed declare line; I name that line in the
   new text so a reader does not take "no console verb table" to mean the Console takes no typed input.

MEASURE (the seat's reply, verbatim head): MEASURE: PASS — LEDGERABSENCE rewrites nine cells from searches run at f5548c11c: five absence claims that were true before their own arc and are false now say so with the building commit and where the thing is today; two that still hold carry the walking command with hits=0 and a control; SR133 cites the sibling file that holds the fact; SR37 states its evidence was never committed and stays red.
Conditions applied: (a) SR9856's new text ends with "; the scope is this tree at f5548c11c: the bench's SR10254, not in this tree, removes EDIT_KEYS from vplay.rs, so this command and these anchors are dated to that sha" (SR10254 written plain: the gate resolves only `→ S<n>` refs, ledger-check.sh:469); no other change. (b) SR37 listed owed in the hand-back with the gate's words. (c) one commit, body = the per-row table + the MEASURE line.
