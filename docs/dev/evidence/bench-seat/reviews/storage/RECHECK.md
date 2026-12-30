# Storage driver study, round 2 section 1: re-check against today's tree

- Sha read: **227eb2e6abd340de7f1f78f349c776850f024935** (branch exec-join, 2026-12-30). The study was read at 99a98dab6, an ancestor.
- Method: by reading only (`git show`, `git grep`, `git log`). Nothing was built or run. Every statement below is "by reading".
- Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/`. "mod.rs" is `drivers/xhci/mod.rs`, the GUARDED file: every cure there needs the owner.
- `arch/aarch64/sdmmc_tegra.rs` and `drivers/emmc2.rs` are unchanged since the study. mod.rs changed only in its write self-test (from about line 13306).
- **Counts, 22 findings: 15 still hold, 2 cured, 5 changed, 0 cannot tell.**

Which disk is which. The MacBook Pro image (`unaos/scripts/image-line.env`) has AHCI, AHCI writing and AHCI root, UnaFS, and the internal SD card read-write by default. It does not have UNAOS_NVME, UNAOS_IRQSTORAGE or tests-at-boot. So its root is the SSD over **AHCI** or the **internal SD card**; the NVMe notes concern other machines and QEMU.

Likelihood columns: (i) ordinary desktop boot and sign-in on the MacBook Pro; (ii) a heavy build writing and renaming thousands of files on UnaFS.

| id | driver | verdict | (i) MacBook boot | (ii) heavy build | cure in guarded file? |
|---|---|---|---|---|---|
| H1 | USB | STILL HOLDS | low; only if a stick is pulled mid-transfer | nil unless the build disk is USB | YES |
| H2 | Orin SD | STILL HOLDS | none | likely on the Orin | no |
| H3 | Orin SD | STILL HOLDS | none | possible on the Orin | no |
| D1 | Orin SD | STILL HOLDS | none | likely on the Orin | no |
| D2 | Orin SD installer | STILL HOLDS | none | none (install time) | no |
| D3 | USB, irqstorage | STILL HOLDS | none (not in the image) | none | no |
| D4 | USB card reader | STILL HOLDS | low; needs a card swap | nil unless swapped | YES |
| D5 | USB 4Kn | CHANGED (narrowed) | very low | very low | no (block.rs) |
| D6 | USB | STILL HOLDS | low; needs a misbehaving stick | nil on SSD/SD; real on USB | partly |
| D7 | USB + UnaFS | STILL HOLDS | nil for the root; moderate for files saved to a stick | must be cured if the disk is USB | YES |
| D8 | FAT | CHANGED | low | only FAT on USB | through D7 |
| D9 | USB self-test | CURED | - | - | - |
| D10 | Pi, default route | STILL HOLDS | none | low | no |
| D11 | Orin SD | STILL HOLDS | none | none in normal builds | no |
| V1 | block, FAT, Files | CHANGED (mostly cured) | very low | very low | no |
| V2 | all | CHANGED (mostly cured on x86) | low | low | partly |
| V3 | USB | STILL HOLDS | very low | nil unless USB | YES |
| V4 | USB > 2 TiB | STILL HOLDS | nil | nil | partly |
| S-a | internal SD card | STILL HOLDS | low on a good card | moderate stall if the build is on the card | no |
| S-b | AHCI | CURED | - | - | - |
| S-c | internal SD card | STILL HOLDS | low | low | no |
| S-d | USB | CHANGED | low | low | no |

---

## Part 1. Before the MacBook Pro boot

**The two worries that prompted this re-check are answered.**

**V1. A read that failed (or was busy) was latched as a permanent verdict. Block layer, FAT, Files. CHANGED, mostly cured.**
- Where: `drivers/block.rs:3822` (BUSYKERNEL SR10235: an unreadable answer is not latched, it is asked again); `block.rs:1219-1271` (BUSYACCOUNTS SR10241: while the boot-medium question is open, default writes are refused and it is re-asked); `fs/unafs.rs:700-712` (the bind stops on Busy, it does not probe past it).
- The "Busy at boot latches a wrong verdict on the boot medium" case is cured, by reading.
- What remains: a hard read ERROR of a stick's clean bit reads as "not dirty" (`removable.rs:353`, `:606`). Sequence: a dirty stick, one failed read of that sector, no "check this disk" offer. Loses nothing by itself.
- Cure: answer "unknown" and offer the check. removable.rs, not guarded.

**D9. A write self-test ran on every USB stick at every boot. USB. CURED.**
- By XHCISAFE SR10570: mod.rs about 13399-13401 returns unless `census::test_lane()`; it also writes only a blank sector or its own leftover. The MacBook image does not set tests-at-boot. The SD card self-test has a similar gate (`drivers/sdhc.rs:3149-3151`, SR10303).

**What still matters at that boot, most dangerous first.**

**H1. Pulling a stick from a root port during a transfer can panic the kernel. USB. STILL HOLDS.**
- Where: unwraps at mod.rs:8722, 8754-8756, 8921; the pump dispatches the disconnect inline (11623, 4217-4220); disposal drops the rings (6311, 6376, 3184-3204); `bot_pending` is not cleared and is matched by address alone (4374, 4418).
- Sequence: a read or write is in flight; the stick is pulled; the pump handles the port event and drops the slot's rings; the awaited completion arrives after it; the stage returns Ok; the next stage unwraps an empty ring; panic. If that late completion never comes, the wait times out instead. Whether real controllers post it is not known; that needs metal.
- Machines: MacBook USB, any xHCI with the stick on a root port, the Pi. Not Orin SD, SSD or SD card.
- (i) low, and avoidable: **do not pull a stick while it is being read or written.** (ii) nil unless the build disk is USB.
- Cure: after each `run_bot_stage`, answer NoDevice when the slot's rings are gone; no unwrap. **GUARDED: needs the owner.**

**D7. The UnaFS flush does nothing on USB and says Ok. UnaFS over USB. STILL HOLDS.**
- Where: `fs/unafs.rs:373-392` flushes only AHCI and NVMe, everything else is `Ok(())`. No SYNCHRONIZE CACHE (0x35) is issued anywhere in mod.rs or block.rs. Eject says "safe" after re-reading the clean bit, with no device flush (`removable.rs:679-708`, `:527-531`).
- Sequence: a save commits on a UnaFS stick; the root record reaches the flash before the tree it names; the stick is pulled or power is cut; the volume's newest root names blocks that were never written. For a FAT stick: the file's clusters or directory entry are lost after "safe".
- Machines: every machine with a USB volume. The flush is truthful on AHCI, NVMe, the MacBook's SD card and the Pi's SD card (those SD writes wait for programming and ask the card). On the Orin it rests on D1.
- (i) nil for an SSD or SD root; moderate for a person who saves to a stick and pulls it at once. (ii) must be cured before a build is trusted on a USB disk.
- Cure: send SYNCHRONIZE CACHE(10) from the block barrier, and before Eject answers. **The command needs a method in the GUARDED mod.rs: owner.** Until then, Eject could wait a few seconds or not say "safe" (removable.rs, not guarded).

**D6. A USB read can return Ok with old bytes in the buffer. USB. STILL HOLDS.**
- Where: `block.rs:705, 1512, 1582` look only at "Passed" and ignore the residue; mod.rs:8825-8830 and 8871 (only the OUT direction faults), 8888-8901, 9011, 9041.
- Sequence: a poor stick answers a READ short and says so in the residue; the tail of the buffer is the previous sector's data; FAT takes it as a directory or FAT sector, changes one entry and writes the whole sector back.
- Machines: every machine with USB storage. (i) low, needs a misbehaving stick. (ii) nil on SSD/SD; real if the volume is USB.
- Cure: in block.rs treat Passed with residue != 0 on a READ as Io (not guarded; covers the plain short read). The folded and stalled cases must also set the residue in mod.rs. **That half is GUARDED: owner.**

**S-a. The internal SD card is taken with a blocking lock held for the whole transfer. SDHC. STILL HOLDS.**
- Where: `drivers/sdhc.rs:4236-4237`; the budget at 3554-3556 allows up to 32 s for a 64-block write.
- Sequence: a slow card is programming; the desktop or a masked file read asks for the card and spins; the screen stalls, possibly until a watchdog acts. No data is lost by the stall itself.
- Machine: the MacBook's internal SD card. (i) low on a healthy card. (ii) moderate if the build is on that card.
- Cure: a bounded take that answers Busy, the shape AHCI and NVMe already use. Not guarded.

**S-c. Two SD card timeouts return without a reset. SDHC. STILL HOLDS.**
- Where: `sdhc.rs:1550-1554, 1578-1582` (the neighbouring error exits do reset).
- Sequence: one read or write times out; the data line stays busy; the next command fails too. A second false error, not a loss.
- Machine: the MacBook's internal SD card. (i) low, (ii) low. Cure: call `reset_cmd_dat` on both exits. Not guarded.

**Also know: one slow SSD command closes the SSD until restart.** Not in section 1; see Part 2, first item. Low at an ordinary boot.

---

## Part 2. Before a self-build is trusted with a disk

### New item A (request timeouts and error reporting): one missed deadline loses the disk for the whole boot
- Where: `drivers/ahci.rs:185` (1000 ms for every command except flush), `:1014` (10 s for flush), `:477` and `:544-566` (a miss MARKS the port and stops it; every later command is refused), `:1108-1112`. Only a test probe clears the mark (1226). `drivers/nvme.rs:109, 206-211, 240-247`: the same, and there the flush too has only 1000 ms.
- Sequence: the build makes thousands of small flushed commits; the SSD pauses more than 1 s to clean its flash; one write misses the bound; the port is dead until restart; UnaFS closes the volume to writes (`fs/unafs.rs` `writeheal`); every program gets -EIO. By design the last committed tree stays whole; the build and unsaved work are lost.
- Machines: MacBook SSD (AHCI), QEMU AHCI and NVMe, any NVMe machine. (i) low. (ii) plausible; how often is not known without a run on the metal. **This is the first thing to cure for a self-build.**
- Cure: on a miss, reset the port (COMRESET, or the NVMe controller) and retry once before marking it. Raise the write bound, and the NVMe flush bound, to about 10 s. ahci.rs and nvme.rs, not guarded.
- Error reporting otherwise: Busy and Io are now kept apart up to the program (EAGAIN/EBUSY and EIO, `fs/attrsys.rs:31-34`). A Linux program waits up to 30 s for a busy disk (`fs/diskwait.rs`), then gets the error.

### New item B (the barrier, end to end)
- UnaFS commit (`unaos/libs/fs/unafs/src/fs.rs`): write fresh blocks, flush (2419, or 887 on the staged road), write one 512-byte root record (2569), flush (2579). A flush still owed blocks later writes until it succeeds (5962-5970). By reading, the order is right.
- What the flush is, per driver:

| driver | flush | trust |
|---|---|---|
| AHCI | FLUSH CACHE EXT | real. The drive's IDENTIFY support bits for it are not decoded |
| NVMe | Flush | real, but bounded at 1 s |
| MacBook SD, Pi SD | no command; each write waited for programming and asked the card (CMD13) | truthful |
| Orin SD | no command; the card is never asked | **not to be trusted (D1)** |
| USB | nothing | **false (D7)** |

- FAT: a whole-file replace has a barrier (D8). Ordinary FAT writes issue none.

### New item C (what a Linux-personality program gets), `arch/x86_64/linuxabi/`

| call | what it does |
|---|---|
| `fsync`, `fdatasync` (sys.rs:1167-1180, vm.rs:1025-1042) | The same code for both. Writes back this program's dirty shared mapped pages of that file. On FAT also writes the held-back size and directory entry. Returns 0 or -EIO. **Issues no device flush itself.** On a directory or pipe: 0 |
| `msync` (vm.rs:1012-1023) | Writes dirty shared pages back; ignores its flags; -EIO on failure. No directory entry, no device flush on FAT |
| `sync`, `syncfs`, `sync_file_range` | **Not there: -ENOSYS** (sys.rs:1185-1190) |
| O_SYNC, O_DSYNC at open | Silently dropped |
| `write` on UnaFS | In pieces of at most 4096 bytes (sys.rs:506-520). Each piece is one committed transaction, flushed before it answers (`fs/vfs.rs:5877` -> `with_unafs_write`, `fs/unafs.rs:4563-4702`) |
| `rename` over a file | UnaFS: one transaction, old or new, never half (sys.rs:904-928). Refused if the replaced file is open. FAT: refused |

- So on UnaFS on the SSD or the MacBook's SD card, data is already on the medium when `write` returns, and fsync answering 0 is true. On FAT it is on the medium only as far as the driver's own writes are; on any USB disk it is not a promise.
- Cost: two flushes or more for each 4 KiB written. Expect a slow build and a constant stream of flushes, which feeds item A.
- Cure: serve `sync` and `syncfs`; let fsync call the block barrier on FAT; group small writes into larger commits. linuxabi, vfs; not guarded.

### Section 1 findings that belong here

**H2. The Orin SD lock is a plain mutex held across the whole transfer. Tegra SD. STILL HOLDS.**
- Where: `arch/aarch64/sdmmc_tegra.rs:1146, 1211, 1222, 3822`. The study left open whether a masked caller gets there. By reading, yes: UnaFS runs with interrupts masked and admits this card (`fs/unafs.rs:188, 624`).
- Sequence: a preemptible FAT reader holds the lock and is preempted; a masked UnaFS read on the same core spins for it; the holder never runs again; that core halts. I did not read whether `sync::Mutex` itself softens this.
- Machine: Orin only. (i) none. (ii) likely enough to matter.
- Cure: the bounded hold with preemption off (`block::hold`), or the Pi driver's claim; answer Busy. Not guarded.

**H3. After a failed data phase nothing resets the Orin's SD controller. Tegra SD. STILL HOLDS.**
- Where: `sdmmc_tegra.rs:565-567` (each command first waits for the lines to be free), `:1174-1202`, `:3773-3808` (error exits with no reset). `reset_cmd_dat` exists at 3200-3220 and is not called there.
- Sequence: one transfer times out; the data line stays inhibited; every later command fails; the root disk is gone until restart.
- Machine: Orin only. (i) none. (ii) possible. Cure: `reset_cmd_dat`, and CMD12 after a multi-block transfer, on every error exit. Not guarded.
- Seen while reading, not a study finding I re-checked: the Pi's `drivers/emmc2.rs` waits the same way (400) and its read and write error exits (752-780, 821-850) reset nothing; the only reset is at init (511). Worth the same cure.

**D1. Orin SD writes answer Ok without asking the card. Tegra SD. STILL HOLDS.**
- Where: `sdmmc_tegra.rs:3803-3810`, 1745, 1770, 499 (200 ms bound), 1419; block route `block.rs:1984, 2555, 2565-2573`. The UnaFS source names this hole itself (`unaos/libs/fs/unafs/src/fs.rs:2414-2418`).
- Sequence, silent: the card fails while programming; DAT0 is released; the driver answers Ok; UnaFS writes a root record naming that block; the file is garbage. Sequence, loud: a slow but legal write passes 200 ms and is reported failed, and then H3 follows.
- Machine: Orin only. (i) none. (ii) likely to meet the slow case.
- Cure: CMD13 after DAT0 is released, check the error bits and the `tran` state; 500 ms per block. Not guarded.

**D8. FAT issued no barrier. FAT. CHANGED.**
- `fs/fat/replace.rs:584-586, 665-684` (SR10253): the whole-file replace now has one, durable on AHCI and NVMe, order-of-issue only elsewhere. Used at `fs/vfs.rs:5518, 5612-5666`. Ordinary writes and fsync on FAT still issue none (`fs/fat.rs:7105-7126`).
- What remains is FAT on USB, sequence as in D7. (i) low, (ii) nil on UnaFS. Cure: with D7; then call the barrier from the FAT fsync road.

**S-a** (above) belongs here too if the build runs on the MacBook's SD card.

**Until these are cured:** run a self-build only on UnaFS on an SSD, with a copy of the source elsewhere. Not on USB, not on the Orin's SD card.

---

## Part 3. The rest

**D4. A card swapped in a USB card reader is used with the old card's geometry. USB. STILL HOLDS.**
- Where: mod.rs:7852, 7863 (UNIT ATTENTION gets a plain retry). The new disk identity (`fs/unafs.rs:268`, `disk.here()` in removable.rs) changes only when the USB device itself is published again.
- Sequence: card A is mounted; swapped for card B; the next write retries and lands on B at A's positions; B is damaged.
- Machines: any with a USB card reader. (i) low; (ii) nil unless swapped. Cure: sense 06/28 on a published unit withdraws it and probes it again. **GUARDED: owner.**

**D3. The interrupt-driven USB reader keeps the first stick's FAT geometry. irqstorage. STILL HOLDS in the code.**
- Where: `drivers/xhci/irqstorage.rs:366-369, 396-405`. Only in builds with UNAOS_IRQSTORAGE; not in the MacBook image.
- Sequence: stick A read; replaced by B; B is read or written through A's layout. (i) none, (ii) none. Cure: drop the cached volume when `usb_publish_gen` changes. irqstorage.rs is not the guarded file.

**D2. The Orin installer and format writers take no lock. Tegra SD. STILL HOLDS.**
- Where: `sdmmc_tegra.rs:1783-1850, 3139, 3157`. Sequence: the installer writes while another task reads the card; two commands interleave on one controller; a block goes wrong. Whether boot order allows a reader then, I did not read.
- Orin, install time only. (i) none, (ii) none. Cure: hold the H2 claim for the whole install. Not guarded.

**D10. The write guard is missing on multi-sector writes on aarch64. Block layer. STILL HOLDS.**
- Where: `block.rs:1527-1546` (the guard at 1533 is x86 only). Sequence: a Pi built with `sdw-ro`, or whose default disk was substituted, gets a multi-sector write; it goes through although single-sector writes are refused.
- Pi only. (i) none, (ii) low. Cure: call `guard_default_write_backend` at the head of `write_blocks`. Not guarded.

**D11. The Orin's counted write ignores `sdw-ro`. Block layer. STILL HOLDS.**
- Where: `block.rs:2003-2004` against its twin at 1984. Sequence: a build with sdwrite and sdw-ro together writes a card meant to be read-only. Mounts are still refused above it (`block.rs:2636-2641`).
- Orin, that build only. (i) none, (ii) none. Cure: the same `cfg` as the twin. Not guarded.

**V3. A USB phase error is returned with no reset. USB. STILL HOLDS.**
- Where: mod.rs:7684-7693. Sequence: the stick reports a phase error; the block layer says Io; the next command meets a device out of step and fails or reads short (then D6).
- USB only. (i) very low, (ii) nil unless USB. Cure: send it to `recover_bot_full`. **GUARDED: owner.**

**V4. A USB disk above 2 TiB is published as 2 TiB. USB. STILL HOLDS.**
- Where: mod.rs:11990, 12741, 12857. Sequence: such a disk mounts with a wrong size; writes past the cap are refused; a format would make a short volume.
- Rare. (i) nil, (ii) nil. Cure: READ CAPACITY(16) (**GUARDED: owner**), or refuse the disk at publication in block.rs.

**D5. A USB disk with 4096-byte sectors is published but addressed as 512. USB. CHANGED, narrowed.**
- The code is as it was (mod.rs:11997, 12022, 12037, 12848-12868), but the self-test writer is off (D9), FAT requires 512 (`fat.rs:65`, `removable.rs:408`) and so does UnaFS (`fs/unafs.rs:234-236`). I found no ordinary road that loses data; the disk does not mount. Cure: refuse it at publication, in block.rs.

**V2. Busy was turned into a plain error. All drivers. CHANGED, mostly cured on x86.**
- Kept now: FAT (`fat.rs:811, 848, 912, 961`), VFS (`vfs.rs:1410`), errno (`attrsys.rs:31-34`), AHCI, NVMe, and the block layer (SR10338, SR10274).
- Still lost: USB "no medium" and "write protected" become Io (`block.rs:705-709`); SDHC maps all to Io (`sdhc.rs:1540, 1544`); the Orin SD answers bare booleans; installers map Busy to Io (`install/mod.rs:246`, `install/pi.rs:106-108`). Effect: a wrong message or a stopped install, not a loss.
- Cure: carry the kind through each of those. The USB deferral part is in the GUARDED file.

**S-d. A failing USB transfer holds the bus longer than others wait. USB. CHANGED.**
- The wait is now about 6 s (`block.rs:82`), masked callers park on x86, and the loan can be shed (`block.rs:4745-4800`). A longer recovery still gives Busy, no longer a false EIO. aarch64 never parks. No loss.

**S-b. The AHCI flush was unbounded under a preemptible lock. AHCI. CURED** by AHCIREGLOCK SR10337 (`ahci.rs:1032-1039`, `dongle::with_port`). What remains: preemption is off for up to 10 s during a slow flush, and others get Busy after 1.5 s.

---

## Not read
- Study sections 4 and 9.
- emmc2.rs and sdmmc_tegra.rs in full: judged by "unchanged since the study" plus the quoted ranges. mod.rs outside the quoted ranges.
- Most of the UnaFS library, vfs.rs and fat.rs. `sync::Mutex` and `block::hold` inside.
- fs/users.rs, bootdisk.rs, exfat.rs; the installers beyond the quoted lines.
- Orin boot order. Whether a virtio block driver exists (I saw no such disk handle).
- The commits behind the cures: they are named by code and SR id.
- Nothing was seen on a wire or on metal. All likelihoods are judgements.
