# REVIEW of exec-guardpage 28c14fd7a (code eed30e80e), base 22dd6f347

REVIEW: PASS WITH CONDITIONS

Read by sha. Nothing built or run. Also read: section tables and symbols of the ELFs the builder left in
`exec/guardpage/unaos/target` (built 22:02 and 22:06; I did not match them to the commit), and the DTB addresses in the
bench capture logs. Paths are under `unaos/crates/kernel/`.

No finding stops a normal boot of either board. Condition 1 is owed before an Orin flight. 2 and 3 are owed before arming.

## Findings, worst first

### F1. Orin: the unprotected stretch of the fault entry got longer, and part of it now stops the whole machine
`src/arch/aarch64/exceptions.rs:366-449`. An EC=0 strike (erratum 1941500) on the entry's own instructions loses the outer
state, as before. The size, counted from the source on the EL1 path:

| stretch | before | now |
|---|---|---|
| vector to the ELR read (first fault) | 39 instructions | 63 |
| after the ELR write, through `eret` | 40 | 54 |

What a strike in there does:
- **Before**: the outer entry banks its own PC as the return address. It ends in the same-PC cap and the fatal print, or in a
  wild resume. That core is lost, the others run on.
- **Now, at 383-385** (count already raised, SP not yet moved): the nested entry sees depth 2 with SP outside the emergency
  stack, takes 391 or 395 to label 7, and calls `aarch64_emergency_spent`. That calls `stop_others` (kstack.rs:64).
  One strike there **stops every core**, where before it cost one.
- **Now, elsewhere in the entry**: the nested pass overwrites TPIDRRO_EL0, save_x1/x2 and save_sp, so the outer x0-x2 and SP
  are lost as well as ELR. The outcome is still a dead core.
- **Now, on the exit after `sub` at 442**: the stub may be re-entered with the count already lowered. The count can wrap below
  0, and the next fault then halts at 454 **without a word**.

No path that leaves the count wrong goes on to run normally, so there is no slow leak towards "spent" on a healthy core.

Fix, small, and it makes both stretches shorter than the old ones:
- Entry: once SP is the emergency stack (label 4), push ELR/SPSR with the interrupted SP, using x1/x2 while they are still
  saved in the per-CPU block, before SAVE_GPRS. About 27 instructions instead of 63.
- Exit: load ELR/SPSR into x2/x3, run RESTORE_FP (it uses only x0/x1), then the two `msr`, then RESTORE_GPRS. About 35.

The frame offsets change with this: `[sp,#816]` at 415, and the `frame` word 0 that `probe_hit` advances (kstack.rs:403).

### F2. The screen for a spent emergency stack can say something that did not happen (reachable today)
kstack.rs:69 "The kernel failed again while it was reporting a failure." It also appears:
- after a strike at 383-385 (F1), where nothing was being reported;
- when a second fault hits inside the heal itself (the D-side read at exceptions.rs:772, the heal print), a repair, not a report;
- for any nested fault with SP outside the emergency stack.

"The kernel failed again while it was handling an earlier fault." is true in all of them.
The serial line ends `-> core halted`, but the function has stopped the other cores too. It should say machine stopped.

### F3. The overrun screen names a task from the fault address alone (not reachable until arming, except the typed test)
`overrun` (kstack.rs:335) takes esr, pc and far, not SP. `guard_of(far)` names the slot's owner. So:
- a stray pointer from task B into A's guard page prints `The kernel task "A" ran past the end of its stack.` A is blamed, and
  A may be asleep;
- a free slot prints `The kernel task "nobody" ran past the end of its stack.`

The handler already has the interrupted SP (`sp`, exceptions.rs:761). Pass it in. If SP is not in that slot (its guard page
included), use another sentence, for example "The kernel wrote to memory it must not touch."
A frame larger than guard and absorber together puts SP in the slot below; no name is certain there, so the second sentence
fits.

### F4. After the last sentence, a technical line is printed on the same screen
kstack.rs:355 calls `stacks::breached` after "Turn the power off and on to start again.", and `say()` prints `:: STACKS: ...
FAIL` below it (runs.txt shows that order). The reason given for "last" is right (a stopped core may hold BUSY), but the line
should go to serial only.
`panic_screen` uses `FBCON.try_lock()` (video/fbcon.rs:2125). If the dying task held that lock, the red screen is not painted.
That is unchanged and best-effort; scheduler.md §2.y.2 says "then the panic screen" as if always.

### F5. `unguarded_peak` never goes back down
kstack.rs:168 latches it and stacks.rs repeats the FAIL every 30 s. One moment with more tasks than slots leaves a person's
machine printing FAIL until power-off. Harmless to the boot, and documented as intended. The Orin's peak task count is **not
measured**; the Pi's was 16 of 90 in QEMU. A small stack may also take a larger class (kstack.rs:154), so a burst of
32 KiB program stacks can use up the 64 and 256 KiB slots. That matters once guards are the protection.

### F6. Comment against code
exceptions.rs:362 says "the count is under 4". The code lets 4 through (`b.hi`, 388). scheduler.md ("a fifth one") is right.

## Check 1. The entry
- **Registers**: exact by reading. x0 through TPIDRRO_EL0, x1/x2 through the per-CPU block, x3-x30 and all FP/FPSR/FPCR by the
  macros, NZCV by SPSR, SP by the 16-byte slot. `[sp,#816]` = 32+528+256 is that slot. SP_EL0 is restored. TPIDRRO_EL0 is 0
  again before `eret`. No other kernel code uses it except the EL0 trampoline, which zeroes it (sched.rs:1817).
- **SP**: hardware sets SPSel=1 on entry, so vectors 0x000 and 0x200 both see SP_ELx. A misaligned interrupted SP is now
  survivable, which it was not before.
- **Re-entrancy**: fine once past the push at 397-400 and with ELR banked. F1 covers the rest.
- **Heal through it**: the handler returns 1, ELR/SPSR come from the frame, and the retry resumes on the interrupted stack.
  Sound by reading at EL1 and EL2. NOT RUN at EL2 (runs.txt says so).
- **Order percpu::init, then vectors**, on every path read:

| path | percpu | vectors |
|---|---|---|
| Pi boot core | mod.rs:210 | :218 |
| Pi secondaries | smp.rs:302 | :306 |
| virt/Orin secondaries, EL2 | smp_virt.rs:285 | :288 |
| Orin secondaries after the drop | smp_virt.rs:355 | :356 |
| virt boot core after the drop | main.rs:410 | :411 |
| Orin boot core, early | main.rs:2137 | :2137 |
| Orin boot core after the drop | main.rs:2750 | :2751 |
| smpprobe | TPIDR=0 at :579, or init at :1427 | :580, :1428 |

  `percpu::init` stores the span before it publishes TPIDR. It leaves `depth` alone, so a second call is harmless.

## Check 2. My conditions as built
- **C1** built: `syndrome()` reads CurrentEL; BOOT_EL is gone.
- **C2** built: over 4, or SP outside the stack, prints one line; at 16 it halts silently. No loop found.
- **C3** built: panic mode comes before the first line in both reports.
- **C4** built: SGI, 100 ms, then park. On the Pi UEFI build no SGI is sent and cores park at dispatch.
- **C6** built: `unguarded` is in `:: STACKS:` and turns it red.
- **C10** built: Pi drop stub, and both `enable_el1_regime`, before the flush.

**A core that parks late, and the disk.** A core with interrupts masked is usually inside a syscall. It runs that syscall to the
end, disk writes and UnaFS commit included, and parks at its next interrupt or dispatch. Its data is as good as any other
write: with guards armed the overrun faults before it damages a neighbour. If it waits for a lock that the dead task or a
parked core holds, it spins for good with interrupts masked and writes nothing more.
The core that parks **promptly** is the one that can leave a write half done: the SGI can land between two sectors. UnaFS is
copy-on-write, so the old root stands. FAT has no journal and can be left torn, as by a power cut. I see no better choice, but
scheduler.md should say it. Devices with DMA are not stopped.
None of this runs today except through F1 and the typed test.

## Check 3. The pool
- **Pi, free**: the builder's ELF has `.bss` 0x600000-0xa42890, `.kstacks` 0xa43000-0xdf7000, `__stack_top` 0xe77000 = 14.5 MiB.
  The heap starts at 32 MiB. The bench captures show the firmware's device tree at 0x2eff1d00, 0x2eff1e00 and 0x2eff2700
  (about 752 MiB), nowhere near. boot.rs:118 records an earlier build whose `.bss` alone ended at 16.69 MiB, higher than this
  whole image. I have no list of the firmware's other reserved ranges.
- **Pi, mapped**: `build_l1` maps all of 0-1 GiB as normal RAM (boot.rs:286-301) and the carve makes it execute-never.
- **Link limit**: the ASSERT is right and has 17.5 MiB to spare.
- **Pi, not cleared**: safe. `KStack::new` fills the whole slot before use, and `TAKEN`/`OWNER` are in `.bss`, which is cleared.
- **virt and Orin**: the pool is ordinary `.bss` inside the RW PT_LOAD. The loader allocates by p_memsz and zeroes the tail
  (bootloader main.rs:797-820).
- **Reuse**: `Drop` clears the owner, then frees the bit with Release; `take` uses Acquire. The task is dropped on the scheduler's
  stack after the switch (sched.rs:5593), so no slot is freed while in use. Safe.
- **Absorber**: 3584 + 512 = 4096, so slots stay page-strided. All readers in sched.rs use the constants. Today an overrun past
  it lands in the slot's own unused 4 KiB first: better than the heap block it hit before.

## Check 4. VTTBR_EL2
- **Pi**: written at EL2, MMU off, before HCR_EL2 and the `isb; eret`; `tlbi vmalle1` follows in `enable_mmu`. Stage 2 is off
  (HCR_EL2 = RW only), so the base address in it is unused. Harmless whatever the firmware left. TPIDR_EL0 as the carrier is
  clean: it is read and zeroed before any program runs.
- **Cores that stay at EL2, not written**: right for their own translation, which has no VMID. Not complete: an EL1 TLB
  invalidate **issued** from such a core acts on that core's VMID. `mmu_tegra_el0.rs:733` (`aside1is` when a program slot is
  built) would miss the EL1 cores if it ran there. I did not trace whether it can. The effect is small (the slot was flushed at
  teardown) and it predates this branch. One `msr vttbr_el2, xzr` in the EL2 secondary entry closes it.

## Check 5. What could stop a board that booted before
- **Pi 4**: nothing found. The new steps before the console are one register read and two writes at EL2. If the firmware's
  device tree or a reserved range ever sat at 10-15 MiB, the image would overwrite it; the captures put the tree far away.
- **Orin**:
  1. F1, during a heal. Rare by size (tens of instructions), but strikes follow the code layout, so a layout that strikes there
     would do so every boot.
  2. The image grows by about 3.9 MiB in one contiguous firmware allocation, and every address moves. The strikes move with it.
     True of any new build.
  3. Every heal now depends on TPIDR and the per-CPU block. The order is right on every path read; it has never run at EL2.
  4. Fault printing now has 16 KiB, not the interrupted stack. The Pi run fits. The Orin's console path is not measured.
- **virt**: ran to completion in both evidence runs; the fixtures did not run at EL2.

## Check 6. The sentences

| sentence | true in every case? |
|---|---|
| "UnaOS stopped." | nearly: a masked core may finish a syscall first; `stopped=a/b` on serial says so |
| "The kernel task X ran past the end of its stack." | no, F3 |
| "The kernel failed again while it was reporting a failure." | no, F2 |
| "Turn the power off and on to start again." | yes |

## Conditions
1. **Before an Orin flight**: bank ELR/SPSR right after SP is set, and write them back after RESTORE_FP (F1). Run `stackemerg` at
   EL2, on virt GICv3, first.
2. **Before arming**: pass SP to `overrun` and use a second sentence when it is not that task's stack (F3).
3. **Before arming**: correct the "failed again" sentence and `-> core halted` (F2), keep `:: STACKS:` off the panel after the last
   sentence (F4), and write the FAT case into scheduler.md (check 2).
4. **Any time**: VTTBR_EL2 = 0 on the cores that stay at EL2; the comment at exceptions.rs:362; read the pool's peak on the first
   Orin boot.
