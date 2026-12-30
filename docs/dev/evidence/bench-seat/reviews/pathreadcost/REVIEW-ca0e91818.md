REVIEW: PASS WITH CONDITIONS

Round 2: aa76649f1..ca0e91818. Read by sha; nothing built or run. Lines are ca0e91818's, under unaos/crates/kernel/src/.

The round 1 blocker is closed. Three gaps remain in the NEW disk identity; each is a few lines.

## Conditions before landing

1. fs/mountcache.rs:239 `root_here` takes a FAT serial match alone as "the same card", and our own media share serials.
   - install/selfguard.rs:392 says our FAT32 formatter leaves the serial at 0. builder/src/vm_image.rs:106 passes no id, so
     the fatfs crate writes 0x12345678. amber_core's formatter defaults to 0x554E4153 (fat32.rs:19, fat32_format.rs:56).
   - So this is not "only a bit-for-bit clone": any other UnaOS stick made the same way, put in the root's place, becomes
     `/`, writes included. A true clone of a FAT root is acceptable. A clone under a native UnaFS root is not, once the
     running system has written since the copy: the mount's in-RAM metadata belongs to the other medium.
   - Require size, cluster count, serial and the kernel match (`compare_window`) together, never accept serial 0 or a
     known constant as evidence, and drop the UnaFS mount when the disk number changed. Unique serials in the
     formatters are the lasting cure.
2. fs/bootdisk.rs:957 takes the USB snapshot before the walk. A stick published during the walk is then walked, found, and
   recorded with `disk: None` (:1000, :1027), which means "not USB".
   - `root_here` (:237) and `split_here` (:251) then accept whatever sits there for the rest of the boot. For a root this is the
     ordinary asynchronous boot: `Default` is empty, the stick publishes, `Usb` finds the kernel.
   - On aarch64 `others` also fails to see that entry as accounted for and mounts the same disk a second time.
   - Treat a USB source with no number as a walk to be made again, not as "not USB".
3. fs/exfat.rs:90 still keys its volume cache on index, slot and size, and nothing clears it on a pull. `reconcile` now
   correctly drops the old volume, then `exfat::probe` hands the new stick the OLD volume's label and geometry. Key it on `DiskId`.

## May follow

4. fs/removable.rs:254, :388, :320: EJECTED and REFUSED also still key on slot and size. EJECTED is never pruned when the disk
   leaves, so an ejected stick replugged on a recycled slot does not mount.
5. fs/removable.rs:554: Eject before `reconcile` has seen a swap writes the clean bit at the old stick's sector on the new
   one. Ask `v.disk.here()` first. (`RemFat::mutate` on a kept clone is the queued CLONENAMESINDEX.)
6. SURVEYBUSY, bootdisk.rs:594 and :3150: the time is stamped only AFTER a walk, so every task asking during a slow walk of a
   dead disk starts its own, and each one doubles the backoff. Claim the retry before walking.
7. bootdisk.rs:602 still caches a root found while another disk did not answer (`unread`). A busy boot disk plus a second
   stick carrying this kernel gives the second stick `/` for the whole boot. Older than this change.
8. drivers/block.rs:988-989: `register_sd` stores the geometry before BACKEND, and the closing `changed()` was removed. The hash
   moves at the first store, so a table built between the two is held. On the Pi this runs before USB arrives, so it
   should be harmless; swap the stores or restore the call.

## What was asked

- Blocker: closed. unafs.rs:3641 declares after the store; table() samples the lock at both ends. The installs (:807, :3630, :4589),
  the probe (:3434) and `keyboot_adopt` (:3933) declare after their stores. No sibling found.
- Registry hash: reads go through each registry's own lock. A collision needs matching 64-bit values with both
  counters unmoved: negligible. Same size and slot 0 hash alike, so an SD, SATA or NVMe disk replaced by one of equal size
  would not move it; nothing retracts those today (queued as SDCARDNOREMOVAL).
- Cost per ask: one list, a handful of short lock takes, and now a copy of the table's rows (one string each). Small beside
  9 ms, but a hit is no longer one reference count. No metal figure exists.
- Tracked: a reader between release and bump builds from the new value and is not held, or is served the old table for that
  instant. The writer itself goes on only after the bump, so Eject's flush still comes after it.
- Boot FAT gate: `bind` arms only when `/` really is the native volume on x86. A FAT-root machine is never armed. A native
  machine whose bind fails later stays armed, so its FAT refuses writes, as before. Before the first native bind, and while
  a keyed root is locked, the gate is open, as before. No new loss either way.
- A running root cannot change: once a root is found it is cached and never surveyed again. A late stick takes `/` only on a
  machine that has no root, which is the intended behaviour.
- A foreign stick in the root's place is mounted nowhere (it is skipped as "the root's disk"). Safe, but silent.

## Fixture

- Most in need of a leg: the unlock store (unafs.rs:3641). It is the one that already broke, and its failure fixes the wrong
  `/`. Then the root grants. The registrations are covered by the hash; the forgets leave stateless backends.
- `mid` cannot go red if the generation re-check is deleted: the table would be held at the older number and the leg asks
  only for "not the current one". Harmless in effect, but it is not evidence for the check.
- `swap` tests the serial rule with an inverted serial, so condition 1's shared serial passes it.
