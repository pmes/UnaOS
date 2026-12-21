# STOR1MV (SR10247) — the installdemo lane's stor1-mv / stor2-mv hang

Branch exec-stor1mv, base exec-keeper d63dae472. Commits: 8c3051fe4 (stor1-mv / stor2-mv placement + sleeping
GO poll), fd08fb354 (busx86 midden pair placement, the same defect one rung on). File touched:
unaos/crates/kernel/src/arch/x86_64/syscall.rs. Design and both measures (MEASURE: PASS twice, an independent
read-only Opus measurer): DESIGN.md beside this file.

Lane: `UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_INSTALLDEMO=1 UNAOS_QEMU_FULL=1 ./arroyo test <secs>`, from unaos/, one
QEMU at a time on this machine (no other QEMU at any start; load at each start in the capture files).

## What it was

Not the rename. In the failing FAIL line every rename leg answered correctly
(`mv1=0 old_open=-2 new_read=16 mv_eexist=-17 mv_open=0 mv_again=-2`, `u2_rc=0`); `w=0x3f/0x7f` is bits 0..5,
bit 6 is the CLEANUP (unlink STOR2.BIN, SIG 1, wait for the launcher's GO, unlink STOR3.BIN), and
`entries_gone=false` is STOR3.BIN left live because the second unlink never ran.

The cleanup handshake deadlocked because the fixture ran on its launcher's own core:

- The lane is the in-memory core (`U11m2 ... in-memory core; no FAT volume`), so `s4_sync_storage()` is false
  and the fixture is spawned cooperative (`spawn_user_in_space`, RFLAGS.IF clear).
- The ladder launcher (u7x-launch, whose task runs the whole chain to stor2_mv_launcher) is pinned to
  `worker_cpu(1)` of the FIRST pool `[c2,c3,c4]` = c3. The pump-wedge watchdog re-homes the pump and
  republishes the pool as `[c3,c4,c5]`; `worker_cpu(0)`, read at fixture time, is then c3.
- The fixture's GO poll was 2^30 `pause` iterations with no syscall. Cooperative + IF clear + no syscall: c3
  never switches, the launcher never runs to write GO. Under TCG that budget is minutes; then the fixture
  skips the second unlink, exits, and the launcher prints FAIL. stor2-mv repeats it.
- A ring-3 loop the kernel runs IF-clear by design (cooperative ring 3), NOT a kernel loop with interrupts off.

Witness capture w2 (temporary `[s1mvw]` lines, removed before the fix commit):
`[s1mvw] spawn fixture_cpu=3 launcher_cpu=3 s4=false pool=[Some(3),Some(4),Some(5)] demo_cpu=2`,
`[s1mvw] d1 sig=2 waited_ticks=205032 rc_u2_unlink=0` (the launcher's 5000-tick wait took 205032 ticks: it
could not run), `[s1mvw] d2 ... rc_u3_unlink=0 poll_left=0x0` (budget exhausted, second unlink never ran),
then `STOR1-MV: rename FAIL [w=0x3f/0x7f]`; `[s2mvw] spawn fixture_cpu=3 launcher_cpu=3`, `d2 waited_ticks=203147`,
`STOR2-MV: rename-while-open FAIL [w=0x3f/0x7f]`. Passing witness capture w1: `fixture_cpu=2 launcher_cpu=3`
(a second re-home had moved the pool to `[c2,c4,c5]` — the same as the passing busyleft kb / k4 captures).

## The fix

- `worker_cpu_apart(nth)` (file tail): the nth worker-pool core that is not this task's own core.
- `stor_mv_fixture_cpu` = `worker_cpu_apart(0)` else `worker_cpu(0)` else `demo_cpu`; `[stormv]` wire line.
- The stor1-mv / stor2-mv GO poll is `SYS_SLEEP_MS(1)` x 10000 (r13), not a `pause` spin: >= 10 s of wall
  clock, the core free while it waits. Line-neutral (one `;`-separated line).
- fd08fb354: with STOR fixed, go-red run g1 stalled at the next rung: the busx86 midden pair took
  `worker_cpu(0)` / `worker_cpu(2)` (skipping the launcher's ORIGINAL core) and midden landed on c3. Now
  `busx86_fixture_cpus()` = `(worker_cpu_apart(0), worker_cpu_apart(1))`, strict (a short pool keeps the
  existing skip line).
- The rename path (`rename_created`) is unchanged: nothing measured shows it leaving a half-done rename.

## Go-red

g1 (the fix with the fixture FORCED onto the launcher's core, a temporary line): `[stormv] stor1-mv fixture=c3
launcher=c3 pool=3`, STOR1-MV PASS, `[stormv] stor2-mv fixture=c3 launcher=c3`, STOR2-MV PASS — the sleeping
poll survives co-location. g1 then stalled at busx86 (above), which is what fd08fb354 fixes.

## Runs (score.txt; capture-<tag>.txt hold the lines)

| capture | tree | completion | STOR1-MV | STOR2-MV | BUSX86-EQ | `*(stor/busx86)` spin lines | marker |
|---|---|---|---|---|---|---|---|
| b1, b2, b3 (readside) | d63dae472 | truncated | none (ended in the spin) | none | none | 39 / 37 / 22 | 0 |
| w2 | d63dae472 + witness | truncated (900 s) | FAIL | FAIL | not reached | 81 | 0 |
| w1 | d63dae472 + witness | truncated (600 s wall) | PASS (placement c2) | PASS | PASS | 0 | 0 |
| g1 | 8c3051fe4 code + forced co-location | truncated (busx86 hang) | PASS | PASS | not reached | 0 | 0 |
| f1 | fd08fb354 clean | complete (1200.6 s) | PASS | PASS | PASS | 0 | 1 |
| f2 | fd08fb354 clean | complete (1200.7 s) | PASS | PASS | PASS | 0 | 1 |
| f3 | fd08fb354 clean | complete (1200.9 s) | PASS | PASS | PASS | 0 | 1 |
| f4 | fd08fb354 clean | complete (1201.0 s) | PASS | PASS | PASS | 0 | 1 |

All four f runs sat in the formerly failing placement at fixture time (pool `[c3,c4,c5]`, launcher c3):
`[stormv] stor1-mv fixture=c4 launcher=c3`, `[stormv] busx86 midden=Some(4) other=Some(5) launcher=c3`.
Marker = `:: zeolite: metrics`, the x86-test.spec COMPLETE row. Each f run's `arroyo test` rc is 1, as on
every capture of this lane (kb and the base included): the lane carries inherited FAIL lines (BATTERY,
BRIGHTKEYS, BEZEL, PWRDRAIN, U6gx, ...). Against the passing busyleft kb (a different base, 3a665d66) the FAIL
name sets differ only in timing-shaped witnesses (SERWIRE, PERFHUD, PREEMPTAUDIT, DOCK*, BOOTLIST ...;
failnames-*.txt); no FAIL line names STOR or BUSX86 in any f run.

A first f1 attempt was VOID: syscall.rs was edited during its kernel build; it was stopped by pid before QEMU
started and re-run.

## Not done here

- U6gx FAILs (`seq=false`) in every capture of this lane, passing or failing; it uses worker-pool placement
  too and may be the same class. It does not hang the chain. Not chased (flagged as its own task).
- The comments "x86 ring 3 ... has no yield syscall" (syscall.rs:830, :16368) are stale (SYS_YIELD and
  SYS_SLEEP_MS exist since WINX-1); left as they are.

## ./arroyo check, round 1 (check-round1.txt)

`cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` at fd08fb354, clean tree, whole, to its end (17:40 to 19:29 UTC
2026-12-02): rc=1. Kernel cfg coverage OK, 98 of 98 legs rc=0. GATE-HOSTTESTS green this run (both host-suite
workspaces). Red, each inherited and none touching this change: GATE-FAMILY (families `current`, `release`,
`sample` — none is in syscall.rs's change; the same red is on exec-readside's check), GATE-ROOTS
(crates/user-linux-rust), gate=status (`status-check ... -> FAIL`), gate=deps (`deps-audit --check: 90
crates, 25 failing`). `GATES: 25 run 23 green`. Note: aarch64 has an unrelated `sched::worker_cpu_apart()`
(B1136, a different job); the x86 helper is a private fn of syscall.rs and GATE-FAMILY does not list it.

## CORRECTION (2026-12-03, after an independent review) — what the record above got wrong

- "the three base runs printed `STOR1-MV: rename FAIL`" (commit 8c3051fe4's body, and the first cut of
  LEDGER SR10247) is FALSE. The base captures on d63dae472 (readside b1, b2, b3) never reached a verdict: each
  ended inside the `100%*(stor1-mv)` spin at the wall (score.txt: `stor1=0P/0F`, 39 / 37 / 22 spin lines). The
  FAIL line was printed by the same lane on a later branch (readside t1..t3 at 615db2712, busyleft k2/k3) and,
  on this base, only by this arc's witness run w2. The commit body is history and is not rewritten; this note
  and the corrected row are the record.
- The witness's `poll_left=0x0` (w2) cannot by itself tell "the GO budget was exhausted" from "the cell was
  never written" (0 is the slot's zeroed initial value; the witness stored rcx only on the GO path). What does
  tell them apart in w2 is the launcher's own line: `d1 sig=2 waited_ticks=205032` — the launcher first ran
  after the fixture had already written SIG=2, i.e. after the fixture left its poll without GO.
- "FAIL names differ only in timing-shaped witnesses" (the round-1 run table) was too strong; settled below.

## ROUND 2 — the class finished (commits 3707e1733 .. b5012592f; DESIGN.md sections 8 and 9, MEASURE: PASS)

What the review found and what changed, each its own commit:
- 3707e1733: ONE pool snapshot (`smp::worker_pool_snapshot`, `fixture_cpus` / `fixture_cpu` / `fixture_pair`)
  — `worker_cpu(i)` rebuilt the pool per call, so two calls could straddle a republish; the helper's doc no
  longer calls the launcher immovable (`rehome_dead_core`, sched.rs:7979, moves pinned tasks off a dead core);
  skip texts say "need 2 pool cores apart from the launcher's".
- 9a674c9d2: u6gx — the identical defect (A/B on worker_cpu(0)/(2); f2/f3 `c3=100%*(u6gx-owner)`, all four
  f runs `U6gx ... FAIL seq=false`): placed apart, its seven GO waits sleep (SYS_SLEEP_MS(1) x 30000, r13).
- be301034d: every remaining wait-for-another-task `pause` spin sleeps — busx86 (7, counter rcx->r9), U7x
  (2 GO + 2 RECV), SOCK-4 (2 GO + 1 RECV). syscall.rs now has no `pause` at all (23 waits converted across
  the arc). Not changed, with the reason: SOCK-2/3/4 network retry loops and zeolite's serve/forward loops
  (they retry network syscalls pumped inline, waiting on the wire, not on another task); WINX7-GO (yields),
  dmg (sleeps), the futex waits, the U3.5 spinner (preemptible by design), byte-compare loops.
- 0d271ddca: every ladder fixture placed on `demo_cpu` (worker_cpu(0) captured before the republish — c2,
  which then is the SERVICE core) or on a fresh worker_cpu(i) takes its core(s) from the snapshot instead
  (u4x, u5x, u6x, u6bx, u7x pair, winx-app, dmg pair, sock2, sock3, sock4 pair, zeolite, u8x..u11m2,
  stor1-name, stor1-wr). Not harmless before: in all four f runs zeolite-resolver held c2 (`100%*`) and in
  f1, f2, f4 the pump then wedged (`PUMPWEDGE ... last_step=net rehome=wedge(pump=40@cpu2)`, census `c2=99`).
- f14197df8: the false comments corrected in place — "x86 ring 3 has no yield syscall" (three headers; SYS_YIELD
  and SYS_SLEEP_MS exist since WINX-1) and "the sysret tail scrubs rdi/rsi/rdx/r8-r10" (seven places; since
  B367 the entry stub restores the argument registers; only rax, rcx, r11 change).
- b5012592f: SYS_SPAWN's HELLO.BIN child is spawned PREEMPTIBLE on the caller's core (it was cooperative,
  IF clear: staged bytes, not a kernel-authored blob, could hold that core forever in any `witness` image).
  Race-freedom unchanged (the pid is recorded inside the IF-masked handler before it returns; the child is
  pinned). Recorded, not changed: a REAPED child would not post its Proc `done` (reap_killed posts only
  `done_sem`); nothing holds that child's KillSwitch, so no reap can happen today.
  NOT SHOWN AT RUNTIME: U4x/U6x run only on `test-fat` (x86-fat.spec). Here `./arroyo test-fat part` stops in
  `esp_x86`'s media banner-cert before QEMU (`census` MISSING: `:: CENSUS: armed=all` hits=0, with or without
  UNAOS_WC — census.rs is untouched by this arc), and building the fixture by hand stops at
  `make-fat-img.sh: 'sfdisk' not found` (a host tool, absent in this sandbox). testfat-attempts.txt. Type-checked
  only; its leg is owed on a box with util-linux.

## Round-2 runs (score2.txt, capture-i1..i6.txt)

`UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_INSTALLDEMO=1 UNAOS_QEMU_FULL=1 ./arroyo test 1200` at b5012592f, clean tree,
one at a time (no other QEMU at any start; another agent's QEMU started during i1; loads at start 10.3, 10.1,
5.6, 5.0, 8.4, 7.8). i1..i6: all completion=complete, marker reached, U6gx PASS (first time on this lane), STOR1-MV
PASS [w=0x7f/0x7f], STOR2-MV PASS, BUSX86-EQ PASS, every fixture placed apart from the launcher
(`[place] ... launcher=c3 pool=[3, 4, 5]`, fixtures c4/c5). No ladder fixture holds a core waiting for another
task: the u6gx / stor / busx86 holds are gone.

Core holds that remain (`100%*(<name>)`, one per 250 ms window with no dispatch), none a wait for another task:
- zeolite-resolver, 9-10 lines in EVERY capture, the passing base captures kb and k4 included (it predates this
  arc), wherever it is placed (c2 before, c4 now). Each SYS_RECVFROM is an IF-masked pump of up to RECV_MS =
  2 s inside the kernel (smolnet.rs `stack_recvfrom_bounded` / `pump_until`, by design: NETHANG / NETCLOCK);
  24 hermetic serve rounds plus the forward rounds keep the cooperative resolver in the kernel ~150 s; it then
  exits on its own (`[task] terminate ... name=zeolite-resolver cause=exit`), after its launcher's 40 s deadline
  has already printed `zeolite: DNS sinkhole FAIL — witness=0x0` (also in kb and k4). Not changed here: the
  fix belongs to the network pump design (smolnet.rs), not to placement. Recorded (LEDGER SR10247).
- one window each: sock2-udp (i2), sock3-tcp (i4, i6), sock4-grantee (i6) — the same IF-masked network pump,
  caught by the sampler; u7x-launch (i2) — the kernel launcher in a long kernel stretch for one window.

## The six FAIL names (census.txt; FAIL-line names per capture)

The base's behaviour past STOR1-MV is unknown (it never got there); kb/k4 are another base, a hint only.

| name | tip b5012592f | fd08fb354 | kb/k4 | FIXTURE_FLAKES | reading |
|---|---|---|---|---|---|
| DOCK | 5/6 | 1/4 | 0/2 | §1e, class 6: 1 in 8 on QEMU, every metal capture | the documented flake, same wire (`vacate=false`, no `[dock] tile remove` between the closes); its settle helper reports `SETTLED folds=0` in reds and greens alike, so the §1e fix does not engage. Rate higher on the tip; the ladder now ends minutes earlier (no u6gx spin), so DOCK runs ~600 lines earlier, amid desktop start-up compositing — consistent with the class-6 mechanism (a sibling core holding COMP_GATE across the closes), not measured as the cause. |
| DOCKRUN | 0/6 | 1/4 | 0/2 | none | not reproduced on the tip. |
| PULSEQUIT | 1/6 | 1/4 | 0/2 | named among neighbours failing together (line 2022) | same shape both trees (`remint_live=false`); a flake at the same rate. |
| BOOTLIST | 3/6 | 2/4 | 0/2 | none | same shape both trees (the first list's heavy probe `fail=1`, `summary=bad`; the second list PASSes in every run); same rate on fd08fb354 and the tip, so not round 2's; vs the base unknown. |
| SINKDRAIN | 1/6 | 1/4 | 0/2 | listed (line 1213) | the documented flake, same rate. |
| SOFTYDOTS | 1/6 | 1/4 | 0/2 | none | `cam=FAIL`, same shape both trees, same rate. |

Also new on the tip only: ZOOM 2/6 (`present_us` over its 4000 us budget — a timing budget) and CONSOLEPICK 1/6
(`reason=no-cable`). Gone on the tip: U6gx (fixed), BUSYREAD / OPENERS / TESTF (kb/k4's other base and card
state). Each name has its count; none of the six fails in a way that points at core placement except DOCK's
rate, which is recorded as open with the numbers above.

## ./arroyo check, round 2 (check.txt)

`cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` at 4de5dc816 (round 2's code b5012592f plus its records), clean
tree, whole, to its end: rc=1. Kernel cfg coverage OK, 98 of 98 legs rc=0; both host-suite workspaces green.
Red, each inherited and the same as round 1: GATE-FAMILY (`current`, `release`, `sample` — none of them this
arc's), GATE-ROOTS (crates/user-linux-rust), gate=status, gate=deps (90 crates, 25 failing). `GATES: 25 run 23
green`. The commit after 4de5dc816 adds only this record (check.txt, this section, the row's check cell).

## ROUND 3 (commits 297643698 .. the tip; DESIGN.md sections 10-12, each with its MEASURE record)

Run list: runs-round3.txt (tag, head, command, host load, completion). A truncated run is not scored.

**A — NETYIELD (297643698, smolnet.rs).** `pump_until` (every SYS_RECVFROM, TCP recv, connect) and the ping/arp
`pump` spun with `spin_loop` up to RECV_MS = 2 s, interrupts masked; they park one tick between polls. zeolite-held.txt:
`100%*(zeolite-resolver)` lines per capture — 9-10 in every capture before (f1, i1..i3), 0 at 86155c8b8 and after (r3a,
bt1..bt3, bx1..bx3); go-red r3g (the spin restored by gored-spin-temporary.diff, never committed) 9. On the FAT lane the
same: fatreplace's base capture 10, r3fat3 0. SOCK-1/2/3/5 and ring-3 SOCK-2/3 lines in r3a as before; SOCK-4 as in i1;
SOCK-6/7 PENDING as before. Aether pair (r3ae tip, r3ae-pre 28f0f817f): both complete, the tip's only FAIL `clip
refused` is on the pre tree too; no `AETHER: net` line in either (the hermetic lane does not fetch). Lumen: the pair
r3lu / r3lu-pre are both truncated and the 600 s retry never ran — Lumen's lane is NOT shown on round 3. zeolite's own
verdict stays `FAIL witness=0x0` (its launcher's 40 s deadline; predates this arc). The launcher core reads `c3=100%`
with a rising switch count while it waits (a yield poll, the same on the base FAT capture); that is dispatch, not a hold.

**C — test-fat leg (86155c8b8 = f478fc799 cherry-picked; it did not apply alone: a LEDGER positional conflict, resolved
by row id, only its SR10260 (SR10254 at the time) row added).** `sfdisk` is absent here, so the `part` layout cannot be built; `test-fat sf`
(superfloppy, no sfdisk) ran: r3fat3, `./arroyo test-fat sf 900`, complete. `:: U4x: ... -> PASS ::`, `:: U6x: ... ->
PASS ::`, `:: U7x: ... -> PASS ::`, `[place] u4x cpus=[2] apart launcher=c3 pool=[2, 3, 4]`, `[place] u6x-spawn cpus=[2]
apart launcher=c3 pool=[2, 3, 4]`, four `[task] terminate ... name=u4x-child cause=exit`, none kill/fault, no
`EXCEPTION:`. x86-fat.spec replay: COUNT>=22 PASS, 25/40 required — the same 15 short lines as fatreplace's base
capture (U9x..U11m2, U6gx, the [vfs]/X86BIND root lines): USB storage arrives ~123 s, after the root pass gives up,
so the FAT battery (and U6gx on this lane) is skipped on base and tip alike. U6gx PASS is shown on the installdemo lane.

**B — the desktop timing tests.** armscore.txt (runs with a FAIL line per name; DOCK's boot time from SMPLOAD):
arms F = fd08fb354 (f1..f4), I = b5012592f (i1..i6), U = fd08fb354 + 3707e1733 + 9a674c9d2 (bu1, bu2), T = 86155c8b8
(bt1..bt3), D = 86155c8b8 + a 400 s sleep before the `winx` battery (bd1..bd3; measurement only, ea9b00c70, never
merged), X = 08cb0bb91 (bx1..bx3). Fewer runs than planned: the host's processes were stopped (bx4 and later never ran).
- DOCK: early (~13 s) before the fix 9 of 11 red (I 5/6, U 2/2, T 2/3); late D 0/3; F 1/4 (late, and f3 red late); after
  the fix X 0/3 (early). Mechanism (temporary witness dw1, capture-dw1.txt, dockw-temporary.diff): the slot BEFORE the
  closes held x=310 w=660 (the strip from before the fixture's windows), the model demanded x=148 w=984; after the
  closes the model was x=310 w=660 = the stale slot, so the after-settle was met at once. Fixed in the fixture
  (DOCKVAC2): both samples settle, the verdict reds if either did not. The rate rose during this arc (0/2 on another
  base, 1/4 at fd08fb354, 5/6 at b5012592f); the placement changes are not ruled out as the cause (QUEUE).
- STARFIELD, DESKTOPCRAFT, ZOOM, PREEMPTAUDIT: these run in another chain (D does not move them: they ran at ~133 s
  there, ~84 s on T/U/X, ~565-711 s on F). STARFIELD gen_ms sits in two clusters, ~326 ms and ~420 ms, across arms and
  start times (f1 326, f3 422 late; bd1 327; bt1 416); the host has 8 threads at 5.09 GHz and 12 at 3.32 GHz, and the
  400 ms budget lies between the clusters. A reading, not a measurement of the cause: the verdict follows where the
  host put the vCPU thread. PREEMPTAUDIT's reds are `reason=switched`. Rates: armscore.txt.
- 54 ms start-up frames (`DESKTOPCRAFT: cost frame_us=`): 23 ms on fd08fb354 (f1) up to 54 ms (i3) on QEMU TCG. A 54 ms
  frame on metal would be seen as a hitch at login; this lane cannot say whether metal does it. QUEUE line STARTFRAMES.

**D — wording (82a00c019).** `[place]` fallback line names the core used; skip lines print the snapshot's pool and the
launcher's core; tier wording in the helper doc; budget comments say ~30 s calibrated, ~24 s before calibration.

**After the review of 08cb0bb91 (2026-12-14).** DOCK's verdict requires both samples SETTLED and `rect_before != 0`;
the settle parks one tick between folds; the census banner is said on the tegra path too (aarch64 type-checked with
`tegra,census` and `tegra`; NOT run on aarch64); `place_pick`'s 64-bit mask comment; LEDGER and QUEUE rows. The final
run at the tip: capture-final.txt.

**The final run (capture-final.txt).** `UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_INSTALLDEMO=1 UNAOS_QEMU_FULL=1 ./arroyo test 1200`
at 385ecfa76, clean tree, no other QEMU at start, full wall, completion=complete at line 5342. `[dock] vacate settle
leg=before folds=5 wait_ms=3 reconciles=0 -> SETTLED`, `leg=after folds=0 -> SETTLED`, `:: DOCK: strip ... vacate=true
:: PASS ::`; STOR1-MV, STOR2-MV PASS [w=0x7f/0x7f]; U6gx, BUSX86-EQ PASS; every ladder fixture `apart launcher=c3`;
0 `100%*(zeolite-resolver)` lines and 0 `100%*` lines of any name. rc=1 from the fault-text scan: 37 FAIL-line names by
failnames-final.txt's rule A (lines starting `:: ` with FAIL; 39 sources counting the bracket-tagged `[wc-d] verify` and
`[vugres] selftest` lines; the reviewer's 38 is not reproduced by either rule). The comparison captures bx1-3, bt1-3
(fast mode) and r3a (full) are tips of THIS branch, not the base line (the base has no complete capture): 30-37 by
rule A (failnames-<tag>.txt). The one name not in them is DONGLEBOOT, and its failing term is `refused_us=3599`
against a bound under 1000 us (desktopbuild.rs:406), NOT hold_ms: `hold_ms=1001` is within HOLD_CEIL_MS = 1500
(ahci.rs:1178). This arc does not touch that path; an indirect effect through serial-sink or PORTS contention is
neither excluded nor shown (QUEUE DONGLEBOOT-REFUSED-US). Not run: the whole `./arroyo check` (the seat runs it
on the merge), aarch64 at runtime, Lumen's lane, the `part` FAT layout (no sfdisk).
