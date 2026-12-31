# Review: join-0-linewait.patch (003e0cf58), to go into 512769e2c

Line numbers: `SL` = `unaos/crates/kernel/src/serial_line.rs` at 003e0cf58 (with the patch). All others are at 512769e2c, under
`unaos/crates/kernel/src/`. Everything here was READ; nothing was built, booted or type-checked.

## Verdict

- **Into the first-boot tree: AFTER THE BOOT.** Not because a fault was found that would stop a boot (none was), but because the
  gain on that machine is small and this patch has no boot on that tree.
- **Into the self-build tree: YES WITH CURES** (M1 and M2; the LOW ones when convenient; aarch64 needs a type check first).

HIGH: none. MEDIUM: 4. LOW: 7.

## Why it is low risk (the central argument)

When the patch is right that the holder is put aside under the caller, the base ends in the SAME call: after 4,194,304 rounds it does
`BYPASS += 1; forward(line)` (SL:173-176). The patch does `DEFERRED += 1; forward(line)` at round 1 (SL:167-172). Same `_print`, same
sinks, same possible losses, only sooner. New behaviour can come only from a WRONG "it is stuck" answer (M1), and that costs the order
of lines between tasks, not a line cut in two on the wire.

**Correction to the task's premise:** nothing was added to the context switch. Both sched.rs changes are two read-only functions,
`ticking()` and `held()`, inside `preemptoff`. The cost is in the print: one flag load and one per-core read for each unmasked print,
and one count read per failed round when the names match.

## Findings

### MEDIUM

**M1. The holder's name can be the wrong core. SL:152, used at SL:155.**
`me` is worked out once, before the loop, with preemption on. The comment at SL:38 says it is "written down in the same step that takes
the turn"; the value is older than that step. A task the scheduler may move (`steal_ok`, arch/x86_64/sched.rs:2444, 2743, 2994) can read
its core on 1, wait or be put aside, go on on core 2, and take the turn as "core 1".
- Put aside on core 2, with a preempt-off printer there: names differ, so the old full wait comes back.
- A preempt-off printer on core 1: hands over although the holder is running. Its line can come out before the holder's. No line is torn.
- The caller's own `me` is sound when it matters: it has preemption off for the whole call.
- How a person meets it: a rare stall as before, or two lines of different tasks swapped. usb-pump is spawned on a named core, so the
  recorded case is covered as long as that spawn does not set `steal_ok` (see open points).
- Cure: work out `me` inside the loop, and do the core read plus the compare-exchange inside one short `without_interrupts`; unmask
  before `forward`.

**M2. The long wait remains for a holder put aside on ANOTHER core. SL:164-166, bound SL:36.**
The bound is still 4,194,304 rounds. A preempt-off caller on core 2 whose holder was put aside on core 1 waits until the holder runs
again, or for the full bound, and stalls every task of core 2 meanwhile. Preempt-off spans that can print exist outside the USB loan:
drivers/ahci.rs:1545, drivers/block.rs:4039, drivers/sdhc.rs:1515, fs/fat.rs:1105. The author had reason not to hand over at once here
(a running holder finishes soon), but there is no middle bound.
- Cure: for a preempt-off caller, a much smaller bound than `UNMASKED_SPINS` (by time, 1 to 2 ms), then the same hand-over.

**M3. The test can say FAIL on a machine with a real serial port though the cure works. SL:765, 773-781.**
Each handed line goes through `_print`, which then drains up to 192 bytes (serial_ring.rs:251), about 16.7 ms at 115200 by that file's own
86.8 us a byte. With a backlog, four lines can take over 60 ms against a limit of 20. A guest's port has no such pace. The owner's
laptop has no port, so that machine is not affected.
- Cure: drain the ring before `t0`, as `serline_selftest` does, or judge against the measured cost of one full wait.

**M4. aarch64 has neither a completed type check nor a test. SL:662, 762; arch/aarch64/sched.rs after line 11314.**
I read it for compile faults and found none: `preemptoff` imports `meter_current_cpu`, `nopreempt_held`, `AtomicBool`, `Ordering`;
`super::SCHED_ACTIVE` is visible to a child module; `arch::without_interrupts` returns the closure's value. The meaning matches x86_64.
But `hold()`/`put()` do not exist there under those names, so the test is x86-only and the cure would go in untested.
- Cure: type-check both arches; port the test with `preemptoff::scoped`.

### LOW

- **L1. Counter meaning changed.** `deferred=` now mixes masked and preempt-off hand-overs (SL:46, 171); the text at SL:186 still says
  "masked". A log reader cannot see how often the cure acted. Cure: its own counter in the census line.
- **L2. `handed` in the test is a global count** (SL:773, 780). Masked prints of other cores during the held turn also raise it. The time
  limit still catches a missing cure. Cure: name both conditions on the FAIL line.
- **L3. The test simulates, it does not reproduce.** See question 6.
- **L4. The test itself can wait the full bound with preemption off** when the turn is with a task put aside on its core (SL:766-768),
  then says SKIP. Cure: take the turn first, or use a small bound.
- **L5. A preemptible printer of higher priority** on the holder's core still spins until the holder is aged up or stolen
  (AGE_TICKS = 16, arch/x86_64/sched.rs:192). `preempt_off()` is false there, so the cure does not apply. Same as base.
- **L6. No lane reads the new line.** The patch registers the test, but adds no row for `:: LINEWAIT:` to
  unaos/scripts/specs/x86-default.spec. The `linewait @60` entry is in the author's lane list only (selfbuild-keys/TESTS.LIST).
- **L7. A second road to the same fact.** `preemptoff::witness().0` already answers what `held()` answers on both arches.

## The questions

**1. Early boot and odd contexts.** I found no invalid read.

| Context | What the new code reads |
|---|---|
| Boot core, first print | interrupt flag, `SCHED_ACTIVE` (false): name = UNNAMED. No per-core read. `me != UNNAMED` (SL:164) stops `preempt_off()` too |
| x86 secondary before its own setup | interrupts are off until after `percpu::init_cpu` (arch/x86_64/smp.rs:693, 705), so masked: no per-core read, even if `SCHED_ACTIVE` is already true |
| Secondary waiting to start | per-core data is set; `current` is null, so the tick does not put it aside (arch/x86_64/sched.rs:5509-5513) |
| Interrupt handler, NMI, machine check | masked: UNNAMED, bound 4096, as before |
| Panic | returns at SL:130, ahead of all new code |
| Shutdown | `SCHED_ACTIVE` is never set back to false (no such store found); the per-core data stays valid. A holder on a halted core costs the old bound, as before |
| aarch64 | same order of checks; TPIDR is written per exception level (arch/aarch64/percpu.rs) and read only when unmasked with the scheduler running |

A supporting point: the per-core read happens only with interrupts on AND `SCHED_ACTIVE` true. In that state the timer tick already reads
the same per-core block (arch/x86_64/sched.rs:5509; arch/aarch64/sched.rs:5216), so a bad register there would already fault the base.
No lock and no allocation in the new path. `held()` masks interrupts for two loads and restores them.

**2. The hand-over.** The queue is global, 64 slots of 1536 bytes (serial_ring.rs:194, 298), claimed by compare-exchange.
- Tick or interrupt during an enqueue: on x86 the UART enqueue is masked (arch/x86_64/serial.rs:144). The FTDI and boot-log side queues
  are filled unmasked, but an interrupting printer claims the next slot and the drain stops at an unfinished one. Sound.
- Queue full: up to 1,000,000 turns, then the line is lost, counted and announced (serial_ring.rs:378, 628-643). If the put-aside holder
  also has the UART lock (it did in the recorded fault: `serial.rs:276 ... ms=1423`), the caller cannot drain; more than 64 lines in one
  loan would then lose lines. The base loses them the same way.
- Nobody prints afterwards: the caller tries to drain itself; the holder drains when it goes on; `residual_drain` (serial_ring.rs:3463)
  is there for the rest. Its own comment says the Jetson never calls `mirror_service`, so a last line there can wait for the next print.
- Holder killed inside its turn: the turn stays taken for good, in the base too. On aarch64 a killed task can exit at the tick
  (arch/aarch64/sched.rs:5251). Afterwards every ordinary print waits the full bound. Not caused by this patch; worth its own job.
- Printed twice: no path found. Each call forwards once and leaves the loop.
- Same-core test against a moving holder: if the holder is stolen after being put aside, the caller hands over needlessly; only order
  between tasks is affected. The wrong-name case is M1.
- Side copies: if the holder was put aside holding the boot-log or FTDI ring, handed lines go to that sink's side queue, 64 slots of 240
  bytes (boot_ring.rs:351, drivers/xhci/ftdi.rs:167). Longer lines are cut there and marked. Same in the base.

**3. Cases that were right.**
- Preemption on, holder on another core: unchanged (names differ; `preempt_off()` false).
- Interrupts off: unchanged, 4096 rounds, then hand-over.
- Panic: unchanged; drains the queue, then writes directly (arch/x86_64/serial.rs:74-84).
- Two lines of ONE task: on x86 all lines go through the one ring, so their wire order holds. The boot log and FTDI drain their side
  queue before a direct write, so order holds there too, except if the holder was put aside in the middle of filling a side slot: the
  drain stops at that slot and a later line can go in directly ahead. That needs the side ring to have been contended as well; the base
  has it. On aarch64 a queued backlog over 192 bytes can let a direct line pass a queued one; also in the base.
- The verdict recorder (`tail_note`) and line counters run before the turn is taken (SL:147), so they are untouched.

**4. Scheduler side.** No hot-path change, both arches the same in meaning (see above and M4). One difference in use: the aarch64 USB
loan does not hold preemption off (drivers/block.rs, the non-x86 `take_block_loan`), so the recorded fault itself is an x86 one;
aarch64 gains for the FAT and card spans.

**5. Bound.** Still 4,194,304. Long waits remain: holder put aside on another core (M2); wrong name (M1); higher-priority preemptible
caller (L5); a turn left behind by a killed task. Separately, the FTDI sink can take 1,000,000 turns when its ring and side queue are both
busy (drivers/xhci/ftdi.rs:255-279). Interrupts-off printers stay at 4096 a line.

**6. The test.** Without the cure it goes red by construction: the test holds the turn itself, so nothing can free it and each line runs
the whole bound; recorded 606 ms for 4 lines. Green shows that the hand-over branch was taken, not luck. It does NOT force the tick to
put a holder aside in mid-line; it writes the holder's name by hand through `turn_name`. So it cannot see M1, and it does not cover a
holder that also has the UART lock. A second test (a task that prints without pause, and a preempt-off printer pinned beside it) would.

**7. Guarded files.** None touched. The patch names three files: serial_line.rs and the two sched.rs.

**8. The first boot.** For it: the built-in keyboard's `hid-pump` task is started on the same core as `usb-pump` and `xhci-poll`
(main.rs:5918; drivers/ehci/mod.rs:19166), so the stall could reach that keyboard although it is not on xHCI. Against it:
- Without a serial port, `_print` declines the UART at once (arch/x86_64/serial.rs:174-182), so a turn is held for much less time than in
  a guest that writes bytes to a port. That supports the author's "rare".
- The stall is bounded and passes; it does not stop a boot.
- The two green boots were on a scratch tree based on 451e0607f, not on 512769e2c, and in QEMU.
- If something else goes wrong in that boot, a changed print path is one more thing to rule out, on a machine that shows little.

If the first-boot tree has to be rebuilt and booted again in QEMU for another reason, taking this patch along is defensible.

## What was only read

The patch; `serial_line.rs` whole; `_print` on both arches; the staging ring's enqueue, drain and loss paths; the boot-log and FTDI taps;
`preemptoff` on both arches (aarch64 in part); the tick, the start of secondaries, and per-core setup; RUNS2.txt lines 505-532; ledger row
SR11058. The three files have the same blob ids at 63da1e2a0 and 512769e2c. The patch's x86 sched.rs was made against another blob
(0c240ca7c, the tree has 7881188e8); its context lines are present about 65 lines higher, so it should apply with an offset. I did not
apply it.

## Open points

1. No boot of 512769e2c with this patch is recorded in what I read.
2. How long the full wait lasts on the laptop is not known; 146 ms a line is a guest's figure.
3. Whether the explicit-core `spawn_stack` used for usb-pump leaves `steal_ok` false: I did not trace that call to its end.
4. `glass_put` (the queue to the screen task) was not read; whether a put-aside holder can make a handed line miss the screen is open.
   The base would have the same result.
5. The size gate (`kernelwall`): serial_line.rs is registered at its seed size, 13613, with headroom by rule. I estimate the growth fits;
   the gate was not run. The two sched.rs files have ceilings I did not measure against.
