# The storage driver contract, measured against every driver (design sheet, wave 36, revision 2)

Read-only study. Tree: `exec-keeper-trunk` at `99a98dab6` ("docs/evidence: the bench's plans, the two failed-save
reviews and its state note"), checked out at `/root/unaos-bench/scratch/cloud/wave36/rev-trunk`. Nothing was built,
run or changed. Every anchor below is `path:line` at that sha, relative to `unaos/crates/kernel/src/` unless it starts
with `docs/`, `unaos/` or `handlers/`. `mod.rs` alone means `drivers/xhci/mod.rs`. The specification statements marked
(spec) come from NVMe 1.4, ATA8-ACS, the SD Physical Layer Simplified Specification, SPC-4/SBC-3 and USB MSC BOT 1.0
as the authors know them, not from the tree.

Revision 2 merges revision 1 with four addenda (GAP-block, GAP-sd, GAP-usb, GAP-seat) whose readers read the code
ranges revision 1 had not read, line by line, and with the editor's own reads of the call paths the addenda left open
(§9). This file stands alone: the bench seat cuts arcs from §6 without the addenda.

## 0. Coverage

### 0.1 Read in full, and by whom

| reader | what was read in full |
|---|---|
| sheet author (r1) | `docs/dev/LAWS.md`, `docs/CODEX.md`, `docs/dev/blueprint/INDEX.md`, `shape.md`, `storage.md`, `docs/dev/evidence/wave36-seat/SAFE-SAVE-PLAN.md`, `drivers/nvme.rs`, `drivers/ahci.rs`, `drivers/emmc2.rs`; `drivers/block.rs` 1-250, 556-1005, 1340-2040, 2500-2940, 3175-4255 |
| block reader (GAP-block) | `drivers/block.rs` 250-555, 1005-1340, 2040-2500, 2940-3175, 4255-5519 (end of file), with 30-56 and 130-141 again; census sites `drivers/xhci/ptp.rs` 1850-1870, `fs/fat.rs` 800-812 and 836-852, `fs/unafs.rs` 278-340 and 2805-2822, `install/mod.rs` 232-256, `install/pi.rs` 90-114, `fs/exfat.rs` 50-58, `shell.rs` 6902-6912, `arch/aarch64/ga10b_fw.rs` 200-215; `tests.rs` 3688-3760; `unaos/libs/fs/unafs/src/storage.rs` 125-165 |
| SD reader (GAP-sd) | `drivers/sdhc.rs` whole (1-4341); `arch/aarch64/sdmmc_tegra.rs` whole (1-3862) |
| USB reader (GAP-usb) | `drivers/xhci/irqstorage.rs` whole (1-832); `mod.rs` 2700-2799, 3179-3253, 4180-4479, 6160-6419, 7340-9059, 9600-10379, 10660-13560, 14850-14939, 17090-17169 |
| seat (GAP-seat) | `drivers/block.rs` 1522-1600, 2613-2660 |
| editor (r2) | `drivers/block.rs` 1730-1830, 1975-2000, 2530-2570, 3336-3346, 3476-3482, 3561-3574 (call paths for SDHC reads and writes, Tegra writes, posture names); `fs/fat.rs` 6860-6928 (deferred dirent); spot reads for the anchor check in §9 |

`drivers/block.rs` is now read in full across the sheet author, the block reader and the seat. `drivers/sdhc.rs`,
`arch/aarch64/sdmmc_tegra.rs`, `drivers/xhci/irqstorage.rs`, `drivers/nvme.rs`, `drivers/ahci.rs` and
`drivers/emmc2.rs` are each read in full by one reader.

### 0.2 Read by section only (sheet author, r1)

`drivers/xhci/mod.rs` 2700-2760, 7400-7860, 8855-8880, 8998-9030, 11915-12225 (now covered by the USB reader's
ranges above); `fs/fat.rs` 60-130, 785-1115, 1262-1360, 1810-1835, 4240-4262, 4689-4699; `fs/unafs.rs` 180-420,
736-750; `fs/removable.rs` 462-560; `fs/bootdisk.rs` 2300-2345; `fs/vfs.rs` 68-92, 1215-1230; `fs/attrsys.rs` 15-60;
`unaos/libs/fs/unafs/src/fs.rs` 1265-1300, 1405-1430; `storage.rs` 140-160; `adapter.rs` 80-95;
`docs/dev/OS/07_USB_STORAGE/ahci.md` 1-50, 310-345; `docs/SECURITY.md` 517-560, 773-800.

### 0.3 Searched only

`drivers/smart.rs`, `fs/volumes.rs`, `fs/rootdisk.rs`, `fs/fatperf.rs`, the rest of `fs/bootdisk.rs`,
`docs/dev/OS/07_USB_STORAGE/sdhc.md`, `usb_xhci.md`, `unaos/docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md`,
`xhci_concurrency.md`, the rest of `docs/SECURITY.md`; every CDB literal in `mod.rs`; `SYNCHRONIZE`, `MODE SENSE`,
opcodes 0x35/0x1A/0x5A in `drivers/xhci/` and `drivers/block.rs`; `BlockError::` and `Denied` in the kernel crate;
`impl ... BlockDevice for` across the tree.

A statement about anything not listed above is NOT MEASURED; the full list is §8. Nothing in this sheet was seen on a
wire capture or on metal: every finding is MEASURED IN CODE only.

## 1. FINDINGS THAT LOSE DATA OR HALT THE MACHINE

Ordered by consequence: halts first, then silent loss or corruption of data, then wrong verdicts that lead to loss,
then delays. Every item is MEASURED IN CODE only; none was seen on a wire or metal capture. The row that closes each
is named.

### 1.1 Halts

**H1. USB root-port removal during a BOT transaction can reach an `unwrap()` on a dropped ring (kernel panic).**
Proven by the code, call by call: the BOT pump drains the event ring while a stage is pending (`mod.rs:11623`
`if self.drain_event_ring_once() {`); a Port Status Change event is dispatched inline (`mod.rs:4217-4220`); a CCS = 0
edge on a port not being enumerated disposes the slot (`mod.rs:6311` `let disposed =
self.dispose_disconnected_slots(port_id);`); disposal calls `reset_soft_state` (`mod.rs:6376`), which takes the bulk
rings (`mod.rs:3185-3186`, `core::mem::forget(r)`), clears the CBW and data buffers (`mod.rs:3202-3204`) and zeroes
the endpoint numbers (`mod.rs:3246-3247`). `bot_pending` is a controller field disposal does not clear, and the claim
matches the awaited TRB by address alone (`mod.rs:4374` `let is_match = param == p.wait_trb_phys;`, `:4418`). If the
awaited TD's completion (success, short packet, stall or babble) is drained after the disposal, `bot_transfer_once`
proceeds to the next stage and unwraps the missing ring: `mod.rs:8754-8756` (data stage after the CBW) or
`mod.rs:8921` `let ring = self.slots[slot_id as usize].bulk_in_ring.as_mut().unwrap();` (CSW stage).
Trigger: a USB disk on a root port is pulled while a transfer is pending, and the controller posts the awaited TD's
completion after the Port Status Change event. What depends on controller behaviour, NOT MEASURED: whether any real
xHCI posts that completion after the PSC event. If none arrives, the command waits out its whole pump budget
(`mod.rs:11642-11643`), recovery finds `in_ep == 0` (`mod.rs:9694`) and the ladder returns `Err(Timeout)` after a
back-off settle (`mod.rs:11401-11406`): a delay, not a panic. The hub-downstream path does not dispose inside the
pump (`mod.rs:10187-10193`, teardown at `mod.rs:14860-14937`), so it is not exposed. Disposal during a recovery
settle is caught by the ladder abort latch (`mod.rs:11080-11087`, `:11411-11414`). QEMU cannot hot-unplug
usb-storage on either leg (`drivers/block.rs:2948-2950`), so no QEMU leg has ever exercised this. Closed by U8.

**H2. Tegra `SD_BLK` is a plain mutex held across a whole transfer, not masked and not preempt-off.**
`arch/aarch64/sdmmc_tegra.rs:1146`, `:1222`, `:3822`; `tegra_sd_card_blocks` takes the same lock (`:1211`). Trigger:
a holder preempted mid-transfer and a masked or preempt-off contender on the same core spin forever: the WEDGE-10 F2
shape emmc2 already closed (`drivers/emmc2.rs:129-169`). Whether any masked caller reaches `SD_BLK` on the Orin is
NOT MEASURED. Closed by T1.

**H3. A Tegra data phase abandoned with DAT Inhibit set is cleared by nothing on the block path; every later block
command then fails until reboot (inference from the code).** `send_command` returns at its entry wait when the lines
are inhibited, with no reset (`arch/aarch64/sdmmc_tegra.rs:565-566` `if !wait_clear(base, STATUS, ST_CMD_INHIBIT |
ST_DAT_INHIBIT, CMD_TIMEOUT_MS) { return Err(read32(base, INTERRUPT));`); the block read and write primitives return
with no reset and no CMD12 (`:1174-1202`, `:3773-3808`). A working `reset_cmd_dat` exists (`:3200-3220`) and is used
only by identify and the probe (`:820`, `:3251`, `:3273`, `:3596-3627`). Trigger: any data-phase timeout on the
block path. Not observed on metal. Closed by T3.

### 1.2 Silent loss or corruption of data

**D1. Tegra writes return success without a card status check, under a fixed 200 ms bound, and a failed CMD25 leaves
the card in receive state.** Every Tegra writer waits only for DAT0 release under `DATA_TIMEOUT_MS` = 200
(`arch/aarch64/sdmmc_tegra.rs:499`) and issues no CMD13: the block-path CMD24 (`:3806`, then `true` at `:3810`), the
armed CMD24 `write_block_at` (`:1419`), and the installer CMD25 `write_blocks_at`, which waits DAT0 once after the
auto-CMD12 under the same 200 ms for the whole run, not scaled by block count (`:1770`), and Buffer Write Ready
between blocks under 200 ms (`:1745`). Consequences: (a) a programming-phase failure (CARD_ECC_FAILED, ERROR,
WP_ERASE_SKIP, reported only by a later SEND_STATUS (spec), as SDHC's comment records at `drivers/sdhc.rs:2869-2872`)
returns `Ok`; (b) 200 ms is below the SD write-busy limit (250 ms, 500 ms for SDXC; spec), so a legal slow write is
convicted; (c) on any CMD25 failure before the block count is reached, the function returns `false` with no CMD12
and no CMD/DAT reset (`:1735-1773`), so the auto-CMD12 never fires and the card is left in `rcv`; nothing in the
install path closes it. CMD25's callers are the GPT writer, ESP zero pass (`:2497-2499`), FAT32 format (`:2506`),
tree clone (`:2526-2549`) and UnaFS format (`:2124-2182`, `:2279`), all through `SdInstallTarget::write_sectors`
(`:1829-1850`). The block layer's Tegra write is live in the default build: `write_block_tegra_sd` routes to
`tegra_sd_write_through` under `sdwrite` and not `sdw-ro` (`drivers/block.rs:1979`), which calls
`tegra_sd_write_block_512` (`:2550`); `sdwrite` is default-on (`drivers/block.rs:2499-2500`). Closed by T2 and T3.

**D2. Tegra installer and UnaFS-format writers take no lock.** `SdInstallTarget` holds a `base` and a `&Card`
(`arch/aarch64/sdmmc_tegra.rs:1783-1786`) and its `write_sectors` calls `write_blocks_at` / `write_block_at`
directly (`:1836-1843`), while the block backend was already published (`:3139`, before the install is stashed at
`:3157`). Trigger: a block-layer read or write of the card while the deferred install writes; two command sequences
interleave on one controller. Whether boot ordering lets that happen is NOT MEASURED. Closed by T1.

**D3. irqstorage keeps the first stick's FAT geometry across an unplug and a replug.** `irqstorage.rs:358-361`
("Cache the mounted volume's GEOMETRY across requests (the BPB fields are stable for the boot ..."), `:387-392`.
Trigger: x86 `irqstorage` build, a stick unplugged and a different stick plugged. File ops including `write_at`,
`write_grow` and `delete_located` then run with the first stick's BPB against the second stick's sectors. Only a
failed first mount leaves the cache empty (`:389`). Closed by W0.10.

**D4. A swapped card in a multi-slot reader is read and written through the old geometry.** A medium change is not a
disconnect and is not re-probed; the LUN census runs only at bring-up (`mod.rs:12630-12631`). The new card answers
UNIT ATTENTION, which earns a plain retry (`mod.rs:7852` `if key != 0x6 && key != 0x2 {`, retry at `:7863`), and the
retry reaches the new card with the old published block count and size; nothing retracts or republishes on 06/28
(spec: not-ready-to-ready, medium may have changed). A card inserted into an empty LUN is never published. Closed by
U13.

**D5. A USB stick with 4096-byte logical blocks is published with a geometry the transfer code does not honour.**
READ CAPACITY admits 512..4096 (`mod.rs:11997`), READ(10)/WRITE(10) size the data stage as `blocks * 512`
(`mod.rs:12022`, `:12037` `let len = (blocks as u32) * 512;`), the block layer sizes the copy from `block_size`
(`drivers/block.rs:1467-1481`). `publish_extra_luns` (`mod.rs:12848-12868`), `usbw_keepout_ceiling`
(`mod.rs:13358-13362`) and `mission_write_selftest` / `restore_sector` (`mod.rs:13500-13553`) assume 512 too.
Trigger: a 4Kn stick. Closed by U6.

**D6. USB reads return `Ok(len)` with stale buffer bytes on three paths.** The block layer checks only
`res.status == Passed` (`drivers/block.rs:701`, `:1372`, `:1507`, `:1577`). (a) A short IN whose residue agrees is
admitted by the driver (`mod.rs:8862-8870`, `:9041`). (b) The zero-data CSW fold returns `Ok(Passed)` before CSW
validation and without a residue check, with the CSW bytes in the data buffer (`mod.rs:8825-8830`, `:8443`). (c) An
IN data-phase stall followed by a Passed CSW skips the buffer invalidate and the residue check (`mod.rs:8888-8889`,
`:8899`, `:9011` `if !data_stalled && ...`). Trigger: a device that answers a READ(10) short, with a zero-length data
phase, or with a stall then Passed. Closed by U1.

**D7. Flush returns `Ok` with nothing issued on USB and SD handles under UnaFS.** `SdSectorDevice::flush`
(`fs/unafs.rs:372-375`) dispatches to `flush_ahci_port` or `flush_nvme` and answers `Ok(())` for every other handle.
On `Global` (x86 xHCI) and `Usb` this is a silent success on a device class that commonly has a volatile cache: no
SYNCHRONIZE CACHE exists in the kernel (no 0x35 CDB in `mod.rs`; no `SYNCHRONIZE` in `drivers/xhci/` or
`drivers/block.rs`). On `Sdhc` and the emmc2 `Global` it is truthful (each write waited for programming and CMD13;
§4 s5, e5). On Tegra the install-path device's flush is also a no-op (`arch/aarch64/sdmmc_tegra.rs:2141-2151`),
resting on D1's unchecked writes. Eject calls a USB volume "safe" after re-reading FAT[1]'s clean bit
(`fs/removable.rs:504-527`), a read the device can serve from its cache. Trigger: power loss or unplug after a UnaFS
commit or an Eject on a caching USB device. Closed by W0.3, W0.6, U4, U5.

**D8. FAT issues no barrier at all.** No device flush call exists in `fs/fat.rs` (search). Its `flush_pending_dirent_by`
(`fs/fat.rs:6918-6927`) writes a deferred directory entry (the SDHCMULTI2 `PEND` deferral of a grown file's dir entry
on the internal SD card, `fs/fat.rs:6864-6866`); it issues no device flush. The deferral window itself is NOT
MEASURED beyond its comment. No FAT source on any lane can answer "durable" (the bench seat's finding). Trigger: the
`/USERS.DAT` and prefs swaps (BP-storage-11, -13) on a caching device. Closed by W0.7.

**D9. The boot-time USB write self-test ignores the read-only posture.** Every boot runs a WRITE(10)
read-modify-write-restore on the primary USB disk, on both arches, from the deferred diagnostics pass
(`mod.rs:13309-13311` `self.mission_write_selftest();`). It is not gated on `handle_write_veto` (BP-storage-5) or on
any knob in the lines read (`mod.rs:13398-13545`), only on a keep-out ceiling parsed from sector 0
(`mod.rs:13427-13446`). The restore is a WRITE(10) (`mod.rs:13550-13553`); its "byte identical" verdict is a read-back
the device may serve from cache (`mod.rs:13534-13541`). Trigger: every boot with a USB disk. A power cut between the
write and the restore leaves one sector altered. Closed by U12.

**D10. The aarch64 `Default` posture guard does not run on multi-sector writes.** `write_blocks` runs the FRGUARD
default-write guard only under `cfg(all(target_arch = "x86_64", feature = "sdhcblk"))` (`drivers/block.rs:1528-1529`);
the comment at `drivers/block.rs:1024-1028` records that the aarch64 guard is called only from `write_block`. On
aarch64 baremetal with the SD backend, `write_blocks` loops `emmc2::write_block_512` (`drivers/block.rs:1534-1540`).
Trigger: a `Default` multi-sector FAT write on the Pi under `sdw-ro` or with the SD backend substituted.
`handle_write_veto`'s `Global` arm does consult `default_writable()` (`drivers/block.rs:2618`), so the mount posture
answers correctly while the counted write path does not. Closed by W0.12.

**D11. The Tegra counted write ignores `sdw-ro` at the block layer.** `write_blocks_tegra_sd` routes to
`tegra_sd_write_blocks_through` under `sdwrite` with no `sdw-ro` arm (`drivers/block.rs:1998-2000`), while the
single-block twin takes the refusal arm under `sdw-ro` (`:1979`), whose own comment says the refusal "has to be HERE
and not only in `tegra_sd_writes_admitted`". Trigger: an `sdwrite` + `sdw-ro` build and a counted write that reaches
the block layer. Whether a caller above refuses first is NOT MEASURED. Editor's read. Closed by T8.

### 1.3 Wrong verdicts that lead to loss

**V1. Read errors latched as permanent verdicts.** (a) `fat::volume_serials` answers an empty list on any read error at
LBA 0 (`fs/fat.rs:1829-1832`) and `pin_boot_medium_once` latches `not-sdhc` from it (`drivers/block.rs:3818-3822`).
(b) `evaluate_boot_medium_once` builds its verdict from the same `volume_serials` (`drivers/block.rs:1224`, `:1238`),
stores it once per occupant (`:1215-1217`), and on neither list holding the serial stores `BM_UNPROVEN`
(`:1248`), which disarms FRGUARD ("writes ALLOWED (guard DISARMED)", `:1252`) until `publish_usb_geometry` resets it
(`:1153-1155`). It runs unmasked and lock-free (`:1206`), so one Busy claim that exhausts its wait, or one I/O error at
LBA 0, disarms the substitution guard for that occupant's stay. A retraction does not reset `BOOT_MEDIUM_VERDICT`, on
purpose (`:310-314`). (c) `removable.rs` reads an unreadable clean bit as "arrived clean" (`fs/removable.rs:259`,
`:466-470`). Trigger: a transient read failure at boot or mount. Closed by W0.8, W0.9.

**V2. Busy and other kinds collapsed to `Io`, and where.**
- FAT counted paths: `read_sectors` sends every non-full result, `Busy` included, to `FatError::Io`
  (`fs/fat.rs:907-910`); `write_sectors` the same (`:958`). The single-sector `read_sector` / `write_sector` keep
  `Busy` (`:803-810`, `:843-847`).
- VFS seam: `fat_err` has no Busy arm and `fat_reason` answers `"mount failed"` (`fs/vfs.rs:1222-1228`,
  `fs/fat.rs:4689-4699`); `VfsError` has no Busy variant (`fs/vfs.rs:68-92`); ring 3 sees `-EIO`. The `BlockError`
  doc says FAT "surfaces `-EAGAIN` on exhaustion" (`drivers/block.rs:48-49`): false against the code.
- USB block layer: every non-Passed CSW becomes `Io` on reads (`drivers/block.rs:700-705`) and on counted writes
  (`:1549-1555`); NOT READY 02/3A and DATA PROTECT are lost there, because `BotResult` carries only status and residue
  (`mod.rs:2739-2742`).
- USB driver: `BotError::NoDevice` also spells deferrals that issued nothing (park refusal `mod.rs:10730`, park verdict
  `:10761`, pass exhausted `:10770`, back-off not due `:10792`, desktop pump throttle `:7639`, mid-ladder disposal
  `:11317`, `:11413`, `:11429`).
- Installers: `install/mod.rs:239-251` and `install/pi.rs:95-112` map `Busy` to `InstallError::Io`.
- Drivers: NVMe every failure `Err(())` (`drivers/nvme.rs:240-268`, `:284-290`, `:345-348`); AHCI the same
  (`drivers/ahci.rs:462-470`, `:538-558`); SDHC `map_err(|_| BlockError::Io)` on the raw word
  (`drivers/sdhc.rs:1540`, `:1544`, `:1729`, `:2794`, `:2802`); Tegra primitives return `bool`, collapsed at
  `arch/aarch64/sdmmc_tegra.rs:1228-1230`, `:3829-3831`, install path to `InstallError::Io` (`:1822`, `:1845`).
- irqstorage: every block or FAT failure is `EIO` (`irqstorage.rs:402-411`, `:450-455`, `:473-476`, `:510-513`);
  `resolve_path` drops the resolver's error with `.ok()` (`:437`), so on `ReadFile`/`WriteFile`/`Grow` a busy lookup
  reads as `EIO` (`:448`, `:471`, `:508`).
- Shape errors that issued nothing are `Io`: `PartitionRange` zero span (`drivers/block.rs:2379-2381`), misaligned
  length (`:2483-2485`), Tegra short buffer (`:2546-2548`), SDHC count and short-buffer refusals
  (`drivers/sdhc.rs:1691-1707`, `:2616-2622`, `:3600-3616`, `:2119-2130`), Tegra (`arch/aarch64/sdmmc_tegra.rs:1219-1221`,
  `:1246-1248`).
Consequence: an app cannot tell a transient refusal from a dead device and treats a retryable save as failed (the
bench seat's data-loss class). Closed by W0.2, W0.4, W0.5, W0.10, W0.11, N2, A3, S2, E3, T4, U2, U9.

**V3. Phase Error is returned as `Ok` from the BOT layer, with no Reset Recovery.** `bot_transfer_body`'s plain `Ok(r)`
arm returns every status other than Failed, PhaseError and Unknown included, and clears the rescue streak
(`mod.rs:7684-7693`). The block layer then reports `Io` (`drivers/block.rs:701-705`). BOT 1.0 requires Reset Recovery
after a Phase Error (spec); the next command meets an unreset device. Closed by U10.

**V4. USB capacity capped at 2^32 blocks.** READ CAPACITY(16) is never issued; a device answering last LBA 0xFFFFFFFF
(spec: too large for 10-byte CDBs) is published with `num_blocks = 2^32` (`mod.rs:11990`, `mod.rs:12741` `let
num_blocks = last_lba as u64 + 1;`; `drivers/block.rs:3056-3062` records the cap). READ(10)/WRITE(10) refuse any LBA
above u32 with `BadLba` and one line (`drivers/block.rs:3067-3079`). Trigger: a disk larger than 2 TiB at 512 B
blocks; a filesystem sized to the real capacity meets `BadLba` past the cap. Closed by U11.

### 1.4 Delays and stalls

- **S-a.** SDHC `CARD.lock()` is a blocking take (`drivers/sdhc.rs:4235`); a counted write's waits each run up to
  `PROG_BUSY_TIMEOUT_MS * count` (`:3552-3554`), 32 s at 64 blocks, applied to Buffer Write Ready (`:3680`),
  Transfer Complete (`:3716`) and DAT0 (`:3746`). Nine one-field reads take `CARD.lock()` masked (`:982`, `:987`,
  `:993`, `:999`, `:1013`, `:2215`, `:3357`, `:3405`, `:4281`) and spin for that long. Closed by S1.
- **S-b.** AHCI `flush_at` takes `PORTS.lock()` directly: unbounded spin, not preempt-off, held across a command
  bounded at 10 s (`drivers/ahci.rs:1021-1026`). Closed by A1.
- **S-c.** SDHC `read_block_512` returns from its data-phase timeouts with no reset (`drivers/sdhc.rs:1550-1554`,
  `:1578-1582`); the next command meets a busy line, resets and fails (`:803-809`). One timeout costs the next
  command too. Closed by S5.
- **S-d.** A failing BOT transfer holds the block loan 6 s or more on x86 (`drivers/block.rs:4739-4741`), longer than
  an unmasked contender's 2 s wait (`:4540`), so a contender answers `Busy` while another context's transfer fails.

## 2. ALIGN

**CODEX handler.** Amber Bytes owns Disks: "The Block. Partitioning (GPT), Formatting, Block-level recovery"
(`docs/CODEX.md:28`). `drivers/nvme.rs:4` carries a `CHARTER:` line naming Amber Bytes and the seam `driver`. The
contract is the driver seam of that handler. Consumers are fs-core (FAT, UnaFS, VFS) and, through the SAFE-SAVE
replace verb, every app.

**ONE shared `no_std` piece versus per driver.**

- Shared, one copy: the error-kind vocabulary, the barrier kind (`Durable` / `IssueOrderOnly`), the attach report
  type, and the four pure decoders that turn a device's own status into a kind: SCSI sense key/ASC/ASCQ, ATA error
  register, SD R1 card status, NVMe status code type/code. These are pure functions over bytes. The kernel crate has
  no `#[cfg(test)]` idiom (`drivers/emmc2.rs:933-935`), so placing them in a `no_std` core under `unaos/libs/` makes
  them host-testable. The MBR decoder `decode_mbr` is already pure ("it reads no device and prints nothing",
  `drivers/block.rs:2164-2165`) and is a candidate for the same core. BP-shape-2 governs where it lives (O1).
- Shared, in the kernel: `drivers/block.rs` keeps `BlockError`, the handle dispatch and gains one barrier entry point
  and one attach-report entry point. The bounded wait and bounded hold already live there
  (`drivers/block.rs:3961-4025`).
- Per driver: issuing the device's flush command, decoding its status into the shared kind, the claim/loan or hold
  discipline, the attach probe (cache present, read-only, sector size), and removal detection.

**BP-storage rows** (`docs/dev/blueprint/storage.md`):

| row | touched? | how |
|---|---|---|
| BP-storage-1, -2 | no | |
| BP-storage-3 (root by content, nothing found is a witnessed refusal) | yes, kept | V1: two latches turn a read error into a verdict (`drivers/block.rs:3818-3822`, `:1248`). W0.8 makes both refusals that retry. |
| BP-storage-4 (boot FAT read-only) | kept | a barrier is not a write; it must not pass `bootfat::raw_guard` and must not be refused by it. |
| BP-storage-5 (one write-posture definition) | kept, extended | `read_only` forwards `handle_write_veto` (`drivers/block.rs:2613`), whose `Global` arm consults `default_writable()` (`:2618`), `Usb` answers `None` for every index (`:2626`), `Ahci`/`Nvme` always veto (`:2637`). D9 (USB self-test) and D10/D11 (counted writes) are paths that bypass it today. |
| BP-storage-6, -7 (UnaFS v7, one implementation) | kept | the unafs crate's `SectorDevice`/`BlockDevice` traits do not change (13 consumers, `storage.md:99`). |
| BP-storage-8 (MOUNT lock, Busy restart, CARD poison, `hold::with`) | yes, kept | C9 is stated against it; `note_sector_busy` (`fs/unafs.rs:736-740`) is the existing Busy latch. |
| BP-storage-9 (NVMe/AHCI grants, read-back, NVM Flush at K8a) | yes, kept | `barrier` dispatches to `flush_nvme` / `flush_ahci_port` unchanged. One constructor call mints the AHCI grant, `WriteGrant::new` in `install::partition::mint_grant`; one caller of `ahci::write_block_at`, `write_sectors_granted` (`drivers/block.rs:3157-3164`); grant fields private (`:3154-3156`). |
| BP-storage-10 | no | |
| BP-storage-11 (prefs swap through `put_file_atomic`) | consumer | durability depends on C5 and on D8. |
| BP-storage-12 | no | |
| BP-storage-13 (`/USERS.DAT` swap on FAT) | consumer | SAFE-SAVE S4/S6 need a FAT barrier (D8). |
| BP-storage-14 to -18 | no | |
| BP-storage-19 (SMART read-only, IDENTIFY parse in `smart.rs`) | yes, kept | IDENTIFY words 82/85 bit 5 and 83 bit 13 join the pure parse; no SET FEATURES may be issued. |
| BP-storage-20 (removable leaves by ONE path) | yes, kept | USB removal follows it for root and hub ports (`mod.rs:6349`, `:14901`) but H1 shows the root path can panic first; the SD drivers gain the same shape (C8). Eject's "safe" must rest on a barrier (U5). |
| BP-storage-21 (ONE errno point, `attrsys::errno_of`) | yes, extended | Busy, no-medium and write-protected become arms at that point (`fs/attrsys.rs:20-33`). irqstorage is a second errno point today (`irqstorage.rs:398-412`); W0.10 addresses it. |
| BP-storage-22 to -28 | no | |

**BP-shape rows** (`docs/dev/blueprint/shape.md`):

| row | touched? | how |
|---|---|---|
| BP-shape-1 (ABI once, in `una-abi`) | yes | `una-abi` has `EAGAIN` (`unaos/crates/una-abi/src/lib.rs:693`) and no `EROFS` or `ENOMEDIUM` (search). New errnos and the SAFE-SAVE "unsure" code go there (O4). |
| BP-shape-2 (shared capability = one `no_std` core) | yes | the decoders and enums (O1). |
| BP-shape-3, -5, -6, -10, -11 | no | |
| BP-shape-4, -7 (subsystem names, no board names) | yes, kept | new code names subsystems (`sd`, `nvme`, `ahci`, `msc`); the existing `tegra_sd_*` names are untouched. |
| BP-shape-8 (CHARTER line on new `fs/` files) | yes, if a file is added under `fs/` | |
| BP-shape-9 | yes | handler from CODEX, above. |
| BP-shape-12 (Jetson: compiles, never runs) | yes | every Tegra item is `./arroyo check` plus a jetson metal flight. |
| BP-shape-13 (hardware census from driver registries) | optional | the attach report is a registry the census may read. |

**LAWS sections that govern.** §3 "Name by subsystem" and "Boot cold" (`docs/dev/LAWS.md:185-228`); §3 R59 default
read-write with a named opt-out (cited at `drivers/block.rs:3272-3280`); §5 "A check that cannot fire is an absent
one" and "An undocumented true property is load-bearing and deletable at once: write the contract down"
(`docs/dev/LAWS.md:402-410`), which is this sheet's reason, and which also rules T5 (a Present State bit 16 check on
Tegra cannot fire, §4 t8); §5 "Wire beats comment" (`:379-396`), which applies to the no-op flush comments
(`fs/unafs.rs:361-371`, `arch/aarch64/sdmmc_tegra.rs:2141-2148`, `unaos/libs/fs/unafs/src/fs.rs:1272-1280`), the
`BlockError::Busy` doc (`drivers/block.rs:48-49`), the stale Tegra "REFUSES" comments (T7) and the stale SDHC
"still LOOPS" comment (`drivers/sdhc.rs:3467-3469`, S5 body); §5 "Verification comes from execution" (`:375-378`),
which is why every work item names its observable; §8 "THE SECOND MEASURE" (`:808`), so each arc cut from §6 carries
a MEASURE line; §8 "Peter is asked two things only" (`:816-823`), which places every open point except O5's wording
with the seat.

## 3. THE CONTRACT

Every block driver, behind every `BlockHandle`, meets C1 to C12. Each obligation names the test that fails when it
is broken.

**C1. Attach report.** At registration the driver publishes: logical block size, block count, read-only (with the
reason, forwarded from `handle_write_veto`), volatile write cache present (`Some(true)`, `Some(false)` or unknown),
barrier kind (C5), and removable (yes/no). A device whose logical block size is not one the read/write path issues is
refused at registration, never published with a size the transfer code ignores. A device whose capacity the
geometry command cannot express (READ CAPACITY(10) last LBA 0xFFFFFFFF) is asked with the long form or refused,
never published capped. Producing the report takes only the registry slot's lock and issues no sector I/O (the
property `source_census` already has, `drivers/block.rs:542-543`; `program_source` must not read a sector or deadlock
masked, `:294-296`).
Test: a `tests` fixture prints one `[block] attach handle=<h> bs=<n> blocks=<n> ro=<why|no> wcache=<0|1|?> barrier=<durable|issue-order> removable=<0|1>` line per published handle, beside the existing `SourceCensus` line and not inside it (its Display is quoted verbatim by three docs, `drivers/block.rs:526-533`); a mutation that drops a field reds the spec.

**C2. Reads.** `buf.len()` is a non-zero whole number of blocks within the per-op cap; the range and shape are checked
before any command is issued (`BadLba`, nothing issued); success means every requested byte came from the medium. A
short transfer is an error, including one the device itself reports as short (SCSI residue, SDHCI drain count, NVMe
NLB) and a zero-length or stalled data phase followed by a Passed status.
Test: a forced short completion returns an error, never `Ok(len)`.

**C3. Writes.** Same shape rules as C2 (a short buffer is refused, never zero-padded). `Ok` means the device accepted
and completed every block. For a device with no volatile cache, completed means on the medium (SD: DAT0 released and
CMD13 reports `tran` with no error bit). `Err` means the contents of the whole range are unknown; no partial count is
returned and the caller assumes none. A counted write that loops single-block commands (emmc2 `drivers/block.rs:1534-1540`,
Tegra `:2560-2568`) meets this: earlier blocks may be on the medium after an `Err`, which "unknown" covers. The driver
never rewrites a block outside the request, except a declared read-modify-write (NVMe 4Kn, `drivers/block.rs:4194-4202`).
Test: a write rejected after programming (SD) or by status (NVMe/ATA/SCSI) returns `Err`, never `Ok`.

**C4. Error vocabulary.** Every failure maps to exactly one kind:

| kind | meaning | issued anything? | who retries |
|---|---|---|---|
| `NotReady` | no device registered, or this build has no path (the existing refusal stubs) | no | nobody |
| `NotReady` (posture, today) | a registered device whose write the kernel's posture refused: FRGUARD substitution (`drivers/block.rs:1311-1319`), aarch64 `sdw-ro` and missing SD backend (`:1322-1340`), AHCI plain write (`:3165-3168`), the Tegra `sdw-ro` refusal stub (`:1979`). C1's `ro=` reason is what tells it from "no device"; W0.13 moves these to `Denied` | no | nobody |
| `Busy` | the controller is held by another context and this call did not wait (masked) or exhausted its bounded wait (unmasked); the holder may be a failing transfer of another device on the same controller | no | exactly one layer: see below |
| `BadLba` | the range is outside the device, not expressible in the command, or the buffer shape is wrong (zero, short, not a whole number of blocks) | no | nobody (caller bug or corrupt metadata) |
| `NoMedium` | the device or medium left (USB disconnect, slot empty, card removed, SCSI NOT READY ASC 0x3A, a slot disposed under the transaction) | maybe | nobody; the volume departs (BP-storage-20) |
| `WriteProtected` | the device refused a write because it is protected (SD switch or CSD, SCSI DATA PROTECT, NVMe namespace write-protected) | maybe | nobody |
| `Denied` | the kernel's own grant or posture refused it (existing, `drivers/block.rs:51-53`; used today only on the granted SATA/NVMe paths, `:3746`, `:4075`) | no | nobody |
| `Io` | the command was issued and failed, after the driver's own bounded recovery | yes | nobody above the driver |

Retry ownership: transport and sense-level recovery belongs to the driver (one bounded recovery, then `Io`). `Busy`
is waited for by ONE layer per call chain: the block layer's bounded claim for an unmasked caller, or the
filesystem's retry outside its masked span for a masked caller; never both in one chain. No layer above the driver
retries `Io`. `Busy` is never returned after a command was issued. A driver-internal deferral that issued nothing
(USB park, back-off, pass budget, throttle) is `Busy`, not `NoMedium`.
Test: a fixture holds each controller's lock and issues a read from a second context; the answer is `Busy` within
the bound and reaches ring 3 as `-EAGAIN`, never `-EIO` and never `-ENOENT`.

**C5. Barrier.** `barrier(handle)` returns `Durable` only when every write that returned `Ok` before the call is on
non-volatile media at return, by one of:

- NVMe: Flush (opcode 0x00, NSID) completed with status 0 (spec); a controller with VWC = 0 may answer `Durable`
  without issuing it, since Flush is a no-op there (spec).
- ATA: FLUSH CACHE EXT (0xEA) completed with no error (spec); `Durable` without a command when IDENTIFY word 85 bit
  5 (write cache enabled) is clear.
- SCSI over USB BOT/UAS: SYNCHRONIZE CACHE(10) (0x35) Passed (spec); `Durable` without a command when the caching
  mode page (0x08) reports WCE = 0. It is a no-data command and fits the existing `Direction::None` shape TEST UNIT
  READY uses (`mod.rs:11922-11924`).
- SD (SDSC/SDHC/SDXC): every write already waited out programming busy and read CMD13 `tran`, and the SD cache
  function (SD 6.0+, off until the host enables it; spec) was never enabled: `Durable`, no command.
- eMMC (none in the tree today): CMD6 SWITCH writing EXT_CSD[32] FLUSH_CACHE = 1 when EXT_CSD[33] CACHE_CTRL = 1, then
  the busy wait (spec).

Otherwise it returns `IssueOrderOnly`. A flush command that fails returns `Err(Io)`; one the driver could not issue
because of a deferral returns `Err(Busy)`, never `Durable`. A barrier never returns a bare success that means neither.
Test: per handle, the barrier answer and the command it issued are printed; a USB device reports `issue-order`
until SYNCHRONIZE CACHE exists, and the UnaFS commit on that handle is reported as not durable.

**C6. Write ordering.** Commands are issued in call order, one outstanding per device, each completed before the
call returns. The driver never reorders, merges or defers writes across calls. Completion order is not durability
order on a caching device; only C5 orders the medium. (FAT's deferred dirent, D8, is a filesystem deferral above the
driver; C6 does not cover it.)
Test: by construction (one command slot); a census line counts outstanding commands and must read 1.

**C7. Timeouts.** Every wait is bounded by a named constant, and a programming-busy bound scales with the number of
blocks in flight. On a timeout the driver leaves the device in a stated state before returning: lines reset and the
card's data state closed (SD: CMD12 when a multi-block command was open, then CMD/DAT software reset), the rings
resynchronised (USB), or the controller/port marked so every later command is refused at once (NVMe/AHCI). A DMA
that completes after the timeout lands only in driver-owned memory.
Test: a forced-timeout leg (the `tests dongleboot` shape) shows the bound, the state word, and the next command's
behaviour.

**C8. Hot removal.** A removable device's departure fails the in-flight command with `NoMedium` (or `Io` when the
driver cannot tell), never with a panic, retracts its geometry through one path with a generation bump, and every
later command answers `NotReady` or `NoMedium`. Stale buffer contents are never returned as data. A medium change
inside a device that stays on the bus (SCSI UNIT ATTENTION 06/28) retracts and re-probes that LUN. A non-removable
device states "not removable" in C1 and treats a vanished controller as a C7 timeout.
Test: on QEMU, the USBUNPUB synthetic publish/retract through the real entry points (`drivers/block.rs:2946-2955`,
`:2981-3033`), because QEMU cannot hot-unplug usb-storage (`:2948-2950`); on metal, a pull during a transfer per
removable driver. What `tests unplug` (`tests.rs:491`) drives is NOT MEASURED; it is not cited as a removal test
until read.

**C9. Concurrency.** One lock per controller (or slot), taken through a bounded hold (`drivers/block.rs:3995-4025`)
or a claim/loan (`drivers/emmc2.rs:241-344`), preempt-off for the hold on every arch, never an unbounded spin. A
contender gets `Busy`. A masked or preempt-off caller never waits on a preemptible holder. Every command the driver
issues, flush, installer and format writes included, goes through the same hold.
Test: hold the lock from one task, issue from another; `Busy` within the bound; `tests lockreg` sees the hold.

**C10. Completion.** Polled or interrupt-woken. When an interrupt exists it is a hint; the device's own completion
status (phase bit, PxCI, transfer event plus CSW, SDHCI interrupt status) is the authority. No ISR takes the
controller lock.
Test: by inspection and the existing `irqs=`/`wakes=` census.

**C11. DMA and buffer ownership.** The device reads and writes only driver-owned buffers that are never freed while
the controller can reach them; the caller's buffer is copied. On aarch64 every DMA buffer gets cache maintenance
before the device reads it and after it writes it.
Test: by inspection; the existing poison witnesses (`mod.rs:11968-11985`).

**C12. Witness.** The first failure of each kind on each device prints one line naming the device status that
convicted it (completion code, sense, task-file error, R1, SCT/SC); further failures are counted.
Test: the line is present after a forced failure and absent on a healthy boot.

## 4. THE MEASURED TABLE

M = MEETS, F = FAILS, A = ABSENT, NM = NOT MEASURED. Each cell is followed by its note below. Cells changed from
revision 1 are marked (r2).

| obligation | NVMe | AHCI | SDHC (x86) | emmc2 (Pi 4) | Tegra SD | USB mass storage |
|---|---|---|---|---|---|---|
| C1 attach report | F (n1) | F (a1) | F (s1) | F (e1) | F (t1) | F (u1) |
| C2 reads, partial | M (n2) | M (a2) | M (s2) | M (e2) | M (t2) | F (u2) |
| C3 writes | M (n3) | M (a3) | M (s3) | M (e3) | F (t3) | M (u3) |
| C4 error vocabulary | F (n4) | F (a4) | F (s4) | F (e4) | F (t4) | F (u4) |
| C5 barrier | M (n5) | M (a5) | M (s5) | M (e5) | M (t5) | F (u5) |
| C6 ordering | M (n6) | M (a6) | M (s6) | M (e6) | M (t6) | M (u6) |
| C7 timeout state | M (n7) | M (a7) | F (s7) (r2) | F (e7) | F (t7) | M (u7) |
| C8 hot removal | A (n8) | A (a8) | A (s8) | A (e8) | A (t8) | F (u8) (r2) |
| C9 concurrency | M (n9) | F (a9) | F (s9) | M (e9) | F (t9) | F aarch64, M x86 (u9) (r2) |
| C10 completion | M (n10) | M (a10) | M (s10) | M (e10) | M (t10) | M (u10) |
| C11 DMA ownership | M (n11) | M (a11) | M (s11) | M (e11) | M (t11) | M (u11) |
| C12 witness | M (n12) | M (a12) | F (s12) (r2) | F (e12) | M (t12) | M (u12) |

### NVMe (`drivers/nvme.rs`, block layer tail of `drivers/block.rs`)

- n1: published with block size and count (`nvme.rs:601-613`, `block.rs:3879-3889`). IDENTIFY Controller is read
  for model and MDTS only (`nvme.rs:531-534`); the VWC byte (offset 525, spec) is not read. Read-only is not part of
  the record (the posture always vetoes, `block.rs:2637`). No barrier kind. Not stated non-removable.
- n2: whole-block and range checks before submission (`nvme.rs:340-348`); status checked per command
  (`nvme.rs:259-264`).
- n3: a write is admitted only inside the root grant, then read back as one run and compared (`block.rs:4061-4089`).
- n4: every failure is `Err(())`: CTRL busy refusal (`nvme.rs:284-290`), timeout (`:240-247`), status (`:261-264`),
  cid mismatch (`:265-268`), range (`:345-348`). The block layer maps them all to `Io` (`block.rs:3904`, `:4079`,
  `:4081`, `:4108`). Busy is lost; an LBA-out-of-range status is not `BadLba`.
- n5: Flush is issued: opcode 0x00, NSID 1, through the same hold (`nvme.rs:720-727`); reachable as
  `block::flush_nvme` (`block.rs:4107-4109`); called by UnaFS's pre- and post-flip barrier (`fs/unafs.rs:373`,
  `unaos/libs/fs/unafs/src/fs.rs:1281`, `:1421`). FAT never calls it. Issued whether or not VWC is set (correct,
  spec; only slower).
- n6: one command outstanding, completion polled before return (`nvme.rs:41-48`, `:228-249`).
- n7: `T_CMD_MS` = 1000 (`nvme.rs:109`); a miss marks the controller DEAD and every later command is refused at once
  (`:206-211`, `:240-247`).
- n8: no removal handling; a vanished controller is a C7 timeout; C1 does not say "not removable".
- n9: `CTRL` held only through `block::hold::with`, preempt-off, bounded `T_HOLD_MS` = 1500 (`nvme.rs:273-299`,
  `:111`); flush uses the same hold (`:721`).
- n10: phase bit is the authority, MSI-X/MSI only a hint (`nvme.rs:232-238`, `:827-831`).
- n11: one driver-owned 32 KiB bounce, copied in and out, never freed (`nvme.rs:151-156`, `:354-360`).
- n12: timeout and status lines (`nvme.rs:243`, `:262`).

### AHCI (`drivers/ahci.rs`)

- a1: published with sector count only, block size fixed at 512 (`ahci.rs:809`, `block.rs:2753-2782`). IDENTIFY
  decode reads words 10-19, 27-46, 60-61, 83 bit 10, 100-103 (`ahci.rs:619-634`); `smart.rs:142-151` reads words
  82/85 bit 0. Words 82/85 bit 5 (write cache), 83 bit 13 (FLUSH CACHE EXT) and 106/117 (logical sector size) are
  not decoded (spec offsets). A 4Kn SATA disk would be published as 512.
- a2: single-sector READ DMA EXT, range checked, LBA48 required (`ahci.rs:669-690`); counted reads loop it
  (`block.rs:2813-2821`).
- a3: writes only through a grant, every sector read back and compared (`block.rs:3726-3758`); the plain write entry
  points return `NotReady` (`block.rs:3161-3168`). The read-back can be served from the drive's cache; it checks the
  protocol, not the medium (O8).
- a4: every failure is `Err(())` (`ahci.rs:462-470`, `:538-558`, `:1137-1143`); the block layer maps to `Io`
  (`block.rs:2795`, `:3257`, `:3720`). The task-file error register is decoded only for the print
  (`ahci.rs:552-556`, `:1002-1012`): IDNF and the busy refusal both become `Io`.
- a5: FLUSH CACHE EXT 0xEA, non-data, bound `T_FLUSH_MS` = 10 s (`ahci.rs:995-999`, `:1017-1027`, `:529`);
  reachable as `block::flush_ahci_port` (`block.rs:3718-3721`); called by UnaFS's barrier (`fs/unafs.rs:373`), by
  a dropped grant (`block.rs:3662-3674`) and by the installer (`install/ahciroot.rs:130`, `:224`). Compiled only
  under `ahciroot`. FAT never calls it.
- a6: one command slot; a busy PxCI bit 0 refuses (`ahci.rs:464-470`).
- a7: a miss marks the port and stops it (`ahci.rs:538-551`); a task-file error stops, clears and restarts the port
  (`:557`).
- a8: no PxIS port-change handling; interrupts stay off (`ahci.rs:32-35`, `:761`). Not stated non-removable.
- a9: reads, writes and SMART go through `dongle::with_port` (bounded, preempt-off, render task refused)
  (`ahci.rs:1124-1159`), but `flush_at` takes `PORTS.lock()` directly: unbounded spin, not preempt-off, held across
  a command bounded at 10 s (`ahci.rs:1021-1026`). A reader meeting a flush spins to its 1500 ms bound and gets `Io`.
- a10: polled `PxCI`/`PxIS` (`ahci.rs:532-534`).
- a11: per-port driver-owned 512 B buffer, never freed (`ahci.rs:241-247`, `:747`). `PRDBC` is written 0 and never
  read back (`ahci.rs:513`); completion is status-based.
- a12: timeout, task-file error and refusal lines (`ahci.rs:544-556`, `:1135-1140`).

### SDHC generic (`drivers/sdhc.rs`, x86, handle `Sdhc`)

Block-layer call path (editor's read): a single-sector read from FAT (`fs/fat.rs:799`), UnaFS (`fs/unafs.rs:186`),
the partition gate (`drivers/block.rs:2411`) or the installer (`install/mod.rs:202`) calls `read_block_sdhc`, which
calls `sdhc::read_block_512` (`drivers/block.rs:1744`). Counted reads call `read_blocks_512` (`:1761`). A counted
write under `sdw` and not `sdw-ro` with more than one block is one CMD25 through `write_blocks_sdhc_mb`
(`drivers/block.rs:1822`, `:3561`, calling `sdhc::write_blocks_512` at `:3574`); otherwise it loops `write_block_sdhc`
(`:1823-1826`). So the comment `drivers/sdhc.rs:3467-3469` ("`write_blocks_sdhc` still LOOPS `write_block_512`") is
stale and `:4036-4038` ("ONE CMD25 per 32 KiB (SDHCPOST)") is true.

- s1: published with count and addressing mode only (`sdhc.rs:3406` `register_sdhc(num_blocks, block_addressed)`;
  `block.rs:1708-1730`). Posture is answered by `sdhc_rw_gate` (`block.rs:3479`, admitting polarity) and
  `sdhc_write_veto` (`block.rs:3343`, `:3390`, both polarities; the driver header names this one,
  `sdhc.rs:107-109`). The driver decodes and stores the CSD write-protect bits (`sdhc.rs:1332-1333`, `:957-959`) and
  the Capabilities slot type `removable`/`embedded`/`shared-bus` (`:478-483`), prints the latter (`:484-491`), and
  reports neither. Cache presence and barrier kind are not reported.
- s2: range checks (`sdhc.rs:1513-1514`, `:1708-1709`); full drain of all 128 words even for a short caller buffer
  (`:1563-1576`); a short counted read is `Io` (`block.rs:1761-1766`). `read_blocks_512` answers `Ok(0)` for
  `count == 0` (`sdhc.rs:2612-2614`); the block layer's `span_blocks` refuses that shape first.
- s3: CMD24/CMD25, then the programming-busy wait and CMD13 with an error-mask check and a `tran` + READY_FOR_DATA
  check (`sdhc.rs:2873-2916`, `:3746-3790`; `:2909`). The programming bound scales: `mb_write_budget_ms(count)` =
  500 ms x count (`:3552-3554`), and `wait_prog_busy_ms` measures the DAT0 window (`:3568-3575`, `:3791`). The
  strongest write verdict in the tree. Shape deviation, cell unchanged: `write_block_512` accepts a buffer shorter
  than 512 and zero-pads the block (`sdhc.rs:2832-2835`), and `write_block_sdhc` passes the buffer unchecked
  (`block.rs:1788-1797`); the durability verdict holds, the shape rule does not; S2 closes it.
- s4: the write-protect switch and CSD refusals return `Io` (`sdhc.rs:2762`, `:2771`, `:3631`, `:3640`); R1
  WP_VIOLATION and OUT_OF_RANGE return `Io` (`:2799-2802`, CMD13 mask `:2900-2905`, `:3772-3778`). `send_command`
  returns the raw interrupt word and `r1_check` the R1 word (`:854-860`); every data-path caller drops them with
  `map_err(|_| BlockError::Io)` (`:1540`, `:1544`, `:1729`, `:2794`, `:2802`). Count and short-buffer refusals are
  `Io` with nothing issued (`:1691-1707`, `:2616-2622`, `:3600-3616`, ADMA `:2119-2130`). The file produces only
  `NotReady`, `BadLba` and `Io`.
- s5: no barrier operation; writes are synchronous to the medium (s3) and the SD cache function is never enabled: no
  CMD6, CMD48 or CMD49 in the file (read whole; high speed via CMD6 "not attempted this milestone", `:284-285`). So
  `SdSectorDevice::flush` answering `Ok` on this handle (`fs/unafs.rs:374`) is truthful. FAT never asks.
- s6: one transfer under `CARD`; every data path takes `card_lock()` once (`sdhc.rs:1511`, `:1678`, `:2205`, `:2624`,
  `:2747`, `:3597`).
- s7 (r2, F): the counted PIO, ADMA2, CMD24 and CMD25 paths run `abort_data_transfer` (CMD12 + reset + status clear)
  on a failed data phase (`sdhc.rs:1661-1665`, used at `:2793-2882`, `:3659-3753`), and every command error resets
  CMD/DAT (`:799-836`). The single-block read `read_block_512`, which the block layer reaches (call path above), does
  not: its two data-phase timeouts return a bare `Err(BlockError::Io)` with no reset (`:1550-1554`, `:1578-1582`) and
  its R1 refusal returns with no abort (`:1544`); its error-bit exits run `reset_cmd_dat`, not
  `abort_data_transfer` (`:1556-1559`, `:1585-1588`). The next command meets a busy line, resets and fails
  (`:803-809`). Recovery limits on the other paths: `reset_cmd_dat` discards its own completion result (`:538-543`)
  and `abort_data_transfer` discards the CMD12 result (`:1662`); after a programming-busy timeout the abort's CMD12
  meets a still-busy DAT line and resets the host (`:803-809`), leaving the card in whatever state it was
  programming in. A dead holder's take is recovered (`:4234-4246`). Every wait is bounded: `CMD_TIMEOUT_MS` 100,
  `DATA_TIMEOUT_MS` 200, `PROG_BUSY_TIMEOUT_MS` 500, `RESET_TIMEOUT_MS` 100, `ACMD41_TIMEOUT_MS` 1000
  (`:258-279`); the controller's own data timeout is set to maximum so software decides (`:646`).
- s8: card-detect is read only at bring-up (`sdhc.rs:679-699`); `INT_CARD_REMOVE` is declared (`:222`) and never
  used; `CARD` is set once (`:3357`) and never set to `None`. Every Status Enable bit is set (`:552`), but every
  command first writes `0xFFFF_FFFF` to clear stale status (`:812`, `:1527`, `:1716`, `:2152`, `:2776`, `:3647`),
  erasing a latched removal before anything reads it. Present State bits 16 and 17 are the usable signal; bit 16 is
  defined only while card-stable reads 1 (`:178-181`).
- s9: `card_lock` is `CARD.lock()`, a blocking take with no try path (`sdhc.rs:4235`), inside preempt-off spans
  (`:1510`, `:1677`, `:2204`, `:2611`, `:2746`, `:3596`). The poison check recovers a dead holder and still hands back
  the guard (`:4236-4245`). No contender is ever told `Busy`. The spin is bounded by the holder's deadlines, which for
  a 64-block write are 32 s per wait (§1.4 S-a). Nine one-field reads take `CARD.lock()` masked (`:982`, `:987`,
  `:993`, `:999`, `:1013`, `:2215`, `:3357`, `:3405`, `:4281`), recorded as owed at `:4296`
  ("PREEMPTOFF-SDHCFIELDS").
- s10: polled; Signal Enable is written 0 in `arm_polled_status` (`sdhc.rs:551-555`, the write at `:553`), called
  once at bring-up (`:3319`).
- s11: writes are PIO (`sdhc.rs:2685-2710` is the rationale); ADMA2 reads land in a driver-owned bounce
  (`sdhc.rs:1818-1826`) and are copied out (`:2196` `dma_copy_out(bounce, &mut buf[..n]);`). ADMA2 is allocated once,
  never freed (`:2003-2017`), refused above 4 GiB (`:2030-2036`), latched `Faulted` on the first live failure with a
  printed PIO fallback (`:2642-2652`).
- s12 (r2, F): the write paths print the raw interrupt status on every failure (`sdhc.rs:2789-2915`); the
  single-block read `read_block_512`, reached by the block layer, prints nothing on any exit except the R1 line inside
  `r1_check`: the `send_command` word is dropped unprinted (`:1534-1540`) and four `return Err(BlockError::Io);` exits
  print nothing (`:1553`, `:1559`, `:1581`, `:1587`). The write census counts failed writes (`:4090`) and prints
  `:: SDHCWR: ... -> PASS|FAIL ::` once per burst (`:4127-4131`).

Other measured facts: identification (`sdhc.rs:1043-1497`) refuses rather than publishes on every unresolved read;
self-tests run at bring-up before registration (`:3361-3375`) and write only a proven-blank scratch sector outside
every partition, then restore it (`:3148-3304`, `:3911-4031`).

### emmc2 (`drivers/emmc2.rs`, Pi 4, the `Global` handle once `register_sd` runs)

- e1: published with count, block size 512 (`emmc2.rs:631-641`, `block.rs:987-998`). The posture line is
  compile-time only (`block.rs:990-997`). `default_writable` on aarch64 baremetal is
  `!cfg!(feature = "sdw-ro") && BACKEND == BACKEND_SD` (`block.rs:1050-1053`) and `handle_write_veto`'s `Global` arm
  consults it (`block.rs:2618`), but the counted write path skips the guard (D10). No cache or barrier field.
- e2: range check (`emmc2.rs:731-733`), checked argument (`:740`, `:903-929`), full drain; counted reads loop
  (`block.rs:1492-1499`).
- e3: CMD24, R1 check, data, programming-busy wait under 500 ms, CMD13 R1 error check (`emmc2.rs:798-865`). CMD13's
  CURRENT_STATE is not checked; the DAT0 release before it already means programming finished (spec), one check
  weaker than SDHC's. A counted write is N single-block CMD24s (`block.rs:1534-1540`), each durable by itself; a
  failure at block i leaves blocks before it written, reported as `Err` with no count (C3 allows it).
- e4: `Busy` is distinct and correct (`emmc2.rs:309-344`). Every card failure is `Io`: WP_VIOLATION and
  OUT_OF_RANGE in R1 (`:430`, `:824`, `:863`). No `NoMedium`, no `WriteProtected`.
- e5: no barrier operation; synchronous writes (e3); `SdSectorDevice::flush` cites this driver as the reason its
  no-op is safe (`fs/unafs.rs:361-371`). No CMD48/CMD49 in the file (search).
- e6: one transfer per loan.
- e7: waits are bounded, but a failed data phase returns with no CMD/DAT reset and no card-side close
  (`emmc2.rs:758-760`, `:773-780`, `:827-829`, `:843-850`, `:857-860`). `sdhc.rs:2736-2741` records this delta.
- e8: no card-detect read anywhere in the file (search).
- e9: private `CARD` mutex held only for O(1) masked take/put; the card is loaned by value; masked contenders spin
  on the claim with a CNTPCT bound, unmasked ones `hlt`-wait, both end in `Busy` (`emmc2.rs:129-344`).
- e10: polled, `IRPT_EN` = 0 (`emmc2.rs:517-519`).
- e11: PIO into kernel buffers, no DMA (`emmc2.rs:722-724`).
- e12: R1 errors and the programming-busy timeout print (`emmc2.rs:430`, `:858`); the READ_RDY, WRITE_RDY and
  DATA_DONE timeouts and controller error bits return `Io` with no line (`:758-760`, `:773-780`, `:827-829`,
  `:843-850`).

### Tegra SD/MMC (`arch/aarch64/sdmmc_tegra.rs`, handle `SdMmc`)

Block-layer call path (editor's read): `write_block_tegra_sd` routes to `tegra_sd_write_through` under `sdwrite` and
not `sdw-ro` (`drivers/block.rs:1979`), which checks bounds and refuses a short buffer with `Io` (`:2536-2550`) and
calls `tegra_sd_write_block_512` (`:2550`). `write_blocks_tegra_sd` routes to `tegra_sd_write_blocks_through` under
`sdwrite`, with no `sdw-ro` arm (`:1998-2000`, D11), which loops the single-block write; "A partial run returns the
FIRST error: the sectors before it are on the medium" (`:2557-2558`, loop `:2560-2568`). `sdwrite` is default-on
(`:2499-2500`). The comments that say the Tegra block write refuses in every cfg are stale on a default build:
`drivers/block.rs:2432-2434`, `:2462`, `fs/fat.rs:836-839`, `arch/aarch64/sdmmc_tegra.rs:1120-1122`, `:1864-1866`
(T7).

- t1: published with count and addressing (`sdmmc_tegra.rs:1272` `register_tegra_sd(card.num_blocks,
  card.block_addressing)`; `block.rs:1912-1934`); posture is compile-time (`block.rs:2524-2526`). The DTB
  `non-removable` property and `cd-gpios` presence are decoded per candidate (`sdmmc_tegra.rs:2906-2907`), printed
  (`:2910-2919`), then dropped (`:2951` `let _ = (pick.enabled, pick.removable);`). The driver decodes no
  write-protect: no CSD WP bits, no switch read. No cache or barrier field.
- t2: range check (`sdmmc_tegra.rs:1224-1225`), checked argument (`:1157-1165`), full drain; counted reads loop,
  taking and dropping `SD_BLK` once per sector (`:1249-1252` calling `:1222`); short counted read is `Io`
  (`block.rs:1962-1964`).
- t3: every writer waits DAT0 release under `DATA_TIMEOUT_MS` = 200 ms (`sdmmc_tegra.rs:499`) and issues no CMD13:
  block-path CMD24 (`:3806`, `true` at `:3810`), armed `write_block_at` (`:1419`), installer CMD25 `write_blocks_at`
  (`:1770`, one wait for the whole run, between-block waits `:1745`). Only the `sdmmcwrite` probe uses a 500 ms
  programming bound (`:3400`, `:3630`), also with no CMD13. A programming-phase failure returns `Ok`; a legal slow
  write is convicted; a failed CMD25 leaves the card in `rcv` (D1). The Tegra write refuses a short buffer, unlike
  SDHC (`:3819-3821`).
- t4: every failure is `false`, then `Io` (`sdmmc_tegra.rs:1228-1230`, `:3829-3831`); R1 WP_VIOLATION is `Io`
  (`:3778-3782`). The primitives return `bool` (`:1151`, `:3752`) and print, then drop, the R1 or interrupt word.
  The install path collapses to `InstallError::Io` (`:1822`, `:1845`) and then to a formatted
  `unafs::storage::Error::Io` string (`:2119-2121`, `:2132-2134`). Only `write_block_probe` returns the step and
  register (`:3583`, `Result<u64, (&'static str, u32)>`). Count and short-buffer refusals are `Io` with nothing issued
  (`:1219-1221`, `:1246-1248`). No `Busy`, no `NoMedium`, no `WriteProtected`.
- t5: no barrier operation; the write path waits for DAT0, so completed writes have left the host; the unafs device's
  no-op flush says so (`sdmmc_tegra.rs:2141-2151`), resting on a 200 ms DAT0 bound and no CMD13 (`:2142-2146`,
  `:1419`, `:1770`). No CMD6, CMD48 or CMD49 in the file. Programming errors are not caught (t3).
- t6: one transfer under `SD_BLK` on the block paths (`sdmmc_tegra.rs:1222`, `:3822`).
- t7: `send_command` returns the interrupt word on error with no reset, including at its inhibit-entry wait
  (`sdmmc_tegra.rs:565-577`); the read and write primitives return with no reset and no CMD12 (`:1174-1202`,
  `:3773-3808`); the installer CMD25 likewise (`:1735-1773`). The SRST bits are defined (`:462-463`) and a working
  `reset_cmd_dat` exists (`:3200-3220`), used only by identify (`:820`, `:3251`, `:3273`) and the probe
  (`:3596`-`:3627`). The Buffer Read/Write Ready waits omit the error mask on the block and armed paths, so a
  controller error in that phase is seen only as a 200 ms timeout (`:1184`, `:1395`, `:1680`, `:1745`, `:3783`; the
  probe includes it, `:3603`). Constants: `CMD_TIMEOUT_MS` 100, 1000, 100, 100, `DATA_TIMEOUT_MS` 200
  (`:495-499`); controller data timeout at maximum (`:620`). H3 is the consequence.
- t8: card-inserted is read at identify only (`sdmmc_tegra.rs:708-709`), and on this controller Present State bit 16
  is a constant 1 (`:720-721`; render12 capture with an empty slot at `:430-435`), so that check never refuses. An
  empty slot is detected only by CMD8 silence when bit 18 reads 0 (`:766`, `:827-833`). Bit 18 is unproven with a
  card seated (`:441`); the board's detect is the DTB `cd-gpios`, which "needs a Tegra GPIO driver this kernel does
  not yet have" (`:443-444`). `SD_BLK` is set at `:1267` and cleared only when registration is refused (`:1275`).
- t9: `SD_BLK` is a plain `Mutex` held across the whole transfer (`sdmmc_tegra.rs:1142-1146`, `:1222`, `:3822`), not
  masked, not preempt-off, no bound, no `Busy` (H2). Three lock regimes for one controller: per sector for block
  reads and writes, the whole run for the `sdmmcwrite` probe (`:3643`), and none for the installer and UnaFS-format
  writers (`:1783-1851`), which run after the block backend is published (`:3139`) (D2).
- t10: polled; `IRPT_EN` is written 0 at `sdmmc_tegra.rs:692` (`:383` is the constant).
- t11: PIO; every data path moves words through `DATA` (`sdmmc_tegra.rs:1189-1193`, `:3788-3792`); no DMA register is
  written.
- t12: every block-path failure prints an `SDBLK:` line (`sdmmc_tegra.rs:1159`, `:1176`, `:1181`, `:1185`, `:1195`,
  `:1201`, `:3758`, `:3775`, `:3780`, `:3784`, `:3794`, `:3800`, `:3807`); the installer CMD25 prints `mb:` lines
  (`:1736`, `:1741`, `:1746`, `:1759`, `:1765`, `:1771`).

Identify, measured: CMD0, CMD8 (timeout is the v1.x branch with a CMD/DAT reset, `:815-835`), CMD55/ACMD41 up to 8
unanswered rounds in 1000 ms (`:873-911`), CMD2, CMD3, CMD9 through the pure CSD decode (`:935-941`), CSD v2 with
byte-addressing refusal (`:973-979`), CMD7, CMD16, 25 MHz; every rung failure is named and resets CMD/DAT
(`:3259-3276`). The armed CMD24 ladder (`sdmmc_arm`, `:1458-1561`) stashes, writes, verifies and restores the last
LBA, refusing on GPT.

### USB mass storage (`mod.rs` BOT, `drivers/block.rs` USB entry points and loan, `drivers/xhci/irqstorage.rs`)

- u1: published with READ CAPACITY(10)'s block size and count and the LUN (`mod.rs:11965-12008`, `:12751-12756`;
  `block.rs:773-814`). Bring-up order: SET_CONFIGURATION, up to 16 TEST UNIT READY attempts that proceed even if none
  passes (`mod.rs:12588-12606`), LUN census, INQUIRY, READ CAPACITY(10), publish (`mod.rs:12533-12777`); extra LUNs
  use the same decode (`mod.rs:12828-12877`). MODE SENSE is never issued: the CDBs are 0x00, 0x03, 0x12, 0x25,
  0x28, 0x2A (`mod.rs:11923-12042`), plus READ(12) 0xA8 and READ(16) 0x88 in the aarch64 PIUSB-37 diagnostic matrix
  (`mod.rs:9379`, `:9388`, grep; enclosing function not read). So write-protect and the caching page are absent.
  INQUIRY byte 1 bit 7 (RMB, spec) is not decoded (`mod.rs:11944-11945` copies bytes 8..32 only). `scsi_inquiry` and
  `scsi_read_capacity10` ignore the CSW status (`mod.rs:11939`, `:11971`; the code says so at `:12391-12392`); READ
  CAPACITY is protected only by the 0xA5 poison (`:11968`) and the clamp (`:11997`). Block size: D5. Capacity: V4.
  (The comment at `block.rs:3056-3062` cites `scsi_read_capacity10` at `mod.rs:11864`; the function is at
  `mod.rs:11965`.)
- u2: range checks (`block.rs:695-697`, `:1467-1481`). The block layer checks only `res.status == Passed`
  (`block.rs:701`, `:1372`, `:1507`, `:1577`). The driver refuses a residue that disagrees with the transfer event on a
  Passed CSW (`mod.rs:9011`, gated at `:17133`) and any short OUT stage (`:8871-8875`), and admits a short IN whose
  residue agrees (`:8862-8870`, `:9041`). The zero-data fold and the IN-stall-then-Passed path skip the residue check
  (D6).
- u3: WRITE(10) Passed is `Ok` (`block.rs:744-750`, `:1423-1431`, `:1607-1613`; driver `mod.rs:9028-9041`). A Passed
  WRITE(10) with non-zero residue is already `Err` in the driver: the OUT stage must move every byte (`mod.rs:8871`)
  and `bot_residue_disagrees(dl, dl, r)` is true for any `r != 0` (`:17148-17149`, fault at `:9019-9024`). A retried
  WRITE(10) re-sends the identical staged bytes; the sense fetch saves and restores the 18 bytes it overwrites
  (`mod.rs:7394-7405`, `:7804-7820`); after any `Err` the device may hold a partial first attempt (C3 "unknown").
- u4: `Busy` is distinct at the claim (`block.rs:68-90`). Driver vocabulary: `BotError { Timeout, Stall,
  BadCswSignature, TagMismatch, TransferError(u8), NoDevice, BadRequest, RingFull }` (`mod.rs:2717-2735`) plus `Ok`
  with `CswStatus { Passed, Failed, PhaseError, Unknown }` (`mod.rs:2713`). A CHECK CONDITION's sense is fetched
  (`mod.rs:7835`), printed (`:7850`) and the original result returned (`:7852-7854`); `BotResult` carries only status
  and residue (`:2739-2742`), so the sense never leaves `check_condition_inner` on the runtime path (its other
  consumer is the bring-up census, `:12418`, `:12439`, which decodes 02/3A into `NO-MEDIUM` at `:12442-12443`). A
  failed sense fetch returns `Ok(failed)` with no sense (`:7822-7825`, `:7837`). Out of range (05/21) and DATA
  PROTECT (key 7) skip the retry; UNIT ATTENTION and NOT READY earn one (`:7852`, `:7863`), including 02/3A, where it
  is useless. Retries (r2 correction): one block-layer call can issue up to four attempts of the same CDB: the first,
  one after Reset Recovery (`mod.rs:7718`, `:7734`), and, once the per-device streak reaches `BOT_RESCUE_N_CONSEC`,
  one after the ring rebase (`:11421`) and one after the port power cycle (`:11437`), each through `bot_transfer_once`
  (`:11330`). When `recover_bot_full` fails the post-recovery retry is skipped and the ladder entered directly
  (`:7718-7722`). Three paths return the original cause without having retried: post-recovery retry deferred
  (`:7727-7732`), ladder yield (`:11387-11393`), streak below the threshold (`:11402-11406`). `NoDevice` also spells
  deferrals that issued nothing (V2). `BadRequest` is raised before anything is queued for `blocks == 0`,
  `blocks > STORAGE_MAX_BLOCKS` (`:12018-12019`) or a CDB outside 1..=16 (`:7422-7423`); `RingFull` is a refusal
  before anything is pushed (`:8700-8704`, `:7983-8020`). The block layer turns every non-Passed CSW into `Io` for
  reads (`block.rs:700-705`) and writes (`:1549-1555`). FAT does not retry `Io` (`fs/fat.rs:803-810`). For `Busy`, an
  unmasked caller waits up to `hw_wait_budget()` in the claim (`block.rs:77-89`) and FAT's RMW wrapper waits again
  (`fs/fat.rs:1313-1333`): two layers in one chain. A failing holder keeps the loan 6 s or more (§1.4 S-d), so `Busy`
  here can mean another device's failing transfer.
- u5: no SYNCHRONIZE CACHE anywhere (no 0x35 CDB; no `SYNCHRONIZE` in `drivers/xhci/` or `drivers/block.rs`). No
  barrier entry point exists for `Global` (x86 xHCI) or `Usb`. UnaFS's barrier on these handles is `Ok(())`
  (`fs/unafs.rs:372-375`). Eject's "safe" rests on a cacheable read (`fs/removable.rs:504-527`). FAT has no device
  flush (D8). irqstorage's `BlockOp` has no flush or barrier op (`irqstorage.rs:65-116`). No UAS driver (search).
- u6: one BOT transaction per loan; three awaited stages, CBW with IOC (`mod.rs:8724`, `:8742`, `:8817`, `:8944`;
  `:2227-2251`). The addressed API mutates `bot_lun` before issuing (`mod.rs:12222`, `:12234`); correctness relies on
  the loan serialising the whole transaction (`:12205-12207`).
- u7: bounded budgets; pump budget = `hw_wait_budget() * bot_budget_scale`, cut by the dead-ring cap and clamped to the
  pass's remaining budget with a floor of `hw_wait_budget()` (`mod.rs:11503-11832`, composed at `:11513-11572`; the
  comments give 8.34 s first attempt and 2.78 s clamped on boot11, `:11543-11546`). Every error exit resynchronises
  both bulk rings and drains the event ring through one chokepoint (`mod.rs:7431-7432`, `:7507-7512`), skipped by
  design for `NoDevice`/`BadRequest` and for a slot with no output context or surrendered (`:7485-7490`); a
  surrendered slot refuses every later transfer (`:7608-7609`). State after each rung: `recover_bot_full` does
  Bulk-Only Reset (`:9720`), CLEAR_FEATURE(HALT) on both pipes (`:9744`), `resync_bulk_ep` on both (`:9764-9765`),
  true only if all succeeded (`:9774`), else the endpoints are left where the failed step left them with an evidence
  line (`:9807-9811`); `rescue_ring_rebase` stops/resets the endpoint and sets TR Dequeue to base (`:10031-10070`);
  `rescue_port_cycle` power-cycles the port so the slot is disposed and the device re-enumerates on a fresh slot
  (`:10097-10102`, `:10142-10152`; hub twin `:10239-10335`); surrender retracts the registry entry against the
  ladder's entry generation (`:11239-11246`) until `bot_rescue_clear` (`:11298-11300`, `:12553`); park refuses until a
  physical replug, with one automatic re-probe for a dead-ring park (`:10712-10743`, `:11138-11140`). Phase Error and
  Unknown CSWs get no Reset Recovery (V3). The cell stays M: every timeout leaves a stated state; V3 is a status, not a
  timeout.
- u8 (r2, F): disconnect retracts geometry by slot with a generation guard and bump (`mod.rs:6349` root, `:14901` hub;
  `block.rs:907-969`); a stale retraction is refused and changes nothing (`block.rs:2968-2976`, `:3003-3012`); later
  calls answer `NotReady` (`block.rs:2353-2356`), and a call between transfers meets `scsi_data_buffer = None` and
  returns `NoDevice` before anything is built (`mod.rs:11917-11918`); the VFS answers `-ENODEV`. A retraction does not
  reset `BOOT_MEDIUM_VERDICT` (`block.rs:310-314`); `program_source` treats a verdict naming an empty slot as
  `verdict=stale-handle` (`:456-459`). Fails C8 because a root-port removal during a transaction can panic (H1), the
  in-flight kind is `Io` not `NoMedium`, and a medium change inside a reader is not re-probed (D4). Disposal runs
  inside whichever block-layer call is pumping and calls `unpublish_usb_geometry` from there (`mod.rs:6349`); how
  `block.rs` locks its registry against that is NOT MEASURED. irqstorage keeps a stale FAT geometry across replug
  (D3).
- u9 (r2, F aarch64 / M x86): on x86 the loan take enters preempt-off before `xhci::claim()` and releases it on refusal
  (`block.rs:4323-4335`); the holder's CPU is published; a masked contender spins at most `LOAN_MASKED_WAIT_MS` = 10
  (`block.rs:4297`) on a published running holder on another CPU, else `Busy` (`:4344-4387`); an unpublished holder
  gets `Busy` at once (`:4364-4367`). A loan held in a failing BOT wait is shed once `LOAN_MASKED_WAIT_MS` old: it
  keeps the claim, loses preempt-off and publication (`block.rs:4776-4796`, described `:4736-4748`; the hook is called
  from `mod.rs:7717`, `:11641`). PTP/MTP holds take the loan claim-only, unpublished, for seconds to minutes
  (`block.rs:4471-4478`, `:4483-4497`); a full mark table or a masked PTP claim is `Busy` at once (`:5330-5344`,
  `:4488-4492`); `yield_now` returns `Busy` after 4 failed re-takes leaving the PTP loan empty, and `Io` when the
  re-taken controller is a different object (`:4542`, `:4573-4575`, `:4596-4612`). On aarch64 there is no preempt-off
  and no publication: "the aarch64 take is the plain claim (no preempt-off count there yet: PREEMPTOFF-ARM)"
  (`block.rs:4338`), and a masked claimant gets `Busy` at once, silently (`:4389`, `:4717`). One loan serialises
  every USB disk, the other xHCI class drivers, PTP/MTP and the xhci-poll task, which takes it every 1 ms tick
  (`block.rs:5038-5044`, `:5158-5159`); under `uvc` a PTP data phase yields to block claimants only in 3 ms windows
  (`:4528-4539`). At most one block loan is live (`:4748`); the hold is given back at most once (`:5287-5306`).
- u10: transfer events matched by slot, DCI and TRB address, with a ring-membership check that refuses an error naming
  a TRB in this slot's rings but not ours, and a first-write latch on `done` (`mod.rs:4369-4438`, `:4379-4384`,
  `:4419-4422`); the stage generation is a log key, not a match criterion (`mod.rs:2760-2762`). The MSI-X handler only
  acks and EOIs to wake the pump's `hlt` (`irqstorage.rs:33-35`); the pump decides from the claimed event and the CSW
  (`mod.rs:11600-11613`, `:8960-9041`).
- u11: per-slot 32 KiB staging buffer, 64 KiB aligned, driver-owned (`mod.rs:7246-7256`, `:2298-2303`); sense
  save/restore keeps a pending write payload intact (`:7806-7807`, `:7819`); cache maintenance on aarch64 (`:8770`,
  `:8900`, `:8962`). Disposal leaks rather than frees the rings (`mod.rs:3185-3186`), so a late DMA lands in
  driver-owned memory. The staging, CBW and CSW buffer fields are cleared (`:3202-3204`); whether those allocations
  are freed is NOT MEASURED (if freed while the controller can reach them, this cell turns F).
- u12: `io_cause_witness`, once per direction per boot (`block.rs:92-122`); BOT lines for sense (`mod.rs:7850`, on
  every CHECK CONDITION, no first-of-kind latch), CSW bytes (`:8978`), pump timeout (`:11697-11699`), SURRENDER
  (`:11249-11250`). On x86 the loan prints once-lines: `[xhci] loan masked claim -> Busy who= why= waited_us=`
  (`block.rs:4727-4732`, why-words at `:4310-4317`) and `[xhci] loan shed cpu= rung= waited_ms=`
  (`:4797-4803`), with census counters (`:4397-4402`, `:4809-4811`). On aarch64 the loan refusal is silent
  (`:4717`).
- irqstorage (x86 `irqstorage` knob): every block or FAT failure is `EIO` (`irqstorage.rs:402-411`, `:450-455`,
  `:473-476`, `:510-513`). An unresolved path is `EIO` on `ReadFile`, `WriteFile` and `Grow` (`:448`, `:471`,
  `:508`), because `resolve_path` drops the resolver's error with `.ok()` (`:437`). `Stat` and `MkDir` distinguish
  `ENOENT`, `ENOTDIR`, `EINVAL` (`:560-563`, `:578-580`); `Delete` and `RmDir` answer 0 for a missing path (`:534`,
  `:595`); `Rename` answers `ENOENT`/`EEXIST`/`EISDIR`/`EINVAL` (`:810-828`); `Create` `ENOTDIR` (`:494`); a resolver
  `Busy`, if `el0_locate` produces one (NOT MEASURED), falls into `Err(_) => EIO` on those arms. A raw `Write`
  reports `req.len` on `Ok` (`:410`). One service task is the only submitter; `REQ_QUEUE` holds are IRQ-masked and
  O(1) (`:242-244`, `:373`); the task is spawned only on a core free of other preemptible `XHCI_CONTROLLER` takers
  (`:619-626`). Geometry cache across replug: D3.

### FAILS and ABSENT counts

| driver | FAILS | ABSENT |
|---|---|---|
| NVMe | 2 (C1, C4) | 1 (C8) |
| AHCI | 3 (C1, C4, C9) | 1 (C8) |
| SDHC generic | 5 (C1, C4, C7, C9, C12) | 1 (C8) |
| emmc2 | 4 (C1, C4, C7, C12) | 1 (C8) |
| Tegra SD | 5 (C1, C3, C4, C7, C9) | 1 (C8) |
| USB mass storage | 6 (C1, C2, C4, C5, C8, C9 on aarch64; the double Busy wait is inside C4) | 0 |

### Flush, per driver, in one table

| driver | device flush command issued? | reachable from the block layer? | does any filesystem call it? |
|---|---|---|---|
| NVMe | yes, Flush 0x00 (`nvme.rs:720-727`) | yes, `flush_nvme` (`block.rs:4107`) | UnaFS pre- and post-flip (`fs/unafs.rs:373`); FAT no |
| AHCI | yes, FLUSH CACHE EXT 0xEA, `ahciroot` only (`ahci.rs:1017-1027`) | yes, `flush_ahci_port` (`block.rs:3718`) | UnaFS (`fs/unafs.rs:373`); FAT no |
| SDHC | not needed: per-write busy + CMD13 `tran` (`sdhc.rs:2873-2916`) | no entry point | UnaFS gets `Ok` (truthful); FAT no |
| emmc2 | not needed: per-write busy + CMD13 (`emmc2.rs:852-864`) | no entry point | UnaFS gets `Ok` (truthful); FAT no |
| Tegra SD | DAT0 release only, no CMD13 (`sdmmc_tegra.rs:3803-3810`, `:1419`, `:1770`) | no entry point | UnaFS and the install-path `SdUnafsDevice` get `Ok` (`sdmmc_tegra.rs:2141-2151`; programming errors unseen); FAT no |
| USB | no SYNCHRONIZE CACHE(10) | no entry point | UnaFS gets `Ok` (silent success); FAT no; Eject reports "safe" without one; irqstorage has no flush op |

FAT's only "flush" is `flush_pending_dirent_by` (`fs/fat.rs:6918-6927`), which writes a deferred directory entry and
issues no device flush. No FAT source on any lane can answer "durable".

### One failing read, from controller status to `fs/`, and where the kind is lost

USB read of a card pulled from a multi-slot reader (the device stays on the bus):

1. The device answers READ(10) with CSW status 1 (Failed). `bot_transfer_once` decodes it (`mod.rs:9028-9030`).
2. `bot_transfer_body` routes Failed to `bot_check_condition` (`mod.rs:7680-7682`). REQUEST SENSE returns key 0x2,
   ASC 0x3A, printed `:: BOT: sense key=0x2 asc=0x3a ascq=0x0 ::` (`:7850`). NOT READY earns one retry regardless of
   ASC (`:7852`, `:7863`); the retry's own Failed comes back through the `BOT_SENSE_ACTIVE` latch without a second
   sense (`:7783-7785`) and is returned as the handler's answer (`:7887`).
3. `read_block_usb_ix` sees `status != Passed`, prints the first-of-boot `io-cause` line, returns `BlockError::Io`
   (`block.rs:700-705`). **The kind (no medium) is lost here.**
4. `fat::read_sector` maps `Io` to `FatError::Io` (`fs/fat.rs:803-810`); `fat_err` maps it to
   `VfsError::Backend("block I/O error")` (`fs/vfs.rs:1222-1228`, `fs/fat.rs:4693`); `errno_of` returns `-EIO`
   (`fs/attrsys.rs:31`).

The same trace for a busy controller on a counted read (the bench seat's data-loss class):

1. `claim_xhci_for_io` returns `BlockError::Busy` (`block.rs:68-90`); `read_blocks` passes it up (`:1504`).
2. `fat::read_sectors` matches `Ok(n) if n == take` and sends every other result to `FatError::Io`
   (`fs/fat.rs:907-910`). **Busy is lost here on every multi-sector read.** `read_sector` keeps it (`:808`);
   `write_sectors` loses it the same way (`:958`).
3. Where it survives as `FatError::Busy`, `fat_err` has no arm and `fat_reason` answers `"mount failed"`
   (`fs/vfs.rs:1222-1228`, `fs/fat.rs:4689-4699`); `VfsError` has no Busy variant (`fs/vfs.rs:68-92`); ring 3 sees
   `-EIO`. **Busy is lost a second time at the VFS seam.** Only the EL0 locate path keeps it (`fs/vfs.rs:3310-3420`).
   The `BlockError::Busy` doc claims `-EAGAIN` (`block.rs:48-49`); the code does not deliver it.
4. The UnaFS side keeps it: `note_sector_busy` latches it before the crate's opaque `SectorError::Io`
   (`fs/unafs.rs:286-291`, `:736-740`) and `with_unafs` restarts or answers `MountError::Busy` (`:391-400`).

## 5. The block-layer seam as it is, and the smallest additive change

### As it is

- Error: `pub enum BlockError { NotReady, Io, BadLba, Busy, Denied }`, deriving `Debug` (`drivers/block.rs:37-54`).
- Geometry: `pub struct BlockDeviceInfo { slot_id: u8, block_size: u32, num_blocks: u64, vendor: [u8; 8], product: [u8; 16] }` (`:124-132`).
- A trait `BlockDevice { block_size, num_blocks, read_block, write_block }` is declared (`:135-140`) and has no
  implementor anywhere in the tree. All eight `impl ... BlockDevice for` in the tree implement the unafs crate's
  trait (`unaos/libs/fs/unafs/src/storage.rs:132`): `handlers/holocron/src/unafs_store.rs:191`,
  `unaos/libs/fs/unafs/src/storage.rs:223`, `:328`, `adapter.rs:223`, `format.rs:77`, `tests/xts.rs:88`,
  `tests.rs:3707` (a RAM fixture whose `flush` is `Ok(())`, `tests.rs:3747-3749`, imported at `:3693`), and
  `arch/aarch64/sdmmc_tegra.rs:2110` (`impl ::unafs::storage::BlockDevice for SdUnafsDevice`). The real seam is not a
  trait.
- Handles: `pub enum BlockHandle { Global, Usb, Sdhc (x86 sdhcblk), SdMmc (tegra+sdmmc), Ahci { port } (x86 ahci), Nvme (x86 nvme) }` (`:562-590`; exhaustive arms at `:2273-2285`, `:2407-2418`).
- Free functions, one family per handle, all `fn(lba: u64, buf: &mut [u8]) -> Result<usize, BlockError>` for reads
  and `fn(lba: u64, buf: &[u8]) -> Result<(), BlockError>` for writes:
  `read_block` / `write_block` / `read_blocks` / `write_blocks` (`:1350`, `:1387`, `:1486`, `:1522`);
  `read_block_usb(_ix)` / `write_block_usb(_ix)` / `read_blocks_usb(_ix)` / `write_blocks_usb(_ix)` (`:679-751`,
  `:1562-1614`); `read_block_sdhc` / `read_blocks_sdhc` / `write_block_sdhc` / `write_blocks_sdhc` (`:1738-1827`);
  `read_block_tegra_sd` / `read_blocks_tegra_sd` / `write_block_tegra_sd` / `write_blocks_tegra_sd` (`:1942-2000`);
  `read_block_ahci_port` / `read_blocks_ahci_port` / `write_block_ahci_port` / `write_blocks_ahci_port`
  (`:2903-2925`); `read_block_nvme` / `read_blocks_nvme` / `write_block_nvme` / `write_blocks_nvme` and the 512 B
  view `read_sectors_nvme` / `write_sectors_nvme` (`:3900`, `:4036-4089`, `:4156-4226`).
- The partition gate `PartitionRange` (`:2379-2386`, `:2481-2485`) answers `Io` for shape errors, `BadLba` outside
  the partition, `NotReady` for a missing device.
- Flush exists for two handles only: `flush_ahci_port(port) -> Result<(), BlockError>` (`:3718`) and
  `flush_nvme() -> Result<(), BlockError>` (`:4107`). None of the ranges the block reader read declares, calls or
  dispatches any other flush or barrier.
- Posture: `handle_write_veto(handle) -> Option<&'static str>` (`:2613`), BP-storage-5's one definition; `Global`
  consults `default_writable()` (`:2618`), whose three cfg arms are `:1050-1053` (aarch64 baremetal), `:1265-1279`
  (x86 sdhcblk, FRGUARD; "pure reads of two atomics, no locks, no sector I/O", `:1263-1264`) and `:1285-1291`
  (constant `true`).
- Registry snapshot: `SourceCensus { global, sdhc: Option<bool>, tegra_sd: Option<bool> }` (`:501-516`), produced by
  `source_census` (`:544-554`), which "takes each slot's lock briefly and changes nothing" (`:542-543`); it covers
  three handles, not `Usb`, `Ahci` or `Nvme`; `program_source` leaves `Usb` out on purpose (`:341-345`).
- Shared bounds: `span_blocks` (`:1467-1481`), `MAX_BLOCKS_PER_OP` (`:19`).
- The dispatch is written twice by consumers: `fs/unafs.rs` `handle_read` / `handle_write` (`:180-204`) and
  `fs/fat.rs` `read_sector` / `write_sector` / `read_sectors` / `write_sectors` (`:791-962`). Neither has a flush arm.
- UnaFS's only barrier call into the kernel is `SdSectorDevice::flush` (`fs/unafs.rs:372-375`).

### The smallest additive change

1. `BlockError` gains `NoMedium` and `WriteProtected`. The census is done: the only exhaustive matches on
   `BlockError` are `install/mod.rs:239-251` (`map_blk`: NotReady, BadLba, Io, Busy->Io, Denied->NotBlank) and
   `install/pi.rs:95-112` (`map_blk`: NotReady, BadLba, Io, Busy->Io, Denied->Io); `drivers/xhci/ptp.rs:1860-1864`
   has a wildcard. Method: every exhaustive match must name `Denied`, and the only `BlockError::Denied` arms are
   `install/mod.rs:249` and `install/pi.rs:110` (the `E::Denied` arms at `arch/aarch64/ga10b_fw.rs:212` and
   `video/facet.rs:730` are `VfsError`); no glob import of `BlockError::*` and no `impl ... for BlockError` exist.
   The wildcard sites compile unchanged but turn a new kind into `Io` or an opaque string, so each producer commit
   edits the one on its path: `fs/fat.rs:803-810`, `:843-847`; `fs/exfat.rs:53-57`; `fs/unafs.rs:282-292`,
   `:308-318`, `:332-339`, `:2813-2820` (`BadLba` -> `OutOfBounds`, else `SectorError::Io(format!(...))`);
   `drivers/xhci/ptp.rs:1860-1864`; `shell.rs:6906-6912`; the loan KATs at `drivers/block.rs:4453-4463`,
   `:4598-4607`, `:4855-4860`, `:4955-4959`. The `matches!` sites `drivers/nvme.rs:742`, `install/ahciroot.rs:164`
   and `fs/unafs.rs:737` need no change. The comment at `drivers/block.rs:1989-1991` records that a new variant
   reshapes matches.
2. In `drivers/block.rs`, beside the two flush functions: `pub enum Barrier { Durable, IssueOrderOnly }` and
   `pub fn barrier(handle: BlockHandle) -> Result<Barrier, BlockError>`, dispatching to `flush_nvme`,
   `flush_ahci_port`, a new USB SYNCHRONIZE CACHE, and the SD answers. The two existing flush functions stay as they
   are; `barrier` calls them.
3. `pub struct AttachReport { block_size: u32, num_blocks: u64, read_only: Option<&'static str>, write_cache: Option<bool>, barrier: Barrier, removable: bool }`
   and `pub fn attach_report(handle: BlockHandle) -> Option<AttachReport>`, taking only the slot lock and issuing no
   sector I/O. `BlockDeviceInfo` and `SourceCensus` are not changed; the report is a second record each driver fills
   at registration, printed beside the census line; `read_only` forwards `handle_write_veto`.
4. `SdSectorDevice::flush` calls `block::barrier(self.handle)` and records the answer in a per-mount "last barrier"
   word that the replace verb (SAFE-SAVE S3/S5) reads to choose Replaced or Unsure. It keeps returning `Ok(())` on
   `IssueOrderOnly` so the unafs crate is untouched.
5. FAT gains `fn barrier(source: BlockSource) -> Result<Barrier, FatError>`; the chain swap (SAFE-SAVE S4) calls it
   after the data writes and after the directory-entry write, after flushing any deferred dirent.
6. The VFS keeps its shape: `fat_err` maps `FatError::Busy` to `VfsError::Backend("busy")`, and `errno_of` maps
   `Backend("busy")` to `-EAGAIN`, the by-name pattern `"nospace"` uses (`fs/attrsys.rs:30`). No new `VfsError`
   variant.

### What must not change

`BlockDeviceInfo`'s fields; `SourceCensus`'s Display (`drivers/block.rs:526-533`); the `BlockHandle` variants and
their cfgs; every existing read/write function signature and its refusal-not-truncation rule; `MAX_BLOCKS_PER_OP`;
`handle_write_veto` as the one posture definition (BP-storage-5); the NVMe and AHCI grants and their read-back
(BP-storage-9); `flush_ahci_port` and `flush_nvme` signatures (the installer and `GrantHold::drop` call them); the
unafs crate's `SectorDevice` and `BlockDevice` trait signatures (BP-storage-7, 13 consumers); `FatError::Busy`'s
meaning and `with_fat_lock_src`'s retry-outside-the-mask rule; `block::hold::with` and the CARD poison take
(BP-storage-8); the USB retraction path and its generation guard (BP-storage-20); `errno_of` as the one errno point
(BP-storage-21).

## 6. The work list

Each row is one commit that builds (`./arroyo check`, both arches, which includes the tegra leg). Order inside a
group is the order to cut; H, D, V tags name the §1 finding the row closes. Test kinds: HOST = `cargo test` on the
host; CHECK = `./arroyo check` only; QEMU = the named machine; METAL = the named lane. Each row names its observable.
QEMU cannot hot-unplug usb-storage (`drivers/block.rs:2948-2950`); QEMU removal proof uses the USBUNPUB synthetic
publish/retract shape (`:2946-2955`), and real removal is METAL.

### W0. Shared, first

| # | change | test kind | observable |
|---|---|---|---|
| W0.1 | `no_std` core with the kind enum, `Barrier`, and the four pure decoders (SCSI sense, ATA error register, SD R1, NVMe SCT/SC), table-driven tests including negative controls (an unknown code maps to `Io`) | HOST | `cargo test -p <core>`: one test per decoder row; a mutated row reds |
| W0.2 | add `NoMedium`, `WriteProtected` to `BlockError`; give the two exhaustive matches arms (`install/mod.rs:239-251`: `NoMedium -> InstallError::NotReady`, `WriteProtected -> InstallError::Io` until `InstallError` grows a kind; `install/pi.rs:95-112`: both `-> InstallError::Io`, as its `Denied` arm is); list the wildcard sites of §5 item 1 in the commit body for the producer rows; no producer yet | CHECK | `./arroyo check` both arches green; zero behaviour change (`knoboff` cannot certify an unconditional change, LAWS §5; the replay of each board's own legs is the proof) |
| W0.3 | `block::Barrier`, `block::barrier`, `AttachReport`, `attach_report` (slot lock only, no sector I/O, `drivers/block.rs:542-543`); initial answers: NVMe and AHCI flush then `Durable`; SD handles `Durable`; `Global` (x86 xHCI) and `Usb` `IssueOrderOnly`; the `ro=` reason for `Global` names the `default_writable` cause (`opt-out`, `substituted`, `no-sd-backend`) | QEMU q35 (`UNAOS_NVME=1`, `UNAOS_AHCI=1`, usb-storage); QEMU raspi4b `sdw-ro` | `tests blockbarrier`: `[block] barrier handle=<h> kind=<durable|issue-order> issued=<0x00|0xea|none>` and the C1 `[block] attach` line per handle, beside the `SourceCensus` line; on raspi4b `sdw-ro` the `Global` line reads `ro=opt-out` |
| W0.4 | `fs/fat.rs` `read_sectors` / `write_sectors` keep `Busy` (`:907-910`, `:958`) (V2) | QEMU q35 usb-storage, and raspi4b (emmc2 claim) | a fixture holds the controller loan (xHCI) or card claim (emmc2) and issues a counted FAT read from a masked span: `FatError::Busy`, never `Io` |
| W0.5 | `fat_err` maps `Busy` to `Backend("busy")`; `fat_reason` gains a Busy arm; `errno_of` maps `"busy"` to `-EAGAIN`; the `BlockError::Busy` doc at `drivers/block.rs:48-49` is corrected to the errno the wire shows (V2) | QEMU q35 | the same fixture through `SYS_PATH_*` returns `-EAGAIN`; a control on an absent path still returns `-ENOENT` |
| W0.6 | `SdSectorDevice::flush` calls `block::barrier` and records the kind per mount; `unafs` exposes it to the replace verb (D7) | QEMU q35 (NVMe lane: durable; usb-storage lane: issue-order) | `[unafs] commit barrier=<durable|issue-order> handle=<h>` once per mount |
| W0.7 | `fat::barrier(source)` for SAFE-SAVE S4, flushing a pending deferred dirent (`fs/fat.rs:6918-6927`) before the device barrier (D8) | QEMU q35 | the chain-swap fixture's line carries `barrier=`; a pending dirent prints `[fs] dirent flushed by=sync` before it |
| W0.8 | `volume_serials` returns `Result`; neither `pin_boot_medium_once` (`drivers/block.rs:3818-3822`) nor `evaluate_boot_medium_once` (`:1224`, `:1238`, `:1248`) latches a verdict on a read error; both retry on the next pass (V1) | QEMU q35 with the sdhci card (`drivers/block.rs:3847-3850` records QEMU's Sdhc card) | forced `Busy` at LBA 0 then success: one `[block] boot medium=... retry` line, no `:: FRGUARD: ... found on NEITHER handle` line, then the real verdict |
| W0.9 | `removable.rs`: an unreadable clean bit is "unknown", not "clean"; the mount says so (V1) | QEMU q35 usb-storage (`UNAOS_USB2=sf`, BP-storage-20) | `[storage] mount ... arrived_dirty=?` on a forced read failure |
| W0.10 | irqstorage maps `Busy` to `-EAGAIN` and a not-found path to `-ENOENT` on `ReadFile`/`WriteFile`/`Grow` (`irqstorage.rs:437`, `:448`, `:471`, `:508`), or the write half is removed (SAFE-SAVE ruling 9); and the cached `FatFs` is dropped when the USB publish generation changes (`irqstorage.rs:358-361`, `:387-392`) (D3, V2) | QEMU q35 `irqstorage` | `bx-blockreq` fixture line shows the three errnos distinctly; a synthetic retract/republish (USBUNPUB shape) prints a fresh geometry mount before the next file op |
| W0.11 | `PartitionRange` zero span (`drivers/block.rs:2379-2381`) and misaligned or empty length (`:2483-2485`) answer `BadLba`, not `Io`; the commit names which callers can produce these shapes, since `fs/unafs.rs` maps `BadLba` to `SectorError::OutOfBounds` (V2) | QEMU q35 | a fixture line with a zero-span and a 511-byte `read_blocks` through a `PartitionRange`: `kind=badlba` both, no `io-cause` line |
| W0.12 | the aarch64 `guard_default_write_backend` also runs in `write_blocks` (gap confirmed live: guard only under x86 sdhcblk at `drivers/block.rs:1528-1529`; aarch64 loop at `:1534-1540`) (D10) | QEMU raspi4b with `sdw-ro` | a multi-sector FAT write on `Default` is refused with the `reason=opt-out` line |
| W0.13 | posture refusals of a registered device (FRGUARD substitution `drivers/block.rs:1311-1319`, aarch64 `sdw-ro` and no-SD-backend `:1322-1340`, AHCI plain write `:3165-3168`, Tegra `sdw-ro` stub `:1979`) answer `Denied`, not `NotReady`; `Denied`'s doc says "grant or posture"; the errno is O4's | QEMU q35 (FRGUARD, AHCI) and raspi4b `sdw-ro` | each refusal's fixture line reads `kind=denied`; a build with no device still reads `kind=notready` |

### NVMe

| # | change | test kind | observable |
|---|---|---|---|
| N1 | IDENTIFY Controller VWC (byte 525 bit 0) into the attach report; `barrier` may answer `Durable` without a command when VWC = 0 | QEMU q35 `UNAOS_NVME=1` | `[nvme] ctrl ... vwc=<0|1>`; `tests nvme` line gains `flush=<issued|skipped-vwc0>` |
| N2 | typed errors: `with_ctrl` refusal is `Busy`; SC 0x80 (LBA out of range) is `BadLba`; namespace write-protected is `WriteProtected` (W0.1 decoder); timeout and DEAD stay `Io` | QEMU q35 | a fixture holding `CTRL` gets `Busy`; an out-of-range command (bypassing `span_blocks` in the fixture) gets `BadLba` |
| N3 | C1 says `removable=0` | QEMU q35 | the attach line |
| N4 | Zenbook values | METAL (zenbook lane) | `vwc=` and `flush=` on the wire |

### AHCI

| # | change | test kind | observable |
|---|---|---|---|
| A1 | `flush_at` through `dongle::with_port` (bounded, preempt-off) (§1.4 S-b) | QEMU q35 `UNAOS_AHCI=1` `ahciroot` | `tests dongleboot` new leg: hold `PORTS`, flush answers `Busy` within `T_CMD_MS + T_PORT_MS`; a healthy flush still `ok` |
| A2 | IDENTIFY words 82/85 bit 5, 83 bit 13, 106/117 into the pure parse (W0.1) and the attach report; refuse a logical sector other than 512 at registration; `barrier` answers `IssueOrderOnly` when the cache is enabled and FLUSH CACHE EXT is unsupported | HOST (parse) + QEMU q35 | host tests on captured IDENTIFY pages; `[ahci] port=<p> wcache=<0|1> flushext=<0|1> lss=<n>` |
| A3 | typed errors: `with_port` refusal is `Busy`; task-file IDNF is `BadLba`; others `Io` | QEMU q35 | `tests dongleboot` render/busy legs report `Busy` |
| A4 | the rMBP SSD's values and flush time | METAL (rmbp) | `[ahci] port=... wcache=... flushext=...` and `[ahci] flush port= ms=` |

### SDHC generic

| # | change | test kind | observable |
|---|---|---|---|
| S1 | `card_lock` and the nine one-field `CARD.lock()` reads (`drivers/sdhc.rs:982-1015`, `:2215`, `:3357`, `:3405`, `:4281`) become one bounded take that answers `Busy` (emmc2's claim/loan shape), keeping the poison recovery (`:4234-4246`); the contender bound is stated against the holder's worst case, 32 s per wait for a 64-block write (`:3552-3554`) (§1.4 S-a) | QEMU q35 sdhci | a fixture holds `CARD` and reads from a second task: `Busy` within the bound; `tests lockreg` `card=registered` unchanged |
| S2 | typed errors, carrying the raw word out of `send_command` / `r1_check` instead of `map_err(|_| Io)` (`:1540`, `:1544`, `:2794-2802`, `:3659-3671`): switch, CSD and R1 WP_VIOLATION are `WriteProtected`; R1 OUT_OF_RANGE / ADDRESS_ERROR are `BadLba`; count and short-buffer refusals (`:1691-1707`, `:2616-2622`, `:3600-3616`) are `BadLba`; `write_block_512` refuses a short buffer instead of zero-padding (`:2832-2835`); Present State card-inserted = 0 with card-stable = 1 at transfer start is `NoMedium` (V2) | QEMU q35 (BadLba); METAL rmbp (switch) | `[sdhc-w] REFUSED ... kind=write-protected` on the bench with the slider locked; a 511-byte write fixture reads `kind=badlba` |
| S3 | removal: read Present State bits 16 and 17 at every transfer start, before the stale-status clear (`INT_CARD_REMOVE` cannot be used as latched because every command clears it first, `:812`, `:1527`); on removal retract the `Sdhc` handle with a generation bump, the USB shape | METAL (rmbp); QEMU q35 for the retraction path only (USBUNPUB synthetic shape) | pull the card mid-copy: `:: BLK: removed ... sdhc` then `-ENODEV` from the VFS |
| S4 | attach report: `write_cache=Some(false)`, `barrier=Durable`, `read_only` from `handle_write_veto` plus the CSD bits (`:957-959`), `removable` from the Capabilities slot type (`:478-483`: removable = 1, embedded = 0) | QEMU q35 | the attach line |
| S5 | `read_block_512`'s timeout and error exits (`:1550-1559`, `:1578-1588`) run `abort_data_transfer` (or `reset_cmd_dat`) and print the raw interrupt word once per kind, as the counted paths do; the stale comment `:3467-3469` is corrected to the SDHCPOST CMD25 route (`drivers/block.rs:1822`) (§1.4 S-c; closes the s7 and s12 F) | QEMU q35 sdhci with a forced-timeout knob | the forced CMD17 timeout prints `[sdhc] cmd17 ... TIMEOUT int=` and the next read succeeds with no failed command between |

### emmc2

| # | change | test kind | observable |
|---|---|---|---|
| E1 | after a failed data phase: CMD/DAT software reset (and CMD12 once multi-block exists), the `abort_data_transfer` shape | QEMU raspi4b with a forced-error knob in the `dongleboot` style; METAL pi4 | forced READ_RDY miss: `[emmc2] abort reason=<..>` then the next read succeeds |
| E2 | CMD13 CURRENT_STATE = `tran` and READY_FOR_DATA check, SDHC's delta | QEMU raspi4b | `kernel8-test` K4 write legs stay PASS; a forced `prg` answer reds |
| E3 | typed errors: WP_VIOLATION `WriteProtected`, OUT_OF_RANGE `BadLba` | QEMU raspi4b (BadLba) | fixture line |
| E4 | a wire line for every data-phase timeout and controller error | QEMU raspi4b | the forced-error leg prints the interrupt word |
| E5 | attach report fields; `removable` per O6 | QEMU raspi4b | the attach line |

### Tegra SD

| # | change | test kind | observable |
|---|---|---|---|
| T1 | `SD_BLK` becomes the claim/loan model (masked O(1) take, `Busy`, preempt-off transfer); the install and UnaFS-format writers (`SdInstallTarget`, `arch/aarch64/sdmmc_tegra.rs:1783-1851`) and the `sdmmcwrite` probe (`:3643`) take the same claim (H2, D2) | CHECK (tegra) + METAL (jetson) | `./arroyo check` tegra leg; on the flight, `tests lockreg` sees the claim, a contended read answers `Busy`, and the install path's writes appear under the claim |
| T2 | every writer gains CMD13 after DAT0 release with the error-mask and `tran` checks: `write_block_rw` (`:3806`), `write_block_at` (`:1419`), `write_blocks_at` (`:1745`, `:1770`); the DAT0 and between-block bounds become 500 ms per block, scaled by the block count for CMD25 (SDHC's `mb_write_budget_ms` shape, `drivers/sdhc.rs:3552-3554`); the no-op flush comment (`:2141-2148`) cites CMD13 (D1) | CHECK + METAL (jetson) | a K4-style write fixture on the card: `cmd13=tran` on the wire for CMD24 and CMD25 |
| T3 | error paths call the existing `reset_cmd_dat` (`:3200-3220`); CMD18/CMD25 failures before the block count is reached (`:1680-1682`, `:1745-1747`) issue CMD12 first; `send_command`'s inhibit-timeout exit (`:565-567`) resets as SDHC's does (`drivers/sdhc.rs:803-809`); the Ready waits include `INT_ERR_ANY` (`:1184`, `:1395`, `:1680`, `:1745`, `:3783`) (H3, D1) | CHECK + METAL (jetson) | a forced-error leg as E1: the reset line, then the next block command succeeds |
| T4 | typed errors through the W0.1 R1 decoder; precondition: the primitives return the step and register (`write_block_probe`'s `Result<u64, (&str, u32)>` shape, `:3583`) instead of `bool`; count and short-buffer refusals (`:1219-1221`, `:1246-1248`, `drivers/block.rs:2546-2548`) are `BadLba` (V2) | CHECK + METAL (jetson) | fixture line naming the kind and the R1 word |
| T5 | interim removal, as O6: a command that still fails after T3's reset is `NoMedium` and retracts the `SdMmc` handle; no Present State bit 16 gate (constant 1 on this controller, `:720-721`); real card detect is O10 | CHECK + METAL (jetson) | one seated boot prints bit 18 (`:731-739`) for O10; pull the card: `NoMedium`, retraction line, `-ENODEV` |
| T6 | attach report: `removable` from the DTB `non-removable` flag (`:2906`, today dropped at `:2951`), `read_only` from `handle_write_veto` (no CSD write-protect is decoded today), `write_cache=Some(false)`, `barrier=Durable` only after T2 | CHECK + METAL (jetson) | the attach line |
| T7 | correct the "REFUSES, in every cfg" comments to the SDWRITE route (`drivers/block.rs:1979`, `:2536-2550`): `drivers/block.rs:2432-2434`, `:2462`, `fs/fat.rs:836-839`, `arch/aarch64/sdmmc_tegra.rs:1120-1122`, `:1864-1866` | CHECK | each comment matches `handle_write_veto(SdMmc)` on a default build; no code change |
| T8 | `write_blocks_tegra_sd` takes the `sdw-ro` refusal arm as `write_block_tegra_sd` does (`drivers/block.rs:1979` versus `:1998-2000`) (D11) | CHECK + METAL (jetson, `sdw-ro` build) | a counted FAT write on the card under `sdw-ro` prints the `posture sdw-ro=1 -> sd=ro` refusal line and nothing reaches CMD24 |

### USB mass storage

| # | change | test kind | observable |
|---|---|---|---|
| U1 | the block layer refuses a Passed CSW with non-zero residue on READ(10) (WRITE(10) is already refused in the driver, `mod.rs:8871`, `:9011-9025`), including the zero-data fold (`mod.rs:8825-8830`) and the IN data-stall-then-Passed path (`mod.rs:8888-8901`) (D6) | QEMU q35 usb-storage, arm virt (the arm usb-write witness is pi's leg, LAWS §3) | `botfaultinject` cases (short IN with agreeing residue; zero-data fold): `Io`, not `Ok` |
| U2 | CHECK CONDITION carries its sense to the block layer: an `Option` sense field on `BotResult`, whose fields (`mod.rs:2739-2742`, today `pub`) become private behind a driver-only constructor; `None` for a failed sense fetch (`:7822-7825`) and the latched nested Failed (`:7783-7785`); 02/3A is `NoMedium`, key 7 is `WriteProtected`, 05/21 is `BadLba`; skip the NOT READY retry when ASC = 0x3A (`:7852`) (V2) | QEMU q35 usb-storage with a read-only drive (QEMU's DATA PROTECT behaviour NOT MEASURED); METAL (bench card reader, empty slot) for 02/3A | `-EROFS` (or the O4 errno) on a write to the read-only drive; `NoMedium` from the empty slot with one REQUEST SENSE, no retry |
| U3 | MODE SENSE(6) (0x1A, page 0x3F) at bring-up: WP bit to `read_only`, caching page 0x08 WCE to `write_cache`; inserted in `bring_up_storage` after READ CAPACITY (`mod.rs:12693-12741`) and in `publish_extra_luns` (`:12848`), under `BOT_SENSE_ACTIVE` as the TEST UNIT READY loop does (`:12587`), so a device that refuses it is recorded `wp=? wce=?` and bring-up continues | QEMU q35 usb-storage | `[usb] lun=<n> wp=<0|1|?> wce=<0|1|?>` |
| U4 | SYNCHRONIZE CACHE(10) (0x35, `Direction::None`) issued by `block::barrier` for `Usb`/`Global`-xHCI; Passed is `Durable`; ILLEGAL REQUEST (05/20) is `IssueOrderOnly` unless WCE = 0 (then `Durable`); a refusal by park or throttle (`NoDevice` today) answers `Busy`, never `Durable`; depends on U2 (D7) | QEMU q35 usb-storage; METAL rmbp and pi4 with the bench sticks | `[usb] sync lun=<n> -> passed|unsupported|failed|busy`; W0.6's `barrier=durable` on the usb-storage lane |
| U5 | Eject's "safe" requires `barrier == Durable` before and after the clean-bit write (D7) | QEMU q35 (synthetic retract); METAL for a real pull | `[storage] eject ... -> safe` only with `sync=passed` beside it |
| U6 | refuse publishing a block size other than 512 until READ(10)/WRITE(10) size the data stage from it (`mod.rs:12022`, `:12037`), covering `publish_extra_luns` (`:12848-12868`), `usbw_keepout_ceiling` (`:13358-13362`) and `mission_write_selftest`/`restore_sector` (`:13500-13553`) (D5) | QEMU q35 usb-storage with a 4 KiB logical block (availability NOT MEASURED) | `[usb] lun=... bs=4096 refused` |
| U7 | one owner for the `Busy` wait (O3), holding on aarch64, where a masked claimant answers `Busy` at once (`drivers/block.rs:4389-4393`), and under PTP/MTP holds, which are unpublished (`:4483-4497`); a failing holder keeps the loan 6 s or more (`:4739-4741`), longer than the 2 s unmasked wait (`:4540`) | QEMU q35 | a contended unmasked write waits at most one `hw_wait_budget()`, measured on the wire |
| U8 | a slot disposed while `bot_pending` names it ends the transaction with `NoDevice` (then `NoMedium`) instead of continuing: check the slot's rings after each `run_bot_stage`, replacing the `unwrap()`s at `mod.rs:8722`, `:8754-8756`, `:8921`, or defer disposal of the pending slot to the pump's exit (the seat chooses; both are named) (H1) | METAL (rmbp, pi4: pull a stick during a 32 KiB READ(10) loop), because QEMU cannot hot-unplug usb-storage (`drivers/block.rs:2948-2950`); QEMU q35 for the no-panic code path via a fault-inject that disposes the pending slot from the pump | no panic; the in-flight call returns `NoMedium` (after W0.2) or `Io`; the retraction line follows |
| U9 | split `BotError::NoDevice`: a distinct variant for park, back-off, pass and throttle refusals (`mod.rs:7639`, `:10730`, `:10761`, `:10770`, `:10792`) mapped to `BlockError::Busy`; a gone device (no buffers, disposed, ladder abort) maps to `NoMedium` (V2) | QEMU q35 usb-storage with `botwedge` | a throttled read answers `Busy`/`-EAGAIN`; a synthetically retracted one `NoMedium` |
| U10 | a Phase Error CSW runs `recover_bot_full` before returning (BOT 1.0, spec) instead of `Ok(r)` (`mod.rs:7684-7693`) (V3) | QEMU q35 with a `botfaultinject` phase-error case | `:: BOT: recover begin cause=PhaseError` then the next command passes |
| U11 | READ CAPACITY(16) when READ CAPACITY(10) answers last LBA 0xFFFFFFFF, or refuse publication (`mod.rs:11990`, `:12741`; `drivers/block.rs:3056-3062`); `read10_lba32`'s `BadLba` (`drivers/block.rs:3067-3079`) stays as the guard (V4) | QEMU q35 usb-storage with a >2 TiB sparse image (availability NOT MEASURED) | `[usb] lun=... rc16 blocks=<n>` or `refused` |
| U12 | gate `mission_write_selftest` (`mod.rs:13311`) on `handle_write_veto` for the USB handle (BP-storage-5) or behind a default-off knob (D9) | QEMU q35 usb-storage with the read-only posture | `[usbw] scratch skipped: posture=<why>`; no WRITE(10) on the wire |
| U13 | UNIT ATTENTION 06/28 on a published LUN retracts that LUN and re-runs its probe instead of retrying into the new medium (`mod.rs:7852`, `:12396-12466`) (D4) | METAL (bench multi-slot reader, card swap) | `:: BLK: removed ...` then a fresh `USBREG: publish` with the new geometry |
| U14 | PREEMPTOFF-ARM for the block loan: aarch64 takes preempt-off and publishes the holder as x86 does (`drivers/block.rs:4338-4342`), and the first masked refusal is said (`:4717-4719`); closes the u9 aarch64 F | QEMU arm virt usb-storage + METAL pi4 | the `tests preemptaudit` loan leg runs on aarch64 instead of skipping; one `[xhci] loan masked claim -> Busy` line on a contended aarch64 boot |

## 7. Open points

- **O1. Where the shared types live.** Ring 3 needs the errno and the SAFE-SAVE answer codes (`una-abi`), not the
  decoders. Recommended: the decoders, `decode_mbr` (`drivers/block.rs:2164-2165`) and the `Barrier`/kind enums in a
  `no_std` core under `unaos/libs/fs/` with host tests, `BlockError` staying in `drivers/block.rs` with a `From`
  mapping. Reason: the kernel crate cannot host unit tests, and the host unafs `FileDevice` and `tools/unafs` can use
  the same `Barrier` type.
- **O2. What "Durable" means on SD.** Each SD write waits for programming and (SDHC; emmc2 after E2; Tegra after T2)
  CMD13 `tran`; the SD cache is never enabled (no CMD6/48/49 in either SD driver, read whole). Recommended: SD answers
  `Durable`, with the residual that a power cut during the one 512 B root or directory-entry write may tear it
  (SAFE-SAVE "Not determined by reading", item 3; `docs/SECURITY.md:552-554`). Tegra answers `Durable` only after T2.
- **O3. Who waits on Busy for an unmasked caller.** Today the block layer's claim waits and then FAT's RMW wrapper
  waits again (u4). Recommended: the block layer's bounded claim is the only wait for an unmasked caller; FAT's retry
  loop runs only when the RMW closure was entered masked or preempt-off. Reason: C4's one-layer rule, and the
  wrapper's own comment says the x86 budget must not be multiplied (`fs/fat.rs:1268-1272`). Note: `Busy` on the
  shared loan can mean another device's failing ladder (`drivers/block.rs:4739-4741`), so the one wait does not
  make `Busy` rare under a failing stick.
- **O4. Errnos for the new kinds.** `una-abi` has no `EROFS` or `ENOMEDIUM` (search). Recommended: `EROFS` (30) for
  `WriteProtected` and for a posture refusal once W0.13 makes it `Denied` on a write; `ENODEV` for `NoMedium`, the
  errno BP-storage-20 uses for a departed volume. Reason: one meaning per errno on the wire. The seat decides; the
  alternative to W0.13 is keeping posture refusals as `NotReady` with C1's `ro=` reason as the only discriminator.
- **O5. What a volume whose barrier is `IssueOrderOnly` may hold.** UnaFS's guarantee assumes the pre-flip barrier
  orders the medium; on a caching USB device without SYNCHRONIZE CACHE it does not. Recommended engineering answer
  (the seat's): the kernel does not seat `/system` stores on an `IssueOrderOnly` volume, and the replace verb on such
  a volume answers Replaced with the attach report saying "not power-safe". **Peter's: what the glass says** (how a
  non-power-safe volume is shown to a person; LAWS §8 `:816-823`).
- **O6. emmc2 and Tegra removal without card detect.** The Pi's microSD is the boot medium and the driver reads no
  card-detect. Recommended: `removable=0` in C1 for the Pi card, and a CMD13 timeout after an error reported as
  `NoMedium` once E1's reset also fails. The same interim applies to Tegra (T5). Reason: removing the boot card is
  not a supported operation; the honest answer is still a kind, not a hang.
- **O7. Flush versus FUA.** Recommended: one barrier operation, no FUA. Reason: the two filesystems need ordering at
  two points per commit, which a flush gives; FUA adds a per-command flag to every driver for no consumer.
- **O8. Read-back after write on caching devices.** The NVMe and AHCI grants read back every write
  (`drivers/block.rs:3749-3757`, `:4080-4085`); the USB self-test does too (`mod.rs:13534-13541`). Recommended: keep it
  as a protocol check and say in its comment that it does not prove the medium; durability comes from C5.
- **O9. eMMC.** No eMMC is driven today (`sdmmc_tegra.rs:13-18`). `resolve_microsd` prefers an enabled removable node
  and falls back to the first enabled one, removable or not (`sdmmc_tegra.rs:2931-2944`); on a DTB with no enabled
  removable node it would run the SD ladder against `sdmmc4`, where an eMMC does not answer ACMD41 and the ladder stops
  (`:891`). "No eMMC is driven" holds by the ladder, not by the selection. Recommended: C5's eMMC clause stays, and
  the selection refuses a non-removable node by name.
- **O10. Tegra card detect (moved from revision 1's T5).** T5 as first written ("card-inserted at transfer start")
  cannot be built: Present State bit 16 is a constant 1 on this controller (`sdmmc_tegra.rs:720-721`), bit 18 is
  unproven with a card seated (`:441`), and the board's detect is the DTB `cd-gpios`, which "needs a Tegra GPIO driver
  this kernel does not yet have" (`:443-444`). Recommended: the T5 interim now; a bit-18 gate only after a seated
  jetson boot prints bit 18 = 1; a `cd-gpios` gate only after a Tegra GPIO driver exists (a separate arc, outside this
  contract).

## 8. NOT MEASURED

Everything below is unmeasured as of revision 2. Items revision 1 listed and an addendum settled with an anchor are
removed (§9 lists them).

Needs QEMU:
- Whether QEMU's usb-storage answers SYNCHRONIZE CACHE(10), MODE SENSE(6) with a WP bit for a read-only drive,
  DATA PROTECT on a write, a 4 KiB logical block size, and whether a >2 TiB sparse image is available (U2, U3, U4,
  U6, U11).
- Whether QEMU's NVMe controller reports VWC = 1 (N1).
- Whether a `botfaultinject` phase-error and zero-data-fold case and a pending-slot disposal inject can be built on the
  existing fault-inject shape (U1, U8, U10).
- What `tests unplug` (`tests.rs:491`, `register("unplug", unplug_selftest)`) drives.

Needs metal:
- The rMBP SSD's write-cache state (IDENTIFY word 85 bit 5) and FLUSH CACHE EXT support; the Zenbook NVMe's VWC; the
  bench USB sticks' WCE and SYNCHRONIZE CACHE behaviour. No wire capture was read for any of them.
- Whether any real xHCI posts an awaited TD's completion after the Port Status Change event of its removal (H1's
  panic condition).
- Whether the SD cards in use tear 512 B sector writes.
- Orin Present State bit 18 with a card seated (O10).
- Every finding in §1: none was seen on a wire or metal capture.

Code not read, or facts the code read does not settle:
- Which `BlockHandle` the native UnaFS root rides at run time on the Orin and the Pi image lines (storage.md §2.1 names
  the volume, not the handle).
- Whether a block-layer reader can run while the Tegra deferred install writes (boot ordering, D2).
- Whether any masked caller reaches `SD_BLK` on the Orin (H2).
- Whether a caller above `write_blocks_tegra_sd` refuses under `sdw-ro` (D11).
- How `drivers/block.rs` locks its USB registry against `unpublish_usb_geometry` called from inside the pump
  (`mod.rs:6349`).
- Whether the staging, CBW and CSW allocations cleared at disposal (`mod.rs:3202-3204`) are freed (u11).
- The body of `loan_shed_hook` on the xHCI side (`mod.rs:7717`, `:11641`).
- Whether `el0_locate` produces a `Busy` (irqstorage arms).
- The window of FAT's deferred dirent (`PEND`) beyond its comment (`fs/fat.rs:6864-6866`).
- `mod.rs` 9060-9599 (PIUSB-36/37/38 aarch64 diagnostic matrices, including the function holding the 0xA8/0x88 CDBs),
  10380-10659 (tail of `bot_timeout_witness`, `bot_event_necropsy`), 1184-1185 and every other constant definition
  (budget values, `BOT_RESCUE_N_CONSEC`, `BOT_PARK_*`, `BOT_EXPIRY_REPEEK_MS`, `BOT_RESCUE_BACKOFF_MS`), the
  `drain_event_ring_once` body (3956), `sync_control` (13884), `run_command_sync`, `TransferRing`, and every other
  range not listed in §0.1.
- `fs/fat.rs`, `fs/unafs.rs`, `fs/bootdisk.rs` outside the ranges in §0.1 and §0.2; `fs/exfat.rs` beyond 50-58;
  `fs/volumes.rs`, `fs/rootdisk.rs`, `fs/fatperf.rs`, `drivers/smart.rs` beyond the search hits quoted; `tests.rs`
  beyond 491 and 3688-3760; `unaos/libs/fs/unafs` beyond the ranges quoted.
- `docs/dev/OS/07_USB_STORAGE/sdhc.md`, `usb_xhci.md`, `unaos/docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md`,
  `xhci_concurrency.md`, and `docs/SECURITY.md` beyond the lines quoted. No claim rests on them except the K8a
  sector-atomicity bound (`docs/SECURITY.md:552-554`); the `NO-MEDIUM` census decode now has a code anchor
  (`mod.rs:12442-12443`).

## 9. Revision log and anchor check

Cell changes from revision 1, with the addendum that drove each: SDHC C7 M to F and C12 M to F (GAP-sd C-1, C-2,
settled by the editor: `fs/fat.rs:799` -> `drivers/block.rs:1744` -> `sdhc::read_block_512`); USB C8 M to F (GAP-usb
CONTRADICT 1); USB C9 M to F on aarch64, M on x86 (GAP-block X1). Anchor corrections: s10 (`sdhc.rs:551-555`), s11
(`sdhc.rs:1818-1826`, `:2196`), t10 (`sdmmc_tegra.rs:692`), u10 (generation is a log key, `mod.rs:2760-2762`), u4
retries (`mod.rs:11421`, `:11437`), irqstorage path errnos (`irqstorage.rs:528-598`, `:801-830`). Revision 1's T5 is
rewritten as an interim and its card-detect half moved to O10.

Revision 1 NOT MEASURED items settled and removed: the trait at `tests.rs:3707` (the unafs trait, GAP-block §3); the
exhaustiveness of the three `NotReady` matches (two exhaustive, GAP-block §3); `drivers/block.rs` 250-555, 1005-1340,
2040-2500, 2940-3175, 4255-5519 (GAP-block; there are no BLOCKSMALL fixtures in 4255-5519); `write_blocks` body and
whether `handle_write_veto` consults `default_writable` (GAP-seat: yes, `:2618`); `drivers/sdhc.rs` and
`arch/aarch64/sdmmc_tegra.rs` outside revision 1's ranges, including whether CMD25 waits for programming (GAP-sd: once,
200 ms, no CMD13, `sdmmc_tegra.rs:1770`); `mod.rs` pump, `recover_bot_full`, rescue ladder, disconnect handler
(GAP-usb §3); `irqstorage.rs` 80-355 and 490-831 (GAP-usb, read whole); which of the two SDHC write comments is true
and whether `tegra_sd_write_through` exists (editor: `drivers/block.rs:1822`, `:2536`).

Anchors the editor opened in the tree and found matching the addendum's quote or description (66): GAP-block:
`drivers/block.rs:4297`, `:4338`, `:4341`, `:4389`, `:4391`, `:2379-2380`, `:2483-2484`, `:1024`, `:1026`, `:1248`,
`:1252`, `:3056`, `:3058`, `:48-49`, `:2432-2433`, `:4717-4718`, `:4739`, `:4540`, `install/mod.rs:241`,
`install/pi.rs:98`, `drivers/xhci/ptp.rs:1861`. GAP-seat: `drivers/block.rs:1528-1529`, `:1534-1540`, `:1553`,
`:2618`, `:2626`, `:2637`. GAP-sd: `drivers/sdhc.rs:1544`, `:1550`, `:1553`, `:1578`, `:1581`, `:1818`, `:2196`, `:2832`,
`:3552-3553`, `:812`, `:4235`, `:4296`, `:3467-3468`, `:4036-4037`; `arch/aarch64/sdmmc_tegra.rs:720-721`,
`:443-444`, `:1770`, `:1745`, `:1419`, `:1783-1784`, `:1836`, `:3139`, `:3157`, `:3643`, `:565-566`, `:3200`,
`:1184`, `:2951`, `:1120-1121`, `:3813`, `:499`, `:1733-1773` (CMD25 exits). GAP-usb: `mod.rs:8754`, `:8921`,
`:4217`, `:4220`, `:6311`, `:6376`, `:3185`, `:4374`, `:11623`, `:9694`, `:7684-7693`, `:13311`, `:11990`, `:12741`,
`:7852`, `:7639`, `:2760`, `:11421`, `:11437`, `:8825-8830`, `:8443`, `:12022`, `:11917-11918`;
`irqstorage.rs:358-359`, `:437`, `:448`, `:534`, `:560-563`, `:410`. None failed. Two notes: GAP-usb's quote
"Err(...NotFound) => ENOENT" for `irqstorage.rs:560-563` sits at `:561` inside that range (`:560` is the `Ok(_)` arm);
the cross-reference inside the comment GAP-block quotes at `drivers/block.rs:3056-3062` names `mod.rs:11864` for
`scsi_read_capacity10`, which is at `mod.rs:11965` (the quote is accurate; the comment's line number is stale).
