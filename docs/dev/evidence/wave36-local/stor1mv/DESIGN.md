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
