# LEDGERGATE (LEDGER SR1314) — design, at cut 8b405f261 (exec-rmbp-ledgergate)

## ALIGN
(a) CODEX handler: none. `unaos/scripts/ledger-check.sh` is repo tooling: the GATE-LEDGER row of the host
    gate family that docs/dev/blueprint/gates.md owns ("files it owns: `unaos/arroyo`, `unaos/scripts/` …",
    INDEX.md:76). It is no handler's capability and ships in no image. CODEX §2's nearest domain is
    Aulë (Forge), but no handler code is touched or created.
(b) BP-shape-2 / BP-handlers-4 / R104: not applicable, and checked rather than assumed. R104 governs an OS
    *capability* (a no_std core under unaos/libs/ linked by the host handler and the ring-3 ELF). This arc
    adds no capability and touches no core, no handler, no ring-3 or kernel file: every changed line is in
    a bash+python host gate, five evidence logs (a one-line provenance header each), LEDGER.md and the
    evidence dir. The kernel sources are READ only (to establish the boot-identity lines). No face-only
    code, because no face exists.
(c) BP-gates rows the diff touches, each checked against the diff:
    - BP-gates-1 (pre-commit leg by exit code into a log): kept. I run `./arroyo gates > gates.log; rc=$?`
      and `ledger-check.sh > log; rc=$?`, never through a pipe.
    - BP-gates-2 (every host gate carries a control; broken pattern = exit 2): kept and extended. Every
      relaxed rule gains a control that must pass AND a plant that must red, inside the script's own `_CTL`
      block (ledger-check.sh:836-892), which exits 2 before any verdict when a control misfires.
    - BP-gates-7 (one row per finding; 7 cells, no pipe, no scratch path; anchor ledger-check.sh:1-20):
      kept. The contract header (lines 1-26) is edited in place for the sha rule; lines 1-20 still exist.
      My SR1314 row is 7 cells, no pipe, no scratch path, no sha (so it cannot add an ancestry finding).
    - BP-gates-10 (durable records in docs/dev/evidence; GATE-LEDGER refuses an unanchored excerpt): kept in
      substance and NARROWED IN SCOPE, not weakened: an unanchored SERIAL capture is still RED; a log that is
      not a serial capture must now say so on line 1 (`# host-log: <command> @ <sha>`, sha judged) or sit on a
      printed, falsifiable registry. The sheet's wording ("unanchored excerpt refused") stays true; gates.md
      is NOT edited.
    - BP-gates-12 (design before code; `./arroyo gates` pre-commit): kept (this file; the commit body).
    - Not touched by the diff, checked: BP-gates-3 (ladder tail; arroyo), -4 (banner/artifact), -5
      (knoboff), -6 (STATUS.tsv; status-check.py), -8 (fold union; BRACES/SELFSYNTAX), -9 (image line),
      -11 (rMBP QEMU policy), -13/-14 (nonet), -15 (speccov). None of their scripts or anchors change.
    blueprint line at hand-back: `blueprint: gates kept=BP-gates-1,BP-gates-2,BP-gates-7,BP-gates-10,BP-gates-12 changed=none`.
(d) LAWS: §5 "A check that cannot fire is an absent one" (each relaxation keeps a must-red plant) and
    "Wrong-strict is worse than wrong-lenient"; §5 "Verification comes from execution" (go-red by mutation);
    §5 "A pipe launders the verdict"; §3 Ledgers (SR row, R13-R15); §0 "a rule names its enforcer";
    §3 "Nothing durable lives in a round's scratch" (R32: evidence copied to docs/dev/evidence/wave36-seat/ledgergate/).

## MEASUREMENT AT THE CUT (8b405f261, shallow clone: `rev-parse --is-shallow-repository` = true)
`bash unaos/scripts/ledger-check.sh` rc=1, 2m38s: `GATE-LEDGER: RED — 520 finding(s) across 5 file(s), 3708 rows`,
`SHALLOW CLONE — 219 cited sha(s) not in this clone`. The 520 by kind (saved, before.txt):
- 266 `is <status> but sha X is not an ancestor of any track head` (165 distinct shas; LEDGER.md 66, orin 50, rmbp 150)
- 41 `evidence excerpt carries no boot anchor`
- 1 `SR37 evidence path docs/dev/evidence/host-1004/DOCSYNC.md does not exist in the tree`
- 0 `names sha X which is not a commit` — in a shallow clone every missing token already goes to SHALLOW_SKIP
- 212 other (status enum 143, owner 47, field count 16, absence 3, queue citation 3), none about rules 1-4.
Track heads (HEADS, ledger-check.sh:173-177: refs/heads/hw-*, main, origin/hw-*, origin/main) here:
main, origin/main, origin/hw-rmbp, origin/hw-jetson, origin/hw-pi4. No `refs/heads/hw-*`. Today a clone
missing a track head says nothing: `reachable()` (:182) is "ancestor of ANY head", and an absent head is
simply not in the list.

The code each rule changes:
1. Sha candidates: ledger-check.sh:506-517. Regex `(?<![0-9A-Za-z])([0-9a-f]{7,8})(?![0-9A-Za-z])`; a
   `label:` within 24 chars before the token skips it as an artifact digest (:508); then
   `sha_exists` (:171, `git cat-file -e <tok>^{commit}`) → missing+SHALLOW → SHALLOW_SKIP (:512), missing → RED
   `not a commit` (:515), `head in FETCHED and not reachable(s)` → RED `not an ancestor` (:516-517).
   `_deferral_promise` (:340-343) uses the same regex but already requires `sha_exists` — unchanged.
   No row uses a `sha:` label today (grep over the five ledgers: 0), so `sha:` is free.
2. Ancestry: `reachable` (:182-183) over HEADS; SHALLOW (:180) is consulted only for missing shas (:512);
   the SHALLOW line is printed at :1027-1028; no-red-but-skipped exits 2 at :1041-1042.
3. Boot anchor: :519-527, one regex `size 0x…|img=\[0x…|KELF min=0x… max=0x…` over every
   docs/dev/evidence/**/*.log. The 41 (noanchor.txt): 31 x86 flight logs under rmbp-0915/flight21..39, 9
   host/build logs, serial-pi.log.
   - `:: WXN-M3B: xseg=[0x…,0x…) …` — unaos/crates/kernel/src/arch/x86_64/memory.rs:3263, :3374, :3502, :3538:
     the executable extent of the MAPPED RUNNING IMAGE, x_lo..x_hi — the same object as the accepted
     `img=[` (WXN-x86, memory.rs:2076/2239), one stage later. It names the image's mapped span.
   - `[vfs] root = boot volume serial=0x… source=… match=<path> sha=<BUILD_SHA> …` — fs/bootdisk.rs:1033,
     BUILD_SHA = option_env!("UNAOS_GIT_SHA") (:330), the build stamp the root match itself compares
     (bootdisk.rs:101-104 "the compared bytes include this build's own identity … The witness prints `sha=`
     beside `match=`"). It names the image by digest of its source commit; `sha=unstamped` names nothing.
     The format prints `match={}`: the Pi capture serial-pi.log:248 carries
     `match=/KERNEL8.IMG sha=6742b1fe` (6742b1fee = the PIKERNEL8TEST2 build, RUN2.md:5), so the rule keys
     on the kernel's format, not on the literal `/KERNEL.ELF`. The `[vfs] root-pass BOUND … match=… at=`
     line (bootdisk.rs:2839) has no sha and does NOT count.
   - Read: f21-boots.log:1 (xseg), f30-boot1.log:2 + :120 (xseg, match sha=a704f79f), f39-boot2.log:74 + :201.
   - flight39/f39-boot3.log carries neither (a tail fragment: line 1 starts mid-line at `[hda]`, 1218 lines;
     its only identity-like line is `:: PSRC: … boot_serial=0xdb914d7b` — a volume serial, not the image).
     It STAYS RED: a true finding.
   - Host/build logs, first lines read (none is a serial capture):
     aethera11y/check.log (27 l, `# AETHERA11Y (SR119) compile record`, line 3 `check4 (ba9933f8): … cargo check -p aether --tests`),
     aetherdevtools/check.log (`# … branch exec-host-aetherdevtools cut from 25d8c447` + cargo check),
     aetherdevtools2/check.log (cargo output only), armvirt-1013/build.log (`⚡ kernel features:`, the
     test-arm run that stopped in the kernel build), foldbuild/foldleg-9e3ae90e.log (`FOLDLEG: tree=…/wt-9e3ae90e`),
     h264core/check.log + vp9core/check.log (cargo warnings), pikernel8test-1013/run1-build.log + run2-build.log
     (arroyo kernel8-test build output).
4. Evidence path: :487-489, `docs/[A-Za-z0-9_./-]+\.md` must exist; no registry. SR37 (LEDGER.md:153).

## THE MECHANISM I EXTEND, AND WHAT I WILL NOT DUPLICATE
One sha judge, one anchor judge, one registry shape. The registry shape is the script's own (FIELDCOUNT_REG
:102-106 + its stale loop :974-976; ABSENCE_REG/DEFERRAL_REG the same): a dict keyed on the thing it
grandfathers, carrying the reason, PRINTED every run, and RED as stale when the defect it names goes away.
The two new registries copy that shape exactly, they do not invent another. The SHALLOW honesty is the
existing SHALLOW_SKIP section (:178-181, :1027-1028, :1041-1042) widened, not a second section. The self-test
is the existing `_CTL` block (:836-892) — the script has no `--selftest` flag and is NOT a row of arroyo's
GATES_SET (arroyo:14977), so `./arroyo gates --selftest` never plants into it; `_CTL` runs before every
verdict and exits 2 on a misfire. I extend `_CTL`; I do not add a second self-test path, and I do not touch
arroyo (not in FILES; adding a `ledger` row to GATES_SET is a seat proposal, owed). The decision logic moves
into small functions that take the repo dir and the head list as arguments, so the main loop and the
fixtures call THE SAME code (a fixture that re-implements the rule proves nothing).

## FILES AND THE SHAPE OF EACH CHANGE
unaos/scripts/ledger-check.sh (the python heredoc; nothing outside it):
- `sha_exists(s, cwd=None)`, `heads(cwd=None)`, `_shallow(cwd=None)`, `reachable(s, heads, cwd=None)`: the existing
  three helpers gain an optional repo dir (`git -C`); the globals HEADS/SHALLOW are computed through them.
- NEW `sha_candidates(rowtext, cwd=None) -> (set, n_numbers)` — the :506-510 loop moved into a fn, plus RULE 1:
  per occurrence: label `sha:` immediately before → ALWAYS a candidate (author-forced); any other `label:` →
  artifact digest, skipped (today); token all-decimal → a candidate only if `sha_exists(tok)`, else counted
  as a number; a token with an a-f letter → candidate (today).
- NEW `TRACK_REF = {"rmbp": "hw-rmbp", "orin": "hw-jetson", "pi": "hw-pi4"}`; `row_track(path, owner_cell)`: the
  owner's first word if mapped, else the ledger file's `<seat>-ledger.md` prefix if mapped, else None
  (zenbook, shared-gate: no track branch exists for them; they keep today's any-head rule).
  `track_present(track, heads)`: `hw-X` or `origin/hw-X` in heads.
- NEW `judge_sha(s, status_head, track, cwd, heads, shallow) -> verdict`, the ONE decision, replacing :511-517:
  not a commit → `nv-shallow-missing` if shallow else `red-missing`; FETCHED status and not reachable →
  `nv-shallow-unreached` if shallow (RULE 2: a shallow history cannot prove non-ancestry); else
  `nv-trackhead` if the row's track head is absent from heads (RULE 2b); else `red-unreached`; otherwise `ok`.
  A positive ancestry answer counts in every posture.
- Main loop :506-517 → `sha_candidates` + `judge_sha`; collects SHALLOW_SKIP (as today), SHALLOW_ANC
  {(where, rid, sha)}, TRACK_NV {track: n}, NUMBERS (count).
- RULE 3, :519-527 → NEW `anchor_verdict(path, body, cwd, heads, shallow)`:
  ANCHOR gains exactly two alternatives —
  `WXN-M3B: xseg=\[0x[0-9A-Fa-f]+,0x[0-9A-Fa-f]+\)` and
  `\[vfs\] root = boot volume serial=0x[0-9a-fA-F]+ source=\S+ match=\S+ sha=[0-9a-f]{7,40}(?![0-9A-Za-z])` —
  with the reason in the comment as the `KELF min=` line has it. A log that is NOT a serial capture carries
  line 1 `# host-log: <command> @ <sha>` (HOSTLOG_HDR `^# host-log: (\S.*?) @ ([0-9a-f]{7,40})\s*$`): it is
  not judged for a boot anchor; its sha goes through `sha_exists` — missing → RED (`host-log header names
  sha X which is not a commit`), or NO VERDICT counted in the SHALLOW line on a shallow clone. Else a log
  on NEW `HOSTLOG_REG {path: reason}` is printed as registered. Else RED (the message now names both ways
  out: a boot anchor, or the host-log header). HOSTLOG_REG stale = RED when the path is gone, or the log now
  carries an anchor or a header ("delete the entry").
- RULE 4, :487-489 → NEW `EVIDENCE_REG {"<file>:<id>:<path>": reason}`, one entry:
  `docs/dev/LEDGER.md:SR37:docs/dev/evidence/host-1004/DOCSYNC.md` → "never committed; searched every ref and
  the object store of both seats' clones 2026-12-03". A missing path whose key is registered → printed
  `EVIDENCE — 1 registered path(s); NOT findings (a never-committed file cannot reach zero by construction)`;
  RED as stale when the path EXISTS (same pass) or when no row cites it any more (after the loop, file in tree).
- Census/summary lines (printed every run): `TRACK HEADS — hw-rmbp: origin/hw-rmbp · hw-jetson: … · hw-pi4: …`
  and, for a missing one, `hw-X: MISSING — N row-sha ancestry answer(s) NO VERDICT`; the SHALLOW line becomes
  `SHALLOW CLONE — N cited sha(s) not in this clone, M "not an ancestor" answer(s) (K distinct shas) and H
  host-log sha(s): NO VERDICT …; NOT a pass`; `SHA TOKENS — N all-decimal token(s) resolve to no commit and
  were read as numbers (write sha:<hex> to force the check)`; the HOSTLOG and EVIDENCE registered lists.
  Exit 2 (no verdict) when there is no red but any NO VERDICT was counted (today's :1041 widened).
- `_CTL` gains the fixtures below; the GO-RED PROOF comment block at the tail gains a FOURTH CUT with each case.
- Contract header (:20-22) rewritten for the sha rule (decimal, `sha:`, shallow, track heads).

Five evidence logs gain ONE first line (nothing else in them changes), recovered, never invented:
- aethera11y/check.log: `# host-log: cargo check -p aether --tests @ ba9933f8` — its own line 3 (`check4 (ba9933f8)`, the last compile it records).
- foldbuild/foldleg-9e3ae90e.log: `# host-log: ./arroyo foldleg @ 9e3ae90e` — its file name and line 1 `tree=…/wt-9e3ae90e`; IMAGE-LINE.md beside it.
- armvirt-1013/build.log: `# host-log: cd unaos && ./arroyo test-arm 60 @ 2c538013f` — RUN.md:1 (`on 2c538013f`), :3 (`cut at 2c538013f`), :7 (command).
- pikernel8test-1013/run1-build.log: `# host-log: set -a && . ./scripts/image-line-pi.env && set +a && ./arroyo kernel8-test @ 2c538013f` — RUN.md:3 (`off 2c538013f`), :7.
- pikernel8test-1013/run2-build.log: the same command `@ f5dd50a63` — RUN.md:28 (fix `f5dd50a63`) and :31 (`Run 2 — with the fix`).
All five shas resolve here (`git cat-file -e`). Four go on HOSTLOG_REG, because no file or row names the commit
the command ran on: aetherdevtools/check.log (names only the CUT 25d8c447, and the compile was of the branch's
edits on top of it), aetherdevtools2/check.log (cited by no row; cargo output only), h264core/check.log
(H264CORE.md:13: "rc=0 at every commit of the series; the last run is check.log", the series' last commit is
named nowhere), vp9core/check.log (row SR116's only sha 7af171f2 is AETHERDEVTOOLS2's fold, not VP9CORE's).
serial-pi.log is judged as a serial capture and passes on its own `[vfs] root … match=/KERNEL8.IMG sha=6742b1fe`.

docs/dev/LEDGER.md: row SR1314 appended after SR1296 (the table's last row, :2191), 7 cells, owner
`rmbp (repo gates)`, status `fixed-unflown — …`, no `|`, no scratch path, no hex token; evidence cites
docs/dev/evidence/wave36-seat/ledgergate/design.md. docs/dev/evidence/wave36-seat/ledgergate/: design.md,
before.txt, after.txt (finding lists), and the per-rule diffs. gates.md: unchanged.

## RULE 1's FALSE NEGATIVE, stated
An all-decimal short sha of a commit that is NOT in this clone (unfetched, or a typo of a real one) now reads as
a number and is silently not judged, where today it is RED (full clone) or SHALLOW NO VERDICT. Acceptable
because (i) P(a 7-char abbreviation is all-decimal) = (10/16)^7 ≈ 3.7%, and those reds were drowned by the 61
false ones; (ii) the census prints the count every run, so the population is visible; (iii) the author can force
the check with `sha:<hex>`, which is ALWAYS judged, digit or not (the plant proves it). The other direction — a
plain number that happens to resolve to a commit — is judged like any sha; P ≈ commits/16^7 per token (~4e-5 at
~10k commits), and the worst case is an ancestry finding on a number, visible and fixable with a reword.

## TESTS (in `_CTL`, every run, before any verdict; misfire = exit 2)
A tiny fixture repo built per run in a tempdir under `$ROOT/unaos/target/gates-tmp` (the path the script already
pins for firmware-census; never /tmp), git with `-c user.name/email -c commit.gpgsign=false`, removed after:
main c1→c2, `hw-rmbp`=c2, `side`=c3 off c1, and a DECIMAL commit (commit-tree with a counter message until the
7-char abbreviation is all digits; expected ~27 tries) on `dec` off c1. Full clone `git clone --no-local file://…`,
shallow clone `git clone --depth 1 --no-single-branch file://…`.
- R1 control: `1234567 bytes` → not a candidate, counted as a number. R1 plant: the decimal commit, flown, in the full
  clone → judged (`red-unreached`; proves a real decimal sha is judged). R1 plant: `deadbee1` → `red-missing` (today).
  R1 plant: `sha:1234567` → candidate, `red-missing` (forced). Control: `sha256:1234567` → skipped (today's digest escape).
- R2 control: c3 flown in the SHALLOW clone → `nv-shallow-unreached`; c2 there → `ok` (positive counts). R2 plant: c3
  in the FULL clone → `red-unreached`. R2b control: full clone, heads minus hw-rmbp, track rmbp → `nv-trackhead`;
  plant: same heads, track None → `red-unreached`.
- R3 controls: a body with `:: WXN-M3B: xseg=[0x78E10000,0x79380000) …` → anchored; with
  `[vfs] root = boot volume serial=0x3ae71168 source=sdhc match=/KERNEL.ELF sha=a704f79f unafs=…` → anchored; a
  `# host-log: cargo check @ <c2>` body in the full clone → host. Plants: `… match=/KERNEL.ELF sha=unstamped …` → RED;
  only `[vfs] root-pass BOUND source=sdhc match=/KERNEL.ELF at=…` → RED; header `@ deadbee1` → RED (full clone);
  a registered path whose body now carries an anchor → stale RED.
- R4 control: registered key, path absent → registered, not red. Plants: registered key, path present → stale RED;
  unregistered missing path → RED (today); registered key no row cites → stale RED.
`./arroyo gates --selftest` stays `plants == caught` (ledger-check is not in GATES_SET; I run it and quote it).

## PREDICTED FINDING DIFF IN THIS CLONE (each rule applied and measured alone, then all)
Rule 1: removes 0 findings here (no `not a commit` reds in a shallow clone); the SHALLOW sha count drops by the
all-decimal non-commit tokens (measured at build). The bench's 61 are in its full clone; I cannot run that list
here and say so; the fixture is built from its description. Rule 2: the 266 ancestry findings → NO VERDICT in the
SHALLOW line; no TRACK HEAD missing here (all three are origin/hw-*). Rule 3: removes 40 of 41 (31 flight/serial
logs on the new anchors incl. serial-pi.log, 5 headers, 4 registered); f39-boot3.log stays. Rule 4: removes 1.
After each rule the diff must be exactly that rule's findings, none other removed; any departure is a STOP.
Final RED predicted 520 − 266 − 40 − 1 = 213: the 212 "other" findings (owners: rmbp-ledger 206, rmbp-queue 3,
orin-ledger 1, pi-ledger 1, zenbook-ledger 1) + f39-boot3.log (rmbp, the bench's flight-39 capture). Exit stays 1.
My SR1314 row adds none (RED count before and after the row stated).

## GATE-BRANCH (report only, unchanged)
Measured here: refs=887 reached=33 unreached=854 registered=46, red=2439 = 1595 malformed registry lines in
docs/dev/exec-branches.txt (the 5-field `<ref> <tip> <state> <fold-or-owner> <date>` shape; 422 of 2052 lines
comply; 367 lines carry 4 fields like `exec-rmbp-x <sha> wave36 cutNNh`, 343 carry 1) + 809 UNREGISTERED unreached
exec refs (640 origin, 169 local) + 35 others (fold shas on no track ref, a `(PARKED` state). Full paragraph
in the hand-back.
