# REVIEW: scheduler changes on exec-selfhost, 42973db1a (A) and f4b9d48e0 (B)

By reading only. Nothing was built, booted or tested. Line numbers are at `f4b9d48e0`; paths are under
`unaos/crates/kernel/src/` unless given in full. `sched.rs` means `arch/x86_64/sched.rs`.

## Verdict

- **A (the interrupt window in `run`): YES.** The window is the same context as the idle arm, which already takes every interrupt there. The
  cures M1, M2 and the LOW ones can follow the first boot.
- **B (the core given up at a call's end and inside a commit): YES WITH CURES.** Before the first boot tree: M3 (one line) and M4 (a stack
  figure). B has not been booted by anyone, so it needs its own `tests` run first. M5 and M6 can follow.

HIGH: 0. MEDIUM: 6 (A: 2, B: 4). LOW: 9.

## HIGH

None found.

## MEDIUM

**M1 (A). A sleeper can still be very late beside slow calls: ticks are lost while interrupts are off.**
`sched.rs:3790` (deadline = this core's `ticks` + n), `sched.rs:6868` (`drain_due_sleepers` compares with the same count),
`interrupts.rs:724` (`note_tick` adds one per interrupt).
The local APIC keeps one pending timer interrupt per vector. If a call runs masked for 50 ms, the window delivers one tick, not 50. A
`sleep_ms(20)` beside a program making such calls back to back then needs about 20 rounds, not 20 ms. RUNS2.txt shows masked spans up to 57 ms.
Older than A, but A's cure is complete only when the rounds are short, as they are in `sleepwake`.
Shows as: late input, late watch tasks, sleeps many times too long under a compiler run; `sleepwake` stays green.
Cure: at the loop top, credit the missed ticks from the ms/TSC clock, as `tickless::idle_exit` does for idle (`sched.rs:9091-9104`).

**M2 (A, test). `sleepwake` can pass without having produced the fault.**
`linuxabi/sleepwake.rs:71`: `pass` looks only at `worst[0]` (open). `shut_ms` is printed and not judged. If another task with interrupts on shares
that core, the ticks arrive through it and both turns are short; the line still says PASS.
Cure: require `shut_ms > bound` for each core; otherwise print SKIP or FAIL with the reason "fault not reproduced".

**M3 (B). With the park table full, a killed program can be reaped while it holds the commit ticket.**
`linuxabi/sys.rs:521-526` opens interrupts whether or not `kept()` got a slot. The table has 64 slots (`drivers/block.rs:5589`, full case 5705-5708);
there can be 96 Linux tasks (`linuxabi/thread.rs:35`). Without a slot `park_keeps` is false, so a tick taken in that window can preempt the task,
and with its kill armed `sched.rs:6559-6561` reaps it. It then owns the UnaFS ticket (`fs/unafs.rs:4663-4668`) and its process's lock.
`reap_killed` (`sched.rs:6630-6687`) does not give the ticket back, which the doc at `drivers/block.rs:5763-5764` says in words; `release_dead`
(`fs/unafs.rs:4583`) is reached through `sync::release_task`, not from there.
Shows as: every UnaFS access answers Busy until reboot, after a kill or Log Out under a heavy many-thread build. Rare.
`diskwait::pause` (`fs/diskwait.rs:112`) already makes the right test; the window before it does not.
Cure: in `between()`, return before `enable()` unless `current_id().is_some_and(park_keeps)`. Also worth having: ticket release in `reap_killed`.

**M4 (B). Interrupts are now taken at the deepest point of the task's kernel stack.**
`fs/unafs.rs:6477` calls `breathe` under syscall -> VFS -> UnaFS commit -> write phase -> `write_staged` -> adapter. A user task's kernel stack is
32 KiB (`sched.rs:100`, allocated at 2747). Before B this path ran with interrupts off to its end, so no handler frame was put on it there. Now the
timer handler (`interrupts.rs:709-792`: profiling sample, deadman, overdue probe with its prints, `timer_preempt`) and the device handlers go on top.
I have no figure for the depth, so this is a question, not a found overflow. The tree's own note gives 28,792 B for one store path
(`sched.rs:10530`), which is why store tasks have 48 KiB (`sched.rs:10726`).
Shows as: a stack-guard fault during a large save, sooner on a real machine, where more device vectors are live.
Cure: read the painted stack's high-water mark after `writeyield`; if less than about 8 KiB is left, give Linux tasks `STORE_STACK_SIZE`.

**M5 (B). The ticket is held longer, and those who wait for it do not sleep.**
The comment at `fs/unafs.rs:6477` says a waiter "waits asleep". It does not: `ticket_wait`/`ticket_take` (`fs/unafs.rs:4545-4574`) loop on `hlt`
(4534) while staying the runnable current task, and a masked caller gets Busy at once (4531-4533, 4554, 4570).
(a) On the holder's core, a waiter of the same priority uses its whole 4-tick quantum in every round. A waiter of higher priority keeps the holder off
until ageing lifts it (`AGE_TICKS` 16 a level). The wait is bounded at 1500 ms, then Busy.
(b) Other Linux programs run masked, so each time they meet the ticket they get Busy at once. B makes that meeting more likely, because the holder now
gives the core up with the ticket held.
Shows as: slower commits, more busy retries, now and then a refused read or save in the desktop during a build.
Cure: when unmasked and in a task, `sleep_ticks(1)` in place of `hlt` at 4534; correct the comment.

**M6 (B). 10 ms is when a slice may end, not a bound on it.**
`breathe` runs only at a call's end (`linuxabi/mod.rs:738`) and before a device write in the write phase. Nothing gives the core up in the first MOUNT
hold (staging), in one run of up to 128 blocks = 512 KiB, in the flush, in the SHA-256 pass over every staged block
(`unaos/libs/fs/unafs/src/fs.rs:911-937`), in the second hold, or in a commit that does not go through the split path.
Shows as: `writeyield` may stay red against its 50 ms bound on a slow disk. RUNS2.txt (A without B) had 108, 44 and 67 ms.
Cure: `breathe` before the flush and every N blocks of the read-back pass; measure before promising a bound.

## LOW

- **L1 (A)** `sched.rs:6315-6316`: "From here through the switch we keep IF=0" now stands above the window, which contradicts it. Move it below 6327.
- **L2 (A)** `sched.rs:6324` precedes the `cld` at 6329. A handler could then start with whatever DF the last
  switch left. I did not look at whether the compiled handlers clear it themselves. Put `cld` before the window.
- **L3 (A)** A tick that was pending through a task's masked span is now taken with no current task, so it is booked on the scheduler:
  `sync.rs:599-623` (`pump_core_hold`, word `sched:switch`, `sched.rs:7947`), `hidstall.rs:2096`, `prof::sample_tick`. The hold census stops naming the
  task that caused the hold. Cure: keep the last task's name per core and use it when `current` is null.
- **L4 (A)** Interrupt time in the window is booked neither as busy nor as idle. Small; matters only in an interrupt storm.
- **L5 (A, test)** `SHUT_WINDOW` (`sched.rs:6302`) is one flag for all cores: each shut turn takes the window from every core for 600 ms, core 0
  included. Make it a core number.
- **L6 (A, test)** `sleepwake.rs:62` leaves out core 0 and the caller's own core, and gives FAIL, not SKIP, when no core is left (`cores > 0`, line 71).
- **L7 (B)** `sys.rs:525-532`: the tick taken in the window may preempt, and `pause()` then yields again at once: two turns lost for one breath. Skip the
  yield if `slice_us()` is small again.
- **L8 (B)** `sched.rs:3680-3691`: `slice_us` was put between `yield_now` and its doc comment, so `slice_us` now carries that text and `yield_now` none.
- **L9 (B)** The comments at `sys.rs:503-505` and `unafs.rs:6477` ("only the ticket is held") leave out the process's lock, the descriptor's turn and
  the park scope, which are held too.

## The questions

**1. State of the core in the window (`sched.rs:6323-6327`).** The scheduler's own stack, as in the idle arm (6612). No lock is held. The switch-back is
complete before the loop top: accounting 6519, stack guard 6530, FPU saved 6532, `current` = 0 6534, priority idle 6535, tid 0 6539, park action consumed
6543, task requeued, parked, dropped or reaped 6549-6571. The previous task's registers were saved inside `switch_context`, so it is whole before any
queue can show it; I see no way for A to put one task on two cores. The timer cannot preempt there: `timer_preempt` returns on a null `current`
(5519-5520), before it looks at the preempt-off count. That count can be nonzero if a task yielded inside such a span; it has no effect in the window.
A wake IPI in the window is not lost: the push comes before the poke, and the pop comes after the `cli`.

**2. Is one `sti; nop; cli` enough?** By the architecture, yes: the shadow covers the `nop`, and a pending interrupt is taken at the boundary before `cli`.
Under KVM the interrupt-window exit gives the same; TCG ends the block after `sti`. Several pending vectors are taken one after another, each after the
last `iretq`. Handlers use interrupt gates, so the depth is one, plus an NMI on its own IST stack (`interrupts.rs:831`, no locks). An SMI can at
worst put the tick off by a round. What the window does not repair is lost ticks (M1).

**3. Cost.** Without a pending interrupt, a few cycles a round. There is no cap on interrupt work between two tasks, but it is the same exposure as any
task with interrupts on. The device handlers I read are short: NVMe (`drivers/nvme.rs:1103`), i8042 (`interrupts.rs:1308`), the EC's SCI with a storm guard
(`drivers/ec.rs:1380-1410`), the touchpad (`dwi2c.rs:2322`), the Kepler vblank with a storm cap (`kepler_vblank.rs:1229`, start only).

**4. What relied on "no interrupts between two tasks".** Spinlocks: none is held there. Per-core data: see 1. FPU: saved before the window. TSS.RSP0 and the
syscall stack still name the previous task's stack, which may be freed, but the CPU does not use them for an interrupt taken in ring 0; same in the idle
arm. CR3 is still the previous task's root, also as in the idle arm; a reaped task goes to the kernel root first (6553-6557). TLB requests are answered
sooner than before. Only the bookkeeping in L3 relied on it.

**5. B.** *Locks.* At a call's end, none. In the write phase: the ticket, the process's lock, the descriptor's turn and a park scope; not MOUNT, and no
preempt-off hold at that line. Waiters for the process's lock yield (`linuxabi/fd.rs:160-167`), so I found no spin deadlock. The one plain
`root.lp.lock()` (`linuxabi/mod.rs:1018`) is on a process that has not started. AHCI disk loans are taken inside the command with preemption off
(`ahci.rs:1301-1310`), after the breath.
*Atomicity.* The staged blocks are free in the committed tree, the root is not written in this phase, others wait for the ticket or restart, the disk's
identity is looked at again after the yield, and the flip refuses if anything moved. A kill is held off until the commit ends, except in M3. I found no
state in which half a commit becomes visible.
*Clock.* `slice_us` (3685) reads this core's TSC against the start set at dispatch, masked. No other core's TSC is involved. SMI and interrupt time count
into the slice, which only ends it sooner.

**6. aarch64.** Neither commit touches an aarch64 file, and the hook in `unafs.rs` is behind `target_arch = "x86_64"`, so by reading that side builds as
before. Its loop has the same shape: `dispatch_next` returns masked (`arch/aarch64/sched.rs:5442`, 5586) and the busy round never opens. But its `yield_now`
(4497) and `sleep_ticks` (5200) unmask always, where x86 restores the caller's state (`sched.rs:3712`). So a pending tick is taken as soon as a yielding
task resumes, and the x86 fault does not arise by that road. The other side of it: a masked caller on aarch64 comes back unmasked, a separate matter
that these commits do not change. There is no `linuxabi` on aarch64.

**7. `tests sleepwake`.** Without the cure and with the two tasks alone on the core, the open turn would last as long as the shut one (615 ms in the given
run): FAIL. It can pass for the wrong reason: M2. The 60 ms bound is fair for 20 ms asked on a quiet core (the run gave 20); on a loaded core
it can go red with no fault. Its yielder has very short rounds, so it says nothing about M1.

**8. Real hardware.** M1 (long masked spans on a slow disk), M4 (more live vectors on a deep stack) and M3 (many threads and a kill) are the ones QEMU is
least likely to show. More cores: longer ticket holds mean more Busy answers (M5).

## What was read

`sched.rs` (10,886 lines) was NOT read whole, although the task asked for it: an outline of every item, and in full the loop, switch-back, dispatch, idle arm,
reaping, sleepers, timer preemption, yield, sleep, exit, stealing, spawn and tickless parts. Also: `interrupts.rs` handlers, `stackguard.rs` in part,
`sync.rs` and `hidstall.rs` tick parts, `linuxabi` dispatch, `sys.rs`, `fd.rs`, `spans.rs`, `sleepwake.rs`, `writeyield.rs`, `fs/diskwait.rs`, the park
scopes in `drivers/block.rs`, the split commit in `fs/unafs.rs`, `write_staged` and the block adapter in `libs/fs/unafs`, both diffs and RUNS2.txt.

## Open points

1. How deep the kernel stack is at `unafs.rs:6477` (M4). Needs a run.
2. B has no boot at all; the SLEEPWAKE line and RUNS2.txt are from A without B.
3. Whether every disk driver other than AHCI keeps preemption off for the whole loan. If one does not, a task resumed on that core could meet a
   preempted holder.
4. Whether a write-back of mapped pages can reach the write phase from the page-fault path, where a yield would need its own look.
5. Not read: the xHCI second vector's handler (`drivers/xhci/mod.rs:19333`), the rest of the Kepler vblank handler, and the parts of `sched.rs` not named above.
