# EXITSTACK (SR10239) — design: closing a window does not paint

Base: exec-exitstack off exec-apstack eafed61c1 (a2042ab18 + SR10238 APSTACK). Line refs are at that base.

## 0. The ONE place, and every caller that reaches it

**"Repaint after a window closes" is owned by ONE cell and ONE taker in `video/wm.rs`:**

- `CLOSE_PASS_OWED` (new `AtomicBool`, x86 + `wc`), armed by `close_pass_owe()` at the two places that used to
  composite inline: the tail of `wm::close` (wm.rs:2691, `composite(); winid_close_hooks_run(..)`) and the tail
  of `wm::close_owner` (wm.rs:2824, `composite(); n`).
- Its taker `close_pass_run()` is one line added to `pace_service`'s first line (wm.rs:1944), beside the
  existing `close_owed_run()` (CONTINUE-CLOSE-DRAIN B1129). `pace_service` is called from
  `desktop_uefi::desktop_app_service` (desktop_uefi.rs:708) on every pass of the x86 `usb-pump` task
  (main.rs:5999, ~1 kHz, its own 32 KiB stack `PUMP_PATH_STACK_SIZE`, interrupts ON, no wm lock held). That pass
  already composites on this lane for the same class of reason (`pace_service`'s tail drain, `close_owed_run`).
- The SECOND existing taker is unchanged and stays the backstop: `close`/`close_owner` already queue the vacated
  boxes as deferred desktop damage (`reclaim` -> `erase` -> `DEFER_N`, plus `damage_intersecting` on survivors and
  `request_full_present`), and `service_damage` (wm.rs:4029), reached from `Screen::flush` on the render task,
  composites whenever `DEFER_N != 0` (the WC-L liveness rule). So if the pump's DESKAPP step is parked
  (`singleton_step_go`), the close still reaches the glass at the render lane's next pass (input or the 250 ms
  `Event::Timer` pulse) — the same bound `close_owed_run` already lives with.
- Builds with no pump host (aarch64, x86 without `wc`): `close_pass_owe()` returns `false` and the caller
  composites at once, exactly as today. This is the `close_owed_host()` split that CONTINUE-CLOSE-DRAIN /
  CLOSE-DRAIN-ARM already use; no second mechanism is invented.

**"Save window prefs after a close" is owned by the existing `video/winmemory.rs` queue + `winmem-flush` worker
(INPUTSTALL M5, B429).** Today `winmemory::closing` (from `wm::close`, wm.rs:2656) calls `save` -> `kick()`,
which `spawn`s the flusher (or, with no worker core, runs `flush_once` = a prefs/FAT write INLINE) without
looking at the interrupt state — on the reap and exit paths that is a spawn (heap allocation) or a FAT write
with IF=0 on the teardown stack. `closed_rows` (from `close_owner`) already uses `kick_queued()` (spawn only with
interrupts on; else leave it queued) — but nothing then takes a queue a masked close left behind until the next
window create (`note`) or drag end. Change: `closing` queues with `save_frame` and calls `kick_queued()` like
`closed_rows`; `close_pass_run()` calls `winmemory::kick_queued()` after its composite (pump, IF on), so a write
a masked close left queued is flushed by the same worker, ~1 ms later. Saved bytes are the same
(`app.<name>.window.frame` = the outer frame read before the row is freed); only who triggers the worker moves.

### Every caller that reaches `wm::close` / `close_owner` / `composite_inner` / a prefs save from teardown, exit,
kill, a syscall, an interrupt handler or scheduler context

| # | arch | path | stack, size | IF | lock held at the close/composite | after this fix |
|---|---|---|---|---|---|---|
| 1 | x86 | `sched::exit` (sched.rs:3691; SYS_EXIT, SYS_THREAD_EXIT last holder, `ring3_fault_kill`, a kill reaching `kill_check_current`) -> `user_space_release` (2879) -> `term_release_edge` (8887) -> `memory::free_user_space_by_cr3` (memory.rs:1106) -> `syscall::win_close_slot` (syscall.rs:4766, WINDOWS released before the loop) -> `wc_shim::destroy` -> `wm::close` | the dying task's own kernel stack, `TASK_STACK_SIZE` 16 KiB (+8 KiB guard span, unmapped guard page) | 0 (exit disables first) | none (WINDOWS dropped; `close` takes and drops TABLE, raises/drops a DrainBarrier, then composited) | no composite, no spawn: owes the pass |
| 1b | x86 | ring-3 single-step: `popfq` sets TF from CPL3 (gdt.rs:43-49) -> #DB -> `debug_handler` (interrupts.rs:656-660), installed on the #DB IST (interrupts.rs:350-353, `DB_IST_INDEX` 2) -> `swapgs` -> `ring3_fault_kill` (464) -> `sched::terminate` (sched.rs:8848) -> `exit` -> the whole chain of 1 | **the per-CPU #DB IST stack, `IST_STACK_SIZE` 8 KiB** (gdt.rs:77-78, "leaf, GS-free handlers"), NOT the task stack: `ring3_fault_kill`'s own doc ("on the faulting task's own kernel stack (TSS.RSP0)") is true for every vector except #DB | 0 | none | FIXED HERE as its own change (2b): `ring3_fault_kill` moves onto a fresh frame at the top of the faulting task's own slab before `terminate` when RSP is not inside that slab (the `stackguard::on_kernel_fault` precedent, stackguard.rs:208-221) |
| 2 | x86 | `sched::run` READY arm / `park_blocked` PARK_SLEEP -> `reap_killed` (6586) -> same chain as 1 | scheduler context on the AP's static stack, 64 KiB since SR10238 (BSP: firmware stack, >=128 KiB) | 0 | none | same |
| 3 | x86 | 1/2 -> `free_user_space_by_cr3` -> `wm::focus_release` (wm.rs:3510) | as 1/2 | 0 | none | unchanged: composites only if the dead owner still holds a wm row; #1 closes every row `WINDOWS` names, so this composites only for a wm row outside `WINDOWS` (none known); measured by the exit witness, which covers it |
| 4 | x86 | `sys_win_present` / `sys_win_present_rows` -> `wc_shim::present*` -> `wm::present_*` -> `composite` | the presenting task's 16 KiB kernel stack | 0 (`IrqGuard::mask_save`, WCPAR: WINDOWS released before the pass) | none | unchanged (a present paints by design); its depth is MEASURED here (life= column, section 1) |
| 5 | x86 | SYS_WIN_CREATE / SYS_WIN_MOVE -> `wm::create` / `move_to` -> `composite` | task 16 KiB | per verb | none | unchanged; measured by the same life= column |
| 6 | x86 | `wc_close_click` (syscall.rs:6430, the close disc) -> `close_owner` | render task, 32 KiB | 1 | none | unmasked: paints at once, as before (amendment 2) |
| 7 | x86 | `session_end_processes` (28655), `end_bus_row` (32582) -> `close_owner` | the caller's task (render / bus service) | 1 | none | unmasked: paints at once, as before (amendment 2) |
| 8 | x86 | kernel windows: dialog, appswitch, activity, helpwin, instgui, player, login, dock, splash, fbcon, uvc, `close_owed_run` -> `wm::close` | render task 32 KiB or pump 32 KiB | 1 | none | unmasked: paints at once, as before (amendment 2) |
| 9 | x86 | `winmemory::closing` (from #1, #2, #8) -> `kick` -> `spawn` / `flush_once` | the closing stack | as caller | none | queues; `kick_queued` (IF-gated); the pump taker kicks |
| 10 | x86 | IRQ handlers (`extern "x86-interrupt"` in interrupts.rs, stackguard.rs, ec, dwi2c, kepler_vblank, nvme, xhci) | IST/current | — | — | none of them calls `close`, `close_owner`, `composite` or `focus_*` (grep); unchanged |
| 11 | aarch64 | `sched::exit` (aarch64/sched.rs:5046) -> `uslots::teardown_user_slot` (boot.rs:955; Orin: mmu_tegra_el0.rs:1000-1033) -> `syscall::clear_handle_row` (4442) -> `win_close_asid` (12734) -> `wc_shim::destroy` -> `wm::close`, then `close_owner` (4551) | dying task's 16 KiB stack (redzone fill, no guard page) | 0 (`mask_irq`) | none | UNCHANGED: no host (`close_pass_owe` false) -> composites at once. Not measured at runtime here (QEMU `virt` has no EL0 task; raspi4b is the Pi seat's leg). OPEN, to QUEUE |
| 12 | aarch64 | `retire_killed` (aarch64/sched.rs:4992) -> same | scheduler stack: secondary `SEC_STACK_SIZE` 64 KiB, core 0 linker stack 512 KiB | 0 | none | UNCHANGED, as 11 |
| 13 | aarch64 | `wc_close_click` (14041), `session_end_processes`, `end_bus_row` -> `close_owner` | render / caller task | 1 | none | unchanged |

Fixtures call `close` / `close_owner` from the `tests` worker (unmasked). Found by READING every close call that
is followed within 25 lines by a glass read (`read_pixel`, `vacated_points`, `sample`): `vacate_selftest`
(wm.rs:22110, both legs: the close, then `vacated_points`), `retile_selftest` (wm.rs:23322: `close(wa)`, then
`read`/`vacated_points`), `closeiso_selftest` (wm.rs:22983: `close_owner(ASID_APP)` then `focus_changed(0)`, which
damages and composites, then `sample`). These "truly need the screen repainted before they return" because they
sample glass synchronously: each gets one explicit `composite()` right after its close (same line, line-neutral).
All three are reached only from `reopen_selftest` (wm.rs:22007), whose one caller is aarch64 (aarch64/syscall.rs:15471),
where `close` still composites at once — so today they are unchanged in effect; the explicit pass keeps them true on
any host. `reopen_selftest`'s own reads follow a `create`+`present` (composites). `desktop_uefi::move_vacate_probe`
closes AFTER its reads. `[wc-fv]` and `[winid] selftest` (in the lane) read nothing from glass after a close. The
lane's verdict diff (section 3) is the second, independent check of this list.

Known limitation, same as the existing `close_owed_host() -> true` (wm.rs:33684): on an x86 + `wc` boot that
declines the two-core split (fewer than two online cores, `framebuffer_addr == 0`, or `rast`; main.rs:1501-1527)
there is no usb-pump, so the owed pass is taken by `service_damage` on the BSP inline loop's flush (DEFER_N) and a
masked close's prefs write waits for the next `kick_queued` (a create's `note`, a drag end). Stated, not changed.

## 1. The measurement

Temporary witness (removed before the fix commit, kept as `witness.diff` in the evidence):

- `stackguard::probe_begin()` / `probe_end()` on the CURRENT stack, chosen by CONTAINMENT and skipped when none
  matches: RSP must lie in `[floor+256, top)` of exactly one of — the current task's slab usable span
  (`base+STACK_GUARD .. base+len`), this AP's static stack (`ap_guard_bounds`), the BSP painted span
  (`BSP_PAINT_LO .. BSP_TOP`). An IST or any other stack: no paint, the line says `kind=other`. `begin` records the
  lifetime high (paint scan), then repaints `[floor, RSP-256)` with that stack's paint byte (task: `STACK_POISON`
  0xAB; AP/BSP: `PAINT` 0xC5) using an in-function `rep stosb` with RSP read in the same function (no call frame
  below the margin). Safe: nothing lives below RSP (IF=0 at exit/reap; with IF=1 on the pump an IRQ frame below
  RSP is live only while the painter is paused). `end` scans up from the floor for the first non-paint byte =
  the deepest point SINCE begin, then RESTORES the lifetime reading: if the lifetime high H0 exceeds the probe's
  high Hx, `[top-H0, top-Hx)` is written non-paint (0), so `[stack] ap-room`, `room kind=apN`, STACKHIGH and
  `tests stackroom` read the max as before.
- Sites: `sched::exit` (user tasks: `user_cr3 != 0`): begin before `user_space_release`, end after it ->
  `[exstk] exit tid= name= size= life=<lifetime high before exit> entry=<top-rsp> high=<since begin>`.
  `reap_killed`: begin at entry, end after `user_space_release` -> `[exstk] reap cpu= tid= size= entry= high=`.
  `wm::close` and `close_owner` (x86): `[exstk] close win=|owner= tid= kind=task|apN size= in=<top-rsp at entry>
  out=<high since the last begin at return>` (meaningful on the exit/reap/taker paths, which armed a begin).
  After the fix also the taker: begin/end around `close_pass_run` -> `[exstk] svc tid= size= entry= high=`.
- Lane: `UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1 CARGO_BUILD_JOBS=6 ./arroyo test 900`
  (apstack's run.sh/window.sh, re-pointed). It already exits windowed apps by themselves: `winx-app`, `WINX3`,
  `winx7-app`, `dmg-owner` (`[task] terminate ... cause=exit windows=1`, 4 per run in apstack w3/f2/f3), and kills
  aether/VUG/STAT/PULSE (reap or own-stack exit). No fixture is added.
- One QEMU at a time (`pgrep -a qemu`, wait), `uptime` at start and end, each run to its completion marker
  (sidecar `completion=complete`).
- Before: >= 2 witness runs on the base. After: >= 1 witness run on the fixed tree. Numbers per site: max and
  every windowed exit. The exit path must drop by about the composite chain (apstack measured the reap at
  ~15.5 KiB from reap entry to its deepest point).

## 2. The fix

1. wm.rs `close`: `composite();` -> `if !close_pass_owe() { composite(); }` (same line, line-neutral).
   `close_owner`: same. Everything before it (TABLE free, DrainBarrier drain, `place`, `reclaim`, `pool_trim`,
   `close_flight_end`) and after it (`winid_close_hooks_run`) is unchanged and in the same order.
2. wm.rs tail: `CLOSE_PASS_OWED`, `close_pass_owe()` (x86+wc: store true, return true; else false),
   `close_pass_run()` (swap false -> `composite()` -> `winmemory::kick_queued()`), called from `pace_service`'s
   first line. A close arriving during the taker's composite re-arms the cell (swap before composite). A taker
   composite that declines on `COMP_GATE` leaves `COMP_PENDING` + the damage on the table exactly as today's inline
   composite would (holder re-run / `service_damage`).
3. winmemory.rs `closing`: `save` -> `save_frame` + `kick_queued()`; `kick_queued` becomes `pub(super)`.
4. Permanent detector (section 3 of the brief): `stackguard::exit_room_begin()/exit_room_end()` around
   `user_space_release` in x86 `sched::exit` for user tasks, ONLY when RSP is inside the current task's slab (the
   containment rule above; after 2b that is every exit) — the same repaint-and-scan as the witness, always on
   (not `witness`-gated; one <=16 KiB fill + scan per user task exit). Prints
   `[stack] exit-room task=<name> tid=<t> high=<b> of <size> site=exit (within a quarter of the guard)` when the
   exit path came within a quarter of the stack (high > 3/4 size) and is deeper than any exit said before
   (one global peak). In a `witness` build the lifetime high is restored after the scan (bytes between the
   lifetime high and the exit high are written non-paint) so STACKHIGH / `tests stackroom` read what they read
   today. `[stack] ap-room` (SR10238) is kept as is. The guard page, the guard span and the switch-out check are
   untouched.
2b. interrupts.rs `ring3_fault_kill`: if RSP is not inside the current task's slab (the #DB IST case, 1b), call
   an `extern "C"` tail (`ring3_fault_kill_on_slab(vec, err, rip, cr2)`, args in rdi/rsi/rdx/rcx) on a fresh frame
   at `((base+len) & !0xF) - 64` of the task's own slab, as `stackguard::on_kernel_fault` does for an overflow. The
   slab holds nothing live: the task was at CPL3 (its kernel stack is empty between syscalls), IF=0 (interrupt
   gate). Every other vector already arrives on RSP0 inside the slab and takes the unchanged path. The kill line,
   `terminate`, the cause and the toast are unchanged. The #DB IST is then free again for the next #DB on this core.
5. Not changed: aarch64 behaviour (no host), x86 non-`wc`, present/create/move paths, the AP stack size.

If after the fix any teardown stack's measured worst case is still above 3/4 of its size (task 12288 of 16384;
AP 49152 of 65536; pump 24576 of 32768), the chain and the numbers are stated and dealt with in this arc.

## 3. How it is shown

1. Witness numbers before / after (section 1), exit path depth per windowed exit; the drop compared with the
   composite chain. The #DB path (1b): the lane has no ring-3 #DB KILL (U2-0a's TF+SYSCALL lands at CPL0 and is
   resumed, `db_resumed=`; the apstack captures carry no `RING-3 FAULT ... vec=1`). So a boot-path fixture beside
   U2-0a, on the same entry point the lane executes (main.rs:950-963, after `await_u2_0a_verdict`): a ring-3 blob
   entry `unaos_user_tf_ring3` (`pushfq; or [rsp],0x100; popfq; nop; jmp 1b`) spawned as `u1b-tf-ring3` (named into the U1b family so x86-fat.spec's ring-3-kill FORBID stands unchanged) -> CPL3 #DB
   on the IST -> 2b's move -> kill. `record_ring3_kill` counts it by name (`U2_0B_KILLED`, off the U1b counter, as
   U2-0a does); verdict `:: U2-0b: ring-3 #DB kill ran its teardown on the task slab -> PASS (killed=1 moved=1) ::`
   where `moved` counts 2b's switches (one line `[stack] ring3-kill vec=1 off-slab -> task slab` per move). Go-red:
   with 2b's move disabled the verdict reads `moved=0` -> FAIL (one QEMU run, mutation, then restored). The window
   teardown on that path is then the exit path of #1, bounded by #1's numbers.
2. The lane's verdict lines before and after: every `-> PASS|FAIL` / `PASS ::|FAIL ::` line multiset-diffed
   between the base runs and the fixed runs; the close / focus / compositor lines listed with before and after:
   `[closemin] close-scope`, `APPQUIT`, `PULSEQUIT`, `WINMEMORY` (`close_save=`), `[winid] selftest`, `APPMENU`,
   `DOCKID`, `MENUDROP`, `WINMENU`, `[wm-act] focus-release ... route=self-exit`, `:: wc-x86: input focus`,
   `[wc-j] vacate`/`retile` if present, `[wcser]`, `[comp2]`, `[wc-h]`, `WINX-*`, `[task] terminate` windows=.
   A line that goes red because a fixture samples glass synchronously gets its explicit `composite()` (section 0).
3. Three complete full-wall runs after the fix with no `[stack] OVERFLOW` (task or ap) and no `KERNEL PANIC`;
   `[winmem] save ... on=close` still printed where the base printed it.
4. Artifact: `LC_ALL=C grep -a -o -F 'site=exit (within a quarter'` = 1 on the built kernel.elf; the witness
   token `[exstk]` = 0 in the committed build.
5. `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole, clean tree: rc, 98 kernel cfg legs, every red gate
   with its own lines; inherited reds named (GATE-HOSTTESTS, GATE-FAMILY, GATE-ROOTS, status, deps).
6. LEDGER SR10239 beside SR10238; QUEUE line for #11/#12 (aarch64) and anything else left open; evidence under
   docs/dev/evidence/wave36-local/exitstack/.

MEASURE: PASS (independent read-only Opus agent, 2026-12-01, second round; the first round FAILED on the missed
ring-3 #DB kill on the 8 KiB #DB IST, now row 1b / fix 2b / fixture U2-0b; its notes: U2-0b's task has no window, so
the windowed close on the moved frame is bounded by #1's exit numbers; the inline-loop limitation is the one
`close_owed_host` already has; row 3 is covered by the exit witness; aarch64 #11/#12 open — redzone, no guard page).

## 4. AMENDMENT after the first measurements (runs w1 base, a1/a2 fix, all complete, witness on)

Measured (exit path = `[exstk] exit high=`, the depth of `user_space_release` from its start; life = the task's
lifetime high before its exit):

| run | winx-app | WINX3 (bg-user) | winx7-app | dmg-owner | deepest reap (AP) | svc taker (pump) |
|---|---|---|---|---|---|---|
| w1 base | exit 12752, life 15936 | exit 13848, life 15088 | exit 6240, life 4464 | exit 13848, life 12312 | 14056 | — |
| a1 fix | exit 6240, life 16384 (floor) | exit 6240, life 14752 | exit 6240, life 12824 | exit 6240, life 12824 | 6928 | 15440 of 32768 |
| a2 fix | exit 6272, life 16384 (floor) | exit 6280, life 15608 | exit 6280, life 12832 | exit 6280, life 4472 | 6928 | 15440 of 32768 |

The exit path dropped from 13848 to 6280 (-7568 B, the close's composite). But the SAME 16 KiB stack also carries
the task's syscalls, and SYS_WIN_CREATE's first composite (chrome text shaping, row 5) reached 15936 on the base and
past the usable floor into the absorber in both fix runs (`:: STACK: task=winx-app overflow guard hit sp=0x411abb0 ...
entered ::`, a2:2090, during `SYS_WIN_CREATE`, `compose_us=12147`). So the teardown stack's worst case is not within a
quarter, it is at its end, and the cause is a syscall that composites on it — rows 4/5, which this arc does not move
(a present paints by design).

2c (added). `sched.rs`: ring-3 tasks (`spawn_user_inner`, `spawn_user_thread`, the two `alloc::vec![0u8;
TASK_STACK_SIZE + STACK_GUARD]` sites, same line) take `USER_STACK_SIZE = 32 KiB`, RENDSTACK's right-sized road with
the measurement beside it; TASK_STACK_SIZE (every kernel task) is untouched. The render and usb-pump stacks that run the
same composite chain are 32 KiB. Cost 16 KiB of heap per live ring-3 task/thread. The `exit-room` threshold follows
the size (3/4 of 32768 = 24576). A third witness run (a3) on 2c measures the lifetime highs on 32 KiB; if any ring-3
task is above 24576 that is stated and dealt with.

Not changed, recorded: `u7x-launch` (a 32 KiB kernel launcher, U7XSTACK) reads a lifetime high of 28832 (base w1) /
29344 (a1, a2) of 32768 when it closes windows — the same on base and fix, not a teardown stack; to QUEUE.

MEASURE: PASS (third round, 2026-12-01, on amendment 2c; condition: a3 shows every ring-3 lifetime high at or under
24576 of 32768, else stated and dealt with; notes: state the peak concurrent ring-3 tasks for the heap cost; aarch64's
16 KiB ring-3 stack (aarch64/sched.rs:3804/3819, no guard page) runs the same create composite — on the aarch64 QUEUE
line; the fixture name is `u1b-tf-ring3` in code, spec and design).

## 5. AMENDMENT 2 — the deferral is for a MASKED caller only (after runs a3, f1, f2)

Finding: `:: APPQUIT: app=quarry ... bar_named=false ... :: FAIL ::` in a3, f1, f2 (1 of 6 base runs: exitstack w1).
In f1 the line before it is PULSEQUIT's menu Quit closing win 3 (an UNMASKED close on the tests worker); APPQUIT's
`focus_and_bar` (winmenu.rs) then runs `focus_changed` + its own `composite()` and reads the bar model — a composite
that DECLINES on COMP_GATE when the pump's owed close pass holds it, so the bar does not name quarry yet. An unmasked
caller that used to own the pass now races the service lane: the glass converges (the holder re-runs), but every
caller that composites or samples right after a close sees a declined pass.

Change: `close_pass_owe()` owes the pass only when the caller has interrupts masked (`arch::irqs_masked()`); an
unmasked caller composites at once exactly as before. Every teardown caller is masked (rows 1, 1b, 2: `exit` disables
first, the reap is scheduler context IF=0, the ring-3 kill is an interrupt gate), so the teardown stacks keep the
measured drop (a1-a3); every interactive close (rows 6-8, fixtures) is byte-for-byte today's behaviour, and the three
fixture `composite()` additions are dropped (no longer needed). This is the house rule already in the tree for the
same hazard: `zoom::kick` ("a masked caller owes") and `winmemory::kick_queued` (spawn only with interrupts on).
Shown by: a4 (witness) and f1..f3 again on the committed tree.

MEASURE: PASS (fourth round, on amendment 2; notes: a masked close that loses the row to another closer queues its save
without owing the pass, and the other closer kicks or owes it, so the queue is still flushed; a masked teardown close
followed at once by an unmasked caller that composites and samples can still see a declined pass — look there first if
such a line goes red; rows 6-8 now read "unmasked: paints at once").
