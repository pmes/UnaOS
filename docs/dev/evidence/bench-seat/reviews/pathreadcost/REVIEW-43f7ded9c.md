REVIEW: PASS WITH CONDITIONS

exec-pathreadcost, tip 43f7ded9c, over 329add14a. Read by sha; the reviewer built and ran nothing. Paths are under
unaos/crates/kernel/src unless said.

## Condition D1 (before landing): the split commit's write phase goes round the guard

fs/unafs.rs:4345, `splitwrite::write_phase`, writes the staged blocks through a device it opens itself, at that moment:
`SdSectorDevice::open_on(handle)`. `open_on` records the disk that is there NOW (:233). If another stick stands in the
place, the new device belongs to the new stick, `own_disk()` compares that stick with itself, and the writes go through.

This is the usual path, not a corner: `with_unafs_write` is what `NativeBackend` uses for its write verbs (vfs.rs
:1902 and on). On x86 `wc`, for a task and an unciphered root, each commit stages in HOLD 1, releases MOUNT, writes in
`write_phase`, then flips in HOLD 2.

What happens on a swap between HOLD 1 and the write phase, or before the first table ask when the op's reads succeed
(warm copies served from RAM by handle, or a copy of the stick):
* The staged data and map blocks land on the new stick, at addresses free on the OLD volume. On the new stick they can be
  live data. The whole staged commit can land there, not one block.
* The flip is then refused, because the mount's own device is guarded. The new stick's root record is untouched, but the
  overwritten blocks stay overwritten.
So the LEDGER sentence "writes only to the disk it was opened on" and the QUEUE sentence "The write half is closed" are
not true at this tip. The hole is older than this commit; the commit claims to close it.

Cure: take the mount's own disk in HOLD 1 (`fs.device.sector_device().disk`), carry it in `Stage::Split`, and have
`write_phase` refuse unless the device it opened has the same `disk`, or give the new device that DiskId. A refused phase
returns false, and HOLD 2's whole commit then goes through the guarded device and fails cleanly.
A fixture can reach this: stage, republish the fixture disk, write, expect a refusal.

## Condition D2 (with D1): one lane at the final tip

The builder's directory holds type checks (rc=0 for x86image, pi, tegra, zenbook) and a wall run for this tip, and no
serial log newer than the lanes of 329add14a. The guard now sits under every UnaFS write. Run the UnaFS lane once after
D1; its MOUNTCACHE, DIALOG2 and unafslock write lines are the ones to read.

## C1: met

The verdict sets the flag (mountcache.rs `root_here`), `dialog::service` -> `root_refused_notice` raises the alert
(dialog.rs tail), it waits while another alert is up, a failed post is tried again, and acceptance of the right disk
before it is shown clears the flag. Once posted it is not withdrawn. The person reads the full sentence as the message.
Cosmetic: the window's title bar is cut at 24 bytes (`TL`, dialog.rs:109), so it reads "This is not the system d". The
fixture was changed to compare only 24 bytes, which hides it. A shorter title would do.

## C2: met

bootdisk.rs:603: `unread_walked` runs before the locked return, and PENDING is cleared on both locked returns. When
`keyheld_take` answers after a claim was taken, the claim stands, but with PENDING empty the first ask after the unlock
walks at once.

## C3, the rest

* Which backends have the guard. USB roots (`Global` over USB, `Usb`): yes, by DiskId. AHCI, NVMe, SDHC, the Pi's and
  Tegra's SD: `disk` is None, so no guard. The SSDs are fixed disks. SD cards have no removal event or number
  (SDCARDNOREMOVAL in QUEUE), so a swapped SD root card is still written to. Known and written down.
  An SD root is not wrongly refused when a USB stick arrives: `source_unit(Default)` answers only when the global device
  IS USB entry 0 (fat.rs:1990).
* A swap during a write. `own_disk` is asked once per `write_sector` / `write_sectors`; a 4 KiB block goes out as eight
  sector writes on USB (`handle_write_multi`), so up to one block can follow a swap. A swap takes an unplug, an
  enumeration and a publish, so this is negligible. The root flip is a single sector.
* What a refused write does to the live mount. No panic and no half commit. `write_slot` fails before the RAM root moves
  (unaos/libs/fs/unafs/src/fs.rs:1415), `commit_inner` and `flip` unwind, and `write_root` also discards the mount. The
  volume is copy-on-write with no journal; the right stick keeps its last committed tree, plus at most leaked blocks.
  The unwind re-reads from whatever stick is there. If that is garbage the allocator is closed; if it is another UnaFS
  volume its tables are loaded, but no write follows, because the device still refuses.
  That unwind can also replace the remembered commit number by the new stick's own, or leave none, so an OLDER copy of
  the stick may then pass `judge`. It is read afresh, so no stale tables are laid over it. Not a condition.
* What the person sees for a save at that moment. TextEdit asks for a table first (textedit.rs:473), so the swap is judged
  before its write: no root, the save fails, and the alert gives the reason once the verdict settles (about 2 s). The
  failed save itself is printed to serial only (textedit.rs:551); the text stays in the editor, still marked unsaved.
  That silence is older than this branch; worth a QUEUE line of its own.
* Same stick replugged. A save by path asks for a table, which judges the stick, drops the old mount and binds afresh, so
  it normally works at the first try. Only a kept table or a direct `with_unafs` caller meets the refusal. It gets an I/O
  error whose text ("the disk was replaced") is lost above the sector layer (`Backend("unafs-write")`). It is not a true
  sentence for the person, but no person-facing save was found that takes that path. The next path ask cures it.
* A bind before anyone has judged is refused (`root_refused`, now on ROOT and the registry): right. SWAP and ROOT are
  taken masked throughout: right.
* The LEFT part of the CLONENAMESINDEX row (reads in the window, one block, the SD probe after a Busy restart) is
  accurate, apart from the write phase above.

## Fit to land?

After D1 and D2. D1 is a few lines. Still owed: the metal run (pull, own stick back, foreign stick).
