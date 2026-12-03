# STOR1MV (SR10247) — design

Base: exec-keeper d63dae472. Worktree /home/pmes/src/github.com/pmes/exec/stor1mv, branch exec-stor1mv.
File touched: unaos/crates/kernel/src/arch/x86_64/syscall.rs only (plus LEDGER row, evidence).

## 1. Measurement

Lane: `UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_INSTALLDEMO=1 UNAOS_QEMU_FULL=1 ./arroyo test <secs>`.

From the nine earlier captures (readside b1..b3, t1..t3; busyleft k1..k3 failing, kb/k4 passing), read with awk:

- Every rename step in the failing FAIL line answered correctly:
  `rc=[create=0 mv1=0 old_open=-2 new_open=0 new_read=16 mv_eexist=-17 src_open=0 mv_open=0 mv_again=-2
  u2_open=0 u2_rc=0 u3_open=0]`, `acl_ok=true`, `replayed=0`. `w=0x3f/0x7f` decodes (blob at
  syscall.rs:27300..27523) as bits 0..5 set: create, rename, old name gone, new name byte-exact, -EEXIST
  leaves source, open-source rename + vacated name. Bit 6 is the CLEANUP: unlink STOR2.BIN, SIG 1, wait
  for the launcher's GO, unlink STOR3.BIN. `entries_gone=false` = STOR3.BIN still live because the second
  unlink never ran.
- The lane is the in-memory core: `U11m2 ... (in-memory core; no FAT volume ...)`, `HELLO.BIN not
  available`. So `s4_sync_storage()` is false and the fixture is spawned with `spawn_user_in_space`:
  a COOPERATIVE ring-3 task, RFLAGS.IF clear (sched.rs:2542), never preempted.
- In every failing capture the load line reads `c3=100%*(stor1-mv)` (the INFERRED form: no span folded
  on c3 for a whole window, sched.rs:1427) with c3's switch count frozen (t1: 17308322 for 37 lines) while
  tasks queue behind it on c3 (`q=[0,0,0,3,0,0]`). c3's switch count climbed by millions per line before
  the fixture started: the ladder launcher (u7x-launch) yield-loops there.
- Placement. `u7x-launch` is spawned on `worker_cpu(1)` of the FIRST pool (`worker=[c2,c3,c4]`) = c3,
  and the whole chain (u7x .. u11m2_launcher -> stor1_mv_launcher -> stor2_mv_launcher) runs in that
  task. The pump wedge watchdog then re-homes the pump (`[pump] census why=wedge`) and republishes the
  pool. Failing runs (b1..b3, t1..t3, k1..k3): one re-home, pool `[c3,c4,c5]`, so
  `stor1_mv_launcher`'s `worker_cpu(0)` = c3 = the launcher's own core. Passing runs (kb, k4): a SECOND
  re-home just before STOR1-MV (`svc=c3 worker=[c2,c4,c5]`), so `worker_cpu(0)` = c2.
- Witness run w1 (this branch + temporary `[s1mvw]` lines, passing):
  `[s1mvw] spawn fixture_cpu=2 launcher_cpu=3 s4=false pool=[Some(2),Some(4),Some(5)] demo_cpu=2`,
  `d1 sig=1 waited_ticks=3 rc_u2_unlink=0`, `d2 sig=2 waited_ticks=5 rc_u3_unlink=0 poll_left=0x3fffe0fa`.
  The launcher IS on c3. (w2, the failing case with the witness, is being run; see section 4.)

## 2. Cause

Not the rename. The fixture's cleanup handshake deadlocks when the fixture is placed on its launcher's
core:

1. `stor1_mv_launcher` / `stor2_mv_launcher` place the cooperative (IF=0) fixture on `worker_cpu(0)`,
   re-read at fixture time, while the launcher itself is pinned to the core it was spawned on from an
   earlier pool. After one pump re-home `worker_cpu(0)` is the launcher's own core. The x86 choreography
   (syscall.rs:830 / 16368: "each fixture on its OWN dedicated AP, the launcher on a third") is
   violated without anything noticing.
2. The fixture then polls GO with a pure user-memory `pause` loop of 2^30 iterations (`.Lmv_p1`,
   `.Ls2_p1`), no syscall. Cooperative + IF=0 + no syscall = the core never switches, so the launcher
   that must write GO never runs. Under QEMU TCG each `pause` leaves the translated block, so 2^30 of
   them is minutes (t1: ~37 load lines). The budget runs out, the fixture skips the second unlink,
   seals `w=0x3f`, exits; only then does the launcher run, read SIG=2, and print FAIL with
   `entries_gone=false`. stor2-mv repeats it on the same core.

Which it is: a RING-3 loop, not a kernel loop. The core is IF-clear because a cooperative ring-3 task
runs IF-clear by design; no kernel code is spinning with interrupts off. The scheduler is doing what
the cooperative contract says; the defect is the placement plus a poll that cannot yield.

The comment "x86 ring 3 ... has no yield syscall" (syscall.rs:830, :16368) is stale: SYS_YIELD (4)
and SYS_SLEEP_MS (5) exist since WINX-1 (una-abi lib.rs:153,157; `sys_yield`/`sys_sleep_ms` are safe
from the IF-masked handler, syscall.rs:3175).

## 3. Fix (both halves, existing mechanisms only)

(a) The rename path: no change. Every rename leg answered correctly in all failing captures; the
FAIL was the cleanup handshake. `rename_created` (syscall.rs:27021) already refuses before mutating,
reserves the destination, and undoes phase 2 on a phase-3 refusal; nothing measured here shows it
leaving a half-done rename, so nothing is changed there (no guess shipped).

(b) The spin, two parts:
  1. Placement. One helper appended at the file TAIL (no panic Location above it moves):
     `stor_mv_fixture_cpu(demo_cpu)` = the first core of the worker pool that is not the calling
     launcher's own core (`percpu::this_cpu()`), else `worker_cpu(0)`, else `demo_cpu`. The two call
     sites change on their own line (`let cpu = stor_mv_fixture_cpu(demo_cpu);`, SAME-LINE fold). It
     prints one wire line `[stormv] <name> fixture=c<f> launcher=c<l> pool=<n>` so the placement is
     on the wire, not inferred.
  2. The poll yields. In both blobs the GO poll becomes `SYS_SLEEP_MS(1)` per iteration with a
     budget of 10000 in r13 (callee-saved across `syscall`, the U7x convention; `syscall` clobbers
     rcx/r11, so rcx cannot stay the counter), replacing `mov rcx, 0x40000000` / `pause` /
     `dec rcx`. Same line count (the three-instruction sleep is one line with `;` separators), so
     nothing below moves. Bound: >= 10 s of wall clock regardless of CPU speed, and the core is free
     while it waits, so even a co-located launcher (a pool of one) runs and writes GO.
No new syscall, no side file, no journal, no new mechanism: the existing worker pool and the existing
SYS_SLEEP_MS.

## 4. How it is shown

- w2 (witness, before fix): if it lands in the failing placement, its `[s1mvw] spawn` line shows
  `fixture_cpu == launcher_cpu`; quoted in evidence either way.
- Go-red for the poll half: a temporary build that forces the fixture onto the launcher's own core
  with the NEW poll must PASS (co-location survives); the pre-fix code in that placement is the nine
  failing captures.
- After the fix (witness removed): at least four complete runs (`completion=complete`, wall 900) with
  `STOR1-MV ... PASS [w=0x7f/0x7f]` and `STOR2-MV ... PASS`, the `[stormv]` lines showing fixture !=
  launcher, one at a time, load stated.
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` whole, rc and every red gate named.
- LEDGER row SR10247; evidence under docs/dev/evidence/wave36-local/stor1mv/.

Out of scope, recorded: U6gx FAILs (`seq=false`) in all eleven captures, passing or failing; it uses the
same worker-pool placement and may be the same class. Not chased here.

## 5. Measure

Independent read-only measurer (Opus agent abe33a4755c7c8f19), 2026-12-02: `MEASURE: PASS`. Notes taken: the t1 U7x PASS lines post-date the re-home and are not spawn-time evidence; the spawn-time placement is shown by c3 climbing by millions of switches per line while c4 (the new worker_cpu(1)) sits at 0%, and by w1 `launcher_cpu=3`. The helper needs `this_cpu().cpu_index as usize`. A leftover cooperative spinner on the chosen core would still block the start (not seen: c4/c5 idle at fixture time).

## 6. Amendment (after go-red g1) — the next rung has the same defect

Measured: run g1 (the fix, plus the fixture FORCED onto the launcher's core) printed `[stormv] stor1-mv
fixture=c3 launcher=c3 pool=3` and both STOR1-MV and STOR2-MV PASS (the sleeping poll survives
co-location). The run then stalled at the next rung of the same chain: `:: BUSX86-EQ: ring-3 midden ...`
printed, `busx86-midden` / `busx86-other` never terminated, no line after it but `[sertx]`/`[status]`,
and the capture truncated at the 900 s wall. `busx86_midden_launcher` places its cooperative pair on
`worker_cpu(0)` and `worker_cpu(2)`; the skip of `worker_cpu(1)` is the launcher's core in the ORIGINAL
pool. After the republish (`worker=[c3,c4,c5]`, launcher c3) `worker_cpu(0)` = c3 = the launcher's core:
the same deadlock. Its blobs poll GO with `pause`. In kb/k4 (pool `[c2,c4,c5]`) it passed.

So the run cannot reach its completion marker until that placement is fixed too. Change (same mechanism):
- tail helper `worker_cpu_apart(nth)`: the nth worker-pool core that is not `this_cpu()`, strict (None
  when short).
- `stor_mv_fixture_cpu` = `worker_cpu_apart(0)` else `worker_cpu(0)` else `demo_cpu` (unchanged
  behaviour, rebuilt on the helper).
- `busx86_fixture_cpus()` = `(worker_cpu_apart(0), worker_cpu_apart(1))`, STRICT (no fallback: those
  blobs poll with `pause`, so a short pool keeps the existing clean skip line). One `[stormv] busx86`
  wire line. The call site changes on its own line (same-line fold); nothing above the tail moves.
- busx86's blobs are NOT changed (their polls are correct when the placement is).
Evidence: g1's tail; the busx86 launcher at syscall.rs:26189 (`worker_cpu(0)`, `worker_cpu(2)`).
U6gx (FAIL in every capture, it does not hang the chain) stays out of scope, flagged as its own task.

## 7. Measure of the amendment

Same measurer, read-only, on the working-tree diff over 8c3051fe4 plus g1 after line 3070: `MEASURE: PASS` (busx86 has the same defect: midden on c3 = launcher, a 2^30 `pause` poll at `.Lbxm_p1`; the strict pair is correct; the stor helper is unchanged; nit: the skip text "need 3" is loose for a pool of 2 without the launcher).

## 8. Round 2 — the coordinator's review: finish the class (design before any edit)

Facts read this round (syscall.rs at fd08fb354 unless named):
- 21 `pause` sites, every one a ring-3 wait: U7x parent GO :889, child GO :929, child RECV :940 :964 (SYS_RECV
  retry, no args); U6gx owner A GO :1914 :1934 :1954, grantee B GO :2006 :2026 :2078 :2098; SOCK-4 grantor GO
  :20102, grantee GO :20129, grantee RECV :20138; busx86 midden GO :25341 :25588 :25665 :25693 :25707, other GO
  :25746 :25759. No other GO-word poll exists (GO/SIG offsets 0x3000/0x3800/0x2808 all land in these loops).
  Not converted, with the reason: SOCK-2 :19683 / SOCK-3 :19874 :19896 / SOCK-4 :20170 and zeolite's serve
  and forward loops retry NETWORK syscalls (sendto/recvfrom/connect/recv), pumped inline in the syscall
  (`e1000-inline`), bounded by round budgets; they wait on the wire, not on another task. Already correct:
  WINX7-GO (:18127, SYS_YIELD every 4096 polls), dmg (:18799 :18923, SYS_SLEEP_MS(20)), futex waits
  (:18046 :18101 :18186), the U3.5 spinner :414 (preemptible by design, reaped by the watchdog).
- Every capture: `c3=100%*(u6gx-owner)` with c3's switch count frozen, then `U6gx ... FAIL seq=false`;
  u6gx_launcher places A/B on `(worker_cpu(0), worker_cpu(2))` — the busx86 shape, same defect.
- `worker_cpu(i)` rebuilds the pool per call (`smp::worker_pool`), so two calls can straddle a republish.
- `rehome_dead_core` (sched.rs:7979) moves ready/sleeping tasks off a dead core, pinned ones included, so a
  launcher can move after placement: placement alone cannot protect a pause-polling fixture.
- `demo_cpu` is `worker_cpu(0)` captured when each launcher chain was spawned (c2 in the first pool). After
  the republish c2 is the SERVICE (pump) core. In all four f runs `zeolite-resolver` (demo_cpu) holds c2 at
  `100%*` for the rest of the run with tasks queued behind it (q=1..2 on c2), followed by
  `PUMPWEDGE ... last_step=net rehome=wedge(pump=40@cpu2)`. So demo_cpu placement is NOT harmless. (The
  resolver's serve loop is bounded at 24 RECVFROM rounds, yet it stays on c2 long after its launcher's 40 s
  wait: it is most likely held inside a syscall. Not guessed at here: placement off the service core is the
  fix this arc makes; if the hold persists off c2 it is recorded as its own finding.)
- sys_spawn (:15164) spawns HELLO.BIN's child `spawn_user_in_space` (cooperative, IF clear) on the caller's
  core. Its race-freedom rests on the IF-masked handler recording the pid before return and the child being
  queued on that core; a preemptible child keeps both (nothing dispatches on that core until the handler
  returns). "byte-identical non-preemptible spawn" at the u6gx gate (:23645) is about u6gx's own knob-off
  image, not sys_spawn; nothing reads the child's cooperativeness. The reap path does not post a
  SYS_SPAWN child's Proc `done` (reap_killed only posts `done_sem`); nothing holds that child's KillSwitch
  today, so no reap can happen — recorded, not changed.

Changes, each its own commit:
C1 (item 3) — smp.rs tail: `pub fn worker_pool_snapshot() -> Vec<usize>` (ONE `worker_pool()` call).
   syscall.rs tail: replace `worker_cpu_apart` with `fixture_cpus(name, n) -> Vec<usize>`: ONE snapshot,
   minus this task's core, the first n, plus one `[place] <name> cpus=[..] launcher=c<me> pool=[..]` line;
   `stor_mv_fixture_cpu` / `busx86_fixture_cpus` rebuilt on it (stor keeps its fallback, busx86 strict).
   Doc corrected: the launcher is pinned at spawn but `rehome_dead_core` can move it, so placement is a
   first defence and the sleeping waits are the guarantee. Skip text at :26200: "need 2 pool cores apart
   from the launcher". Line-neutral above the tail (same-line edits).
C2 (item 1) — u6gx: `(cpu_a, cpu_b)` from `fixture_cpus("u6gx", 2)` (strict, same skip); A's and B's seven
   GO waits become SYS_SLEEP_MS(1) x 30000 in r13 (A writes r13 only after its last wait; B never uses it).
C3 (item 2) — busx86 midden (5) and other (2) GO waits -> SYS_SLEEP_MS(1) x 30000 in r9 (unused in both
   blobs; r13 is live in midden); U7x parent/child GO and child RECV waits, SOCK-4 grantor/grantee GO and
   grantee RECV waits -> the same sleep, keeping their r14/r15 counters, budgets 30000 (>= 30 s, past every
   launcher deadline, which are <= 10 s per step). Each edit replaces `mov <reg>, <budget>` / `pause` /
   `dec <reg>` in place: line-neutral.
C4 (item 4) — every cooperative fixture placed on `demo_cpu` or on a fresh `worker_cpu(i)` by a ladder launcher
   takes its core(s) from `fixture_cpus` instead (same line, `.unwrap_or(<old>)` fallback so a short pool
   behaves as before): u4x-parent/orphan, u5x-cap, u6x-spawn, u6bx-file, u7x child+parent (one snapshot),
   winx-app, dmg owner+probe (one snapshot), sock2, sock3, sock4 grantee+grantor (one snapshot), zeolite,
   u8x, u9x, u10x, u10cx, u10dx, u11x, u11m2, stor1-name, stor1-wr. Not changed: winx7 (runs on the
   launcher's own core by design and yields), u2-hello / U3 readers (not on a ladder chain).
C5 (item 5) — the three "no yield syscall" comments (:830, :16368, :20044) corrected in place, same lines.
C6 (item 6) — sys_spawn's child: `spawn_user_preemptible(..., Arc::new(KillSwitch::new()))` on the same
   core; comment updated on the same lines. Shown on the lane that stages HELLO.BIN (`./arroyo test`
   default x86 lane: U4x/U6x PASS), one run.
C7 (items 7/8) — records: SR10247 corrected in place (the base runs never reached a verdict; the FAIL line
   exists only in w2), a correcting note in NOTES.md (`poll_left=0x0` cannot tell exhausted from never
   written), and the FAIL-name census over >= 8 complete runs on the final tip against kb/k4 (hint only)
   and FIXTURE_FLAKES.md, each of DOCK, DOCKRUN, PULSEQUIT, BOOTLIST, SINKDRAIN, SOFTYDOTS with its count.
Shown by: >= 4 complete runs on the final tip with U6gx, STOR1-MV, STOR2-MV, BUSX86-EQ PASS and zero
`100%*(<fixture>)` lines for any ladder fixture; one default-lane run for C6; the whole ./arroyo check.

## 9. Measure of section 8

Independent read-only Opus measurer (ab3a7bb72bc5e48c0): `MEASURE: PASS`. Corrections taken into the facts:
the `100%*(u6gx-owner)` hold line is in f2 and f3 only (all four FAIL `seq=false`); the zeolite hold is in all
four but the `PUMPWEDGE ... last_step=net` follows in three (f1, f2, f4), not four. The comment lines are
:16369 and :20045. Also stale: "the entry stub scrubs r8/r9/r10" (:443, :17245, :18112, :18750, :19638,
:19842, :25780) — false since B367; corrected with C5. Risk noted: a fixture whose GO never comes now waits
its whole >= 30 s budget before exiting (failing runs only).
