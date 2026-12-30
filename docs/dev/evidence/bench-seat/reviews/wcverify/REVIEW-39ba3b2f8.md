REVIEW: PASS WITH CONDITIONS

WCVERIFY, `1077e7560..39ba3b2f8` (exec-wcverify). Read by sha; nothing built or run. wm = unaos/crates/kernel/src/video/wm.rs at
39ba3b2f8. "By reading" is what the code says; what comes from a log is named as such.

# Conditions

Before landing:
- W1. A lane must notice a RACED window that ends without a verdict. No spec and no script reads RACED today:
  x86-witness.spec:274 and pi4-regression.spec:584 forbid only `-> FAIL`, tools/serial-analyzer.py has no RACED case. Add to the specs that
  hold those lines, and to x86-wc.spec, which has no `[wc-d] verify` rule at all:
  `FORBID \[wc-d\] verify .*cause=(source|table-busy|row-changed) reread=no -> RACED`. That is every sealed window; `row-gone` stays free.
  If a cap on row-gone is wanted it needs a counter; the clean lane had 0 RACED.
- W2. Run the tip. 9db465637 has not run. One x86 lane clean, one with the planted pixel (the closing BIG window must now print FAIL).
- W3. Run the Pi image at the tip. aarch64 is compiled only, and both the one-copy blit and the new repair rule are live there.

Queue rows, or fix now if cheap:
- W4. A failed re-damage is dropped (wm:7197). The line says `reread=yes`, but if TABLE is contended for all the tries the row is not
  damaged; a window that never repaints is then never read again and nothing says so. Print the outcome, or seal it.
- W5. The verdict state is stored by id with plain stores (wcd_commit wm:9270, wcd_unwind wm:9318). A closed id can be handed out while the
  old pass still runs. 9db465637 sends the closed-with-bad-pixel case back to FAIL, hence to `wcd_commit` (wm:7445), which can mark the NEW
  window as judged. It only follows a printed FAIL, so no lane goes green by it. Skip the commit when the row is Gone.
- W6. Abandoned drain and heap surfaces: section 1. Old, not made by this branch.
- W7. `occ_after` is taken before the walks (wm:6756). A higher window that opens during a walk leaves this row Held and is charged as FAIL.
  Old; it can now also reach `charged`. Re-take it with the last row lookup.

# 1. Is (b) only the checker? Yes, by reading, for the case seen

Order in `close`: row cleared under TABLE, then `DrainBarrier::drain()`, then the erase, then return; the owner frees after that. A pass takes its
row snapshot and `BlitGuard::enter()` in one TABLE section (wm:5962), so a pass that saw the row is already counted when the drain looks, and
a later pass sees DRAIN_PENDING and leaves. So clearing before draining does not open a window on the memory.

- BIG's surface is a `frames` run: freed only when no pass, no counted present and no core's translation can reach it, else retired. The
  forgiveness hole from the last review is closed at wm:11078 (the count moves again per credit).
- pacer: its copies are read under their own locks; the presenter's source read is counted.
- the log fits: `moved=0` means every wrong pixel's source still held the reference value when it was re-read, and got= is the desktop colour.
  A freed and reused surface would show as moved. This supports the reading; the race was not reproduced.

What remains, older than this branch: the drain can give up. It does so after 2^30 spins (wm:12147), and at once when the pass it waits for is
on the same core and the closer cannot yield (ARM 2, wm:12037). `close` then returns with a pass still in flight. `frames` surfaces are safe,
because they check for themselves. Heap surfaces are not: Facet drops its surface right after `wm::close` (video/facet.rs `close`, `closed_free`),
and `close_drain_wait` cannot help because the close's flight ends with the abandoned drain. A read of freed heap is possible there. The clean and
the planted logs of this work have no DRAIN ABANDONED and no DRAIN SAME-CORE line.

# 2. Desktop in the closing box

Not a flash on every close. It needs a desktop-layer present with damage inside the box while a pass is in flight. There is no close animation in wm. The
desktop drawn there is what the erase is about to draw; windows underneath are still subtracted by `occluders`, so they are not painted over. The
visible result is the box emptying a moment early. The bad order is the other one: the in-flight pass draws the closed window AFTER that desktop
paint, so it reappears until the erase. That can last as long as the rest of the pass.

Draining before clearing the row is the wrong fix by itself: the next pass would snapshot the row again. A right version is barrier up,
drain, clear, erase, barrier down. It keeps presents to the row alive during the wait and changes the order three functions share (`close`, `close_owner`,
`minimise`). Not worth it for this. The removed repair redraw (`verify_repair`) was the larger cause of a window coming back, and that is right.

# 3. Can RACED hide a real fault?

Only one path prints RACED (wm:7159-7203). It needs a bad pixel, or a pardon that excused one.
- row-gone: a fault seen in the first walk is now charged. One seen only in the second walk is lost, and cannot be re-read. Acceptable.
- row-changed: the same, and it is re-read once. On aarch64 the second walk is the one that asks whether pixels reached RAM; a fault only
  there, with the window raised or moved meanwhile, is excused.
- source: real and moved pixels in one read are all excused. With the one-copy reference it cannot happen, but a stage-2 chunk is not
  copied (wm:8136, `whole`), and the bench image arms UNAOS_WCG_PAYGO. Kernel furniture has no pacer copy, so an animated kernel window can race
  twice there.
- table-busy: a real fault with TABLE contended at the lookup.
The count is one re-read per window for its whole life, over both stages (wm:7172). The second race seals the window (wm:7187): no verdict, for
ever, printed as `reread=no`. Under paygo an UNPAID line follows. Nothing fails a lane on it: W1.
A window that races for ever does not loop; it goes quiet after two.

# 4. The one-copy reference

- failure: `try_reserve_exact`, then the old row-range copy, then the old SKIP with the latch handed back. No panic path in it.
- size: a whole-box verdict already took a buffer of visible rows x columns, so 20 MB at 2880x1800 is not new for it. New: a BANDED first verdict
  now copies the whole surface, and the buffer is zero-filled before the copy, so memory is written twice.
- held: the pass's gate and guard, and whatever interrupt state the caller had (a syscall present is masked). No TABLE lock. The next
  statement but one, `surface_checksum` (wm:8204, 9506), already walks the whole surface byte by byte with volatile reads in the same place, and I expect
  it to cost more than the copy. If the hold matters, that is the one to cut.
- Pi: once per window in stage 1, and once more after a race. The kernel heap is 48 MiB there; a full 1920x1200 surface is 9.2 MB for the length of the
  pass. One long frame at a window's first showing, not a steady cost. Not timed on metal; keep the queue row.
- pointer safety: `rw.surf` points into the buffer that `VerifyRef` owns. `verify_reference` has no `None` after the swap, and `verify_window` has no
  return before it restores the address (wm:7082). Sound.
- side effect: `[wc-g]` now samples the copy on those passes, so it cannot see a source changing under the blit for a window's first draws.

# 5. 9db465637

Right. A desktop writer takes its table snapshot after the row changed, so a row still Held after the first walk means the first walk's bad pixels are
not a close's or a move's. It adds one bounded try-lock and only when a bad pixel was seen. Busy counts as not Held, so the miss is towards RACED,
not towards a false FAIL. The FAIL line then reads the closed window's live surface for `cksum=`; the pass is still counted, so that memory is
protected like the rest of the pass (section 1's exception applies). See W5 and W7 for what else it touches.

# 6. The try-lock

Bounded: 4096 tries, interrupts masked only for each try (`verify_table`). It cannot hang or deadlock a pass. A clean read never takes it. Starved, it
answers Busy: RACED table-busy, one re-read, then sealed. W1 makes that visible, W4 covers the dropped re-damage. The older pardon from the same
contention printed 4 times in the clean lane, so contention on TABLE is ordinary, though none of those reads had a pixel to excuse.

# Evidence read

serial-x86-green.log: PASS 47, FAIL 0, RACED 0, SKIP 4. serial-x86-gored.log: PASS 41, FAIL 3, RACED 2, SKIP 4. Both match the builder's account.
The clean lane is one run and the old rate was 2 to 4 a run. No run since the fix has met an unplanted close under a read.
