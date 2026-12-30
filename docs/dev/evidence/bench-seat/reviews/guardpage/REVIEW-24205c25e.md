REVIEW: PASS WITH CONDITIONS

# STACKGUARDPAGE (SR10306), exec-guardpage at 24205c25e

Method: reading by sha only. No build, no run. The Orin half is type-checked by the builder and has never run.
Paths are under `unaos/crates/kernel/src/`. The merged branches' own work was not reviewed.

- Fit to land: yes.
- Fit to boot on a real Pi 4: yes. The mechanism ran in QEMU raspi4b; no real Pi has run it.
- Fit to boot on a real Orin: yes, as a first test boot with serial attached. I found nothing by reading that would
  hang or brick it. It writes no firmware or boot media, so a bad boot costs a reset.

## Conditions

1. ORIN: do not call it armed until a metal boot prints the lines in "First Orin boot" below.
2. PI LANE: rerun it at the landed tip. The last lane was at f8475abd9 (132/136); the ROWKEEP cure and the last merge
   have not run, and `tests stackstop irq` and `tests stackstop emergency` were never typed.
3. POOL: measure the peak on the Orin and on a full desktop, and stop 48 KiB stacks spilling into the 64, 96 and
   256 KiB slots (finding 1).
4. HEAL WINDOW: queue the pre-existing hole in `__vec_irq` / `__vec_svc` (finding 2).
5. `install_nc_window`: refuse an L2 entry that is already a table (finding 3).
6. VIRT EL2 ROOT: write down in the security ledger that its RAM is writable and executable (finding 4).

1 and 2 are owed before "works on that board" is said. 3 to 6 may land after.

## Findings, worst first

### 1. An exhausted pool removes the guard quietly (check 5)
`arch/aarch64/kstack.rs:164-181`. A request takes the smallest class that fits, then spills UP. 48 KiB is the stack of
every program and program thread, and it can use 48+12+3+2 = 65 slots. Many programs can therefore take every 64, 96
and 256 KiB slot, and the next render, glass or player stack gets none.
- 113 can run out: I found no limit on threads per program on aarch64, and program slots go to 127.
- When it does, the spawn is NOT refused. The stack comes from the heap, unguarded, with
  `[stack] UNGUARDED task= size= now= peak=` on serial, and STACKS then reports FAIL.
- A person sees nothing. The desktop works as it did before this branch, less the guard for that one task.
- A size above 256 KiB takes the same heap path. The largest aarch64 request I found, other than the players' 256 KiB,
  is 96 KiB.
- Measured peak: 16, QEMU Pi only. Not measured on the Orin.

### 2. The EC=0 heal can still resume wrongly inside the IRQ/SVC entry (check 2; pre-existing)
`arch/aarch64/exceptions.rs:540` (`state_lost`) covers the sync entry's windows and the vector slots. It does not cover
`__vec_irq` (`:271`) or `__vec_svc` before they bank ELR/SPSR, or after they restore them: about 40 instructions each way
in `__vec_irq`. A phantom EC=0 strike (A78AE erratum) there overwrites the outer ELR/SPSR, is "healed", and returns to
the wrong place. Not made by this branch; Orin only in practice.

### 3. One later map edit does not look for a split block (check 1)
`arch/aarch64/mmu_tegra.rs:1279-1291`: `install_nc_window` writes a 2 MiB block over the L2 entry without asking
`is_table_desc`. The window is reserved from firmware-usable RAM, not the image, so I see no overlap with a guard today.
If one ever happened it would drop the guards and turn kernel memory non-cacheable without a word. `repair_fb_l2`
(`:1059`, `:1068`) already has the check.

### 4. virt only: RAM is RWX on cores that stay at EL2 (check 3)
`arch/aarch64/boot_virt.rs:164-187`. See check 3.

### 5. MISSING does not stop anything
`arch/aarch64/stackguard.rs:119-157, 194`. If `split` meets an invalid entry or runs out of tables the page stays
mapped; `check_here` prints `guards MISSING` and the boot goes on. That is the right choice, but the line must be read.
Table budget by my count: at most 9 L3 tables needed, 10 present (`L3_N`, `:104`).

## Check 1: split, punch, TLB
The claim that no flush is owed holds by reading: every root is punched while it is not live.
- Pi `boot.rs:307`: MMU off, secondaries not released; each core does `tlbi vmalle1` as it turns translation on.
- virt `boot_virt.rs:153` (EL1 root, dormant) and `:176` (EL2 root, before the first CPU_ON).
- Orin `mmu_tegra.rs:676,678`: before the tables are cleaned and before `enable_el2`, which does `tlbi alle2`; the EL1
  drop does `tlbi vmalle1`. Secondaries do `tlbi alle2` in `enable_mmu_virt` (`smp_virt.rs`) before SCTLR.M.

So a secondary cannot carry a stale entry past its own flush. `split` does no break-before-make, which is correct only
on a root that is not live; do not call it later on a live one.
Split entries copy the block's attributes less the contiguous bit, so neighbours are unchanged. `check_here` tests both
neighbours of every guard with AT instructions.
Holes: every guard is a dedicated padding page in its own array. I found no DMA buffer, per-CPU data, framebuffer or
device memory in one, and no cache sweep that walks across one: `clean_ap_stacks` skips them, and `vugras.rs:140`
sweeps only the heap and the span above it.

## Check 2: a hit with SP in the hole
- Sync at EL1 and EL2 (`exceptions.rs:372`, `:475`, `:478`): the entry moves SP to the emergency stack before its first
  push. Same macro for both levels, so Pi, virt secondaries and Orin share it.
- IRQ, FIQ, SError, SVC: the first push faults, which enters the sync path; the report says `via=irq` and so on. The
  virt run shows this on an EL2 core.
- Idle loop: runs on the core's own or boot stack, named by `core_guard_of` (`stackguard.rs:87`). Not run by the builder.
- Nested, or emergency stack used up: depth and SP bounds end in `EMERGENCY SPENT` and a stop.
- Inside the fault entry's own windows: `state_lost` turns the heal off and stops the machine. Right.
- Not covered: a core before `percpu::init`, and the Orin's short span between MMU-on and `exceptions::install`
  (`main.rs:2152`). A hit there runs on the interrupted stack and is not named.

## Check 3: WXN and the EL2 root
virt: `el2_regime` clears SCTLR_EL2.WXN and the root maps RAM writable and executable. It is weaker than before to the
extent the firmware's map marked data execute-never; I did not read the firmware's map. No program runs at EL2.
- Reach: `build_el2_root` / `el2_regime` are not compiled for tegra (`smp_virt.rs:506-508`), and the Pi boots through
  `boot.rs`. None of it reaches either board.
- "The Orin is already so": yes by reading. `ram_block(pa, 2)` (`mmu_tegra.rs:507-509`) sets no execute-never bit, and
  the W^X carve is applied only to the EL1 root. This branch does not change that.

## Check 4: the Orin path
- `_start` (`main.rs:19-28`) moves SP to the 512 KiB `BOOT_STACK` and keeps x0. The stack is in .bss, inside the
  loaded segment and zeroed by the loader. `boot_info` is a leaked heap box in the loader, not on the old stack.
- `build_l1` marks the GiB of the live SP and PC as RAM: both are now the image's GiB. The firmware's stack is no
  longer needed.
- Both roots are punched, before the clean to memory. `repair_fb_l2` leaves tables alone. A framebuffer page sharing a
  2 MiB block with a guard would not be repaired; image and scanout do not share one in practice.
- The late-found scanout calls `fbcon::init` (`main.rs:2187`), which publishes the panel to the stop screen
  (`fbcon.rs:516`), so a stop after that can paint.
- The image grows by about 6.5 MiB (pool 5.66, boot stack 0.5, tables and core stacks). Addresses move, so old
  strike-address notes do not carry over.
- With `orinwdt`, the boot watchdog can reset a stopped machine and take the stop screen away. Read serial.

### First Orin boot: what must be on serial
- `[stack] guards armed cpu=0 holes=130 want=130 neighbours=1 regime=el1 page=4096`
- the same for each secondary with `regime=el2`, and again with `regime=el1` for each one that drops
- `:: STACKGUARD: ... -> PASS ::`, and STACKEMERG and STACKPOOL PASS
- none of: `guards MISSING`, `OVERFLOW`, `GUARD HIT`, `EMERGENCY SPENT`, `UNGUARDED`

Gap: core 0 never reports the EL2 root it runs on until its drop. The secondaries' `regime=el2` lines cover that root,
but only on a build that starts them. One `check_here()` after `main.rs:2152` would close it.

## Check 6: stop_machine
`kstack.rs:305-350` masks the caller, asks every other core by SGI, waits 100 ms, prints `stopped=a/b` and names each
core that did not park.
- A core with interrupts masked finishes what it is doing, disk writes included, and parks at its next interrupt or
  dispatch. One spinning on a dead lock never parks and writes nothing.
- A core that parks at once can leave a FAT write half done. UnaFS keeps its old root. Device DMA is not stopped.
- Behaviour change to know: any aarch64 kernel fault or panic now stops all cores. Before, only the faulting core
  halted. Safer for data; one bad driver task now ends the session.
- Lost state now stops the machine rather than returning to an unknown place. Right.

## Check 7: x86
`arch/x86_64/interrupts.rs:464-486`. Right. The painted path is only a ring-3 fault with NO current task, which already
halted the machine. An ordinary program fault still kills that program and the kernel goes on. With the compositor
built in, the machine now counts down and restarts instead of halting. Not run by the builder.

## Not run by anyone
Any Orin; any real Pi; a core's own stack running out; a core that fails to stop in 100 ms; virt without GICv3; the x86
path above; the landed tip as a whole.
