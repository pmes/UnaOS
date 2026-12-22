# APSTACK (SR10238) — design: the x86 AP stack overflow in the killed-task reap

Base: exec-apstack at a2042ab18 (seat-l1-stria). x86_64 only.

## 1. What the captures show (read with awk, every serial capture under exec/scratch and exec/*/unaos/target)

Five AP-stack overflows in four captures, out of 39 captures that carry an Aether start (the lane); every one is a
`#DF` on an AP's guard page, never the BSP, and every one is the line after `[wc-a] close win=N`:

| capture | line | CPU | fault | rip resolves to | what was closing |
|---|---|---|---|---|---|
| busykernel/serial-f3.log | 3863 | ap1 | 0x3ccc9ff8 = lo-8 | `GlobalAlloc::alloc` (f3's own kernel.elf, base 0x3c07c000 from AP_STACKS) | VUG killed (WINX-8), its thread reaped on c1 |
| l3-sticky/run1/serial.log | 2980 | ap2 | lo-0x38 | (ELF rebuilt since; not resolvable) | VUG launched by quarry, killed |
| l3-justify2/serial-r6b | 5751 | ap2 | lo-0x18 | `sync::reg::acquire` (l3-scrolldamage ELF, same KELF max 0xc93b60) | AETHER closed after font_size=20 |
| l3-scrolldamage target/serial.log | 2916 | ap2 | lo-8 | `GlobalAlloc::alloc` | VUG launched by quarry, killed |
| same | 8987 | ap2 | lo-0x18 | `sync::reg::acquire` | AETHER closed after font_size=20 |

No capture carries a backtrace (`static_exit` prints cr2 and rip only).

## 2. The code

- x86 AP stacks: `smp.rs:36` `AP_STACK_SIZE = 4096 * 4` (16 KiB) in `.bss`, guard page below
  (`AP_GUARD`, STACKGUARD2). The BSP's scheduler runs on the firmware stack (>=128 KiB). Task
  kernel stacks are 16 KiB (`TASK_STACK_SIZE`), render/pump 32 KiB. aarch64 secondary stacks are
  `SEC_STACK_SIZE = 0x1_0000` (64 KiB, aarch64/smp.rs:42) and aarch64 retires killed tasks at a
  kill boundary on the task's own stack, so aarch64 has no scheduler-context reap.
- The x86 scheduler loop `sched::run()` runs on the AP stack with IF=0 (no interrupt nests on it;
  NMI/#DF/#DB/#MC are on IST stacks). Its READY arm and `park_blocked`'s PARK_SLEEP arm call
  `reap_killed(task)` for a task whose KillSwitch is armed — in scheduler context, on the AP stack.
- `reap_killed` -> `user_space_release` -> `term_release_edge` -> `memory::free_user_space_by_cr3`
  -> `syscall::win_close_slot` -> `wm::close` (prints `[wc-a] close`, then calls `composite()`)
  -> `composite_inner` -> `draw_window` -> `paint_window` -> `desktop::chrome_paint` ->
  `chrome_row` -> text draw (`font_core::ui::Engine::draw_with`, OpenType apply, variation deltas)
  -> heap `alloc`/`dealloc`. `wm::close` also runs winmemory -> prefs save (a FAT write) on the same
  stack. Static frame sizes in f3's ELF: `wm::close` 1760 B, `composite_inner` 3280 B,
  `draw_window` 2016 B, `serial_line::emit_src` 2272 B. Nothing recurses and nothing allocates while
  allocating; the depth is the sum of big frames on one legitimate path.

## 3. Measurement (temporary witness, not committed)

Witness: AP stack raised to 64 KiB for measurement; after every scheduler-context reap, finished
drop, blocked park and once a second when idle, the AP's paint high mark is read and a line
`[apstk] grow cpu= high= of 65536 site= tid=` printed when it grew; above 9000 B the stale return
addresses below the low-water mark are dumped and resolved offline against that run's kernel.elf.
Three full 900 s aether-lane runs (UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1
./arroyo test 900), one at a time, load 0.2-1.9:

| run | deepest reap (bytes of AP stack used) | deepest non-reap site | AP overflows |
|---|---|---|---|
| w1 | 12360 (PULSE killed: close + composite + prefs save + `[task] terminate`) | 4064 | 0 |
| w2 | 13800 (STAT/winx demo thread killed) | 4064 | 0 |
| w3 | 16040 (VUG launched by quarry and killed: the sticky/scrolldamage scenario) | 4064 | 0 |

The reap is entered with 528-560 B of AP stack in use. Every other scheduler-context site
(finished drop, blocked park, idle with interrupts) stays at or under 4064 B. w3's 16040 B leaves
344 B of the old 16384 B — one #PF frame and a few more bytes of glyph-shaping frame, which is what
the five historical captures went past. The deepest frames of w3's event resolve to
`chrome_row` -> `font_core::ui::Engine::draw_with` -> `Apply::apply_at` /
`ItemVariationStore::delta` -> `linked_list_allocator::Heap::allocate_first_fit` / `dealloc`:
the allocator is where the chain ends, not its cause.

## 4. The cause

The killed-task reap runs the whole window teardown — `wm::close`'s synchronous composite pass
with chrome text shaping, and a prefs save — on the AP's 16 KiB scheduler stack. Its legitimate
depth is measured at up to 16040 B (w3) and has exceeded 16384 B five times. The fault fires in
the allocator because the allocator is the deepest leaf of that path.

## 5. The fix

`smp.rs:36`: `AP_STACK_SIZE = 4096 * 16` (64 KiB), the size aarch64 already gives its secondary
stacks for the same role. Measured headroom: 16040 B of 65536 B (4.1x the deepest measured reap,
4x the old size). The guard page is unchanged (`AP_GUARD`, STACKGUARD2, `static_hit` /
`static_fault`), so an overflow still faults at its first touch and panics with the same line —
the detector is exactly as strict; only the room above it grows. Cost: 48 KiB x 8 `.bss` slots =
384 KiB.

Permanent witness (so the next sizing problem is a line, not a panic): at the tail of
`reap_killed` (both callers are scheduler context), `stackguard::ap_reap_room(tid)` reads this
AP's paint high mark (the same `high_mark` `tests stackroom` uses) and prints
`[stack] ap-room cpu=<n> high=<b> of 65536 site=reap tid=<t> (deeper than the old 16384)` once
per new per-CPU peak above 16384 B. A reap costs one scan of at most 64 KiB; reaps are ~10 per
boot. BSP skipped (firmware stack, `ap_guard_bounds` is None).

Alternatives considered and rejected:
- Reap on the dying task's own kernel stack (the aarch64 shape): that stack is also 16 KiB and the
  chain alone is ~15.5 KiB from reap entry, so it would move the overflow, not remove it, and turn
  it into a task halt in the middle of a teardown that holds the wm table.
- A reaper kernel task: changes the order of CR3 restore vs slot free across cores and the
  `mark_reaped` handshake timing; larger change, no measured need.
- Cutting the composite out of `wm::close` on the reap path: changes what the panel shows on a
  kill and the close-drain barrier order in wm.rs; out of this arc's scope.

Open (to QUEUE, not fixed here): `exit()` runs the same `user_space_release` chain on the dying
task's own 16 KiB kernel stack (SYS_EXIT of a windowed app). No task-stack overflow of that kind
appears in any capture (only the intentional `lockreg-guard`), but the measured chain leaves little
room there too.

## 6. How it is shown

1. Witness runs w1-w3 (above) on the 64 KiB size: three complete captures, 0 AP overflows, deepest
   reap 16040 B. Before the fix: 5 overflows in 4 of 39 captures, all on the same reap.
2. After the fix (witness removed, permanent `ap-room` line in): full aether-lane runs one at a
   time; complete capture, 0 `OVERFLOW stack=ap`, `[stack] room kind=apN ... of 65536` at boot; any
   reap past 16384 B shows as an `ap-room` line instead of a panic.
3. The artifact carries the change: `LC_ALL=C grep -a -o -F 'deeper than the old 16384'` on the
   built kernel.elf; the `AP_STACKS` symbol size in `nm -S` is 8 x 0x11000.
4. `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check`, whole.

MEASURE: PASS (independent read-only Opus agent, 2026-12-01; its one weak point: "by how much" past 16384 is a lower bound — the historical faults are 8 to 56 B under lo and the 64 KiB witness never caught a reap past 16384, maximum 16040; the permanent ap-room line is how the real figure arrives).
