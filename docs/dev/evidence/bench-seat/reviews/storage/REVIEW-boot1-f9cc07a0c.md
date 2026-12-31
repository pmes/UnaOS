# Review: exec-storage-boot1, d56b2032d..f9cc07a0c (last code change 6529afc9c)

**To be merged for the first install on the owner's laptop: YES WITH CURES.** Cure H1 before the merge, or tell the owner plainly:
"after the install, do not start from the stick while the installed disk is in; if a sign-in screen says two disks hold a system
volume, start again from the internal disk". M1 and M2 are a few lines each and belong in the same round.

**Worst thing that can happen to the owner's disk by reading, and how:** the power goes in the short moment between the primary
entry array and the primary header (install/gpt.rs:429-430): the primary table then fails its checksum and only the backup table is
whole. If the Mac's firmware does not use the backup, macOS does not start until the install is run again from the stick. No write of
the `--beside` road was found outside free space and the two tables.

Everything below was only READ. Nothing was built or run. Paths without a root are under `unaos/crates/kernel/src/`. QEMU results
named here are the builder's own (`docs/dev/evidence/storage/tests.txt`).

## HIGH

**H1. Started from the stick with the installed disk in: when the SATA disk is there first, no root for that start.**
fs/bootdisk.rs:3071-3072, :609-611, :3264-3274, :3562-3587; install/ahciroot.rs:109-128; fs/unafs.rs:646-649, :727-784.
- `root_pass_service` surveys as soon as any disk is present (bootdisk.rs:2903-2910). `pick_root` takes the loader's disk, else the
  first with a kernel. An installed SATA disk has the kernel. If the stick is not registered yet, the SATA disk is taken and put in
  `CACHE`, which nothing clears in that start. `unread_hold` waits only for a disk that is present and silent, not for an absent one.
- The new rule then says the other thing: `may_be_root(Ahci)` is `None` until the stick comes, then `Some(false)`, and `ROOT_NONE` is
  set. The FAT root is the SATA disk, and its system volume may not be opened. Either nothing binds, or the stick's volume is
  unlocked and "rides another disk" (`Why::TwoVolumes`). Its words are "Shut Down, and start UnaOS from the internal disk."
- How a person meets it: after the install, a start from the stick. SATA is brought up in the PCI pass and USB storage later
  (the note at bootdisk.rs:576-580), so on the Mac this order is likely; which order it has there is not known. In QEMU the stick was
  there in time. Before this range the same start worked, with the internal disk's root (a mixed system, but a usable one).
- It does not harm the disk. It does not stop the first install (no kernel on the SATA disk yet), a rerun after a cut (the start
  partition's head is withheld, so there is no kernel hit), or a start from the internal disk.
- Cure: while the loader's serial counts and its disk is not found, do not cache or publish a root on another disk before
  `STARTER_WAIT_MS`; answer "still looking". Test it with a stick that is attached late.

## MEDIUM

**M1. A grow that failed counts as a good install.** install/selfinstall.rs:1805-1808 returns `true` for every `Err`, also for an I/O
error half way or a volume that did not open, and no check follows. The caller (:2296-2315) then writes the last sector and the dialog
says the copy is the same. A restart of the disk is caught elsewhere, what was sent is read back (:1793), and the grow is laid out so
that the old size stays mountable, so this is mostly a silent small volume; but the check that would say so is not made.
Cure: on `Err`, run `fsck_target` again at the old size; not clean = `false`. Say the smaller size in the last line.

**M2. A busy read of the source gives an EMPTY system, and the person is told all is well.** install/unafsmirror.rs:57-68 returns
`None` for "no volume" and for "could not be located now" alike. selfinstall.rs:2200 passes `None` on, and :2294 makes a fresh volume.
No accounts, none of the owner's files; the install passes, and a second one beside is refused. The beside dry run does not say "copy"
or "empty". Unlikely in a signed-in session, costly when it happens.
Cure: when `/` is native and `source()` is `None`, refuse before the first write; print "copy of ... MiB" or "new, empty" in the plan.

**M3. After 20 s a start disk that could not be READ is taken as absent.** bootdisk.rs:3573 (`let _ = unread;`) and :3586. One busy
read of the stick after 20 s makes the internal twin the root of a computer started from the stick: the mixed system again.
Cure: `if unread { return None }`, with a longer limit of its own, and say it on the screen.

**M4. A finished install that does not start cannot be done again beside macOS.** selfinstall.rs:2202 (`beside-present`). If Apple's
start menu does not list the partition, or the copy is bad in a way no check saw, the ways out are deleting the two partitions from
macOS or erasing the whole disk. The refusal names neither. (Known: REINSTALL-ASK.md.)
Cure now: the refusal says "delete UNAOS-ESP and UNAOS-UNAFS in the other system, then install again".

**M5. The table moment named at the top.** gpt.rs:424-431. The order is right (backup pair, flush, primary pair, flush) and one pair is
whole at every point, if the disk's flush is honest. Whether this Mac starts from a backup table is not known.
Cure: none in code beyond this. Tell the owner to keep the charger in, and that running the same command again repairs it.

**M6. NVMe: a false twin.** fs/unafs.rs:5742 asks `may_be_root(Nvme)` before `locate_on(Nvme)` (:5747). A disk with only Windows on it
sets TWIN: the dialog "Two disks with UnaOS" is untrue and accounts on other disks are passed over. Not on the owner's machine.
Cure: locate first, ask after.

## LOW

- **L1.** Tokens bind port and sector count only (selfinstall.rs:1834, :2105-2109). The write works everything out again but does not
  compare with what the dry run showed; if the table changed in between it goes to another free span. For `--beside` still only free
  space. Another disk of the same size on the same port takes the ERASE token too. Cure: put the table's CRC in the token.
- **L2.** An old-style (hybrid) MBR is not looked at. LBA 0 is never written, but a partition named only there, inside what the GPT
  calls free, would be overwritten. Boot Camp disks have hybrid tables, whose entries normally are in the GPT as well. Cure: refuse a
  gap that a non-0xEE MBR entry touches.
- **L3.** The largest free gap wins wherever it is (`beside_plan`, :1982-2008), also one between two partitions. The dry run prints the
  range; the owner should compare it with what they left free.
- **L4.** Neighbours are compared by LBA 0 and the first 4 KiB of each partition. The words say so. What protects them is the grant's
  range (drivers/block.rs:3249-3276), not this comparison.
- **L5.** `fsck_target` opens the volume for writing and may drain a reclaim queue after the read-back; those writes are not noted.
  Cure: run it through `Noting` too.
- **L6.** selfinstall.rs:2275 "nothing else was written" is not exact: eight sectors of the mark were, in free space.
- **L7.** `BootLast::finish` (:617-631): if the last sector landed and both the flush and the put-back fail, the person is told to run it
  again and then hears "already installed".
- **L8.** Two sticks: `handle_of(UsbN(_))` is entry 0 (fs/fat.rs:1743), so the wrong stick may be asked for the system volume.
- **L9.** The two-disks dialog comes only when started from the stick. From the internal disk with the stick in, nothing is said.
- **L10.** `has_twin` (bootdisk.rs:3592, used at unafs.rs:8696) passes over the accounts of every other disk, not only the twin's.
- **L11.** The check of the copy opens it with the key in RAM; for cipher 0 the volume code does not consult the key further
  (unaos/libs/fs/unafs/src/fs.rs:1503-1510). So it does not show that the password or the 24 words open the disk's slot. That rests on the
  slot being a byte copy that is read back.
- **L12.** The digest map for 4,096 MiB is about 131,000 entries (4-5 MB) and its allocation cannot fail softly.
- **L13.** `--fixture slow|reset|name|flip` is in the owner's image (UNAOS_WITNESS). Only by typing it.

## The ten questions

1. **Writing where it must not.** Target: first SATA disk that is not the start disk (selfinstall.rs:79-91); an unreadable one is
   refused; the stick is never in the SATA registry; the UnaFS source is never SATA, and the file source is refused on the target's port
   (:204, :2214). `--beside` has its own function (:2245) and never falls through to the whole disk. `--force` does not reach another
   system's disk (:739). Free space is checked again when the grant is made (install/partition.rs:1612). LBA 0 is in no grant (:1625).
   Existing entries keep their bytes (gpt.rs:415-419). A backup header that is not in the last sector is taken where the primary names
   it (gpt.rs:353-399). Partitions start on 1 MiB. Arithmetic is 64 bit throughout; both ends of a write are judged against the grant.
   512-byte sectors are assumed; on a 4K disk no table would be found, and the beside road refuses.
2. **Started-from rule.** Loader passes the serial of its own FAT volume, 0 for none (unaos/crates/bootloader/src/main.rs:193-250). 0 or
   a known constant turns the rule off and the first volume wins, as before. Each installed start partition draws its own serial, so
   stick and copy differ. Late stick: H1, M3. Dialog: L9, M6. Nothing falls to the stick before sign-in when started from inside.
3. **Keyed copy.** The key is only in RAM, given out only for the very handle it opened (unafs.rs:3861); I found no print, log or write
   of it. Password and words: the slot is copied, and kept over the grow; the RAM leg opens it with both. No key: a keyed source is
   refused, an unkeyed one is copied. See L11.
4. **Read back.** Every piece sent is read back after a flush, the grow's sectors too (:1793), the newest write replacing the older sum.
   A read error is tried five times, then stops the install. One differing 8-byte word is always seen; a wrong chunk otherwise passes
   with about 2^-64. Whether the drive answers from its own cache is not knowable here. A stop leaves the disk unstartable. See M1, L5.
5. **Refusals and dry run.** One body for both (`beside_ready`, :2178). Only in the write: the grant slot being taken (:2258), the disk
   leaving (:2260), and the administrator (:962, which the dry run prints). "Nothing was written" is true at those; L6 is the exception.
   Tokens: L1. The dry run does not say copy or empty: M2.
6. **A cut at each stage.** macOS's partitions and LBA 0 are untouched at all of them. The next start from the stick is the stick's own.

   | Cut | The disk then | What the person does |
   |---|---|---|
   | before the table | old table whole; a mark in free space | start from the stick, sign in, dry run, the printed command |
   | in the table | one pair whole; macOS perhaps not starting (M5) | the same; it repairs the table |
   | copying, reading back, growing | table new, start partition marked, not startable, nobody's root | the same; the same two partitions are used |
   | in the last sector's write | either of its neighbours in this table | if the disk is not in the start menu, the same |
   | after it, before the dialog | complete | start it; a rerun says "already installed" |

   If the stick's volume has become larger than the partition in the meantime, the rerun ends with `no-free-space`.
7. **drivers/diskslow.rs** is test code only: words for NOT RUN, a flush counter, the test's own flush. ahci.rs and diskcmd.rs are
   unchanged. I see no way for it to give an install a false Busy. DISKSICK: the answer was Busy in all three runs, late (544, 102, 226
   for 150 ms) while other steps were late as well; a busy host is a fair reading, a pass on a quiet one is not shown.
8. **Beyond words?** console.rs: a progress line now replaces the last one on the drained road too. video/dialog.rs: two titles, dialogs
   that stay. video/install3.rs: a comment and a test's stage list. wholefile_core: a new cause `OtherName` with its words and trace
   letter; it is decided before the key and file checks, as `Rides` is. amber_core: one re-export, one test prints NOT RUN. Nothing else.
9. **Guarded files:** player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy and video/text.rs are not in the range.
10. **What no test in the range covers:** a real SSD, its flush and a real power cut; the Mac's start menu and firmware with the new
    table; macOS afterwards; a hybrid MBR; two free gaps; a stick that comes late; two sticks; NVMe; the 24 words at a real start of the
    installed disk (only in RAM); an I/O error inside the grow; a busy source; a table changed between dry run and write; a 4K disk; a
    grow to hundreds of GB; the password changed on one twin; `tests selfinstall` in the boot battery; DISKSICK on a quiet host.

## Open points

- Which is registered first on the Mac, SATA or the stick? One start's serial log answers how likely H1 is (`[vfs] root-pass BOUND source=`).
- Does this Mac start from a backup GPT, and does its start menu list a second EFI partition on the internal disk?
- The two twins drift apart: a password changed on one is not changed on the other. Nothing tells the person.
- Pulling the stick during a transfer (RECHECK.md, H1 there) was not looked at again: the stick stays in until the machine is off.
