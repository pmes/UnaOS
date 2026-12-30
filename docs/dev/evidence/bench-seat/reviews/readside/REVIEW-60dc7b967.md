REVIEW: PASS WITH CONDITIONS

exec-readside, tip 60dc7b967 (code tip 103e574e6), diff from 6793912c7. Read by sha only; nothing built or run.
Paths are under unaos/crates/kernel/src unless given in full. "Read" means from source, not from a run.

## Findings, worst first

### F1 (condition 1): one refused settings load holds every save until the session user changes
- prefs.rs `load` (:364-446): a refused folder listing or legacy read pushes HOLD_ALL ("*"); a refused domain read holds that domain.
- `ensure_loaded` (:452) stores LOADED_FOR and marks PREFS_SEEN BEFORE the load and whatever its result. Nothing loads again when
  the volume appears or the device recovers. The other callers of `reload_from_store` are apptrust.rs:623 and fixtures.
- 103e574e6 makes NoSuchVolume a refusal (:186-195, :305). So a build with no login, or a desktop up before its root binds, holds every
  save for the boot. The queue row PREFS-LATE-VOLUME says this. The same hold follows from a device busy for both asks of `once_more`
  at login (x86 FAT: two claim waits; UnaFS root: two sets of 8 restarts, no sleep between); the row does not say that.
- What a person sees: `set_applied` rolls the tree back and returns Err("held: ..."), but `set_sys` (:740) drops the error. Its callers
  (settings window, dock, brightness keys, by its own doc) apply the change live. It works, then is gone at the next login. The only
  notice is the serial line `[prefs] save held`. `decisions_flush` likewise keeps answers in RAM for the boot, serial line only.
  So yes: settings a person changed can be silently lost.
- The opposite hole (error read as absent, defaults written over the file) is CLOSED here: only NoSuchPath is absence, migration needs
  an empty hold list, the clamp re-save skips held domains, `watch_deleted` acts on NoSuchPath only.
- Fix: while a hold comes from a refused READ, load again from `prefs::service`, paced (about 1 s), merging nothing over the files;
  keep the hold for a parse failure. Say on screen once that settings are not being saved.

### F2 (condition 2): a masked FAT writer without a ParkScope now spins up to 8 s with interrupts off
- fs/fat/replace.rs `vol_lock` (:207-247): masked and NotMine falls to `spin_loop` until 4 x hw_wait_budget (about 8 s).
- Holders now sleep while they own the slot: a parked path syscall takes the slot in vfs.rs (create / write / replace / fat_hold) and
  parks at PARK_SITE_CLAIM for up to 6 s. `busy_park` does not look at the slot (and need not: it is not a spinlock).
- Roads without a scope on x86: the Linux-ABI calls (linuxabi/mod.rs:563 "IF masked by SFMASK"), with KERNEL_PRINCIPAL so
  authorize_write passes on FAT: linuxabi/sys.rs:243-244, 257, 405, 727, 750, 770 and sys3.rs:224-241. Only four x86 syscalls open a
  scope (arch/x86_64/syscall.rs:30063, 30719, 30760, 30982). If the parked holder belongs to the spinning CPU it cannot wake there:
  the CPU is dead to input for the whole budget, then the call answers -EACCES (sys.rs maps every error to it).
- At 6793912c7 there was no volume lock on these roads, so this is new.
- aarch64: SYS_PATH_WRITE reaches `fat_hold`/`vol_lock` from the masked SVC (selfdiag.rs path_fulfil -> put_file / write_all_at), and the
  hold is taken before authorize_write, so a principal that will be Denied waits too. arch/aarch64/syscall.rs:28304 says no syscall
  may take that lock. The two texts disagree.
- Fix: a ParkScope in the Linux-ABI file-mutating calls (or at their one entry); on aarch64, and for any masked caller that is not a
  parker, `vol_try_lock` then busy.

### F3 (condition 3): savers that do not use vein_ring3 lost their only wait on a UnaFS root
- x86 selfdiag kernels ran the whole of `sys_pathio` under `pausable`: a busy `stat` in a write (MKDIRS, TRUNC, append) waited up to
  2 s. Now `vfs_busy` asks once, `with_unafs_arm` holds NoPark, and in a masked syscall its 8 restarts are `spin_loop`, not hlt
  (unafs.rs:911). On a holder that is not running they end almost at once.
- vein_ring3 callers are covered (`retry_busy`, 2 s). These are not: user-una/src/fs.rs:172 (Ctrl+S), :189 (unlink), :203 (mkdir);
  user-aether/src/store.rs:87; user-holocron/src/main.rs:256 and :350; user-diag/src/main.rs:132. On a briefly busy UnaFS stick those
  saves can now fail where they used to land. This is the worst outcome you named. QUEUE RING3SAVEBUSY lists the programs but as
  older debt, not as a wait this round removed.
- Fix: make `path_write1` public and send those calls through it (identical request, safe to repeat; never the rename).
- On FAT the same savers are better off than before (6 s park, and the swap keeps the old file up to 32 KiB).

### F4 (condition 4): BLKBUSY-FX can print PASS with failed or skipped legs
- fs/fat/replace.rs:2780, 2791, 2803, 2817, 2824: a failed `reset_old` yields the text `FAIL(reset)` / `FAIL(reset2)` and does NOT set
  `fail`. Legs R, W, K and P can all read FAIL and the line still ends `-> PASS ::`.
- Fewer than 3 CPUs: all six x86 legs read `skip` and the line still ends PASS.
- x86-fat.spec:361 `REQUIRE :: BLKBUSY-FX: .* -> PASS ::` accepts both; the FORBID at :362 wants `-> FAIL`, so it misses them.
- Leg A accepts `prefs=novolume`, which is what the recorded run shows: prefs refused by a busy device has not run.
- Fix: set `fail` in the reset arms; REQUIRE `A=ok.* R=ok.* W=ok.* K=ok.* P=ok.* X1=ok.* X2=ok`.

### F5 (condition 5): an unreadable Trash index shows as an empty Trash, and Empty still deletes everything
- fs/trash.rs:186 `entries()` turns the error into an empty list. `count()` and `usage()` follow, so Quarry's prompt reads "delete 0
  items for good" (video/quarry/ops.rs:823) while `trash_core::empty` (libs/fs/trash_core/src/lib.rs:405) lists the folder, deletes
  every item and writes an empty index.
- Older than this range for a read error, but wider now: INDEX_MAX went from 4 MiB to 1 MiB (:500), so an index between the two that
  worked is refused as `too-big`. That person sees an empty Trash, restore refused with "trash index unreadable", and can still trash
  more (append reads nothing), so it never shrinks except by Empty.
- Fix: carry the error to the dock and Quarry ("the Trash could not be read") and refuse Empty's count prompt on it; put INDEX_MAX back
  to 4 MiB or say why not (UnaFS homes use attributes; this is FAT homes only).

### F6 (note): what the one-wait rule still stacks
- The admitted one: refused at once, then parked on the re-ask: 2 s + 6 s.
- Kernel callers: `once_more` in prefs asks twice, and an unmasked claim now waits 3 x budget (drivers/block.rs:5631), so a dead-busy
  FAT device can cost 6 s + 6 s per refused read, inside the desktop service pass (video/settings.rs:484 -> prefs::service). Before
  this range the same claim waited 2 s.
- `vol_lock` (8 s, unmasked kernel caller) and then the claim (6 s) are two sleeping waits on one save road.
- A whole-file read is several calls, each with its own park bound.

### F7 (note): wording
- user-una errno_text(EAGAIN) begins "the loader refused", and is used for saves and renames too.
- replace.rs:121 says the volume slot is "never slept on"; the park sleeps while its owner holds it (leg X1/X2 is that case).

## The eight checks
1. ONE-WAIT. The seven x86 VFS sites ask once; stacks in F6; roads that lost a wait in F3.
   - Login, account create: users.rs, login and seat files are untouched; on FAT they write through `store_mount_write` and write_grow,
     not the volume lock; the unmasked claim wait is longer, not shorter; on UnaFS `with_unafs` is as before. No new instant refusal.
   - Prefs save: kernel task, claim wait longer; F1 is the hold, not the wait. Trash: the same, F5.
   - Rename never re-asked: right (one that landed and answered busy would be asked into ENOENT). It never waited in the VFS before.
   - Spawn once: acceptable, not a regression. FAT parks 6 s; a UnaFS stick can refuse at once and the person reads EAGAIN with "or the
     disk stayed busy". A refused spawn made nothing, so one retry in user-una and user-midden would be safe.
2. Error read as absent, then defaults written: none found in prefs. trash.rs:129 maps NoSuchVolume to "no index", but no write follows
   that could land. linuxabi/sys.rs:251-257 creates on any stat error with O_CREAT; an existing name is refused, nothing is lost.
   linuxabi/sys.rs:243-244 O_TRUNC is unlink then create: a refusal between loses the file (the TRUNCINPLACE class; add this site).
3. Lock order. FAT table and DIR locks hold the preempt-off count, which `busy_park` refuses, so no park under either; the RMW park step
   runs outside the closure. UnaFS MOUNT and the commit ticket hold NoPark. Kill path: the probe answers Stop, Busy unwinds; reaped in
   the probe-to-switch window, `release_dead_quiet` and `park_release_dead` give both slots back. A reap between whole RMWs can leave
   lost clusters; move_entry and the long-name rename do their paired writes inside one DIR hold, so no two live names from a park.
   A composite over 32 KiB, or on a removable stick, reaped between unlink and write loses the old file (REMFATREPLACE, TRUNCINPLACE).
4. read_index: a shorter or longer replace is caught by the size re-check, three tries, then busy; an equal-size one is whole because
   one read crosses no publish (seq_read). Torn: not found. Oversize: F5.
5. claim_run / set_fat_entry_inner. Copy 0 Busy goes up with nothing written, so the re-run finds its entries free; a later failure rolls
   back under the same FAT hold and is not re-run; dropping the `cur == ours` rule removes a way to adopt another claimer's cluster.
   The tail link failing rolls back the run's copies too. If the rollback itself fails the answer is Io and clusters may stay marked:
   lost, never owned twice. No double claim found. No run injects a busy into either function.
6. aarch64 `arm_wait`: same budget, tries, permit and refusal terms for the read sites, with one difference: a held FAT volume slot counts
   as a lock, so the stat inside put_file_said, put_file_atomic and write_all_at on FAT answers busy at once where it used to wait 2 s.
   vein_ring3 re-asks writes for 2 s; the savers in F3 do not. Intended by the decision, but not "the same for every site". No aarch64
   boot has run; FATREPLACEARMFRESH holds a red FATREPLACE there.
7. Accounts seat: no diff in users.rs, the login files or seat.rs. Its callees changed only in how long a claim waits (F6), so a probe of
   a busy stick can take up to 6 s where it took 2 s. As I passed it otherwise.
8. Specs. BUSYWORD: can go red, and did with the old word restored. BUSYREAD (x86-aether.spec): the code computes each term, can go red,
   has not run on x86. BLKBUSY-FX: F4. Also: the test-fat verb stops at standing failures before scoring x86-fat.spec (28/43 by hand,
   12 forbidden hits), so none of the new REQUIRE lines gates anything until that is fixed.

## Not covered by any run so far
Any aarch64 boot; BUSYREAD on x86; prefs refused by a busy device; the prefs hold and re-read; ring-3 retry_busy in a boot; a busy
injected into claim_run or set_fat_entry_inner; a second FAT writer from the Linux ABI while a parker holds the volume slot.
