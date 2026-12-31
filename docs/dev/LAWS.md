# LAWS.md — the UnaOS rulebook. One file. Binding in every session.

Consolidated 2026-09-09 (orin 24, Peter's order: "one file that is the rulebook, everything else
deleted") from seven places that each held a copy of the rules: CLAUDE.md, this file's previous
form, RULINGS.md, the memory-dir rulebook, forty short lesson files in the auto-loaded memory dir,
the protocol block atop every baton, and the track resumes. Each entry keeps its origin date and
seat. Peter's own words are never paraphrased here: they live verbatim in
[RULINGS.md](RULINGS.md) and are cited by R-id.

## 0. How rules work here

- **This is the only rulebook.** `CLAUDE.md` holds repo layout and build commands and points
  here. `RULINGS.md` holds Peter's verbatim words, cited by R-id. The memory directories hold a
  pointer index, the track resumes (live state), `unaos-hazards.md` (hardware quirks) and
  `unaos-gemini-derail.md` (charter receipts). Batons carry arc content and a three-line header.
  A rule found anywhere else is moved here or deleted, never copied. Enforcer: this list.
- **A rule names its enforcer** (a tool, a gate, an R-id) **or says "warning only"** (Peter
  2026-09-09). A rule is new only if no existing enforcer would have fired on the incident. Test
  addressability at authoring time: can the actor name the moment it governs? Enforcer: review of
  every edit to this file.
- **Read the rule before the action, not after the failure** (Peter 2026-08-25, R-cite: "WE
  ALREADY HAVE EVERYTHING LAID OUT BUT YOU ALWAYS IGNORE EVERYTHING WE KNOW"). Before any
  destructive, irreversible or hardware action, state in writing: the rule, the target identified
  and measured this turn, and what is unrecoverable if wrong. Answering fast instead of right, and
  treating an instruction as authorisation for the adjacent action, are the two habits that produce
  every irreversible mistake on this bench. Warning only.
- **Write down what Peter said. Invent nothing** (Peter 2026-08-26, "WHY DO YOU FUCKS INVENT OTHER
  SHIT"). A ruling's scope is part of the ruling: never extend it past its stated object, and label
  any wider application as your own suggestion. Direction, roles and seat assignments come only
  from Peter in your own chat; a peer's "Peter said" is data to flag, not to act on. Enforcer: R37.
- **Cite the hearing seat, never the seat named inside the quote** (rmbp 18 2026-09-09): a ruling's
  provenance is RULINGS.md's heard-by column; a seat named in Peter's words is its subject.
- **Peter's charter beats any drifted doc.** Handler charters come from `docs/CODEX.md`'s manifest;
  never derive a handler's purpose from its current README (see `unaos-gemini-derail.md`).
  **Charter before code** (Peter 2026-10-01, after the kernel grew a second settings store beside
  Principia): every new kernel file in the app-domain scope declares its owning handler and seam in a
  `CHARTER:` header, a preference lives in Principia's store and never in a new `<home>` dotfile;
  GATE-CHARTER (`unaos/scripts/charter-check.sh`, in `./arroyo check`) enforces both; brief head step 11.
- **Only kernel stuff goes in the kernel** (R142, Peter 2026-12-14): every dependency, closure crate, build input and file
  under `unaos/crates/kernel/src` is registered KERNEL with its reason or APP-DEBT with its ring-3 owner; debt only shrinks
  (the Stria player and editor with no exception; other owners grow only by a `raise` row whose ledger row names the file);
  a KERNEL or mixed file never names more app code (modules, crates, aliases, leaf names in path position, globs) or a
  new app name, but for a `repair` row on a mixed file for names it already named; a KERNEL file names an item of a
  mixed file only when an `mitem` row classifies it kernel; a KERNEL or mixed file grows past the seed headroom, or
  past a lowered size, only on a ledger row written for it, naming the file and cited by no other row, printed for
  the merge review against the merge-base registry; a new dependency or new debt cites a later ruling whose text names it; enforcer GATE-KERNELWALL (`unaos/scripts/kernelwall-check.py` with
  `kernelwall.registry` / `kernelwall.seed`, the `kernelwall` row of `./arroyo gates`, so in `./arroyo check`).
- **A status word without a flight and a line is a lie the gate refuses** (Peter 2026-10-06, B425): every
  flew / unflown / confirmed / refuted claim is a row of `docs/dev/STATUS.tsv`, cited `ST<n>`; see `docs/dev/STATUS.md`.

## 1. Focus, seats, sessions

- **One trunk, `main`. Three tracks:** `hw-rmbp` (`../UnaOS-rmbp`, x86 2012 rMBP), `hw-pi4`
  (`../UnaOS-hw-pi4`, Pi 4), `hw-jetson` (`../UnaOS-orin`, Jetson Orin Nano). Trunk worktree
  `../UnaOS`. **ONE SESSION AT A TIME** (Peter 2026-09-12: "there will only be the one session"): no seats, no
  peers, no ccd coordination, no integrator. The order of a session is [PLAYBOOK.md](PLAYBOOK.md).
- **One focus per session, named by Peter; the session is ALL LANES** (R46, Peter 2026-09-11: "you are all
  lanes. there is no owner of anything. it's just work on the OS" / "there will still be a overarching focus per
  session such as orin for this one"). The focus names the board whose metal this session flies and the track
  branch it commits on; it does not fence files, subsystems or the other tracks' queues. Retired by R46 on
  2026-09-11: the weekly focus track, the travel pivot to `hw-rmbp`, and the support seat. Enforcer: R46.
- **The focus is inherited, never re-asked** (Peter 2026-09-06). A new session reads its own last
  close and the bench; if they agree, start on turn one. Ask only when they conflict. The focus comes
  from Peter in your own session; a baton is an owed list, never an assignment and never evidence
  about another seat (Peter 2026-08-25; R37). **Never read another seat's baton, for anything**
  (Peter 2026-09-08). Enforcer: R37; `orin-open.sh` ends in START.
- **There is no support seat** (R46, 2026-09-11). The bullet that stood here ("a support seat spawns nothing and
  reports nothing", Peter 2026-08-25/2026-09-06) is retired, not deleted: its history is in git. A session syncs
  trunk at arc boundaries and prints `rev-list --count HEAD..origin/main` in its state line. Enforcer: R46.
- **Only Peter closes a seat.** `isArchived` is the flag; `isRunning:false` and a baton's "closed"
  are not evidence (2026-08-31).
- **Never set the session title, and never tell an executor to** (Peter 2026-08-21).
- **Session open:** orin runs `~/unaos-bench/tools/orin-open.sh` then `cd unaos && ./arroyo state`.
  Metal sessions execute `~/.claude/plans/unaos/metal/BENCH-PROCESS.md` first, unprompted.
- **Work sizing** (Peter 2026-08-19): never spend a seat on a couple of little fixes; arcs come from
  the mountain (baton big-arc list, ROADMAP); sitting defects fold into big arcs. A session near full
  context starts nothing new: it writes the baton, resume, report, pushes, and closes.
- **A glass defect Peter sees at the bench is fixed in the round he saw it,** by executors spawned
  that turn; never ledgered for a later arc; "not this arc" is not an answer (R34). Six cores online
  means six cores hosting (R35).
- **Close means stop starting** (Peter 2026-09-06): on "move on", "close", "next session": no new
  executors or gate chains; only card, baton, resume, report, pushes.
- **The focus seat closes lean** (Peter 2026-09-06): this is about the seat's own context (awk
  slices, one monitor, batched peer traffic, executors report once), not about executor count.
- **Rejected framings are struck everywhere they are inherited** (EVAC, 2026-08-25): present a
  recurring item's premise for judgment; when Peter rejects it, remove it from baton, resume, board.

## 2. Batons and handoff

- **The queues are the handoff; there are no batons and no numbered sessions** (Peter 2026-09-12: "there is no more orin 28 or rmbp 19 or pi 11"; "one session after the next with whatever focus I tell you"). What a session learns goes into the queue it belongs to THE TURN IT IS LEARNED: metal-specific facts and jobs into that platform's `docs/dev/OS/<track>-queue.md`, everything else into `docs/dev/QUEUE.md` on main — including the other platforms' queues when a finding touches them. R48's challenge ("maybe something is being missed") is written as open questions in those queue entries, not in a separate file. The focus is what Peter says at the start of a session and nothing else; it is not a place to store state. Enforcer: R48, R45; warning only.
- **An executor branch is closed only by a line in `docs/dev/exec-branches.txt` naming its fold
  sha; the gate is GATE-BRANCH in `ledger-check.sh`, RED on an unregistered or stale executor tip on
  no track.** A ref whose tip is an ancestor of a track needs no line — git closed it. Enforcer:
  `unaos/scripts/branch-census.sh` (GATE-BRANCH), called by `unaos/scripts/ledger-check.sh`, which
  `./arroyo check` runs; it walks every `refs/heads/exec-*` and `refs/remotes/origin/exec-*` PER REF,
  never by name (BRANCHCENSUS 935d099a: one name held two different tips and a name-keyed record
  dropped one of them), and a close-out written anywhere but that file is a close-out trunk cannot
  see — which is how 23 executor commits, 19 of them shared code, went missing, 14 in one day
  (nominated rmbp 2026-09-22 — Peter's word pending).
- **Every baton fact is a claim.** Verify each sha with `git log --oneline -1` and reachability with
  `ls-remote`; an inherited open question is checked in the peer's ledger at their head (`git show
  <peer-head>:<ledger>`) before re-asking; a wrong instruction in a baton is executed, not reviewed,
  so correct the baton itself, not just the message (orin 19 2026-09-07).
- **The baton is the durable handoff; the whiteboard holds only questions that only Peter can
  answer** (Peter 2026-08-25). A finding that changes what the next seat does goes in the baton that
  turn.
- **Close-out:** baton, resume update (live state only), landing report (what landed, gate results,
  anything flagged), push line. Verify the branch and tip before briefing from any resume.
- **Recurring documents have a corpus:** `ls` for prior instances and match location and format
  exactly; never invent a parallel format (Peter 2026-08-28).

## 3. Arcs, git, lanes

- **One arc per session, multi-milestone,** each green and committed before the next; no adjacent
  improvements.
- **The blueprint is the front gate** (Peter 2026-10-19: "a set of blueprints … to keep the os architecture
  stable and work as a front-side gate so that coding efforts are not wasted on some accidental tangent"; "only
  what's necessary is contextualized"). `docs/dev/blueprint/` holds one short sheet per subsystem with its
  invariants (`BP-<sheet>-<n>`, each anchored `path:line`). A brief names the sheets its arc touches; the seat and
  the executor read only those before the first edit; an invariant changes only by an arc that says so and edits
  the sheet in the same commit. GATE-BLUEPRINT (`./arroyo gates`) holds the sheets to the tree: anchors exist,
  ids unique, sheets listed and short, no claim words. DONE gate: the brief's outputs, `./arroyo check` both arches, the track's OWN-BOARD QEMU suite
  once per staged image, the named doc update.
- **Commit only on your own track or executor branch.** Message `subsystem: imperative summary`
  plus the model's `Co-Authored-By`; a message carrying code goes through `git commit -F`.
- **The seat never pushes; Peter does.** Name every push he will need in your first turn, batched,
  including pushes for commits not yet written. Before announcing any sha: `flatpak-spawn --host git
  ls-remote --heads origin` and `git log --oneline -1 <sha>` (in-sandbox `ls-remote` dies on
  publickey). A locally readable object is not a pushed one: the worktrees share one object store.
  An unpushed sha is not a deliverable (Peter 2026-08-03). Re-fetch before reporting a push as
  outstanding.
- **Any sentence containing a remote sha or an owed count is an announce:** re-derive it that turn
  or replace it with a predicate (`git merge-base --is-ancestor <sha> <fresh-ref>`). `ls-remote`
  answers value; `git reflog show origin/<b> --date=iso` answers movement. Refs older than a minute
  are guesses (pi 7 2026-09-06: four of five moved in three minutes).
- **Never `git stash`** anywhere in this repo: one stash stack across all worktrees. Baselines:
  snapshot the diff to `~/unaos-bench/scratch/<arc>/`, verify it re-applies, `git apply -R`; or a
  throwaway worktree.
- **Never force-push, rewrite history, or merge outside the two sanctioned kinds:** trunk into track
  (a merge, never a rebase of a pushed tip) at arc boundaries, and reviewed, peer-acked arc into trunk
  with `--no-ff`.
- **Landing an arc:** adversarial review by an agent panel (the author never reviews alone), scoped
  `origin/main..<tip>` and attributed per commit; the panel is the review — there is no peer and no ack (one session, 2026-09-12); an
  objection the session cannot answer in code goes to Peter; immediately before the merge re-check trunk,
  merging it in and re-running the legs if it moved; merge `--no-ff`;
  run **the landing seat's OWN-BOARD legs, never the trunk battery** (R39, 2026-09-10 — the cross-platform
  battery is what made every landing proof all three boards, so the rule that required it is the rule that
  had to change); then prove the shape: `git log --pretty=%p -1 <merge>` shows two parents,
  and a zero `git diff <arc-tip> <merge>` is safe only if `git log --no-merges --oneline
  <merge-base>..<trunk-tip>` is empty (pi 6 2026-09-05). Doc and `arroyo` conflicts resolve by union.
- **NO SEAT PROOFS, GATES OR DEBUGS ANOTHER SEAT'S BOARD** (R39, Peter 2026-09-10). Each board's legs are run
  by the seat that owns it: **x86** — `test`, `test-fat`, the ELF-off-FAT legs and the x86 usb-write witness;
  **pi** — `kernel8-test`; **jetson** — `check (tegra)` and `esp-jetson`. `check` is NOT platform-scoped: it is a
  compile, one invocation type-checks both arches, and every seat runs it whole — a cfg-widen must compile the
  configuration it turns ON (pi 10's amendment). **A leg with no NAMED owner defaults to whoever is running, and
  that is the landing seat, so every leg is named here unconditionally — never "mine unless you want it", which
  is a conditional claim and defaults the same way (pi 10 made and then fixed exactly that error in the message
  after diagnosing it).** SETTLED 2026-09-10: **`arm virt v2`, `arm virt v3 (CAPSTONE)` and the arm usb-write
  witness belong to PI**, unconditionally. QEMU `virt` is neither board — not BCM2711, not Tegra234 — so both
  aarch64 seats had standing; pi took them because pi holds one board leg while orin carries a bench-flight
  cadence, and orin may claim them by saying so. The counter-argument is on record and is stronger than "nobody's
  board": `virt` is the ONLY runtime aarch64 proof available without hardware, and therefore the only runtime
  coverage the Jetson can ever get. The arm usb-write witness is not a boot at all — it is an assertion ON the v2
  capture, the second-order orphan the unowned-leg mechanism produced.
  ⚠ **`virt` IS NOT A BOARD, and that distinction closes a hole R39 would otherwise open** (orin 25, 2026-09-10,
  who measured the coverage and then declined the legs anyway). It is a generic QEMU machine no seat owns
  hardware for, so it is nobody's PLATFORM and R39's words are about one platform debugging another. The case:
  jetson lands shared aarch64 code, no aarch64 peer is awake, jetson's own legs are build-only — and the landing
  carries ZERO runtime evidence. Both peers were dormant for hours on 2026-09-10, so it is not hypothetical.
  **Therefore: the virt legs are PI's to run and ack in the normal case; ANY aarch64 seat may run them FOR ITS
  OWN LANDING when no aarch64 peer is available, and says so in the ack. Running them for another seat's board
  stays banned outright.** What is at stake is measured, not asserted: across `c7407753..751cb816`, virt cannot
  execute the 696 changed lines of tegra-named files but does execute the other 617 of the aarch64 arch surface
  and all 8,477 changed lines of shared kernel (`shell.rs` 7256, `fs/vfs.rs` 816, `main.rs` 405 — added plus
  deleted, `git diff --numstat c7407753..751cb816`, paths under `unaos/crates/kernel/src/`; the first cut said
  ~7,700 and omitted `fs/vfs.rs`, corrected by orin 25 who made the original measurement). **The virt legs are the only
  runtime evidence that exists for most of what an aarch64 landing changes.**
  **A LANDING IS THREE GREENS AT ONE SHA, NOT ONE SEAT'S BATTERY** — each seat runs its own board in its own tree
  and acks with the command and the result.
  ⚠ **AND A BOARD'S SELF-PROOF IS ONLY WHAT THAT BOARD CAN PROVE ALONE** (orin 25's amendment, and it is load-
  bearing): there is NO QEMU model for the Jetson — `arroyo` launches `q35`, `raspi4b` and generic `virt`, and
  zero tegra machines. x86 self-proves on q35, pi on raspi4b, **jetson cannot self-prove at runtime at all.** So
  a jetson green certifies that it COMPILES AND LINKS, not that it runs; Orin runtime is proven by a render
  flight, which is a scheduled bench event and NEVER a landing gate. Any reader of a jetson ack must know that is
  all it is — and any scheme that demands more would block every landing on Peter's calendar.
  Enforcer: R39; the platform selector on `battery()`; and this list, which names every leg's owner.
- **No lanes** (R46, 2026-09-11). The lane rule that stood here (rmbp owns shared kernel core; pi and jetson touch
  the files their brief names; out-of-lane needs negotiated over ccd) is retired: any session edits any file, and
  the gates, not an owner, decide whether the edit lands. What survives of it: read your own diff; a finding needs
  no owner; a change to a shared file is announced in the commit message by the files it touches. Enforcer: R46.
- **STOP tripwires** (record what you saw, report, do not improvise): behaviour diverges from the
  brief; a workaround would weaken a protection (SMEP, NXE, WXN,
  page permissions, checksums); any urge to force-push, rewrite or merge outside the two kinds.
- **Name by subsystem, never by board,** in any file both arches compile (R16, Peter 2026-09-03).
  ONE OS (Peter 2026-08-13): the desktop is the same product on every chip; experience-layer code
  gates on its feature knob, never on `target_arch` without a stated hardware reason. No board, bus,
  slot, serial or card geometry in kernel source; root is the volume the kernel was found on, by
  content (Peter 2026-09-08). No reserving cores by policy (Peter 2026-08-19).
- **Boot cold, boot dumb, presume nothing about the machine** (Peter,
  2026-09-08, to the orin seat; the sentence above is his, recorded as a gist
  rather than word-for-word in the orin 22 bulletin §1, and the two quotations
  below are verbatim). The card is the hard drive, and every boot is stone
  cold: no prefs, no special checks, no accumulated knowledge of the box —
  even though it is the same box every time. Four consequences, in the order
  they were broken. **(1) The kernel finds the disk that has THIS kernel on
  it, by content**: it compares a window of its own running image against the
  candidate files on every block source it enumerated, and roots the OS layout
  on the disk that matches. Nothing else identifies the disk. **(2) No board,
  bus, slot, card serial, card geometry, knob or BOOT METHOD appears in that
  decision.** The boot method is a presumption like any other — a design in
  which the loader hands the kernel the volume it was loaded from works under
  UEFI and not under Pi firmware, which lets the machine decide what the
  kernel is allowed to know. Peter, to the pi seat the same day: *"WTF does it
  matter what method I choose to boot? You are assuming too much."* **(3)
  Every disk driver the board has is in the default image.** A driver behind a
  knob is the same presumption one layer up — that the operator knows which
  disk they used — and it is not academic: with `sdmmc` opt-in, the
  `BlockHandle::TegraSd` variant exists only under that feature, so a plain
  image could not see the slot at all. Default-on with a named opt-out, never
  opt-in. **(4) Nothing found is a witnessed refusal, never a guess**: no
  fallback to a table of volumes the machine may not have, and the wire
  carries the refusal with its reason. **Incident**: orin 19–21 built the
  opposite and none of it flew — root bound by name to one SoC's SD slot
  (`sdmmc_root_bind`, `locate_on(TegraSd)`, `fat::mount_source(TegraSd)`,
  baton orin-22 D1); `boot_medium_verdict`, a guard asking "is the slot card
  the card I booted from?", a question only a board with exactly this slot can
  be asked (D2); this bench's card serials as kernel `const`s with
  compile-time assertions (`RENDER9_LOADER_SERIAL`, `RENDER9_CARD_ESP_VOL_ID`,
  `RENDER10_STAGED_ESP_VOL_ID`, D3); `/boot` and `/apps` bound to
  `FatBackend::new_tegra_sd` (D4); and knobs and check legs named for the
  board (`UNAOS_SDMMCROOT`, `arm-tegra-sdmmcroot`, D5). Two more of the same
  shape were caught mid-round rather than in the tree: the loader-serial
  hand-off of (2), and the opt-in driver of (3). Peter, verbatim, on why it
  matters: *"We're making an OS for computers. The Orin is one specific
  computer we are doing early development on, and you are hard-coding it in
  while we are removing hard-coding."*
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **Never trash code, never offer to discard work** (2026-07-16; R20). Stopped or superseded work is
  archived and catalogued in `wip/`; finish a questioned job on the gate you have and name the leg
  that did not run.
- **Executor worktrees** cannot commit to the track branch: `git switch -c exec-<track><n>-<arc>`
  before the first commit and report the branch with every sha; a `(detached HEAD)` in `git worktree
  list` is the tell. Verify the base with `git merge-base --is-ancestor <track-tip> HEAD` and an
  unpinned identity probe (`git rev-parse --show-toplevel`, `HEAD`) from the agent's own cwd; a
  `-C <abspath>` pin protects the check, not the work, and `--git-common-dir` fires on every worktree.
- **Conflicts:** cherry-pick singly near them; after any union in a `.rs` file rebuild from both
  versions (`git merge-file --union`), count braces, gate, then continue; never chain
  `git apply && …` without `|| exit`. A fold of two green commits is a new configuration: re-gate the
  union, count conflict markers before `git add`, and `LC_ALL=C grep -a -o -F` every witness in the
  built artifact after any merge that touches one.
- **A clean merge is where composition defects hide** (ORINFOLD, orin 21, 2026-09-07/08; the class
  orin 20 met first). Two correct changes compose wrong with nothing for `git` to report. orin 20:
  Task A's cfg widening in `drivers/block.rs` was inert alone because the tegra publish sat below
  the `tegra_early_stop` divergence in `main.rs`, and an arm keyed on `sdmmcroot` would compile to
  nothing once C15 deleted the feature — a silent miscompile, not a conflict. orin 21: the
  three-way fold `21727dc0` merged unafsgrow's `FORBID span_blocks=2048 fits=` cleanly onto
  fitsland's rewritten `fs::unafs::span_fit_report`, leaving a tripwire no emitted line could match
  (false GREEN). Two rules follow. Re-run each change's OWN falsifier on the FOLDED tree, not only
  the fold's build gate — the dead row was found by holding the row fixed and running it against
  two wires of the same stale geometry, the pre-fitsland wire (1 hit / exit 1) and the fold's
  (0 / 0), and its repair `6cf9f13b` (`FORBID span_blocks=2048 sb_blocks=`) was proved the same
  way, red on the stale wire first. And predict conflicts from
  diffstats against each change's own base, never from intuition: the brief's "they touch different
  files, so a clean merge is likely" was refuted by `git diff --stat` before the merge ran
  (unafsgrow forked below integrate2, so `unaos/arroyo` and `jetson-sync1.spec` were two-sided; one
  conflict region, union-resolved, the conflicted original kept).
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **Folds** (rmbp 2026-09-16, QUEUEGATE — 12 branches, six defects, every one CLEAN-auto-merged past
  green gates): a fold is UNION BY ROW ID, never by hunk — a queue/ledger row present in both parents
  is present in the result or the merge message names it `DROPPED <id>`; every `.rs` union is followed
  by brace and line arithmetic against BOTH parents (git's common-suffix dedup eats a shared `}`/`fi`
  tail and the file still reads right); `ledger-check.sh` runs BEFORE the commit, while `MERGE_HEAD`
  still names the other side and a repair costs an edit, AND after it; and a resolving chain STOPS on
  its own failure (`|| exit`, never a chain that commits past a red step). Enforcer: GATE-LEDGER's
  FOLD SHAPES block (STATE-line uniqueness, row continuity, trailing text), GATE-BRACES and
  GATE-SELFSYNTAX in `./arroyo check`; `docs/dev/STRUCTURAL_GATES.md`.
- **Ledgers** (Peter 2026-09-05, R13–R15): one per arch (`docs/dev/OS/<track>-ledger.md`) and one
  shared (`docs/dev/LEDGER.md`), gated by `unaos/scripts/ledger-check.sh`. Every finding lands on
  exactly one list the turn it is found; the arc that fixes, flies or drops an item ticks it in the
  same commit; every audit is briefed with the ledger and reports only what is new; a cross-lane
  finding goes on `LEDGER.md` with an owner and to that seat the same turn. Ids are seat-prefixed
  (`SO`, `SP`, `SR`; S1–S32 frozen). A cross-seat "is it landed" row tracks content, not shas (folds
  cherry-pick). Never re-derive an audit; re-derivation is the waste, the audit is the value.
- **Queues** (R45, Peter 2026-09-11): ONE trunk queue, `docs/dev/QUEUE.md` on `main`, holds every job that does
  not need a specific board ("the primary queue for all platform agnostic jobs"); each track queue,
  `docs/dev/OS/<track>-queue.md`, holds ONLY the jobs that need that board's metal or that board's own files. A
  job is cut down to its metal-specific part and the rest is routed to the trunk queue ("isolate down to the
  specific metal requirement as far as possible so as to maximize shared code"). A queue is kept current as work
  happens, never at close, and lives in git, never in a plans directory (rmbp 19, 2026-09-11: 16 items existed only
  outside the repo). All four branches stay level so any track can merge to main at any time. Enforcer: GATE-LEDGER
  (`unaos/scripts/ledger-check.sh`), which reads all four queue files for conflict markers and for ledger ids that resolve.
- **Nothing durable lives in a round's scratch** (R32): tools go to `~/unaos-bench/tools/`, records
  to `docs/dev/evidence/<round>/`. A tool's name carries no round number; a record's does (R33).
  **Never write to `/tmp`** (Peter, standing since 2026-08-19: 3-day clear and RAM-backed; it
  OOM-killed a session): every temp path, FIFO, lock and mktemp default is under
  `~/unaos-bench/scratch/<seat>/`.
- **Dependencies: built in UnaOS whenever possible; otherwise latest stable, always** (Peter 2026-07-21, amended R83 2026-10-04). Never a downgrade. A pre-release only when a feature UnaOS needs is only there yet, named in the doc. A crate that does the work of a capability UnaOS claims (decoding, crypto, TLS, layout) is chicken wire: the ledger names it until a UnaOS core replaces it.
- **Docs:** the brief-named doc updates as part of DONE; professional voice; the lore voice only in
  `docs/CODEX.md` and `MEMORIA.md`; re-verify line numbers when touching prose around them (a
  drifted citation defeats the one check a reader runs). Vessels in `vessels/`, CLI in `tools/`.
- **Licence:** GPL-3.0-or-later. GPLv2-only code is never copied in; per-file SPDX decides; hardware
  facts are always usable; proprietary blobs never — with ONE carve-out (R52, Peter 2026-09-12): a
  vendor firmware image (the GA10B GSP/boot firmware set) may be STAGED UNMODIFIED on the board's
  boot media beside the vendor's licence agreement and loaded by the kernel as data from that
  volume. It is never linked into any UnaOS artifact, never embedded, never committed to the
  repository, and never modified; the flight's ledger row names each file, its size, its sha256
  and the licence it ships under. Enforcer: no binary firmware under `unaos/` (the git ls-files
  census, tools/firmware-census.py, the gates row firmware, SR166); the ledger row's file list.

## 4. Executors

- **Executors run Opus,** `model:"opus"` explicit on every Agent call; never inherit the seat's
  model, never spawn on another model when Opus is limited, never present a downgrade as an option
  (Peter 2026-09-08). **A Fable executor is for the few key tasks only** (R47, 2026-09-11: "use whatever level
  opus model rated high enough for the job at hand. fable executors for only the most key tasks"); the seat names
  the task as key in the brief and in the report.
- **An executor builds and proves its own fixture; it runs no battery** (R38, Peter 2026-09-09).
  Allowed: `./arroyo check` and one QEMU run that hosts its fixture, with go-red proven by mutation.
  One battery runs once, on the fold, by the seat, before the card. Batteries belong to the staged
  image, not the arc (Peter 2026-08-18). The design closes before any gate: a brief is frozen after
  the peer round and Peter's word.
- **Fleet size:** the focus seat keeps its floor of three executors while undone work exists (a
  pending question blocks only its dependents; "standing by" and "awaiting your go" are banned
  phrases; an empty floor is proven that turn or is Peter's explicit hold) and never exceeds nine
  (Peter 2026-08-27: a ceiling, queue past it). While Peter is
  steering conversationally, no fan-outs without asking. A capacity or model-fallback notice is a
  spend emergency: pause heavy loops.
- **Never stop running work; Peter has a stop button** (Peter 2026-08-22). "Pause", "hold", "no more
  jobs", "limit" mean stop starting. Ambiguity resolves toward continuing; if genuinely unsure, ask.
  A kill discards paid-for work and roughly doubles the job's cost. Killed work is recovered from
  the scratchpad, the agent worktree (`git diff HEAD`), and the task output before anything is re-run.
- **Manual mode is real** (Peter 2026-09-09): executor launches and memory-dir writes do not prompt
  in this harness. Until `.claude/settings.json` carries deny or ask rules for `Agent` and for writes
  outside the repo, the seat asks Peter before launching any executor or creating any file.
  Enforcer: settings.json once written; until then warning only.
- **An agent-written file with a `\uXXXX` escape is re-read after the write** (HOSTSUITES, 2026-10-13: the harness's Write tool decoded the typed `\u00e9` into a literal `é` in the syntax_core KAT fixtures and in a ledger row; three tests went red). Enforcer: `grep -c '\\u[0-9a-fA-F]\{4\}' <file>` after the write, in the brief's DONE gate; the seat writes such files with sed or a heredoc.
- **Briefs are lean:** intent, invariants, anchors, DONE gate, lane. Every brief states: never `git
  checkout/restore/stash/clean` any file; foreign red files are report-not-touch; no title
  instruction; no unscoped `pkill` (a pattern naming `cargo` kills the issuing shell; stop your own
  gate by `/proc/<pid>/cwd`); report by final message only, with any STOP question in it.
- **The brief is the only channel into a running executor** (orin 22,
  2026-09-08). There is no message path into an executor once it is running,
  so a brief that turns out to be wrong cannot be amended — it can only be
  replaced, and everything the executor has done to that point is spend with
  no product. It cost three restarts of one arc inside a single hour:
  BOOTROOT v1 killed at ~4 minutes when a peer's lane grant arrived carrying
  conditions; v2 stopped when the mechanism itself changed (a ruling that the
  boot method may not be load-bearing, plus DISPOSE finding the brief's
  central call site dead on the board — the terminus rule above); v3 stopped
  in setup when a peer's blocker landed (the driver was opt-in, so the plain
  image could not see the disk). Every one of those facts existed and was
  reachable BEFORE the spawn, and not one of them was found by the executor.
  Three rules follow. **(1) Close the peer round first.** Before spawning any
  executor that touches a shared file or carries a design decision, the grants
  AND the facts those peers hold are settled; a grant with conditions is not
  closed until its conditions are in the brief. **(2) Batch the peer asks into
  the same turn as the read-first, and spawn in the next.** This does not
  suspend the Throughput floor and is not a licence to stand by — the arcs
  whose briefs depend on nothing pending spawn in the first turn as always;
  only the design-bearing one waits, and it waits one turn, not a round.
  **(3) Give the brief a written amendment channel.** The brief names a
  `BRIEF-AMENDMENT.md` in the executor's own scratch directory
  (`~/unaos-bench/scratch/<arc>/<exec>/`) and instructs the executor to
  re-read it at every commit boundary. It does not buy a stop-free round — an
  executor already past the boundary an amendment invalidates still has to be
  replaced — but it turns the cheap corrections into edits and leaves the
  restarts for the ones that are genuinely structural.
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **An executor's summary is a claim, not the seat's measurement.** Before relaying it, run the
  census yourself or name it as the executor's. Absence of signal is not "still running": inspect
  before reporting agent status.
- **Approval:** new lines, lanes, campaigns and design verdicts need Peter's go, asked the moment
  they arise. The natural next arc within an approved direction spawns by default. **On the GPU
  line (R53, Peter 2026-09-12) the session never stops to ask: it builds the next rung and the one
  after, and halts only where a download or a metal boot is needed — those are Peter's.**
  Enforcer: R53. In a metal tight
  loop the loop is the approval (fixes, instruments, next rungs); destructive boots and new lanes
  need a fresh go. Direction sketched in conversation is captured as ideas for his review, never
  operationalised into sessions or briefs he did not ask for (Peter 2026-08-25). Budget discipline:
  high-value jobs, no exploratory fleets (R12).

## 5. Gates and verification

- **Verification comes from execution, never from re-reading** (pi 7, rmbp 13, 2026-09-06: five
  gate defects in a day, none found by reading). To verify a gate, make it fail by mutation; to
  verify a branch, make it print and quote the output; to verify a claim about a peer's tree, read
  at their sha (`git show <sha>:<path>`); run a peer's new gate against your tree before folding it.
- **Wire beats comment** (rmbp 16, orin 22, 2026-09-08). A source comment that
  asserts a fact about the MACHINE is a claim like any other, but unlike code
  it is never re-executed: it ages silently and reads with the authority of
  the file it sits in.
  `unaos/crates/kernel/src/arch/aarch64/sdmmc_tegra.rs:36-37`, in the recon
  driver's list of documented vendor-quirk assumptions, states that "the
  bootloader read the card to boot". For the slot card on the render9 flight
  that is false — the loader's volume serial is not that card's, and the boot
  medium that flight was USB. rmbp 16 built a blocker premise on the comment,
  was shown the render9 wire line, and withdrew the premise in one message,
  inside an hour of the comment first misleading a seat. Two rules. **A
  comment that asserts a machine fact carries the wire line or capture that
  proved it, or says `unverified`** — and its repair is scheduled the turn the
  comment is found wrong, by the arc that found it. **In a disagreement
  between prose and a capture, the capture settles it**, and the seat holding
  the capture quotes the line rather than summarising it; this one closed in a
  single exchange because the line itself was sent.
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **The structural gates, their recorded go-red proofs and their legitimate update paths** live in
  `docs/dev/STRUCTURAL_GATES.md` (~1360 lines as of 2026-09-16; rmbp 11's GATESDOC). Every such gate carries a control
  probe so a zero result is distinguishable from a broken pattern. That file is on `hw-rmbp` only and
  arrives when that track lands — cited here, never copied, because a second copy is how two divergent
  ones happen. Read it at the ref: `git show hw-rmbp:docs/dev/STRUCTURAL_GATES.md`.
- **A check that cannot fire is an absent one** (2026-08-28, all three seats). Before any destructive
  sweep: would the behaviour be identical with the check's output deleted? and is a zero a fact about
  the data or about the pattern? Prove it with a control that must hit. A true check can answer a
  different question than the one asked: say what the check measures and what the decision needs;
  if those are different sentences, the gap is the error. A check is trusted only when its corpus can
  produce more than one outcome (a green log cannot show a late failure: ask it about content).
  Wrong-strict is worse than wrong-lenient (pi 7). An undocumented true property is load-bearing and
  deletable at once: write the contract down. A re-derivation launders provenance: CONFIRMED carries
  what was measured and what was not. Two seats grepping the same directory is one check.
- **Scope, time, observability** (2026-09-06, all seats): state the population and the moment with
  the claim, prefer per-item tables to class sentences; only the branch's own seat can say "nothing
  owed"; reading a function is a citation, verify the path from entry point to behaviour; watch the
  adverb added in relay; record defended near-misses as counter-examples. Scope the search to a file
  and you may only claim about that file (rmbp 17); before saying a symbol does not exist, search
  content not filenames and read the peer's sha. The same bound holds for a count — **a
  measurement is scoped to its base exactly as a claim is scoped to its
  check** (orin 21 Correction-01, 2026-09-07; rmbp 15's phrasing, 2026-09-08).
  The orin 21 baton's "thirteen `sdmmcroot` cfgs" was measured at `98213b7f`
  and handed to executors based at its descendant `aec2c604`, where
  BOOTIDLIVE had made it 22 live predicates (23 raw): true where measured,
  false where used, and the brief said to force the number. Report a count
  with the sha it was taken at, and derive it again at the base you actually
  build from. (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **A pipe launders the verdict** (rmbp 18 2026-09-08): never score a gate through `| tail`,
  `| head`, `| grep`; `cmd > log 2>&1; echo rc=$?`, then filter the file. When text and exit code
  disagree, the text wins until proven otherwise. Say which channel you read.
  **A pipe also launders a POPULATION** (orin 25 + rmbp 18, 2026-09-10, one instance each in one
  day): `| head` turned `grep -n 'UNAOS_NOBSP' unaos/arroyo` into a ten-line sample — the file had
  exactly ten matches before the two that refuted the conclusion — and the universal "read ONLY
  inside a `UNAOS_TEGRA` guard" was then written off the capped list. The same hour, `sort -u` in a
  union check hid four duplicated ledger rows while the id SET still matched. **Never quantify over
  a filtered list: count it first (`| wc -l`), or run it unfiltered.** A set-equality check is
  necessary and not sufficient — it needs "and no member appears twice". Enforcer: warning only;
  the standing tools are `wc -l` before any "all"/"only" claim, and GATE-LEDGER's duplicate-id
  check, which is what caught the `sort -u` case.
- **Logs:** `awk`, never bare `grep`, on serial logs; bracketed witness tags need
  `awk 'index($0,"[tag]")'` (a bare `[tag]` is a character class; gawk warns of nothing);
  `grep -a -c` on a bracket token needs `-F` and a known-absent control. Artifact certification uses
  `LC_ALL=C grep -a -o -F`, never `strings` (counts moved 320 to 322); witness tokens exceed 8 bytes
  or LLVM immediate-encodes them out of `.rodata`.
- **An instrument's presence is proven in the artifact,** never in the diff, the check or the
  banner (three seats 2026-08-22). A full-knob gate needs the knob armed and the string proven in the
  builder-path artifact; `./arroyo check` skips baremetal, so `kernel8-test` is the Pi gate after
  arch or asm changes; a video gate carries `UNAOS_WC=1` and is verified reachable, not merely
  compiled. A certification names a control string that exists only in the build under test.
  rmbp 15's
  ruling on the Orin card path (orin 21 Correction-03, 2026-09-08) sharpens
  the split into three parts: a spec's `#require=` asserts only what a build
  log can honestly assert — the features the image needs (`tegra`, `sdmmc`) —
  and is not evidence of arming; arming is proven on the ARTIFACT, by
  `strings` for the witnesses the armed path emits; and every scored capture
  carries a REQUIRED arming field, established by `strings` on the image that
  was flashed, never by which knobs were typed. A capture without that field
  FAILS TO SCORE rather than scoring wrong, because an unarmed image's absent
  witnesses are unexercised while an armed image's absent witnesses are a
  defect, and the scorer must know which. rmbp 16's amendment (Correction-04,
  same day) fixes what the field IS: the bind's own four witnesses present or
  absent — `boot-medium-mismatch`, `SAME-MEDIUM`, `bootid DISARMED`,
  `covers the native leg`, all in `sdmmc_tegra.rs` at BOOTIDLIVE `aec2c604` —
  never a feature name one layer up, because pre-C15 `UNAOS_SDMMC=1` arms
  recon but not
  `sdmmc_root_bind` (that is `sdmmcroot`-gated) while post-C15 the same knob
  arms both, so "sdmmc armed" is ambiguous on one side and the witnesses are
  correct on both without knowing the side. Do not invent a narrower feature
  to give `#require` teeth; that re-creates the knob C15 deletes.
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **A TRUNCATED RUN IS NEVER A PASS** (orin, 2026-09-13; LEDGER S8's truncation half). The same tree
  and the same `./arroyo test` gave rc=1 idle and rc=0 loaded — the loaded run ran out of wall before
  `[dmgovlp]` — because `scan_serial_faults` is NEGATIVE-ONLY and cannot tell a clean capture from a
  short one, so the gate was greenest when the box was busiest. A verb that judges a capture must
  know the LAST line its ladder prints and REFUSE (non-zero, named reason) when the capture ends
  before it; truncation only ever removes a SUFFIX, so a terminal marker cannot be truncated into
  looking present, while a COUNT or a non-empty log can. Enforcer: `ladder_tail_check` in
  `unaos/arroyo` (LADDER-TAIL), exit 5 = no verdict, with a census line naming the furthest rung
  reached; go-red is a short wall, go-green a sufficient one, both on the same tree.
- **THE BANNER AND THE ARTIFACT MUST AGREE, and an unarmed family certifies nothing** (orin,
  2026-09-13). `⚡ kernel features:` states what cargo was handed; only `LC_ALL=C grep -a -o -F` on
  the BUILT ELF states what is in the image. A DONE gate that says "build `UNAOS_TEGRA=1`, certify
  `:: NET6:`" passes on a build with no `net6` because the family is CORRECTLY absent. Enforcer:
  `banner_artifact_check` in `unaos/arroyo` (BANNER-ARTIFACT), run on every kernel ELF from a
  DECLARED feature→family map with a present- and an absent-CONTROL; ARMED-and-missing is a hard red,
  unmapped features are NAMED not skipped, and unarmed-but-present is a warning because Cargo, not
  `arroyo`'s string, is the enumerator of what a build enabled (`ga10bprobe5a` pulls in
  `ga10bprobe4a`; a red there would be wrong-strict).
- **A FEATURE GATE KEYS ON THE BUILD TARGET, NEVER ON ONE SPELLING OF ITS NAME** (orin, 2026-09-13;
  the fix is 2e48d721). `arroyo:1147`'s `[ "$1" = "esp-jetson" ]` gated the GA10B ignition on one of
  the SIX spellings the dispatcher accepts, so five built a different feature set under a banner
  naming the rung they were not building — one power cycle spent on a card that boots and prints
  nothing. Enforcer: `unaos/scripts/verb-alias-closure.sh`, wired into `./arroyo check`; it parses
  the dispatcher's alias groups and reds on any `$1`-keyed guard naming a subset, exit 2 = no
  verdict. Go-red proven on the pre-fix file at `2e48d721^`.
- **A FIXTURE MUST LIVE ON AN ENTRY POINT THE GATE'S OWN BOOT EXECUTES** (orin, 2026-09-13; found by
  executor LUN2 declining a file its brief named). A leg added to an interactive-only entry point
  compiles, ships in the image, carries a perfectly good go-red — and is run by neither
  `./arroyo test` nor `test-arm`, with the dead diff indistinguishable from the live one. PROVE IT
  BY THE VERDICT IN THE CAPTURE, never by the string in the image: `crates/kernel/src/selftest.rs`'s
  `run()` is the `tste` SHELL suite (sole caller `shell.rs:5727`), and `:: TSTE: suite start ::` has
  0 hits in a healthy 2,089-line capture that nevertheless carries 23 `:: TSTE:` lines, every one a
  BOOT-PATH fixture in `shell.rs` borrowing the same shape (only `selftest.rs` and `shell.rs` print
  that token at all — 6 sites and 20). Enforcer:
  `unaos/scripts/fixture-reachable.sh`, wired into `./arroyo check`; it freezes that entry point's
  13-leg roster (a leg there is accounted for, not forbidden — the `k8-reach.registry` shape) and
  reds by name on a fourteenth, exit 2 = no verdict. The universal form — every `-> PASS` in the ELF
  must appear in some capture — is deliberately NOT built: knob-, arch- and skip-gated fixtures are
  absent from healthy captures by design, so it would be wrong-strict.
- **A knob lives in FIVE places or it is not armed where it matters** (rmbp 2026-09-22, the four-place trap fired on IOAPIC, KVBLANK, CAMERA1 and SDHCWRITE in one day): `unaos/arroyo` (knob → feature, a literal check leg), the kernel's `Cargo.toml` (the feature), `unaos/builder/src/main.rs` (the env→feature line — the x86 kernel a QEMU or metal boot RUNS is compiled from the builder's own map, and arroyo's `$KERNEL_FEATURES` never reaches it), `unaos/scripts/banner-cert.sh` (a row, or every armed media build exits 2 NO VERDICT) and `unaos/scripts/k8-reach.registry` (a row, or `check` reds `k8-reach UNREGISTERED`). A brief that names fewer files sends the executor to a DONE gate it cannot reach, and an armed run on a builder-built kernel with the line missing is vacuous: the banner names the feature and the artifact carries none of it. Enforcer: the KNOB→BUILDER WIRING CHECK and `knob-parity.sh` in `./arroyo check`; `banner-cert.sh`'s exit 2; this list in every brief that adds a knob.
- **Knob-off identity cannot certify a change to unconditional code, and asking for it is asking for two things that cannot both be true** (rmbp 2026-09-22: RENDCONV M2 refused, FLAKEFIX's two owed fixes blocked, NEUTRAL by construction — LEDGER B144's collision). `knoboff` compares the OFF image; a fix in code compiled on every build moves that image by definition. The proof for such a change is the REPLAY on the board's own legs (and the census diff, e.g. `[PCI-STOR]` byte-identical but timestamps), stated in the brief as the gate; a brief that demands `knoboff … exit 0` for a default-image fix is wrong before it is sent. Enforcer: warning only; the brief author checks the touched fn's `cfg`.
- **Never edit a script while its own gate is running** (rmbp 2026-09-22, FLAKEFIX): bash reads a script by byte offset, so an edit to `unaos/arroyo` (or any `.sh` a running gate is executing) can silently corrupt the run in progress and the verdict it prints. Copy the script to the scratch dir and run the copy, or wait for the gate; a run whose script moved under it is VOID, never quoted. Enforcer: warning only; the seat's fold and gate scripts run from `~/unaos-bench/scratch/<seat>/` copies, never from the tree under test.
- **Byte identity is measured, never argued** (orin 1 2026-08-19): compare the loadable image
  (`objcopy -O binary`), never `.elf` or anything embedding `SRC.TGZ`; a baseline is a per-tree chain
  naming its recipe and HEAD (`kernel8-test` auto-arms `UNAOS_WITNESS`; `genet.rs` embeds the git
  sha). `#[cfg]` does not protect it: a cfg'd-off block still shifts `panic::Location` lines below it,
  so fold line-neutral or append at the tail; a cfg'd-out `pub mod` declaration is the exception (the
  file is never lexed) and the module root is not. Folded witnesses survive only by grep: gate a
  re-cut by witness symbol count, never by a clean apply. **A comment inserted mid-line kills the
  code to its right** with every gate green: code first, comments last, assert the column. The CACHE
  is part of the recipe — one pristine tree hashed 2638 B apart cold vs warm (SMALLFIX 2026-09-16) —
  so a `knoboff` verdict is trusted only with `warm=yes` printed beside it (GATE-KNOBOFF).
- **A cfg-widen's gates compile the configuration it turns on, in a fresh tree** (orin 1; pi 7 +
  orin 17 2026-09-06); prove the leg by re-applying the broken change and watching it go red.
- **Before shipping a check into a brief, feed it a case that must pass and one that must fail**; a
  guard that fires on every input is a constant; before building a warning, measure how often it will
  fire (22 names on every run trains the eye to skip the region).
- **Require a PROPERTY, never a LIMITATION** (pi 9's nomination, adopted by
  orin 22, 2026-09-08). A spec row exists to make a defect impossible to ship
  green. A REQUIRE keyed on a line the system emits only when it FAILS inverts
  that: the row makes the gate the defect's advocate. Green then certifies the
  limitation, the floor number counts it as coverage, and the fix that removes
  the limitation must argue its way past a green gate and a floor decrement in
  order to delete its own tripwire. The instance was caught before it was
  written. While the Pi was expected to come out with no root, pi 9's grant to
  the orin 22 root arc asked for a `REQUIRE` on `[vfs] root -> NONE reason=…`
  and moved the Pi floor 120 → 121; when the mechanism changed the same hour
  and the Pi was expected to mount after all, the condition was withdrawn and
  the floor stayed 120. The discriminator is one question — **what does this
  row certify when it is GREEN?** If the answer is "the system is limited",
  the row is upside down. The failure mode belongs to a FORBID, and the shape
  that gets both is already in the tree: `pi4-regression.spec:2032` REQUIREs
  `PASS` OR a stated skip, and at `:2052` the row
  `FORBID aclsym: .*vfs\.aclsym skipped`
  closes the skip arm (the eighth directive, `42eb2736`). REQUIRE
  catches the family disappearing; FORBID catches it taking the wrong arm;
  neither substitutes, and neither requires the defect.
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **An absence is evidence only if the producing path ran** (pi 4 2026-08-22); an instrument's
  silence counts only if it can execute in the state it reports on; a flat series is compared to the
  absolute, not to itself; an inherited success has its capture re-read before it is built on.
- **The early-stop terminus kills everything below it** (orin 22's DISPOSE
  survey, 2026-09-08; the same shape as pi 8's bit-3 witness the day before).
  On a `tegra` image `kernel_main` diverges into `tegra_early_stop(boot_info)`
  at `unaos/crates/kernel/src/main.rs:190`, and that function returns `!`
  (declared at `:2029`), so EVERY un-gated line below the call is dead on that
  board while compiling clean, type-checking on both arches, and passing every
  QEMU leg — `tegra` is off in every QEMU build, so no gate this fleet runs by
  default can observe the difference. The measured instance: `main.rs:263`'s
  boot-volume-serial publish, taken to be the kernel's one source for the
  loader's volume, sits below the divergence AND is `x86_64`-gated, so on the
  Orin it ran zero times; a second publish had been folded into
  `tegra_early_stop` in `72e2ecff` for exactly this reason, and a brief
  written from the first site alone was wrong. The same terminus is why the
  Orin runs no U-series battery at all (~47 legs, baton orin-22 C8) — a port,
  not a knob. Note that the call site is ALREADY commented as unreachable
  (`main.rs:185-188`) and was missed anyway, so the comment is not the
  control. **A change to the shared entry path names the terminus above it and
  proves reachability on the DIVERGING board by `strings` on the artifact that
  will be flashed AND by a line on that board's wire — never by a `cfg` that
  reads correctly, and never by a green `check`.**
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **Verify before claiming owed; no deferred verification.** Never write an owed or pending line
  without running the falsifying check that turn; owed verification runs the moment it is noticed;
  inherited claims are hypotheses; facts have a shelf life. The null hypothesis is our code: code and
  boot-chain theories outrank hardware and firmware theories.
- **Flakes:** consult `docs/dev/FIXTURE_FLAKES.md` before a re-run; re-run a red leg alone before
  reading it; `kernel8-test` exit 4 is a harness flake.
- **Specs and scorers:** a spec is look-around free (`foreman` preflight refuses the dialect and
  prints no verdict table); `COUNT n` means hits >= n, so adding witnesses never reds a spec and a
  rename batch is the change that can; the scored set is what the harness invokes (`grep -n --
  '--spec' unaos/arroyo`), not what a glob finds; `mbench.py` installs `DEFAULT_FORBIDS` (`-> FAIL`,
  `FAIL ::`, `PANIC`) into every spec, so a passing path never emits them; a gate that protects rules
  that never fire on a real wire is theatre; a rename batch must keep witness tags and move path
  literals, and the new path is a design question.
- **A scorer keys on a token UNIQUE to the verdict it scores, never on a fragment another emitter
  can reach** (orin 2026-09-13, WIREHYG/A83, off SO47). `-> NO REPLY ::` was ARP's failure; ARP's
  wording changed and the fragment did not disappear, it CHANGED VERBS — `ping` still emits those
  exact bytes, composing `" -> {} ::"` against `"NO REPLY"` (`net_phy.rs:1360`, `:1365`). Nothing
  about that looks wrong: the count on the wire is unchanged and the string is still reachable, so
  a scorer built to catch a failing ARP goes quietly green on exactly that failure, while an
  ARTIFACT scorer on the same fragment reads 0 (a runtime composition is never in `.rodata`) and
  reds a healthy build. **A string that CHANGES MEANING is more dangerous than one that
  disappears**, and the wire token and the artifact token are different objects that must be named
  separately. Enforcer: `docs/dev/evidence/orin28/scorer-token-uniqueness.sh` —
  `--verb <verb> '<token>'` maps a token to every kernel print site that can emit it, composition
  through a `{}` hole included, and exits 1 when the emitter set names a different verb, more than
  one verb, or none; `--selftest` carries its three controls and its go-red is
  `--verb arp '-> NO REPLY ::'`.
- **Cite the declaration site, not the symbol** (rmbp 16 2026-09-08): a check leg is not the image
  verb, a library crate is not the kernel module, the legible instrument is not the sound one.
- **Legibility outcompetes soundness** (pi 8 and rmbp 15, orin 20,
  2026-09-07; recorded as the pair both seats asked for, each having
  nominated the other's half). The vacuous check printed a readable word,
  `fits=yes`; the sound check was bit 3 of a hex mask, `w=0x1ff`. Nobody
  quotes a hex mask; everybody quoted `fits=yes` — in the baton's headline
  finding, the bulletin, and three seats' messages all day. rmbp's half says
  why it survives scrutiny: the legible instrument is not broken — it is
  right and irrelevant, and nothing malfunctions. pi 8's half says why it
  gets cited: legibility drove citation, not soundness. Together: a working
  instrument, answering an unasked question, in the more readable format.
  Three artifacts that day presented as measurements and were not — `fits=`,
  a symbol name, a timestamp — each quoted because it presented well. This
  is not scope, time or observability; it is the summary beating the source,
  one layer down. Before quoting a field, ask what it compares; and when the
  legible field is the vacuous one, make it sound rather than rename it
  honest (rmbp 15's ruling on `fits=`: renaming documents the gap precisely
  and leaves it open on the artifact that boots).
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **Derive from a different end and compare** (pi 8, rmbp 15 and orin 20,
  2026-09-07). In one day three seats propagated a unit error (1 MiB), a
  phantom symbol (`layout_volid`) and a timezone-broken absence claim, all
  by relay. The `fits=` vacuity was found by pi 8 forward from
  `libs/fs/unafs/src/adapter.rs`, rmbp backward from `sdmmc_tegra.rs`'s
  sizing guard, and orin from the caller graph of `fs/unafs.rs`'s `mount_on`
  — none relaying another, same result — which is the strongest evidence
  shape this fleet has produced. What makes it adoptable is the cost: the
  second derivation only has to be INDEPENDENT, not thorough, and
  independence is a test you run by trying to write why the two are
  independent — if that sentence cannot be written, it is one derivation
  relayed. It is also what caught Correction-01 §C3 the next day (C15KNOBS
  from `esp_jetson()`, the seat from the check-leg list).
  (nominated orin 21/22, rescued 2026-09-22 — Peter's word pending)
- **A defect that reappears each layer down belongs at the bottom layer;** ship the layer's fix
  anyway and carry the design as its own arc. An unstated invariant shared by two objects is this
  codebase's defect shape: check it in code. Identity comes from the enumerator, never from bytes
  (rmbp 17 2026-09-08: dedupe only the alias the registry itself creates).
- **The wire may not lose lines** (SERWIT-1 fixture, 2026-07-29). A wrapped bootloader record is
  not a truncated one: read loader windows through `~/unaos-bench/tools/unwrap80.sh`. Default-quiet
  boot: confirmed test families live behind knobs; gate, never delete.
- **A probe rung that fails is "failed under <conditions>", never "ruled out"** (R19); code and knob
  kept; every ladder rung names the earlier rungs it needs open.
- **QEMU-green is not correct.** Hardware verification is attended, at arc boundaries; rounds close
  on metal, not merges.

- **A default-quiet knob has two polarities and the gate must compile the one
  that SHIPS** (orin 20, 2026-09-07). `witness` is armed for exactly the four
  battery commands (`unaos/arroyo:44`) and left OFF for every boot/media
  command, so `esp-jetson`, `esp-arm`, `esp-x86`, `kernel8` and `vm-image` all
  build witness-FREE — and until this arc all 47 board legs of
  `KERNEL_CFG_MATRIX` carried it ON. Nothing anywhere compiled a BOARD feature
  set (`tegra`, `pi`, `baremetal`, `tegra_el0`, `bsptick`, `bsprun`) with the
  knob OFF, which is every configuration that reaches a card. It is not enough
  that *some* leg is witness-free: five derived `x86-mix-N` legs and both
  default legs in `check_both` already were, but they are x86 or carry no board
  feature, and the arm-only board features are dropped from
  `x86_cfg_universe` by construction — so the coverage read as present and was
  absent where it mattered. **The generalisation: for a knob whose OFF state is
  the shipped state, coverage of the ON state is coverage of a build nobody
  boots.** Read the polarity, not the leg count — `./arroyo check` now prints
  the census (ON/OFF split by arch, plus the witness-free legs by name) so a
  future gap is a line in the log instead of a near-miss. This is the sibling of
  the **Full-knob gate** rule above, running the other way: that one says an
  ARMED knob needs the gate run armed; this one says a DEFAULT-OFF knob needs a
  leg that compiles it off *with the board*. Both were paid for the same way —
  orin 19's BATTERY1S1 would have shipped a link with eight undefined symbols
  on `UNAOS_TEGRA_EL0=1 ./arroyo esp-jetson`, and a reader in review caught it,
  not an instrument.
- **QEMU verbs exit at COMPLETION + GRACE, not at a wall; the DONE gate keeps
  the wall** (Peter, 2026-09-08; orin 22). Every QEMU verb in `unaos/arroyo`
  used to sit out a blind `sleep`, and no verb was special about it — measured
  on this box, three `kernel8-test 300` runs were over at +11.0 / +45.3 / +13.7 s
  and then idled 85–96% of the QEMU span (orin 21 buildperf §2). All of them now
  run through `qemu_wait_or_complete`, which stops when the verb's OWN checker
  says the run finished — mbench's shipped `Matcher.complete()` predicate over
  the spec that verb already replays, never an invented marker — then holds
  `UNAOS_QEMU_GRACE` (default 20 s, the measured load spread) with every FORBID
  still live, and never exceeds the verb's `secs` in either mode. **A verb with
  no declared completion source pays the full wall, and every non-completing
  outcome pays it too** — `nosignal`, a cap reached, a broken waiter. A gate that
  cannot say when a run finished must never shorten it; that branch shipping
  wrong for one afternoon is what this clause is made of.
  **`UNAOS_QEMU_FULL=1` restores the whole wall and is the form an arc's DONE
  gate runs.**
- **A fast capture is sound for pass/fail and is a FLOOR for anything monotonic**
  (same ruling). Completion means every REQUIRE and COUNT has already landed, so
  a fast run cannot be short of a witness and cannot shorten a failing run at all.
  What it does drop is TIME: an accumulator's high-water value (`[u7stk] hw=` and
  its kind) read from a fast capture is a lower bound, not a final value, and a
  periodic instrument's soak shrinks with it (`[pstrip] rollup` fires once per
  10 s — 28 windows on a 300 s wall, 2–3 after a graced exit). Measure
  accumulators and soaks under `UNAOS_QEMU_FULL=1` only. **The pair that makes
  this concrete: a fault emitted INSIDE the grace reds both modes; a fault
  emitted BEYOND it reds only the full wall.** That second case is hidden by
  design and is the whole price of fast mode.
- **A harness never writes into its own evidence; it writes BESIDE it** (Peter's
  amendment, 2026-09-08; orin 22). The run stamp naming a capture's mode does not
  go into the serial log — that log is the thing mbench and `scan_serial_faults`
  then judge, and a harness line in it could match a FORBID (reddening healthy
  runs) or a REQUIRE/COMPLETE (satisfying a witness the guest never printed). The
  first shape of this arc did append a trailer and proposed a gate to keep it
  inert; the gate was the tell. `arroyo` writes `<logfile>.run` instead, the log
  stays pure guest bytes, and no spec author ever has to think about it.
- **A capture's mode is read THREE-VALUED: fast, full, or unknown** (same
  amendment). `unknown` covers absent, unreadable, malformed **and stale**, it
  must be sayable in a verdict line (`[mode unknown: …]`), and **every consumer
  treats unknown as NOT-FULL** and refuses to certify a tail clean or read a final
  accumulator off that capture. A reader that infers "not fast, therefore full"
  has collapsed the third value in the unsafe direction. Staleness is detected,
  not assumed away: the sidecar carries the log's byte length and sha256,
  recorded **after QEMU exited and was `wait`ed, immediately before the replay** —
  written at the exit decision instead, it would mismatch on every run (late
  flush, teardown) and a check that fires every time gets deleted within the week.
- **The image build line is ONE file and every fold builds under it** (FOLDBUILD, rmbp-ledger B517; image 21 did not
  compile though every fold leg was green — the image's knob set was no leg's): `unaos/scripts/image-line.env` holds the
  line, a STATE cites it as `image-line.env @<sha>` and never restates it, `./arroyo gates` row `image-line` checks it
  against arroyo's knob map and the builder's, and `./arroyo foldleg` (the x86 kernel + loader built under it) is a fold
  leg beside the compile legs.
- **Every fold boots the image line twice** (TWOBOOT, rmbp-ledger B526; flight 29's two defects were a second boot and
  a post-desktop wedge, out of reach of a compile and of one userless `./arroyo test`): `./arroyo twoboot` — boot 1 on a
  fresh volume types the first user and must reach `[desktop] built` and the services, boot 2 of the same image on the
  same volume must reach the login screen — is a fold leg beside `foldleg`, and its FAIL is the fold's FAIL.

## 6. Bench, media, serial

- **Flash staging:** never a `target/` path. Stage to
  `~/unaos-bench/flash/<platform>/<artifact>-<UTC>-<git7>/` with a MANIFEST line (sha256,
  branch@commit, session, exact knob line), re-hashed after the copy; staged media is never
  overwritten and only Peter deletes it. Staged is not flashed; **"ready" needs a command that
  proves it in the same turn, otherwise the word is "staged"** (Peter 2026-08-22).
- **The card writer is `~/unaos-bench/tools/media-writer.sh`** (R33; selftest and dry run built in).
  A card line is dry-run by the seat before it is typed to Peter, and he gets exactly one line.
- **Verify what booted, not what you wrote** (orin 11 2026-09-01): a sha-verified card proves the
  write; the loader's `max_vaddr` and boot-volume serial, matched against the staged artifact, prove
  what loaded. Score every boot by that first; a mismatch means the experiment did not run. Record
  `max_vaddr` per image at staging; derive provenance at build time, never by hand.
- **Bench process is standing:** `BENCH-PROCESS.md` at pickup; `bench-state.sh` before every flash
  claim; `PORTS.md` is the wire ledger and changes in the same action as a claim or release; the card
  waker is armed at pickup and never writes to whatever appears without an identity guard.
- **Serial:** exactly one reader per port, held by `~/unaos-bench/tools/line-butler.py`; on any boot
  signal verify the holder that turn with `flatpak-spawn --host lsof -t <dev>` (in-sandbox `lsof`
  says free while held; `pgrep -f` matches its own shell); kill by PID, never `pkill -f`; a log's
  mtime is a file open, not board bytes: claim a board's wire only from board-attributed content
  after a mark; map port to machine by content, never by label; `/dev/ttyACM0` is one probe moved by
  hand. Wakers: exact patterns anchored past marks, no brackets in awk patterns, two-stage, arm on
  `A_PAT=.`, kill by PID.
- **`kernel8-test`:** 150 s minimum window, longer under load; QEMU `if=sd` writes back into the
  image, so never flash an image that booted in QEMU; rebuild last. `test-arm` clobbers tegra media
  and x86 `test*` clobbers USBDEBUG media: rebuild the flight image last.
- **Operator-blocking regression: restage first, diagnose after** (Peter 2026-08-19). A new knob
  combination on a sitting card is itself a change to verify. Diagnosis cards run the real desktop.
- **Cold-boot signal is machine off** (Peter 2026-08-25): a flight that needs a cold boot next ends
  in `SYSTEM_OFF`.
- **Playbooks and briefs:** one playbook per bench, sent with `SendUserFile` every boot; sitting
  briefs give campaign shape and why, media path and sha, hardware, expected observations; both
  outcome branches pre-staged. **State what you need, never how to do it** (Peter 2026-08-18).
- **The operator owns the sitting.** Within a metal sitting the loop is the approval; Peter ends
  sittings and rounds; the rig stays armed between tests. **Check, don't ask:** one-second state
  (`ls`, `lsof`, mtimes) is checked, not asked. **Decide, don't ask** (Peter 2026-08-22): if you can
  find the answer or make it and be accountable, it is yours.
- **Glass rulings, verbatim in RULINGS.md, applied as:** a gap or offset complaint is fixed in place,
  never by relocation; the desktop is a Mac clone and any placement contradicting the Mac layout is
  wrong by default; a fixture move to another edge is a one-line question before code (R25 as
  heard by orin 17). Menus
  live in the menu bar, never inside a window (R21). **The console and the shell are apps with pinned taskbar tiles; closing is a quit and
  the tile launches a fresh instance — no furniture route or re-mint (R49, 2026-09-12).** Esc dismisses menus only; the Tab focus cycle is
  retired (R24 as heard by orin 17, 2026-09-06). Shell verbs use standard names and are not pinned to a platform (R26). A window's
  title is the app's name; numbering is for untitled documents only (R36). Crispy is a theme, never a
  lock-in; two GUI modes only (self-drawn, or real host widgets). The bench loop is a scaffold and
  serial is a dev hack; self-hosting is the goal; it is UnaOS, not OrinOS (Peter 2026-08-25).

- **NO SHORTCUTS. Build the real thing, the way the OS is meant to work.** Not one kind of
  shortcut named and the next one taken: none. If the real way is long, it is done in order; it is
  never swapped for a stand-in, a borrowed part of another system, or a special case (Peter
  2026-12-31: "DID I SAY TAKE A ... SHORTCUT"; "YOU CANNOT JUST SIMPLY NOT TAKE ... SHORTCUTS").
  First case: self-hosting through `linuxabi` running a Linux-built compiler. Bench seat entry on
  `exec-benchlog`, for Peter to take or change.
- **UnaOS is to be a target of Rust; code meant for another project follows THAT project's
  standards** (layout, naming, style, tests, licence headers, how a platform is added), as if it
  were to be offered tomorrow. Their source is ported, not replaced; every line of theirs we
  change is listed with its reason (Peter 2026-12-31: "the goal should be unaos is part of rust
  not unaos makes its own rust"; "maybe they will take our code someday maybe not but we plan
  they will so must follow their standards"). Bench seat entry on `exec-benchlog`.
- **RESTORED BY THE rmbp 18 FOLD (2026-09-10).** The two rules below were on `hw-rmbp`'s LAWS.md and are
  absent from the 2026-09-09 consolidation — dropped by accident, not retired. Both name an enforcer, which is
  why they are restored rather than reported: the first is enforced every run by the SERWIT-1 fixture, the
  second by holding the image-identity witness under 80 columns. Verified absent from the consolidated file
  before restoring: a grep for each rule's distinctive wire token returned 0 on the consolidated file. That
  check is deliberately not quoted here — a verification note that contains its own search terms answers a later
  grep from the note instead of from the rule, which is a false positive by construction.
- **The wire may not lose lines** (2026-07-29). Serial output is the evidence
  every gate is counted from, so the transport is held to a stricter standard
  than what it reports on: a line that cannot be written is DEFERRED, and a
  line that is genuinely lost is COUNTED and announced on the wire
  (`[serial] dropped N lines`). Silent loss is forbidden — a missing `PASS`
  must never be indistinguishable from a fixture that never ran, and a
  regression's `FAIL` must never be able to evaporate. Enforced every run by
  the SERWIT-1 fixture; see
  [`docs/dev/OS/02_KERNEL_CORE/serial_transport.md`](OS/02_KERNEL_CORE/serial_transport.md).
- **A wrapped record is not a truncated one** (2026-08-31). The UEFI console
  the bootloader logs to is sometimes 80 columns wide — the loader never calls
  `SetMode`, so the width is inherited firmware state — and at 80 columns the
  firmware hard-wraps every write with a real CRLF. No bytes are lost, but a
  line-oriented read loses the tail, so `awk '/pattern/'` reports a witness
  that is present as a witness that was cut off. Orin 11 spent a session on
  an identity line that appeared to end at the word `max_vaddr` while the
  value was on the wire throughout. Read bootloader-window captures through
  `~/unaos-bench/tools/unwrap80.sh` (bench-side, outside the repo)
  — it is a no-op on a wide-console capture, so there is no cost to always
  using it. The image-identity witness itself is held under 80 columns so it
  never needs the tool; see
  [`docs/dev/OS/01_BOOT_HAL/bootloader_spec.md`](OS/01_BOOT_HAL/bootloader_spec.md) §4.

## 7. Coordination between seats — RETIRED 2026-09-12

- There is one session at a time (Peter: "there will only be the one session"). Peers, ccd messages, relays,
  seat-to-seat grants and acks do not exist. The section that stood here is in git history. What a session
  must tell the next one goes into the queues (§3 Queues). Executors report by final message only.

## 8. Communication with Peter

- **MEASURED TWICE, CUT ONCE; THE RESCUE BATTERY (Peter, 2026-10-19: "this rescue battery needs to be a check on soundness not a crutch" / "it is to rescue us from unseen accidents (which should not happen because nothing should be shit thrown on the wall. it should be 'measured twice and cut once.')").** The seat's folds are right by construction: every hunk read, braces and tokens counted, tab indexes, key lists and sheet ids reconciled by hand, the owed seat-side lines applied, before the commit. The RESCUE BATTERY (the x86 line, the Orin and Pi lines, the host crates, `./arroyo gates`, `kernel8`) runs ONCE, at the end of the day, on Peter's machine, never on the cloud; it is named for what it is — a rescue from an unseen accident — and a red there is a fold that was not measured. No battery per fold, no battery as a crutch.
- **THE SECOND MEASURE (R131, 2026-10-19).** Peter: "ANYONE AND EVERYONE WHO HEARS ABOUT UNAOS WILL IMMEDIATELY NOT TRUST IT AND WONDER IF IT IS TOTAL SPAGHETTI CODE UNDERNEATH. MEASURE TWICE AND CUT ONCE, THE MEASURING BEING THE ARCHITECTURAL/CODING CORRECTNESS FOR THE PROBLEM AT HAND" and "how do we get a second measure on an agent's coding plan that sticks". The rule: before the first edit the executor writes its DESIGN (the CODEX handler and seam, the existing mechanism it extends by name, what it will not duplicate, the data that moves and its lock, the shape of each change) and a SECOND agent, the measurer, judges it against the sheet and the code and answers `MEASURE: PASS` or `MEASURE: FAIL — <the one thing wrong>`; the executor cuts only after a PASS and carries the line in its commit body; the fold REFUSES a commit without it. The gate is at the FRONT DOOR, in the seat's hands (Peter: "having the gate on the back side is like a person having their gate inside their house"): the seat measures the arc, has a designer write the design, has the measurer pass it, and only then launches the executor with the passed design as its brief; the fold's refusal of an unmeasured commit is the lock on the back door, never the gate. It sticks because it is a gate, not a habit. The same measure applies to the seat's own positions put to Peter.
- **THE ONE CHECK, before every reply to Peter** (Peter 2026-10-19: "would Enzo Ferrari approve of this high
  performance thing? all it is, is win" / "you are often incorrectly assertive. not hallucinating. incorrect. there is
  a massive difference"): would the man who built the machine (Enzo Ferrari, not the driver) approve this reply, and is every assertion in it
  something a command run THIS TURN proved? If either is no, the reply is not sent: the command is run, or the
  assertion is removed. The failure is never "hallucination" (the fact was available); it is asserting what was not
  checked — a push said absent without `git log HEAD..origin/<branch>`, an executor said running without `ps`, a
  decision passed to Peter without reading the note that already answered it. One check, every reply.
- **Peter is asked two things only: to run the metal, and what the glass looks like.** (Peter 2026-10-19: "more and more
  all i should be here for is to run the metal tests"; the same day, on an executor's `RULE ON IT` note about the FPU
  for ring 3 that the seat relayed to him: "there was no question".) Every engineering decision — a mechanism, a
  target, a context switch, a crate, an ABI field, which of two designs — is the SEAT's, made on the blueprint and
  the ledgers and written into the commit; an executor's `RULE ON IT`, `needs Peter`, or `open question` is a note
  TO THE SEAT and the seat answers it in the next arc. Peter's rulings (RULINGS.md) are about how the OS looks and
  behaves for a person, and what to build next; never about how. A question to Peter that he could answer only by
  reading code is the seat's own failure, and the seat answers it itself.
- **Report outcomes, not process** (orin 23 close). **"What is your status" means the full arc
  report on the first ask** (Peter 2026-09-09): tree state, what flew, what is fixed and gated, what
  is half done per branch, what is not started, peers, pushes owed. Never the last five minutes,
  never ending in a question.
- **No dramatic prose** (Peter 2026-08-13): no coined phrases, no metaphors, no em-dash chains; facts,
  shas, gate results. Mid-sitting replies are one line in bench terms. No handholding, no reassurance.
- **Report the focus you were given** (one session); a conflict or blocker he must rule on is stated as
  the decision needed.
- **Decisions lead,** as `DECISION NEEDED` with numbered one-line options, and only for destructive,
  first-of-kind, strategy-pivot or genuinely balanced forks; otherwise decide, do it, state it. Never
  ask a question you can answer; a decision being important does not make it his; a question he has
  answered before does not become new by changing subsystem.
- **Never offer to close, never wait for an expected answer, never offer to discard** (R20). A
  one-word reply answers the question on the table and is not a green light to spawn.
- **Files are clickable links, deliverables go to the sidebar** with `SendUserFile` (render) the
  moment they are created or meaningfully changed (Peter 2026-08-22, 2026-08-25).
- **Quote him, never paraphrase him:** his words go in RULINGS.md verbatim with the seat's reading in
  a separate marked clause; when a row and his sentence disagree, the sentence wins.

## 9. Standing facts (reference, not rules)

- **Paths:** memory `~/.claude/projects/-home-pmes-src-github-com-pmes-UnaOS/memory/` (track
  resumes, hazards, derail receipts; loaded by no session, read on purpose). The harness's
  auto-load dir for the orin, pi AND rmbp seats is `…/-home-pmes-src-github-com-pmes-UnaOS-hw-pi4/memory/`
  (the main checkout owns `.git`; no `-orin` or `-rmbp` memory dir exists) and it now holds only a
  pointer; Peter turned the app's memory keeping off on 2026-09-09, but whether a given session
  still auto-loads it is observable only from inside that session (pi 10 saw it loaded the same
  hour), so never claim it for another seat; plans
  `~/.claude/plans/unaos/`; bench `~/unaos-bench/` (tools/, flash/, scratch/, capture/). Claude runs
  in a toolbox; host tools via `flatpak-spawn --host bash -c '…'` with `PATH=$HOME/.cargo/bin:$PATH`.
- **Full push line:** `git push origin main hw-jetson hw-pi4 hw-rmbp net-sock1`. A local branch is
  unbacked iff its tip is neither an ancestor of `origin/main` nor contained in any origin ref.
- **Serial:** `/dev/ttyACM0`, re-enumerates on every move; an idle port drips NULs. Pi-share NAT
  leases 10.42.0.x.
- **Pi 4:** kernel runs at EL1; QEMU raspi4b has no V3D and no Group-1 interrupts, panel 640x480
  versus bench 1920x1200 (`UNAOS_FBW=1920 UNAOS_FBH=1200`); desktop build line of record 2026-08-18:
  `UNAOS_WITNESS=1 UNAOS_PIUSB=1 UNAOS_GENET=1 UNAOS_SMP7=1 UNAOS_NETTEST=1 UNAOS_V3D=1 UNAOS_VUGPAR=1
  UNAOS_WEDGE2=1 UNAOS_PIDESK=1 UNAOS_PIRAST=1 UNAOS_QUARRY=1 ./arroyo kernel8`; boot series `v3d boot
  N` and `dsktp boot N`, media `<series>-boot<N>-<git7>.img`; unafs v3 volume capped at 2 GiB (the Pi's; the x86 card's v7 image is sized content + 25 % + 512 MiB, floor 4 GiB, ROOTDISK2 B401 — `UNAOS_X86_UNAFS_MB` raises it, never lowers);
  `[vugfps]` divisor is arch-conditional; click grammar: click = select + ack, SPACE = stop/start,
  focus never stops anything; `vug.rs` is deleted (pi 5 2026-08-28).
- **Orin:** fifteen-knob flight line is in each staged image's MANIFEST `# KNOBS:` line; the Pi
  floor is quoted per tree, never across trees; the slot card may hold a stale image and the firmware
  chooses the medium.
- **Handler manifest** (`docs/CODEX.md`): Aether=Web, Amber Bytes=Disks, Aulë=Forge, Comscan=Signals,
  Facet=Images, Geode=Archives, Helm=Control interlock, Holocron=Secrets, Matrix=Files, Mica=Data,
  Midden=Shell, Obsidian=Binary, Principia=System policy (every settings and preference decision
  routes there, never to Peter in-session), Junct=Colab, Stria=A/V, Tabula=Text, Vairë=Repos,
  Vein=AI, Vug=3D/CAD, Xenolith=VMs. "Palantír" is vetoed in every spelling.
- **Hardware quirks** live in the memory dir's `unaos-hazards.md`, one line each.
