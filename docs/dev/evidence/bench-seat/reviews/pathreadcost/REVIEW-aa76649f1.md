REVIEW: PASS WITH CONDITIONS

Conditions:
1. (before landing) Call `mountcache::changed()` after `KB_UNLOCKED.store(true)` at fs/unafs.rs:3641.
2. (before landing) In `mountcache::table`, sample `locked()` before the build too, and hold nothing if either sample is locked.
3. (before landing) Make MOUNTCACHE fail when nothing is held, stop it counting other tasks' builds, and compare each mount's backend and source, not only its prefix.
4. (may follow) Add fixture legs for a generation move during a build, a USB publish and retract, and an edit to a clone.
5. (may follow) Correct the "never the new stick" comment at fs/removable.rs:130-131, and ledger the same-slot, same-size swap as an open hole.

Change: exec-pathreadcost aa76649f1 over bdd641a91. Read by sha; nothing built or run. Line numbers are aa76649f1's,
under unaos/crates/kernel/src/.

Not fit to land as it stands: finding 1 can fix the wrong volume at `/`. The cure is one line. The design itself
(change first, declare second; hold only at an unmoved generation) holds up everywhere else I followed it.

## Findings, worst first

1. BLOCKER, new. The unlock of a keyed root declares its change BEFORE its last fact changes.
   - fs/unafs.rs:3630 makes the `Edge` (generation moves) and installs the mount. fs/unafs.rs:3641 stores
     `KB_UNLOCKED` later, with no `changed()` after it. When the root is already bound (:3625) nothing is declared at all.
   - Interleaving: an ask reads the generation after :3630 (mountcache.rs:128). The root still reads as locked, so
     `survey` and `keyheld_unafs` answer from KEYHELD (bootdisk.rs:599, :3126) with the locked root's word, which
     gives a FAT `/`. The unlock then stores :3641. The end check (mountcache.rs:147) sees unlocked and an unmoved
     generation, and holds that table.
   - Result: `/` is the boot FAT for every later caller until some unrelated change. A hit never reaches `survey`, so
     KEYHELD is not cleared either. Before this change the next call rebuilt. The window is short (KEYHELD builds
     do no walk, so they are quick), but preemption widens it and the result persists.
   - Cure: `changed()` after :3641. Also refuse to hold when the root was locked at the START of the build.

2. FIXTURE, new. MOUNTCACHE (mountcache.rs:162-225) sees little of what can break.
   - `builds <= moves` (:220) stays green when nothing is ever held: a root whose bind never lands declares a change on
     every ask (bootdisk.rs:1300), giving 64 builds, 64 changes, PASS.
   - It can also go red falsely: BUILDS is global, and two tasks building after one move count 2 builds to 1 change.
     In the same way another task's build can satisfy `forced >= 8`.
   - `same` (:194) compares prefixes only. A table with the right names over the wrong sources passes, and finding 1
     on a FAT-shaped layout is exactly a question of which backend sits at `/`.
   - It calls `changed()` itself, so removing any one of the real declarations leaves it green. No leg covers a stick
     swap, eject, unlock, poison, a mid-build change, or a caller editing its clone.

3. PRE-EXISTING, but the new comment claims otherwise. The x86 stick guard (removable.rs:132) compares index, slot id
   and block count. block.rs itself says slot numbers are recycled. A same-size stick on the same index and slot,
   swapped between two `service` passes, passes the guard, and `reconcile` (removable.rs:229) keeps the old record: old name, old
   `VolState`, old FAT[1] location. The next write may then set the dirty bit at the OLD stick's sector on the NEW one
   (removable.rs:585-589). Rebuilding per call had the same hole. The guard is right for a different slot or size: index 255
   resolves to no disk, so it answers an error. "Never the new stick" (:130-131) is too strong.

4. PRE-EXISTING, unchanged. A clone's backends name a source INDEX, not a disk. A reader that keeps a clone across a
   swap reads or writes whatever now holds the index. Callers keep a clone no longer than they kept their own table.
   aarch64 USB sticks and SD card swaps: the SD drivers register at probe only, and I found no removal path that
   retracts a card, so no declaration exists to be missed.

5. COST ONLY. While a UnaFS root is refused or an AHCI grant is live (ahciroot.rs:87), every ask declares a change and
   nothing is held. That is the old cost and is safe, but nothing on the wire says so except builds= against hits=.

## What I looked for and did not find

- Races in the cache itself: a table stored after a bump carries the old generation and never matches; an older builder
  overwriting a newer one costs one rebuild. Both counters only rise.
- Bind paths: `Edge::new` runs before the install into MOUNT (also through BIND_OUT), which breaks the stated rule, but
  a reader that sees no mount declares a change itself (bootdisk.rs `None` arm, unafs.rs `bind_root_on`), so nothing
  stale is held. All three `mem::forget` sites declare. `force_remount` drops the Edge.
- Deadlock: `changed()` is one atomic, safe under MOUNT and with interrupts off. HELD is never held across a build, a
  read or a table drop, and nothing is taken under it.
- Copy-on-write: `mount` and `unmount` both go through `Arc::make_mut`; no caller I found edits a held table in place.
- Security: backends carry the kernel principal and a posture, never the caller's; the principal arrives per call, and
  `write_veto` is read per call. No per-person view was applied at build time, so login and logout change nothing.
- Cameras: `PtpFs` holds only a name and asks the live session, so an equal name with a new camera is safe.
- Installer: `format_fresh` declares before it writes, but asks under the live install grant are never held, so the
  first ask after the release rebuilds.
- Memory: one held table plus one reference per live clone. No growth.
