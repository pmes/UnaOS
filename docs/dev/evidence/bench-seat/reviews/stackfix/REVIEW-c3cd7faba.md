REVIEW: PASS WITH CONDITIONS

STACKFIX, exec-stackfix, a59c3d93d..c3cd7faba (code tip 659069a59). Read-only: nothing built, booted or edited in the
repo. I read the diff, the code around it and the captures, and disassembled the two ELFs already in the worktree
(target/aarch64-base, 18:23, the red2 build; target/x86_64-unaos, 17:26) with a copy of the builder's chain.py. Chain
figures are static, direct calls only. Paths are under unaos/crates/kernel/src.

## Summary
The u7-launch overrun is closed by both the size and the rule, and the Pi captures agree: 24 binds on=task, none
on=caller, launcher mark 14704 of 65536 at the tip. No regression that should stop the fold. But "a bind never starts
with less than 64 KiB" is false for every syscall (condition 1). It was worse before (16 KiB stacks), so it is a
condition and not a blocker; the text that says it is closed must not land as written.

## 1. The bind rule
- Room: `caller_stack` (fs/unafs.rs, above `small_caller`) = address of a local minus the usable floor. The floor is
  `current_stack_bounds`: arch/aarch64/sched.rs:11223 (base + redzone), arch/x86_64/sched.rs:7774 (base + STACK_GUARD).
  Right on both arches; the subtraction saturates to 0 if already below the floor. Boot context: no task, so no rule; it
  binds in the hold (`bind_in_hold`). The code says so. I did not size the boot stack.
- Paths: `bind_mount` is reached from `bind_boxed` (task or caller) and `bind_in_hold` (no-task only). `kb_bind_root`
  (:3603) and main.rs:2587 (Orin, boot) call the mount directly; I did not follow those two for stack.
- MASKED IS THE OPEN DOOR. `small_caller` returns None when IRQs are masked, so the bind runs on the caller. On aarch64
  the whole SVC handler is masked (arch/aarch64/syscall.rs:6810 comment; __vec_svc never unmasks). x86 is the same
  (SFMASK, arch/x86_64/syscall.rs:287). So any syscall that finds the mount unbound binds on the program's kernel stack:
  32 KiB on aarch64 now, 16 KiB on x86 (sched.rs:2727).
  Direct-call routes to `prebind`, bytes from aarch64_svc_handler: bus_mv -> native_persist_rename 6256; msend -> prefs
  -> survey -> bind_now 6064 (9504 less the no-task frame); fgrant_revoke 5792; create 5328; unlink -> acl_clear 4976.
  Then add 816 (vector), 352 (prebind) and the bind.
    not keyed: the bind measured high_kib=23, so about 30-31 KB of 32768: 1-3 KB left, under the 6144 floor;
    passphrase-keyed: bind chain 34384, so 816+6256+352+34384 = 41808: about 9 KB past the floor, 8 KB past the absorber.
  The mount becomes unbound after boot: `request_mount_discard` (unafs.rs:996; vfs.rs:1937, 2090), the Busy abort
  (`*guard = None`), `force_remount`. Not seen in any capture (0 `why=masked` lines).
  On x86 the same case meets an unmapped page and the task dies by name.
  arch/aarch64/sched.rs `EL0_KSTACK_SIZE` says "a bind on its own task" for the syscall chain. That is wrong.
- unafs-bind: one at a time. The BIND latch (aarch64, x86 without wc) or the commit ticket (x86 wc), plus BIND_LIVE. A
  second caller gets Ok from `prebind`, finds no mount, reads Busy and retries: 8 attempts, then Err(Busy).
- Lifetimes: sound. The task gets a generation number; the result is a Box in a static (BIND_OUT). Nothing points into
  the caller's stack, so a dead caller is not written to. A stale result is dropped or taken by the next binder.
- Caller killed while waiting, aarch64: `yield_now` and the tick path are kill points (`kill_check_current` -> `exit`,
  sched.rs:4980), and exit runs no destructors, so the static BIND latch stays held and UnaFS cannot be bound again that
  boot. The death release is x86's (comment at BIND; `bind_release_dead` is x86-only). The road existed for 16 KiB
  callers; now every caller with less than 64 KiB takes it. Syscalls are masked and do not wait, so only a killed
  kernel task can do it (video/wm.rs:33170 kills by tid). Condition 5.
- Bind that never returns: bounded at 1500 ms, then Busy, and BIND_LIVE keeps others out for the rest of the boot on
  aarch64.
- Slow bind: callers with 17-64 KiB used to wait as long as the bind took. Now past 1500 ms they get Busy after a few
  short retries. A keyed (argon2) bind on real Pi hardware is not timed anywhere I read. Condition 6.
- Non-live timer: `yield_now` with the clock from CNTVCT, so it is bounded at 1.5 s and other tasks run.
- Small race: the bind task clears BIND_LIVE before `run_done`; a late task can set RUN_DONE after a new bind cleared
  it, and the new caller returns Busy early. Its own bind installs next time. Harmless, older than this change.
- Locks: the NAMESPACE and OWNED_FILES guards mask IRQs, so their holders never reach the wait. `bind_mount` takes the
  block-layer claim, not the caller's latch. I found no kernel task holding a lock the bind needs, but did not audit
  every `with_unafs` caller in vfs.rs and shell.rs.
- Priority: PRIO_NORMAL, CPU_AUTO. A PRIO_SERVICE caller on a non-live timer that shares the core could starve it
  for 1.5 s. I did not see it in a capture.

## 2. The floor and the sizes
- aarch64 6144: the IRQ stub never unmasks (stated invariant in exceptions.rs), so interrupts do not nest. FIQ and the
  sync fault path end the machine or retry; SError resumes only inside an armed window. One interrupt is the right model.
  The worst IRQ chain is 11728 (a killed task's exit -> window close -> composite). It needs an address space, and an
  EL0 task is interruptible only with an empty kernel stack, so leaving it out is right.
- On metal the paint already holds the interrupts that landed, so the floor asks for a second one. Strict, not unsafe.
- By the builder's own numbers a 24 KiB launcher fails its own floor: 13600 + 5776 = 19376 of 24576, 5200 left. That is a
  false red on metal the first time the USB rescue and a tick meet in u6b-launch. Condition 3.
- EL0 32 KiB: the "5504 left" sum adds an interrupt to a masked syscall, which cannot happen; without it about 11 KB is
  left (8.8 KB with the 2448 of indirect calls). So the builder's "about 3 KB" is too low when no bind runs, and far too
  high when one does (section 1).
- Measured at the tip (QEMU, no interrupts): el0-midden 14904, k2own 13360, shell-run 13312 of 32768. Lowest headroom
  of any task 12448 (capstone, 16 KiB), so u6b-launch used at most 12128 of 24576. m6g-loader used 16128 in the red run:
  about 16.6 KB left on QEMU, 6752 by the builder's metal sum, 608 over the floor. Thin, but it holds.
- x86 1024: guard pages are real for kernel task stacks (arch/x86_64/stackguard.rs: one unmapped page inside STACK_GUARD =
  8192, armed at spawn). The handler chain reads 8472 worst (`sync::reg::scan` -> print), matching the remark. If arming
  fails (ARM_FAIL) there is no page; that is counted, not refused. The floor does not cover the wedge report, as stated.
- Memory: EL0 stacks go from 16 to 32 KiB of heap per task and per thread. I found no charge for them in this tree.
  At heap_free_mib=34 it is small. The budget branch must count it when they meet.

## 3. stacks.rs
- Runs at switch-out on the scheduler's stack, IRQs masked, before the task is queued again (aarch64 `dispatch_next`, x86
  `stack_guard_check`). No other core can run the task then, so the read is sound.
- Cost: one byte read per switch; a scan of at most 6144 bytes for a task that touched the floor byte or ended.
- A long-lived task whose frame skips the one watched byte is missed until it ends. The header says so.
- WITHOUT `witness` it prints `under=? min_headroom=? -> PASS` (say(), the usize::MAX arm). The guard bytes are painted in
  every build, so `traversed` is measured, but the floor is not, and `entered=1` also reads PASS. A PASS for something not
  measured. Condition 2.
- On a traversal `task=`/`of=` name the first traverser while `min_headroom=` is the lowest of any task. serial-pi-red.log
  line 1278 reads `min_headroom=240 of=32768 task=u7-launch`; the 240 is m6g-loader's. Condition 7.
- The value is a high-water over the boot; each line is a snapshot, printed when a number changes. The early PASS at
  line 530 satisfies REQUIRE before u7-launch runs its deep steps. A later FAIL prints at once and the FORBID catches it,
  so this is sound, except for a task that overruns and never leaves the core.
- `capstone` instead of `m6g-loader` is right: the loader grew and capstone became the lowest.
- The TRAVERSED FORBID matches the printed line. x86 also counts a guard-page death.

## 4. The battery wait
- The body needs baremetal + tests-at-boot + not login (tests.rs `battery_wait`). A shipped image has no tests-at-boot, so
  it is empty there. With login: empty. x86, virt, Orin: empty. No panel, bootlog, usbdebug: `battery_expect` is not
  called and it prints "waited 0 ms". The battery is spawned under framebuffer_addr != 0 and at least one core online, and
  the launcher block needs a core too.
- The only shape that can wait 30 s is a tests-at-boot image whose battery hangs. That is a lane image.
- FLIGHTRING: the builder's cause fits. `flightring_selftest` reads `rolling_kib` first (flightring.rs:141) and prints
  last; `arm_once` (boot_ring.rs) grows the ring from the boot core's first `mirror_service`. At the tip the battery starts
  at line 518 and the ring grows at 531. In base, fix, fix2 and red2 the battery starts long after. It is a race the
  test had; red2 has the same wait and passes. pi4-regression.spec has no FLIGHTRING row, so the spec does not go red, but
  the capture has a FAIL base does not. Fix it here: it is one line. Condition 4.

## 5. The prebind frame
Behaviour unchanged by reading: the same bind, the result boxed, moved out under the same short masked take; the loser is
still dropped outside the hold. `no_task` only moves a frame. prebind is 352 B in the ELF now.

## 6. Specs and x86
- Without `witness` the REQUIRE cannot match (`?` against `[0-9]+`), so such a lane goes red, not falsely green. The test
  lanes arm it by default (arroyo:77).
- The x86 capture predates the floor: its lines have no `floor=` field, so the new x86 REQUIRE row does not match it. There
  is no x86 run of the tip code. Lowest x86 headroom there is 5600 (winx-app), so I expect a PASS. Condition 8.
- x86 half of the rule: room measured from the usable floor, `join_timeout` sleeps on a live tick, the ticket stays with
  the caller. I found no fault. No bind has run on x86.

## 7. Guarded files
None of the listed files is in the diff (16 files). gates2.log shows the `deps` gate rc=1; I did not check if base has it.

## Conditions
Before the fold:
1. Masked binds. Correct the text (THE RULE at BIND_STACK, `EL0_KSTACK_SIZE`, scheduler.md 2.y.1, SR10277): a syscall is
   masked and binds on its own stack. Add `FORBID \[unafs\] bind on=caller .* why=masked` to both specs, and a QUEUE row
   for the real fix: run a masked bind on a static 64 KiB stack under the BIND latch, switching SP with no park.
2. stacks.rs: when nothing was painted, end the line `-> UNMEASURED` (FAIL still wins).
3. `DEEP_STACK_SIZE` 24 -> 32 KiB.
4. `flightring_selftest`: call `boot_ring::arm_once()` first, and if another core is mid-arm wait for ARMED_KIB != 0.
8. One `./arroyo test` at the tip, with the STACKS row matched.
Can be queued by name:
5. BIND latch after a killed waiter on aarch64: free it at task death, as x86 does.
6. Print the bind's time on the on=task line, and read it on Pi metal with a keyed volume before trusting 1500 ms.
7. Print the task that owns `min_headroom` separately (`min_task=`).

## Not checked
No build, boot or metal. Indirect calls in every chain. Every `with_unafs` caller for held locks. The boot stack size.
Whether a keyed Pi volume is in use today. Orin and virt output of the verdict (no capture exists). That every aarch64
stack allocation is painted on Orin and virt.
