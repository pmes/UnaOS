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

## ./arroyo check (check.txt)

`cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` at fd08fb354, clean tree, whole, to its end (17:40 to 19:29 UTC
2026-12-02): rc=1. Kernel cfg coverage OK, 98 of 98 legs rc=0. GATE-HOSTTESTS green this run (both host-suite
workspaces). Red, each inherited and none touching this change: GATE-FAMILY (families `current`, `release`,
`sample` — none is in syscall.rs's change; the same red is on exec-readside's check), GATE-ROOTS
(crates/user-linux-rust), gate=status (`status-check ... -> FAIL`), gate=deps (`deps-audit --check: 90
crates, 25 failing`). `GATES: 25 run 23 green`. Note: aarch64 has an unrelated `sched::worker_cpu_apart()`
(B1136, a different job); the x86 helper is a private fn of syscall.rs and GATE-FAMILY does not list it.
