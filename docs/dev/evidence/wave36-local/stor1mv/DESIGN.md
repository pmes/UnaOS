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
   first defence and the sleeping waits are what makes a misplacement survivable. Skip text at :26200: "need 2 pool cores apart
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

## 10. Round 3, part A — network waits release the core (smolnet.rs), design before any code

### ALIGN

Shared places (one home each) and every caller:
| capability | ONE home | callers |
|---|---|---|
| "drive the persistent stack until a check answers or a wall budget passes" | smolnet.rs `pump_until` (:688) | `dhcp_acquire` (:596, DHCP_WAIT_MS; from `smolnet::init` on launcher tasks, the BSP boot path, the wifi verb), `stack_recvfrom_bounded` (:875, RECV_MS = 2000; SYS_RECVFROM), `tcp_pump_chunked` (:1158 -> `stack_connect` CONNECT_MS, `stack_send` SEND_MS, `stack_recv` RECV_MS; SYS_CONNECT / SYS_SEND / SYS_RECV, tests.rs:1377, netring3 resolve), `stack_accept` (:1322, ACCEPT_E1000_MS; SYS_ACCEPT and the SOCK-6/7 witness inside `usb_pump`'s `service_net` step) |
| "block the current task one tick, legal from the IF-masked syscall handler, a no-op off a scheduled task" | arch `sched::sleep_ticks` (x86 sched.rs:3756; aarch64 :5156) | SYS_SLEEP_MS, the fixtures' new GO waits — and now `pump_until` and `ping` |
| "wait for an ICMP echo until a wall deadline" | smolnet.rs `ping` (:192-205), its own loop (not `pump_until`) | shell `ping` (render task), the SOCK-1 witness |

Lines outside the shared places, and why they stay: smolnet.rs :2214 (NETCLOCK's measurement window) and :2513
(LEASERENEW's renew probe) spin on purpose — they are witness instruments that MEASURE polls per second over a fixed
window; making them sleep changes what they measure. Listed, not changed.

Private copies deleted: none (the change is inside the one home).

Laws: LAWS §5 verification by execution (go-red by restoring the spin, on the same lane); "a fixture must live on an
entry point the gate's own boot executes" (the zeolite / SOCK lanes do); B94 line-neutrality (the edit replaces
one line in place).

### The defect (measured)
`pump_until` waits between polls with `core::hint::spin_loop()`; inside a syscall that is IF-masked, so for up to
RECV_MS = 2 s per SYS_RECVFROM / SYS_RECV (CONNECT_MS per connect) the calling task holds its core with no tick: every
task queued there stalls, and on the USB pump's core input stops. Wire: zeolite-resolver `100%*` for 9-10 windows in
every installdemo capture (kb, k4, f1-f4, i1-i6), sock2/sock3/sock4 single windows (i2, i4, i6).

### The fix
- `pump_until`: `core::hint::spin_loop()` -> `crate::arch::sched::sleep_ticks(1)`. `STACK` is already released
  between iterations (the guard drops at the end of the `if first || due` block), so the sleep never holds it.
  Contexts: a ring-3 task in an IF-masked syscall (SYS_SLEEP_MS's own path: the task parks, IF restored on switch,
  re-masked on resume); a kernel task (launchers, `usb_pump`'s net step, a test task, the render/shell task via the
  wifi verb) — parks one tick; the BSP before the GUI handoff (not a scheduled task) — `sleep_ticks` is a no-op and
  the loop spins exactly as today. No caller holds a lock across these calls (the syscall handlers take none around
  them; the preempt-off sleep check would count one on the wire if a span were held). Deadline is wall-clock
  (`now_ms`), so budgets are unchanged; added latency <= 1 tick per poll.
- `ping`: its `core::hint::spin_loop(); continue;` -> `sleep_ticks(1); continue;` (same reasoning; its callers are the
  render task and the pump task).
- What it does NOT change: the pump task's own net step still lasts as long as the pumps it calls (it now sleeps
  instead of spinning, so other tasks on its core run; its keyboard/mouse handling still waits for that step).
- A blocking wait woken by the RX path is the better end state (no 1 ms polling); not small here (the RX path has no
  waiter list), so not this arc — recorded.

### How it is shown
- go-red: the installdemo lane with the spin restored (temporary) shows `100%*(zeolite-resolver)`; with the fix, zero
  such lines, and SOCK-2/3/4, zeolite verdict lines as before (zeolite's own FAIL `witness=0x0` predates: its
  launcher's 40 s deadline vs ~150 s of RECVFROM budget — unchanged by sleeping, recorded).
- Aether lane (`UNAOS_WC=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1 ./arroyo test 300`, x86-aether.spec) and the Lumen path
  (`UNAOS_LUMEN=1`, `tests lumen`) before and after the change, the same verdict lines.

### Measure of section 10
Independent read-only Opus measurer (a70f8cb568c9f2380): `MEASURE: PASS`. Corrections taken: the caller table also
has the `net-tick` task (net_tick.rs:53/61: dhcp_link_tick, witness_tick_sntp, witness_ladder), shell `arp` (shares
`pump`'s loop with `ping`, fixed by the same edit), shell `resolve` and the netgrant test — all kernel tasks; smolnet is
x86-only (lib.rs:42), so aarch64 does not apply; the preempt-off sleep check counts only `preemptoff` holds, NOT a plain
`crate::sync::Mutex` — "no lock held" rests on reading every caller, not on that instrument; the `pump_until` doc line
(:686) is updated in place. Add to the showing: `sleep_in_span=` and the SOCK-1/6/7 lines in the fixed run.

## 11. Round 3, parts D and C (design before commit)

D (review items 4, 5) — syscall.rs, the placement helpers at the tail and four skip lines, line-neutral above the tail:
- `place_pick(n)` takes the ONE snapshot and records it (pool as a core mask, launcher core) in two atomics;
  `fixture_cpus` prints `[place] <name> cpus=[..] launcher=c<me> pool=[..]`; `fixture_cpu` prints the core actually
  USED with `apart` or `fallback` (was `cpus=[]` on a fallback); `fixture_pair` unchanged in behaviour.
- The four skip lines (U7x, SOCK-4, U6gx, BUSX86-EQ) print `place_last()` = the snapshot's `pool=[..] launcher=c<n>`
  instead of a fresh `online_aps().len()` / `worker_pool_len()`; the second argument line becomes a comment (same
  line count).
- Doc says what holds in which tier (Exclusive with a core apart: off launcher and service; short pool or
  SvcShared/RenderShared: single falls back, pair skips) and no longer makes the unconditional promise the review flagged. Budget comments say
  "30000 x SYS_SLEEP_MS(1) (~30 s at the calibrated 1 kHz tick, ~24 s before calibration)".
C (review item 3) — `git cherry-pick f478fc799` (exec-fatreplace CENSUSBANNER: main.rs calls `census::boot_banner()`
after the heap line; census.rs). It also carries LEDGER/QUEUE rows and an evidence log; if it does not apply alone
that is said and the code half is taken only if the coordinator allows it. Then `./arroyo test-fat sf 300` (the
superfloppy layout needs no sfdisk) for the review's list: U4x PASS, U6x PASS, `[place] u4x`, `[place] u6x-spawn`, four
`[task] terminate ... name=u4x-child cause=exit` and none kill/fault, spec COUNT 22 PASS, U6gx PASS, U7x PASS, no
`EXCEPTION:`.

### Measure of section 11
Independent read-only measurer (a71803e8aaab039a0): `MEASURE: PASS`.

## 12. Round 3, part B — DOCK's before-sample (design before code)

### What was measured
- Arms (installdemo lane, one QEMU at a time, `UNAOS_QEMU_FULL=` — the run still waits out output quiet, so each is
  ~the full wall): U = fd08fb354 + 3707e1733 + 9a674c9d2, D = the tip + a 400 s sleep before the `winx` battery is
  registered (measurement only, never committed), T = the tip, F = fd08fb354 alone (and the earlier f1..f4).
  DOCK's start time (the SMPLOAD bracket): F 489..635 s; U, T 13 s; D 409 s. Running tallies in armscore.txt.
- Temporary witness (detached worktree stor1mv-dockw, never committed) at leg 6 of `dock::selftest`, run dw1:
  `before=0x2e0013600340294 model_before=0x2e00094003403d8 scan_before=6 after=0x2e0013600340294
  model_after=0x2e0013600340294 scan_after=3` above `vacate=false :: FAIL ::` and `vacate settle folds=0 ... SETTLED`.
  Decoded (y, x, h, w): the slot BEFORE the closes held x=310 w=660 — the strip from before the three fixture windows
  existed — while the model with them demands x=148 w=984 (the `:: DOCK: strip ... x=148 w=984` the line prints). After
  the closes the model is again x=310 w=660, equal to the stale slot, so DOCKVAC's after-settle is satisfied at once
  (`folds=0`) and `rect_after == rect_before`.
- Mechanism: the slot's one writer is `compose`, which keeps the OLD rect when its paint declines (dock.rs:903-906,
  DOCKGONE: "the slot keeps the old rect so the next pass retries"); `[dock] census tiles=9` prints before that, so the
  wire shows nine tiles while the slot still says six. Early in the boot (desktop start-up compositing on sibling
  cores) a declined paint is common; 400 s in it is not. DOCKVAC (FIXTURE_FLAKES §1e) settled only the AFTER-sample;
  the BEFORE-sample is the same Class 6 read — the fixture scores a value a declined step was to publish.

### The change (video/dock.rs only, line-neutral)
- `vacate_settle(pw, ph)` gains `leg: &'static str` and prints `[dock] vacate settle leg=<before|after> folds=...`
  (the token goes on the format line and the argument on the `folds,` line: no line added). Its predicate, budget,
  pacing and return are unchanged (slot == `strip::pack_rect(strip_rect(pw, ph))`, the live model).
- Leg 6: `let rect_before = SLOT.packed();` becomes `let rect_before = vacate_settle(pw, ph, "before");` (same line),
  `vacate_settle(pw, ph)` at :1435 becomes `vacate_settle(pw, ph, "after")`.
- Verdict expression unchanged. A strip that never re-publishes still reds: then the before-settle reports
  `UNSETTLED why=pass-ran` (or no-pass) and the samples are what they were.
- FIXTURE_FLAKES §1e gains a dated paragraph naming the before-sample and the `leg=` token. No spec pins the line.

### ALIGN
- Shared place, one home: `vacate_settle` (dock.rs tail, DOCKVAC block) — callers: `dock::selftest` leg 6 only (two
  calls after this change). `strip_rect` (dock.rs:698) — callers unchanged (`strip::TENANTS`, `vacate_settle`).
- Caller-only lines: the two call sites at dock.rs:1431 and :1435.
- Private copies deleted: none made (no second settle loop).
- Laws: LAWS §5 (the wait is reported, never gated on; no PASS/FAIL token on the settle line); B94 line-neutral;
  witness-gated as before.

### How it is shown
- Five tip runs after the change: DOCK line and `leg=before` / `leg=after` settle lines; DOCK's rate against arm D and F.
- Go-red: `leg=before` replaced by a bare `SLOT.packed()` again (= the tip before this change, i.e. the bt runs).

### Measure of section 12
Independent read-only measurer (a61ac6e6cc46f131e): `MEASURE: PASS`. Corrections taken:
- The mechanism text was wrong on the cause: the declined-PAINT arm (dock.rs:903-906) latches `[dock] paint declined
  ... -> OWED` and that line is in no capture. The slot kept its old rect because (a) the pass declined at the silent
  `panel_snapshot` refusal (dock.rs:844-847, LOCKFIX B1), after `settle(.., true)` had already printed `census tiles=9`
  (fits i1 and dw1), or (b) no pass reached `compose` at all (f3: no `[dock]` line for the fixture's creates or closes).
- "400 s in it is not" is contradicted by f3 (late DOCK, red, the no-pass variant): F reads 3 PASS / 1 FAIL. The start
  time is stated as a tally, not a cause.
- i3 (green, `folds=0`, no reconcile between the closes and the verdict) is UNDECODED on the wire; not claimed.
- Doc edits in place (line-neutral): dock.rs DOCKVAC block (format with `leg=`, "after-sample" wording), FIXTURE_FLAKES
  §1e format line (:971) beside the new paragraph; the before line carries a same-line DOCKVAC2 comment.
- The proof reports the `leg=before` outcome of every run. A COMP_GATE held past the 250 ms budget still reds the leg
  (`UNSETTLED why=no-pass`), honestly.

### Amendment after the review of 08cb0bb91 (2026-12-14; directed by the coordinator, no separate MEASURE)
- The verdict reads the settle outcome: `vacate_settle` returns `(rect, settled)` and
  `vacate_ok = before_ok && after_ok && rect_before != 0 && rect_after != rect_before` (was
  `rect_before == 0 || rect_after != rect_before`, which passed an unpublished slot and an UNSETTLED sample).
- Between folds the fixture parks one tick (`sched::sleep_ticks(1)`, both arches have it) instead of a
  `DOCKID_FOLD_SPIN_MAX` `spin_loop`.
- Both edits line-neutral (same-line folds; the five spin lines become five park lines).
