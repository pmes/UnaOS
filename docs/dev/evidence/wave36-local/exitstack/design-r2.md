# EXITSTACK (SR10239) round 2 — design note for the review conditions

Base of this round: exec-exitstack 7c8ccdd50 (code 325f6f403 + 280040b57 on eafed61c1). Review:
/home/pmes/src/github.com/pmes/exec/scratch/exitstack-review.md (PASS WITH CONDITIONS). Every line number below was
read at 7c8ccdd50. Round 1's design (design.md, sections 0-5) stays the record of what the arc did; this note changes
only what the seat's four decisions name.

## ALIGN

(a) CODEX handler and what it is FOR. None. This arc lives in Ring 0's Wolfpack zones (CODEX §6): Zone 3 "The Scream"
(the IDT: the ring-3 #DB kill), Zone 4 "The Pulse" (the scheduler: `sched::exit`, the reaper, task stacks) and the
kernel compositor (`video/wm.rs`, seam `wm`). No handler capability is built or changed. The window-prefs write
(`video/winmemory.rs`) is Principia's store reached as a bus client (BP-ring3-5); only WHEN the kernel kicks its
flusher moves, never what it writes.

(b) BP-shape-2 / BP-handlers-4 / R104: the capability here is "a program's end never costs a core or the desktop"
(BP-cores-17) and "a window close repaints" — kernel-only behaviour by nature: task teardown, the IST, the kernel's
compositor and its service lanes exist only on UnaOS metal; no host face has a kernel stack or a teardown, so there is
no second face and no `no_std` core to share. Nothing lands under `unaos/libs/`. Every edited line is kernel
(`unaos/crates/kernel/src/**`) or a spec (`unaos/scripts/specs/**`) or docs. R104 (keep the other platforms' code,
insert the UnaOS-native code) is untouched: no host or GTK code is edited.

(c) Blueprint rows kept, each checked against this round's diff:
- BP-cores-17 (a ring-3 fault costs the program; `terminate` runs on the dying task's OWN kernel stack). KEPT and
  made true for #DB: the #DB kill moves onto the task slab before `terminate` (round 1); this round's U2-0b scores it on
  a windowed task.
- BP-ring3-15 (one end path, `terminate` -> `user_space_release`, `[task] terminate ... windows=`). KEPT: the fixture
  ends through it; the verdict reads the window row going free.
- BP-cores-9 (the service core is a one-pass compositor holder; a masked composite on it declines). KEPT: every taker
  below runs unmasked and calls `composite()` once; `close_pass_run` refuses to run masked (it leaves the cell owed).
- BP-cores-16 (the pump never holds COMP_GATE across a long step; a composite inside the bracket declines). KEPT: the
  pump takers sit OUTSIDE every bracket (pump top; before `pump_gate_off(P_PRTSCR)`), and `close_pass_run` refuses
  while the pump-gate word names the calling task (read-only check, no decline counted), so it never swaps the cell
  into a pass that would decline.
- BP-cores-7 (only `composite()` takes COMP_GATE). KEPT: takers call `composite()`.
- BP-cores-3 (render and service cores distinct or the split declines). KEPT, read: it decides which machines have a
  pump (main.rs:1511-1527); the inline taker covers the declined case.
- BP-video-11 (the device-service pass is the idle tick source). KEPT: unchanged; the pump-top taker is one relaxed
  load per pass when nothing is owed.
- BP-ring3-9 (window ABI 29-33). KEPT: the fixture calls SYS_WIN_CREATE(29) and SYS_WIN_PRESENT(30); una-abi is not
  edited.

(d) LAWS sections that govern this round: §3 (commit only on the executor branch; never stash; no /tmp), §4 (executor:
`./arroyo check` + QEMU runs; go-red by mutation), §5 "A check that cannot fire is an absent one" (the U2-0b go-red),
§5 "A FIXTURE MUST LIVE ON AN ENTRY POINT THE GATE'S OWN BOOT EXECUTES" (the verdict is read in the capture), §5
"A TRUNCATED RUN IS NEVER A PASS" (sidecar `completion=complete` only), §5 "An instrument's presence is proven in the
artifact" (`LC_ALL=C grep -a -o -F` on kernel.elf), §5 "Byte identity is measured / fold line-neutral or append at the
tail" (LAWS.md:512-516), §5 "Require a PROPERTY" (the verdict requires the teardown's room, not a counter), §5 logs by
awk, §8 the second measure (this note is measured before any edit). The coordinator's memory rule: CARGO_BUILD_JOBS=4,
one cargo and one QEMU of mine at a time, no whole check beside another build of mine, wait while `free -g` shows under
4 GB available.

## 1. Seat decision 1 — the repaint's takers and its real bound

### What is wrong at 7c8ccdd50
`close_pass_run` has one caller, `pace_service` (wm.rs:1944), called from `desktop_uefi::desktop_app_service` in the
pump's P_DESKAPP step (main.rs:5999): behind P_STORE, P_PRTSCR (a screenshot) and P_SELFHOST in the same pass, and
P_DESKAPP is parkable. No pump exists on a machine that declines the split (fewer than two distinct online APs,
`framebuffer_addr == 0`, or `rast`: main.rs:1511-1527), so there the owed pass and a masked close's queued prefs write
had no taker.

### The change
`close_pass_run` becomes `pub` (wm.rs tail), with a no-op stub for builds without `all(x86_64, wc)` so every call site
compiles unconditionally. It gains three refusals, each returning BEFORE the swap so the cell stays owed for the next
taker: IF masked (`crate::arch::irqs_masked()`); the pump-gate word naming the calling task (new private read-only
`pump_lane_off()` beside it: `PUMP_GATE_OFF` != 0 and `current_id() == Some(w >> 8)`; no counter moves); and COMP_GATE
held (`COMP_GATE.load(Acquire)`). The third one is the declined-take term: a holder that took the gate BEFORE the close
may be painting a table read before the close, and a service-core holder is one-pass (wm.rs:5026-5028), so swapping
the cell into a declined pass could leave the repaint waiting on COMP_PENDING's next servicer. Leaving the cell owed
instead hands it to the next taker. A holder that takes the gate between this load and `composite()`'s CAS started
after the close (the close's row free, drain, re-tile and queued damage are in the table before the cell is owed), so
its pass covers the close and our declined pass costs nothing. Otherwise as now: one relaxed load when nothing is
owed; swap before `composite()`; then `winmemory::kick_queued()`.

Takers (each a same-line fold, code before any comment, no line added):
- T1 pump top: main.rs:5885, after `lag::pump_top();` — before every step of the pass (storage, screenshot, selfhost,
  desktop-app). Outside any pump-gate bracket (the previous pass ended with `pump_gate_on()` at main.rs:6056).
- T2 pump, before the screenshot: main.rs:5965, immediately before `pump_gate_off(P_PRTSCR)` — outside the bracket, so
  `composite()` runs; a close owed during P_STORE is taken before the capture step posts or runs.
- T3 render lane, every pass: main.rs:6979, before `pal.render();`. The render lane wakes on every GUI event and on the
  input task's heartbeat (`input_service`, X86_GUI_PULSE_MS = 250, main.rs:6200-6210: its own task, "input", spawned
  beside the pump at main.rs:1569 on x86, not the pump). No `continue` between the lane's `recv` and main.rs:6979.
- T4 the screenshot itself: prtscr.rs:526, first statement of `service_owed` (the capture worker `prtscr-capture`, the
  inline fallback and the two fixtures enter it, none holding a lock there). On the worker (unmasked, not the pump) it
  takes a close owed before the capture opens. A close taken between slices of a capture already open repaints
  mid-capture (a capture reads panel rows across slices, prtscr.rs:2744), as any other composite during a sliced
  capture does. On the pump's inline fallback it runs inside the P_PRTSCR bracket, where the `pump_lane_off` refusal
  leaves the cell to T2/T1 (no declined pass, no swap lost).
- T5 the inline loop (no pump): main.rs:1714, before `prtscr::service();` — every iteration of the BSP loop, which
  `hlt()`s at most until core 0's periodic 1 kHz tick (tickless applies only on the scheduler's idle path, sched.rs:6567;
  the inline loop calls `hlt()` itself at main.rs:2030 on core 0, whose 1 kHz tick is put back on dispatch,
  sched.rs:6337). No fold at main.rs:1224: that loop is `cfg(all(usbdebug, not(all(x86_64, wc))))` (main.rs:1145), where the
  taker would be the no-op stub.
- `pace_service` (wm.rs:1944) is restored to its base text: the P_DESKAPP call is dropped, T1 replaces it.

### The real bound (replaces "within ~1 ms" in the wm.rs comment and the LEDGER)
A masked close's repaint and its prefs-flusher kick happen at the FIRST of: the pump's next pass top (T1: one tick of
nap after the current pass; a long step in the current pass delays it, a parked step does not, a parked step is
skipped); the render lane's next pass (T3: the next GUI event, else the input task's 250 ms heartbeat, plus the length
of a pass in progress); on a machine with no pump, the inline loop's next iteration (T5: at most one 1 kHz tick of
`hlt` plus the iteration in progress). A taker that finds COMP_GATE held leaves the cell owed, so the bound then runs
from the first taker that finds the gate free, or ends at the pass of a holder that took the gate after the close. A refusing taker never calls `composite()`, so it
never steals the gate from a wedged holder; that stays with the render lane and the other composites. (Round 1's taker called `composite()` unchecked and so
could itself steal; this one no longer does: a small change, named.) A
Print Screen takes a close owed before its capture opens (T2, T4; T5 on the inline loop). No figure is claimed beyond
these terms; the runs report what they read.

### Why this does not lose or double a pass
The cell is a coalescing bool cleared by swap BEFORE `composite()` (a close during the pass owes another), and every
refusal returns before the swap. `composite()` re-derives from the table and the queued damage, so two takers racing
yield at most one extra composite, which is what any other unmasked painter does. The masked-only deferral of round 1
(280040b57) is unchanged: unmasked closes still paint at once.

## 2. Seat decision 2 — U2-0b on a task that owns a window, scored on the lane

### Removed (restores base text; this also undoes round 1's mid-file insertions in syscall.rs and main.rs)
The windowless `u1b-tf-ring3` blob (syscall.rs:383-394), its extern (441), `UserDemo.tf_ring3` (10421-10422, 10503),
the spawn and `await_u2_0b_verdict` fold on main.rs:963, `U2_0B_KILLED` (2299-2300) and its 4-line arm in
`record_ring3_kill` (2348-2351), `await_u2_0b_verdict` (10907-10921). x86-fat.spec is restored to its base text
(round 1's REQUIRE at :18 and its comment at :234-235 removed): the fat lane is not run by this arc, so its spec gets
no pin this arc cannot score.

### Added (syscall.rs TAIL, plus same-line folds)
- A position-independent blob `unaos_user_dbwin` (global_asm at the file tail, the winx idiom): SYS_WIN_CREATE(29)
  128x128 (negative -> SYS_EXIT(1)); SYS_WIN_PRESENT(30) of it; SYS_SLEEP_MS(5) 300 (the launcher sees the window row
  before the kill); then `pushfq; or qword ptr [rsp], 0x100; popfq; nop` (TF set: #DB after the `nop`, delivered at
  CPL 3 on the #DB IST, DB_IST_INDEX 2); a `jmp` self-loop after it as the never-reached guard.
- `dbwin_launcher(demo_cpu)`, registered as `tests dbwin` by a same-line fold on syscall.rs:21532 right after
  `register("winx", …)`, code before the `// R77 M3` comment (under `tests-at-boot` a registration runs it at once, so
  it runs on the lane's boot right after WINX-1). Flow: build a private slot (the `winx_build` shape, its own copy
  `dbwin_build`), set `stackguard::exit_watch(tid)` from `spawn_user_in_space("u1b-dbwin", …)`'s returned tid, wait
  bounded (5 s) for `owned` = a WINDOWS row with `owner == slot && wm_id != WIN_NONE`, wait bounded (5 s) for the kill
  (`DBWIN_KILLED`, counted in `record_ring3_kill` by a same-line fold onto its `const PF: u8 = 14;` line), wait bounded
  (2 s) for `cleared` = no WINDOWS row for the slot, then read the teardown record and the IST mark and print:
  `:: U2-0b: a windowed ring-3 #DB kill tore its window down on the task slab -> PASS|FAIL (owned= killed= moved=
  cleared= teardown=slab|ist|other|none high=<B> of <B> ist_db=<B>|unarmed|saturated of 8192 cpu=<n>) ::`
- PASS iff `owned && killed == 1 && moved >= 1 && cleared && teardown == slab && high <= size*3/4 && ist_db <=
  8192/2`. `ist_db` is `stackguard::ist_high(cpu, 2)`: `Some(h)` from `high_mark`; `None` when the IST is not armed
  (printed `unarmed`) or when `high_mark` finds no paint left, the floor overwritten (printed `saturated`); both are
  FAIL (the lane arms every IST: `[stack] guards armed … ist=`). On cpu 0 the boot paint stops 2048 B under the IST top
  (stackguard.rs:354), so a kill on cpu 0 reads at least about 2048 there; the line prints `cpu=`. That is the PROPERTY
  "the teardown of a program that owned a window ran on its own slab with a quarter of it left, and the #DB IST stayed
  shallow", not a counter: on the pre-fix code (move off) the teardown runs on the IST (`teardown=ist`, `moved=0`, and
  the IST lifetime mark carries the teardown's depth), so the verdict is FAIL whether or not the IST overflowed. A build
  without `wc` (no compositor window can exist) prints `-> SKIP (no compositor on this build)` instead; on a `wc` build
  `owned=false` is FAIL.
- The task name `u1b-dbwin` is in the `u1b-` family that x86-fat.spec's ring-3-kill FORBID excludes.

### Measurement plumbing (stackguard.rs and interrupts.rs TAILS, folds on existing lines)
- `stackguard::exit_watch(tid)`, and a record `(kind, high, size)` for that tid written by `exit_room_end` (or by
  `exit_room_begin` when no probe runs: `teardown=other`). `exit_room_begin(tid)` takes the tid (the sched.rs:3730
  fold changes on its own line).
- `stackguard::ist_high(cpu, k) -> Option<(u64, u64)>` as defined above, with the reason for `None`.
- The kill CPU: `DB_KILL_CPU` stored by the #DB move function (interrupts.rs tail) before it decides to move.

### Scored on the lane run, and what the go-red can and cannot show
The evidence lane (UNAOS_WC + UNAOS_AETHER) replays x86-aether.spec (arroyo `x86_pick_capture_spec`). Add
`REQUIRE U2-0b: a windowed ring-3 #DB kill tore its window down on the task slab -> PASS` to x86-aether.spec (comment
lines naming SR10239). Said plainly in the evidence: the x86 lane never reaches its own replay while the capture
carries standing `-> FAIL` lines (arroyo's fault scan exits first), and a manual `mbench.py --replay … --spec
x86-aether.spec` of the base-class capture f4 is already red (`9/9 required witnesses, 97 forbidden hit(s)`: the same
standing FAIL lines counted by both default forbids, 70 by `-> FAIL` and 27 by `FAIL ::`). No gate of this lane is
green at base, so no gate's overall verdict can flip green to red. The go-red is therefore shown, and named in exactly
these words in the LEDGER and the hand-back, as A ROW FLIP INSIDE A GATE THAT IS ALREADY RED, for the seat to accept or
refuse: (i) the U2-0b REQUIRE row of the aether replay (`✅` and `10/10 required witnesses` on tip captures; `❌` and
`9/10` on the go-red capture); (ii) dropped: a one-pin scratch spec cannot give rc 0 on a tip capture, because mbench
always adds its default forbids (`parse_spec`, scripts/mbench.py:431-432) and every capture of this lane carries the
standing FAIL lines, so it is rc 1 on both; (iii) arroyo's fault list
gaining the U2-0b `-> FAIL` line. The go-red mutation: the #DB move disabled (`if false &&` in the tail move function),
one lane run, then restored. If the windowed teardown overflows the 8 KiB IST in that run (guard hit, `[stack] OVERFLOW
stack=ist-db…`, or a #DF halt), the capture may be truncated; a truncated capture is not evidence for the replay rows,
so it is reported as what it is (the fault line, the harm the move prevents) and the go-red is rerun once; if it
truncates again, the report says the go-red could only be read as that fault line.

## 3. Seat decision 3 — the probe filters before it paints; the #DB print after the switch

- `stack_of(rsp)` becomes `stack_kind(rsp)` returning `(lo, top, paint, kind)` for kind 0 (task slab), 1 (AP), 2 (BSP),
  3 (this CPU's IST slot, any of `IST_SLOTS`, by containment with the same 256 B margin) WITHOUT painting. A new
  `probe_on(rsp, lo, top, paint, kind)` paints. `probe_begin()` = `stack_kind` then `probe_on` (unchanged behaviour for
  any other caller). `exit_room_begin(tid)` calls `stack_kind` FIRST and paints only for kind 0 (the task slab) or kind
  3 (an IST: a teardown there is the case U2-0b and the detector must see); kinds 1/2 and unknown return `None`
  before any byte is written.
- Restore: `probe_end` already puts back the lifetime reading when it was read (kind != 0, or `witness`). For kind 0 in
  a non-witness build the paint left below the teardown's deepest point is the task slab's own `STACK_POISON` byte on a
  slab freed right after `exit` (no lifetime reader reads it afterwards); stated in the comment, unchanged.
- Detector, kept at least as strict: the kind-0 line stays `[stack] exit-room task= tid= high= of size site=exit
  (within a quarter of the guard)` at > 3/4; a kind-3 teardown prints `[stack] exit-room task= tid= high= of size
  site=exit stack=ist (a teardown off the task slab)` every time (it must never happen after the move).
- `[stack] ap-room` and every round-1 detector stay.
- interrupts.rs: the 30-line block at the top of `ring3_fault_kill` (465-494) becomes ONE fold on line 465's place
  (`if vec == VEC_DB { unsafe { db_kill_move(vec, err, rip, cr2) } }`, then the existing first comment line text kept
  after the code) and `db_kill_move` (file tail) does the containment test, stores `DB_KILL_CPU`, counts
  `DB_KILL_MOVED`, and switches RSP with the asm `call` passing the old RSP in r8. `ring3_fault_kill_on_slab(vec, err,
  rip, cr2, from)` (tail) prints `[stack] ring3-kill vec= off-slab rsp=<from> -> task slab top=<its own frame>` ON THE
  SLAB, then calls `ring3_fault_kill`. Nothing is printed on the IST.

## 4. Seat decision 4 — line-neutral insertions and the docs

### Line-neutral (LAWS.md:512-516)
Against eafed61c1, after this round, every changed line in a kernel `.rs` file is either a same-line fold of an
existing line or below the file's last base line: interrupts.rs (one fold at the block's place: the 30 inserted lines
and the 14 at 519-532 go to the tail), syscall.rs (the windowless fixture removed, so 383-394/441/2299-2351/10421-
10503/10907-10921 return to base; the new code at the tail; folds on `const PF` and the `register("winx"…)` line),
winmemory.rs (`closing` folded back onto its single base line `save(id, "close");`'s place:
`if let Some(f) = super::frame_of(id).filter(|_| id != WIN_NONE) { if save_frame(id, f, "close") { kick_queued(); } }`
with its comment after the code), main.rs (folds only; line 963 back to base), wm.rs (folds at 2691/2824, 1944
restored, tail), sched.rs (folds and tail), stackguard.rs (tail only; the round-1 block is already at the tail, and its
in-place rewrite stays below the last base line), prtscr.rs (one fold). Shown by `git diff -U0 eafed61c1` hunk headers:
every hunk is `-N,1 +N,1` (a fold) or starts past the base file's length.

### Docs
- LEDGER SR10239 (line 825) and index.txt: every "After:" number names its run (a2 = exit 6280, reap 6928; a3 = ring-3
  lifetime 16448, teardown 6272; and this round's tip runs by tag); a1 is named as "tree moved during its build" and
  dropped from "two fixed runs" (a2 alone carries the guard-absorber reading at 16 KiB); "MEASURE: four rounds" written
  as "round 1 FAIL, PASS on rounds 2, 3, 4; round 2 of the review conditions: <this note's result>", design.md:165's
  "second round" left as written (it IS the first PASS, round 2).
- design.md:85: "Safe: nothing lives below RSP" becomes "Nothing lives below RSP (…)": the reason stays, the bare word
  goes.
- "the close, focus and compositor lines match the base" replaced by the token-by-token reading of the new runs: what
  matches the base, and each FAIL that differs, named (DOCK strip FAIL in f3 is also in base apstack f2/f3).
- SCROLLVIEW `icons=FAIL(the blitted pane differs from a full paint)`: measured, not argued. At 7c8ccdd50's captures:
  tip-class a1, f4 = 2 of 9 complete (a1 a2 a3 f2 f3 f4 g1 p1 p2); base 0 of 6 complete (exitstack w1; apstack w1 w2 w3
  f2 f3). The leg compares two private buffers (`pane_walk`, video/quarry/live.rs:5365-5405: the stepped paint `a`
  against a fresh full paint `b`), never the glass, and the base fails its siblings `quarry=` with the same message
  (a1 also printed `[scrollview] quarry step=4 … differs`). This round adds three base runs (eafed61c1, same lane, same
  wall) and the round's tip runs, and files the counts as they fall: if base and tip rates cannot be told apart at
  these counts, the QUEUE line says that and names the counts; verdicts.txt moves it out of "fails on the base too"
  unless a base capture shows it.
- QUEUE: the two round-1 lines stay; a line for the SCROLLVIEW count as measured.

## 5. How this round is shown
- Takers present in the artifact: `LC_ALL=C grep -a -o -F` on kernel.elf for the U2-0b verdict text, `stack=ist (a
  teardown off the task slab`, `ring3-kill vec=`, and the new spec text in the spec file; T1-T5 are folds with no
  wire text of their own, shown by the diff and by the absence of any regression in the lane's close/focus/compositor
  tokens.
- Lane runs (UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1, `./arroyo test 900`, CARGO_BUILD_JOBS=4),
  one QEMU of mine at a time, `pgrep -a qemu`, `uptime` and `free -g` before each: at least three complete on the new
  tip, each with the U2-0b PASS line and its numbers, no `[stack] OVERFLOW` on a ring-3 task or the exit path, no
  `site=exit` line, and the manual aether replay's U2-0b REQUIRE row green; one go-red run (move disabled) whose U2-0b
  line is FAIL with `teardown=ist moved=0` and whose replay REQUIRE row is red; three base runs at eafed61c1 for the
  SCROLLVIEW count.
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` once on the committed clean tip (with UNAOS_MEDIA_VECTORS set to the
  scratch vectors), reds named against the base's.
- The bound, measured with a TEMPORARY witness (never committed; its diff kept in the evidence as witness-r2.diff):
  `close_pass_owe` stamps `ms()` into a static when it owes; each taker call site passes its number (T1..T5) and the
  take prints `[exstk2] close-pass taker=T<n> waited_ms=<now - stamp> kicked=<queued prefs write: 0|1>` for the
  first 64 takes. Two witness runs on the tip + witness: the lane as above (`-smp 6`: pump + render lane), and the same
  lane with `UNAOS_SMP=2` (builder/src/main.rs:2372; one AP, so the split declines and the inline loop runs: T5's
  machine class). Each is read only if `completion=complete`; if the smp=2 lane does not complete within its wall, that
  is reported as such and its lines are not evidence.
- What is NOT shown: real metal with fewer than three cores; only QEMU `-smp 2` stands in for it.


MEASURE: FAIL (round-2 measure 1, independent read-only Opus agent, foreground, 2026-12-03): x86-fat.spec changed with no fat-lane run;
go-red changed no gate's verdict; bound omitted the declined take; ist_high None undefined.
MEASURE: FAIL (round-2 measure 2): the one-pin scratch spec cannot give rc 0 (mbench default forbids).
MEASURE: PASS (round-2 measure 3, same agent resumed): defects closed; go-red named as a row flip inside an already-red
gate, put to the seat; note: name that this taker no longer steals (done above).
