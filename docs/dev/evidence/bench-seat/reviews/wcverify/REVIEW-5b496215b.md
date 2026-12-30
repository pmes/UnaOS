REVIEW: PASS WITH CONDITIONS

WCVERIFY round 2, `39ba3b2f8..5b496215b` (last code fefe0ca65). Read by sha; nothing built or run. wm = video/wm.rs, alloc = allocator.rs,
both under unaos/crates/kernel/src at 5b496215b. Statements are by reading unless a log is named.

Fit to land once L1 and L2 are in. Both are a few lines. They need a type-check; the next lane that runs anyway covers the rest.

# Conditions

L1 (before landing). The refusal must not take the system's own windows. `heap_full` stands at the head of `create_inner` (wm:23715) for every row.
   `login.rs` answers a refused create with `screen open window=no (create refused — headless form)`: the login or locked card is then not on
   the panel. Dialogs are refused the same way. Apply the bound to app rows only (`!compat && owner_asid != 0`, less the kernel-owner band), and
   for them call `wincap::note_open_refused`, which posts the notice. Today a refused app window gets one serial line and nothing on screen.
L2 (before landing). A small block caught by the hold is lost for the boot, and leaves the slow path on. `keep_slow` counts a block under 24 bytes
   (or loosely aligned) but does not link it, so `blocks` never returns to 0 and BUSY never clears (alloc:1280-1293). With exact spans no
   such block can hold a window's surface. But the 33rd span is merged into the last (alloc:1268), and the merged range covers unrelated
   heap, small strings included. Fix: return false (free it) for a block too small to link. A surface of five pixels does not exist.
L3 (before the next bench image). Run one x86 lane with UNAOS_WCG_PAYGO=1. The image line arms it, dea7b8a21 rewrote its state cell, and it is
   type-checked only.
Queue: Q1 the forgiven core (section a). Q2 the check's `UNJUDGED (another pass)` arm makes a REQUIRE miss by timing; retry it instead.
Q3 its `release(..).0 - before` can underflow if another core releases in between; use saturating_sub, as the line below it does.

# (a) Correctness of the hold

- handed out again: no. A kept block is never given to the heap, so it stays allocated until `release`.
- double free: no. `release` unlinks under HELD, then calls `ALLOCATOR.dealloc` with no lock. If a new span covers the block by then it is kept again,
  and the loop ends because no pass over the list finds it.
- who is covered: `heap_leaving` runs in the TABLE section that empties the row, in `close` (wm:2674) and `close_owner` (wm:2772). A pass counts itself in the
  TABLE section of its snapshot, so a pass that saw the row is counted before the span exists, and `release` sees that count. `shell_remint` (wm:10304)
  re-points a row with no hold, but the old buffer belonged to a dead shell and nothing frees it. The compat paths re-point at user or static memory,
  or at the buffer the row was just created with.
- quiet test: the same rule as the surface runs, with the count taken before the row is in the table.
- never released: (1) a pass that never ends keeps BLIT_ACTIVE above zero, so everything closed after it stays. That desktop is already stopped.
  (2) a core declared dead that never returns: its credit stays in BLIT_FORGIVEN_CORE, so `blit_quiet_since` (wm:34458) answers no, for the whole boot, for every
  window shown BEFORE the death. Windows shown after it are free of this. The desktop is alive in this case, so closing a few large old windows can
  reach the bound for good. It fails safe, and L1 makes it bearable. Surface runs have the same property.
- in an interrupt, or masked: HELD is taken with interrupts off, so a handler on the same core cannot meet it held. An NMI handler that frees could; the heap lock has
  the same limit.
- with the allocator lock held: `keep` runs before the heap lock, `release` frees after dropping HELD, and the two are never held together. The order is
  TABLE then HELD; the quiet test inside HELD reads atomics only.
- recursion or allocation: none. The link lives in the block's own first 24 bytes. A pass still reading sees six wrong pixels (the comment says three).
- `realloc` is the default (allocate, copy, free), so it goes through the hook.
- evidence: the plant (a guard held on the closing core, masked close, immediate free) logs `kept=(1, 262144) freed_after=true` in both planted runs. No other line
  shows a kept block, so it has not been needed in a clean run.

# (b) Cost

Idle: one atomic load per free, nothing on alloc. While any close of a heap surface is between its TABLE section and the end of its drain, or anything
is kept: each free takes one global spin lock with interrupts off and compares at most 32 ranges, normally 1. That lasts as long as the pass being waited
for (up to about a second under a full read-back in witness builds, milliseconds otherwise). `release` restarts its walk per freed block, which is
quadratic in kept blocks; normally that is one. Acceptable. In the forgiven-core case the slow path stays on for the boot: correct, slower, Q1.

# (c) The quarter-heap refusal

64 MiB on x86, 12 MiB on the Pi. A person sees a window that does not open and no reason (L1).
Can a program force it? Not directly, by reading. Its surfaces are frames runs or slot records, which its close does not free into the heap. Only
kernel windows have heap surfaces, and only bytes freed while a pass is in flight are kept. The next pass end with no pass running returns them. So opening and
closing fast does not accumulate; it needs a pass that does not end, or the forgiven core.

# (d) A simpler cure?

Handing the surface to wm at close, and freeing it after the last pass, is the cleaner design: ownership is explicit and dealloc stays untouched. It
also means changing about forty close sites that keep surfaces in different ways (a static Vec, a grown block with its own retire slots, a buffer on
a task's stack), and each site missed is the old fault again, silently.
I would ship the hook. It covers every owner, present and future, for one load. Move to owned surfaces if the owners are ever unified; then the hook goes.

# The other conditions as built

- W1, unresolved RACED: done, in all three specs, and row-gone stays free. The paygo image can now go red on `cause=source`; the builder queued that honestly.
- W2, tip run on x86: done. Clean r3 log PASS 40 FAIL 0; planted PASS 42 FAIL 5 RACED 1, with the two BIG windows that closed under the read now FAIL.
- W3, Pi run: done, one FAIL (below).
- W4, re-damage before the line: done. The release goes first, so another core may take the verdict before the seal; the seal then fails and the line still says
  reread=no. A false red at worst.
- W5, verdict per window: done with generation and stage in one compare-exchange; a late commit from a closed window changes nothing. `born` is 29 bits, never 0
  until it wraps. The two bitmasks are gone. Sound.
- fefe0ca65: right. The pixel is read first and the row looked up after, so Held means nobody had taken it yet. One bounded try-lock per walk, only on a bad pixel.
- W7 (a higher window opening during a walk): queued.

# The Pi FAIL

Real, and older than this branch. The same window, position and colours (win=2 64x64 at (152,46), got=0xc0c0c0 want=0x5a5a5a) FAIL in three earlier logs
from other branches: scratch/serialloss/logs/serial-pi.log, scratch/platform/m/serial-pi-p3.log, scratch/platform/pi-manual-gored.serial.log, with 7745 to 15425 bad
pixels against 361 here. pi4-regression.spec's header describes the class. The colour is fbcon's default text colour; the cause is inferred, not traced.
The window is a test window, but the mechanism is not test-only: `fbcon` paints the panel directly while there is no console window, and does not
subtract live windows. On the bare Pi image a person running a windowed program while the console prints would see text over it. On an image with the
desktop it is limited to the time before the console window opens. The verifier is right to fail. It does not block this branch; the queue
row and its cure (subtract live windows, as `present_background` does) are right.
