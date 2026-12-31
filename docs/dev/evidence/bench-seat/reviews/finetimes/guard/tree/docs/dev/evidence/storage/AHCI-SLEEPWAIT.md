# AHCI: the command wait sleeps (design; nothing built)

Read at the tip of `exec-storage`, 2026-12-30. Nothing here was run. Points marked (spec) are to be checked against the
AHCI 1.3.1 text before code: the tree cites it but I did not read it for this note.

## Answer first
* It must not go in before the first boot. It changes who may run while a disk command is out, on every disk road.
* **The driver alone does not cure the 72 ms call.** `ahci::with_port` takes preemption off for ONE command (8 ms worst).
  A call that keeps the core for 36 commands does so because its CALLER holds the core across them: `with_unafs` masks
  interrupts for its whole attempt, and a Linux system call arrives masked. Those callers may not sleep, so they would go on
  polling. This is read from the code, not measured. Step 3 below is what cures it.
* **NVMe has the same fault.** `nvme::cq_wait` has a vector, but does `sti; hlt` with preemption off, and only on the
  vector's own core. The core idles; no other task gets it. Copying that to AHCI would save power and nothing else.

## Today
`GHC.IE` and every `PxIE` are 0. `issue_once` writes `PxCI`, then `wait::bounded` spins on `PxCI`/`PxIS.TFES`. The port is a
`diskcmd::Loan`, not a lock, so a holder may in principle sleep; `Loan::dead` and `settle` already take care of one that dies.

## Completion
* Vector: `vectors::alloc("ahci", ..)` and `PciScanner::enable_msi`, as NVMe does. No MSI: that machine polls as today. The
  legacy line is left out: it is shared and level-triggered, and a mistake there is an interrupt storm.
* After all ports are up: `PxIE`=0 on every implemented port, `HBA.IS` cleared, then `GHC.IE`=1.
* Per command, when the caller may sleep: `PxIS` cleared (as now), the wake armed, `PxIE` = register FIS, task-file error,
  fatal and interface errors, port change; then `PxCI`.
* Handler: for each port in `HBA.IS`: `PxIE`=0, the port's `HBA.IS` bit cleared, wake, EOI. It does NOT clear `PxIS`: the
  waiter reads the error from it (spec: no second message while `PxIE` is 0). No lock but the wait queue's, no print.
* `PxCI`/`PxIS` stay the only authority. An interrupt is a hint to look.

## The sleep and its bound
The scheduler has `Semaphore::wait` (no timeout) and `sleep_ticks` (no early wake), nothing that is both. So per port: one
static `Semaphore` and one word `ARMED` = deadline, 0 for none. Handler and timer tick (deadline passed) both `swap(0)`; only
the one that got a non-zero word posts, so there is one post per sleep. The waiter spins some 50 us, then sleeps, then looks at
`PxCI` BEFORE the clock: a late wake is never a miss. If the command ended before it slept, it disarms by the same swap, and if
that finds 0 it takes the post. The bound is today's `attempt_ms`; the miss, the reset and the second try are unchanged.
16 sleeps ended by the clock and none by the interrupt: back to polling for that boot, one line (NVMe's latch).

## Who may sleep
A scheduled task, interrupts on, preemption count 0 before the hold, not the drawing task, not `turning()`. All else polls as
now: bring-up, `settle` and `recover`, power-off, the main loop. I found no AHCI call in the panic or flight-recorder files.

## What the hold must change
`hold::with` keeps preemption off around `held`. A sleeper must give that back first (a switch under the count is a "leak"
there). Then a waiter for the loan can sit on the sleeper's own core and keep it from waking, so:
* a waiter that may sleep tries, then `sleep_ticks(1)`, up to the same `T_HOLD_MS`;
* one that may not, on the sleeper's core, is told Busy at once. `with_unafs` then uses up its 8 attempts faster than a command
  ends (a `verdict=EXHAUSTED` is on today's wire already), so its limit must be time, not 8.

## Callers that hold something
| Caller | Holds | Needed |
|---|---|---|
| `with_unafs`, `with_unafs_arm` (reads in an operation, the stage of a save) | MOUNT, interrupts off | the operation returns "needs block N", N is read with MOUNT free, it runs again |
| `with_unafs_read` | MOUNT, preemption off, interrupts on | the same |
| `splitread` step 2, `splitwrite::write_phase` | the save ticket only | may sleep as they are, if the caller came unmasked |
| root mount, bind, `force_remount`, lock-owner release | MOUNT, interrupts off | keep polling: rare |
| `fat.rs` `with_fat_lock_src`, `with_dir_lock_src` | FAT lock, preemption off | keep polling: a few sectors each |
| Linux system calls | interrupts off on entry | turn them on before file work; the other builder's files |

## The install and the rerun
A task inside `diskcmd::patient()` polls, always. Its commands, bounds, order, flushes and loss count then stay the reviewed
ones. Letting it sleep is a later change with its own cut and rerun runs.

## Order, each step its own review, after the first boot
1. The vector, counted only; nobody sleeps. On metal: does it fire, once per command?
2. Sleep for eligible callers and the two waiter rules. Tests: lost interrupt (the clock ends it, no error), interrupt before
   the sleep, holder killed asleep, waiter on the same core, DISKSICK and BESIDERERUN unchanged.
3. Reads out of the MOUNT hold. **This one brings the 44-108 ms down;** 1 and 2 bring a single command's 8 ms down.
4. NVMe on the same wait.

Asked back: with 1-3 out, is the 64 MB write's worst wait during the stage (masked) or the write phase? If the write phase,
step 2 is enough for it.
