# The storage driver contract, measured against every driver (design sheet, wave 36)

Read-only study. Tree: `exec-keeper-trunk` at `99a98dab6` ("docs/evidence: the bench's plans, the two failed-save
reviews and its state note"), checked out at `/root/unaos-bench/scratch/cloud/wave36/rev-trunk`. Nothing was built,
run or changed. Every anchor below is `path:line` at that sha, relative to `unaos/crates/kernel/src/` unless it starts
with `docs/` or `unaos/`. The specification statements marked (spec) come from my knowledge of NVMe 1.4, ATA8-ACS,
the SD Physical Layer Simplified Specification, SPC-4/SBC-3 and USB MSC BOT 1.0, not from the tree.

## 0. Coverage, stated first

The brief asked for whole-file reads. The named set is about 7 MB of text (`drivers/xhci/mod.rs` 1.36 MB,
`docs/dev/OS/07_USB_STORAGE/usb_xhci.md` 0.70 MB, `docs/SECURITY.md` 0.48 MB, `fs/fat.rs` 0.42 MB, `fs/unafs.rs`
0.34 MB, `drivers/block.rs` 0.33 MB), which is more than one session can hold. What was read, and how:

| read whole | read by section (line ranges) | searched only (grep for the terms this sheet needs) |
|---|---|---|
| `docs/dev/LAWS.md`, `docs/CODEX.md`, `docs/dev/blueprint/INDEX.md`, `shape.md`, `storage.md`, `docs/dev/evidence/wave36-seat/SAFE-SAVE-PLAN.md`, `drivers/nvme.rs`, `drivers/ahci.rs`, `drivers/emmc2.rs` | `drivers/block.rs` 1-250, 556-1005, 1340-2040, 2500-2940, 3175-4255; `drivers/sdhc.rs` 1-142, 795-1034, 1500-1820, 2605-2944, 3520-3830, 4225-4340; `arch/aarch64/sdmmc_tegra.rs` 1-88, 556-595, 1120-1440, 2130-2160, 3740-3861; `drivers/xhci/mod.rs` 2700-2760, 7400-7860, 8855-8880, 8998-9030, 11915-12225; `drivers/xhci/irqstorage.rs` 1-80, 355-490; `fs/fat.rs` 60-130, 785-1115, 1262-1360, 1810-1835, 4240-4262, 4689-4699; `fs/unafs.rs` 180-420, 736-750; `fs/removable.rs` 462-560; `fs/bootdisk.rs` 2300-2345; `fs/vfs.rs` 68-92, 1215-1230; `fs/attrsys.rs` 15-60; `unaos/libs/fs/unafs/src/fs.rs` 1265-1300, 1405-1430; `storage.rs` 140-160; `adapter.rs` 80-95; `docs/dev/OS/07_USB_STORAGE/ahci.md` 1-50, 310-345; `docs/SECURITY.md` 517-560, 773-800 | `drivers/smart.rs`, `fs/volumes.rs`, `fs/rootdisk.rs`, `fs/fatperf.rs`, the rest of `fs/bootdisk.rs`, `docs/dev/OS/07_USB_STORAGE/sdhc.md`, `usb_xhci.md`, `unaos/docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md`, `xhci_concurrency.md`, the rest of `docs/SECURITY.md` |

A statement about a range outside these is NOT MEASURED and is listed in §7.

## 1. ALIGN

**CODEX handler.** Amber Bytes owns Disks: "The Block. Partitioning (GPT), Formatting, Block-level recovery"
(`docs/CODEX.md:28`). `drivers/nvme.rs:4` already carries a `CHARTER:` line naming Amber Bytes and the seam `driver`. The contract is the
driver seam of that handler. Consumers are fs-core (FAT, UnaFS, VFS) and, through the SAFE-SAVE replace verb, every
app.

**ONE shared `no_std` piece versus per driver.**

- Shared, one copy: the error-kind vocabulary, the barrier kind (`Durable` / `IssueOrderOnly`), the attach report
  type, and the four pure decoders that turn a device's own status into a kind: SCSI sense key/ASC/ASCQ, ATA error
  register, SD R1 card status, NVMe status code type/code. These are pure functions over bytes. The kernel crate has
  no `#[cfg(test)]` idiom (`drivers/emmc2.rs:933-935` says so), so placing them in a `no_std` core under
  `unaos/libs/` is what makes them host-testable. BP-shape-2 governs where it lives (open point O1).
- Shared, in the kernel: `drivers/block.rs` keeps `BlockError`, the handle dispatch and gains one barrier entry point
  and one attach-report entry point. The bounded wait and bounded hold already live there
  (`drivers/block.rs:3961-4025`) and are the shared concurrency primitive.
- Per driver: issuing the device's flush command, decoding its status into the shared kind, the claim/loan or hold
  discipline, the attach probe (cache present, read-only, sector size), and removal detection.

**BP-storage rows, one by one** (`docs/dev/blueprint/storage.md`):

| row | touched? | how |
|---|---|---|
| BP-storage-1 (mount table is the one name authority) | no | |
| BP-storage-2 (native root dirs) | no | |
| BP-storage-3 (root by content, nothing found is a witnessed refusal) | yes, kept | `fat::volume_serials` answers an empty list on any read error (`fs/fat.rs:1829-1832`), and `pin_boot_medium_once` latches a permanent `not-sdhc` verdict from it (`drivers/block.rs:3818-3822`). A Busy read becomes a guess. Work item W0.8 makes it a refusal that retries. |
| BP-storage-4 (boot FAT read-only) | kept | a barrier is not a write; it must not pass `bootfat::raw_guard` and must not be refused by it. |
| BP-storage-5 (one write-posture definition) | kept, extended | the attach report's `read_only` field must forward `handle_write_veto` (`drivers/block.rs:2613`), never a second policy. |
| BP-storage-6, -7 (UnaFS v7, one implementation) | kept | the unafs crate's `SectorDevice`/`BlockDevice` traits do not change (13 consumers, `storage.md:99`). |
| BP-storage-8 (the MOUNT lock, Busy restart, CARD poison, `hold::with`) | yes, kept | every concurrency obligation (C9) is stated against it; `note_sector_busy` (`fs/unafs.rs:736-740`) is the existing Busy latch the contract keeps. |
| BP-storage-9 (NVMe/AHCI grants, read-back, NVM Flush at the K8a barrier) | yes, kept | the barrier entry point dispatches to `flush_nvme` / `flush_ahci_port` unchanged. |
| BP-storage-10 (installer verifies by content) | no | |
| BP-storage-11 (prefs swap through `put_file_atomic`) | consumer | durability of the swap depends on C5; no change to the row. |
| BP-storage-12 | no | |
| BP-storage-13 (users store `/USERS.DAT` swap on FAT) | consumer | SAFE-SAVE S4/S6 depend on a FAT barrier; this row is why it is needed. |
| BP-storage-14 to -18 | no | |
| BP-storage-19 (SMART read-only, IDENTIFY parse in `smart.rs`) | yes, kept | decoding IDENTIFY words 82/85 bit 5 and 83 bit 13 joins the existing pure parse; no SET FEATURES (write-cache enable/disable) may be issued. |
| BP-storage-20 (removable leaves by ONE path) | yes, kept | USB removal already follows it; the SD drivers gain the same shape (C8). Eject's "safe" must rest on a barrier (W-U5). |
| BP-storage-21 (ONE errno point, `attrsys::errno_of`) | yes, extended | Busy, no-medium and write-protected become errno arms at that one point (`fs/attrsys.rs:20-33`). |
| BP-storage-22 to -28 | no | |

**BP-shape rows, one by one** (`docs/dev/blueprint/shape.md`):

| row | touched? | how |
|---|---|---|
| BP-shape-1 (ABI once, in `una-abi`) | yes | `una-abi` has `EAGAIN` (`unaos/crates/una-abi/src/lib.rs:693`) and no `EROFS` or `ENOMEDIUM` (search). New errnos and the SAFE-SAVE "unsure" code go there (O4). |
| BP-shape-2 (shared capability = one `no_std` core) | yes | the decoders and enums (O1). |
| BP-shape-3 | no | |
| BP-shape-4, -7 (subsystem names, no board names) | yes, kept | new code names subsystems (`sd`, `nvme`, `ahci`, `msc`); the existing `tegra_sd_*` names are untouched. |
| BP-shape-5, -6 | no | |
| BP-shape-8 (CHARTER line on new `fs/` files) | yes, if a file is added under `fs/` | |
| BP-shape-9 | yes | handler from CODEX, above. |
| BP-shape-10, -11 | no | |
| BP-shape-12 (Jetson: compiles, never runs) | yes | every Tegra item below is `./arroyo check` plus a jetson metal flight. |
| BP-shape-13 (hardware census from driver registries) | optional | the attach report is a registry the census may read; not required. |

**LAWS sections that govern.** §3 "Name by subsystem" and "Boot cold" (`docs/dev/LAWS.md:185-228`); §3 R59 default
read-write with a named opt-out (cited at `drivers/block.rs:3272-3280`); §5 "A check that cannot fire is an absent
one" and "An undocumented true property is load-bearing and deletable at once: write the contract down"
(`docs/dev/LAWS.md:402-410`), which is this sheet's reason; §5 "Wire beats comment" (`:379-396`), which applies to
the three no-op flush comments (`fs/unafs.rs:361-371`, `sdmmc_tegra.rs:2141-2148`,
`unaos/libs/fs/unafs/src/fs.rs:1272-1280`); §5 "Verification comes from execution" (`:375-378`), which is why every
work item names its observable; §8 "THE SECOND MEASURE" (`:808`), so each arc cut from §5 carries a MEASURE line.

## 2. THE CONTRACT

Every block driver, behind every `BlockHandle`, meets C1 to C12. Each obligation names the test that fails when it
is broken.

**C1. Attach report.** At registration the driver publishes: logical block size, block count, read-only (with the
reason, forwarded from `handle_write_veto`), volatile write cache present (`Some(true)`, `Some(false)` or unknown),
barrier kind (C5), and removable (yes/no). A device whose logical block size is not one the read/write path issues is
refused at registration, never published with a size the transfer code ignores.
Test: a `tests` fixture prints one `[block] attach handle=<h> bs=<n> blocks=<n> ro=<why|no> wcache=<0|1|?> barrier=<durable|issue-order> removable=<0|1>` line per published handle; a mutation that drops a field reds the spec.

**C2. Reads.** `buf.len()` is a non-zero whole number of blocks within the per-op cap; the range is checked before
any command is issued (`BadLba`, nothing issued); success means every requested byte came from the medium. A short
transfer is an error, including one the device itself reports as short (SCSI residue, SDHCI drain count, NVMe NLB).
Test: a forced short completion returns an error, never `Ok(len)`.

**C3. Writes.** Same shape rules as C2. `Ok` means the device accepted and completed every block. For a device with
no volatile cache, completed means on the medium (SD: DAT0 released and CMD13 reports `tran` with no error bit).
`Err` means the contents of the whole range are unknown; no partial count is returned and the caller assumes none.
The driver never rewrites a block outside the request, except a declared read-modify-write (NVMe 4Kn,
`drivers/block.rs:4194-4202`).
Test: a write rejected after programming (SD) or by status (NVMe/ATA/SCSI) returns `Err`, never `Ok`.

**C4. Error vocabulary.** Every failure maps to exactly one kind:

| kind | meaning | issued anything? | who retries |
|---|---|---|---|
| `NotReady` | no device registered, or this build has no path (the existing refusal stubs) | no | nobody |
| `Busy` | the controller is held by another context and this call did not wait (masked) or exhausted its bounded wait (unmasked) | no | exactly one layer: see below |
| `BadLba` | the range is outside the device or not expressible in the command | no | nobody (caller bug or corrupt metadata) |
| `NoMedium` | the device or medium left (USB disconnect, slot empty, card removed, SCSI NOT READY ASC 0x3A) | maybe | nobody; the volume departs (BP-storage-20) |
| `WriteProtected` | the device refused a write because it is protected (SD switch or CSD, SCSI DATA PROTECT, NVMe namespace write-protected) | maybe | nobody |
| `Denied` | the kernel's own grant refused it (existing, `drivers/block.rs:51-53`) | no | nobody |
| `Io` | the command was issued and failed, after the driver's own bounded recovery | yes | nobody above the driver |

Retry ownership: transport and sense-level recovery belongs to the driver (one bounded recovery, then `Io`). `Busy`
is waited for by ONE layer per call chain: the block layer's bounded claim for an unmasked caller, or the
filesystem's retry outside its masked span for a masked caller; never both in one chain. No layer above the driver
retries `Io`. `Busy` is never returned after a command was issued.
Test: a fixture holds each controller's lock and issues a read from a second context; the answer is `Busy` within
the bound and reaches ring 3 as `-EAGAIN`, never `-EIO` and never `-ENOENT`.

**C5. Barrier.** `barrier(handle)` returns `Durable` only when every write that returned `Ok` before the call is on
non-volatile media at return, by one of:

- NVMe: Flush (opcode 0x00, NSID) completed with status 0 (spec); a controller with VWC = 0 may answer `Durable`
  without issuing it, since Flush is a no-op there (spec).
- ATA: FLUSH CACHE EXT (0xEA) completed with no error (spec); `Durable` without a command when IDENTIFY word 85 bit
  5 (write cache enabled) is clear.
- SCSI over USB BOT/UAS: SYNCHRONIZE CACHE(10) (0x35) Passed (spec); `Durable` without a command when the caching
  mode page (0x08) reports WCE = 0.
- SD (SDSC/SDHC/SDXC): every write already waited out programming busy and read CMD13 `tran`, and the SD cache
  function (SD 6.0+, off until the host enables it; spec) was never enabled: `Durable`, no command.
- eMMC (none in the tree today): CMD6 SWITCH writing EXT_CSD[32] FLUSH_CACHE = 1 when EXT_CSD[33] CACHE_CTRL = 1, then
  the busy wait (spec).

Otherwise it returns `IssueOrderOnly` (the device may hold completed writes in a volatile cache and this driver has
no command that drains it). A flush command that fails returns `Err(Io)`. A barrier never returns a bare success
that means neither.
Test: per handle, the barrier answer and the command it issued are printed; a USB device reports `issue-order`
until SYNCHRONIZE CACHE exists, and the UnaFS commit on that handle is reported as not durable.

**C6. Write ordering.** Commands are issued in call order, one outstanding per device, each completed before the
call returns. The driver never reorders, merges or defers writes across calls. Completion order is not durability
order on a caching device; only C5 orders the medium.
Test: by construction (one command slot); a census line counts outstanding commands and must read 1.

**C7. Timeouts.** Every wait is bounded by a named constant. On a timeout the driver leaves the device in a stated
state before returning: lines reset and the card's data state closed (SD: CMD12 when a multi-block command was open,
then CMD/DAT software reset), the rings resynchronised (USB), or the controller/port marked so every later command
is refused at once (NVMe/AHCI). A DMA that completes after the timeout lands only in driver-owned memory.
Test: a forced-timeout leg (the `tests dongleboot` shape) shows the bound, the state word, and the next command's
behaviour.

**C8. Hot removal.** A removable device's departure fails the in-flight command with `NoMedium` (or `Io` when the
driver cannot tell), retracts its geometry through one path with a generation bump, and every later command answers
`NotReady` or `NoMedium`. Stale buffer contents are never returned as data. A non-removable device states "not
removable" in C1 and treats a vanished controller as a C7 timeout.
Test: `tests unplug` shape per removable driver.

**C9. Concurrency.** One lock per controller (or slot), taken through a bounded hold (`drivers/block.rs:3995-4025`)
or a claim/loan (`drivers/emmc2.rs:241-344`), preempt-off for the hold, never an unbounded spin. A contender gets
`Busy`. A masked or preempt-off caller never waits on a preemptible holder. Every command the driver issues,
flush included, goes through the same hold.
Test: hold the lock from one task, issue from another; `Busy` within the bound; `tests lockreg` sees the hold.

**C10. Completion.** Polled or interrupt-woken. When an interrupt exists it is a hint; the device's own completion
status (phase bit, PxCI, transfer event plus CSW, SDHCI interrupt status) is the authority. No ISR takes the
controller lock.
Test: by inspection and the existing `irqs=`/`wakes=` census.

**C11. DMA and buffer ownership.** The device reads and writes only driver-owned buffers that are never freed while
the controller can reach them; the caller's buffer is copied. On aarch64 every DMA buffer gets cache maintenance
before the device reads it and after it writes it.
Test: by inspection; the existing poison witnesses (`drivers/xhci/mod.rs:11968-11985`).

**C12. Witness.** The first failure of each kind on each device prints one line naming the device status that
convicted it (completion code, sense, task-file error, R1, SCT/SC); further failures are counted.
Test: the line is present after a forced failure and absent on a healthy boot.

## 3. THE MEASURED TABLE

M = MEETS, F = FAILS, A = ABSENT, NM = NOT MEASURED. Each cell is followed by its anchor in the notes under the table.

| obligation | NVMe | AHCI | SDHC (x86) | emmc2 (Pi 4) | Tegra SD | USB mass storage |
|---|---|---|---|---|---|---|
| C1 attach report | F (n1) | F (a1) | F (s1) | F (e1) | F (t1) | F (u1) |
| C2 reads, partial | M (n2) | M (a2) | M (s2) | M (e2) | M (t2) | F (u2) |
| C3 writes | M (n3) | M (a3) | M (s3) | M (e3) | F (t3) | M (u3) |
| C4 error vocabulary | F (n4) | F (a4) | F (s4) | F (e4) | F (t4) | F (u4) |
| C5 barrier | M (n5) | M (a5) | M (s5) | M (e5) | M (t5) | F (u5) |
| C6 ordering | M (n6) | M (a6) | M (s6) | M (e6) | M (t6) | M (u6) |
| C7 timeout state | M (n7) | M (a7) | M (s7) | F (e7) | F (t7) | M (u7) |
| C8 hot removal | A (n8) | A (a8) | A (s8) | A (e8) | A (t8) | M (u8) |
| C9 concurrency | M (n9) | F (a9) | F (s9) | M (e9) | F (t9) | M (u9) |
| C10 completion | M (n10) | M (a10) | M (s10) | M (e10) | M (t10) | M (u10) |
| C11 DMA ownership | M (n11) | M (a11) | M (s11) | M (e11) | M (t11) | M (u11) |
| C12 witness | M (n12) | M (a12) | M (s12) | F (e12) | M (t12) | M (u12) |

### NVMe (`drivers/nvme.rs`, block layer tail of `drivers/block.rs`)

- n1: published with block size and count (`nvme.rs:601-613`, `block.rs:3879-3889`). IDENTIFY Controller is read
  for model and MDTS only (`nvme.rs:531-534`); the VWC byte (offset 525, spec) is not read, so cache presence is
  absent. Read-only is not part of the record (the grant decides, `block.rs:2637`). No barrier kind.
- n2: whole-block and range checks before submission (`nvme.rs:340-348`); status checked per command
  (`nvme.rs:259-264`).
- n3: a write is admitted only inside the root grant, then read back as one run and compared (`block.rs:4061-4089`).
- n4: every failure is `Err(())`: CTRL busy refusal (`nvme.rs:284-290`), timeout (`:240-247`), status (`:261-264`),
  cid mismatch (`:265-268`), range (`:345-348`). The block layer maps them all to `Io` (`block.rs:3904`, `:4079`,
  `:4081`, `:4108`). Busy is lost; an LBA-out-of-range status is not `BadLba`.
- n5: Flush is issued: opcode 0x00, NSID 1, through the same hold (`nvme.rs:720-727`); reachable as
  `block::flush_nvme` (`block.rs:4107-4109`); called by UnaFS's pre- and post-flip barrier
  (`fs/unafs.rs:373`, `unaos/libs/fs/unafs/src/fs.rs:1281`, `:1421`). FAT never calls it. It is issued whether or
  not VWC is set, which is correct (spec), only slower.
- n6: one command outstanding, completion polled before return (`nvme.rs:41-48`, `:228-249`).
- n7: `T_CMD_MS` = 1000 (`nvme.rs:109`); a miss marks the controller DEAD and every later command is refused at once
  (`:206-211`, `:240-247`). No reset; the state is stated.
- n8: no removal handling; a vanished controller is a C7 timeout. Not removable, but C1 does not say so.
- n9: `CTRL` held only through `block::hold::with`, preempt-off, bounded `T_HOLD_MS` = 1500 (`nvme.rs:273-299`,
  `:111`); flush uses the same hold (`:721`).
- n10: phase bit is the authority, MSI-X/MSI only a hint (`nvme.rs:232-238`, `:827-831`).
- n11: one driver-owned 32 KiB bounce, copied in and out, never freed (`nvme.rs:151-156`, `:354-360`).
- n12: timeout and status lines (`nvme.rs:243`, `:262`).

### AHCI (`drivers/ahci.rs`)

- a1: published with sector count only, block size fixed at 512 (`ahci.rs:809`, `block.rs:2753-2782`). IDENTIFY
  decode reads words 10-19, 27-46, 60-61, 83 bit 10, 100-103 (`ahci.rs:619-634`); `smart.rs:142-151` reads words
  82/85 bit 0 (SMART). Words 82 bit 5 / 85 bit 5 (write cache supported/enabled), 83 bit 13 (FLUSH CACHE EXT
  supported) and 106/117 (logical sector size) are not decoded (spec offsets). A 4Kn SATA disk would be published
  as 512.
- a2: single-sector READ DMA EXT, range checked, LBA48 required (`ahci.rs:669-690`); counted reads loop it
  (`block.rs:2813-2821`).
- a3: writes only through a grant, every sector read back and compared (`block.rs:3726-3758`). The read-back can be
  served from the drive's cache; it checks the protocol, not the medium.
- a4: every failure is `Err(())` (`ahci.rs:462-470`, `:538-558`, `:1137-1143`); the block layer maps to `Io`
  (`block.rs:2795`, `:3257`, `:3720`). The task-file error register is decoded only for the print
  (`ahci.rs:552-556`, `:1002-1012`): IDNF (out of range) and the busy refusal both become `Io`.
- a5: FLUSH CACHE EXT 0xEA, non-data, bound `T_FLUSH_MS` = 10 s (`ahci.rs:995-999`, `:1017-1027`, `:529`);
  reachable as `block::flush_ahci_port` (`block.rs:3718-3721`); called by UnaFS's barrier (`fs/unafs.rs:373`), by
  a dropped grant (`block.rs:3662-3674`) and by the installer (`install/ahciroot.rs:130`, `:224`). Compiled only
  under `ahciroot`. FAT never calls it.
- a6: one command slot; a busy PxCI bit 0 refuses (`ahci.rs:464-470`).
- a7: a miss marks the port and stops it (`ahci.rs:538-551`); a task-file error stops, clears and restarts the port
  (`:557`).
- a8: no PxIS port-change handling; interrupts stay off (`ahci.rs:32-35`, `:761`). Not removable, not said in C1.
- a9: reads, writes and SMART go through `dongle::with_port` (bounded, preempt-off, render task refused)
  (`ahci.rs:1124-1159`), but `flush_at` takes `PORTS.lock()` directly: unbounded spin, not preempt-off, held across
  a command bounded at 10 s (`ahci.rs:1021-1026`). A reader that meets a flush in progress spins to its 1500 ms bound
  and gets `Err(())`, which the block layer reports as `Io`.
- a10: polled `PxCI`/`PxIS` (`ahci.rs:532-534`).
- a11: per-port driver-owned 512 B buffer, never freed (`ahci.rs:241-247`, `:747`). `PRDBC` is written 0 and never
  read back (`ahci.rs:513`); completion is status-based.
- a12: timeout, task-file error and refusal lines (`ahci.rs:544-556`, `:1135-1140`).

### SDHC generic (`drivers/sdhc.rs`, x86, handle `Sdhc`)

- s1: published with count and addressing mode (`block.rs:1708-1730`). Read-only posture is answered once at mount
  by `sdhc_rw_gate` (`block.rs:3479-3537`). Cache presence and barrier kind are not reported.
- s2: range checks (`sdhc.rs:1513-1525`, `:1708-1713`); full FIFO drain; a short counted read is `Io`
  (`block.rs:1761-1766`).
- s3: CMD24/CMD25, then the programming-busy wait and CMD13 with an error-mask check AND a `tran` +
  READY_FOR_DATA check (`sdhc.rs:2869-2917`, `:3742-3791`). This is the strongest write verdict in the tree.
- s4: the write-protect switch and CSD refusals return `Io` (`sdhc.rs:2756-2772`, `:3625-3641`); an R1
  WP_VIOLATION returns `Io` (`:2799-2803`); OUT_OF_RANGE returns `Io`. There is no `Busy` (see s9) and no
  `NoMedium`.
- s5: no barrier operation; writes are synchronous to the medium (s3) and the SD cache function is never enabled (no
  CMD48/CMD49 in the file, search), so `SdSectorDevice::flush` answering `Ok` on this handle (`fs/unafs.rs:374`) is
  truthful. FAT never asks.
- s6: one transfer under `CARD`.
- s7: every command error resets the CMD and DAT circuits (`sdhc.rs:799-836`); every failed data phase runs
  `abort_data_transfer` (CMD12 + reset + status clear) (`:1661-1665`, used at `:2793-2882`, `:3659-3753`); a dead
  holder's take is recovered (`:4234-4246`).
- s8: card-detect is read only at bring-up (`sdhc.rs:679-699`); `INT_CARD_REMOVE` is declared (`:222`) and never
  handled; the handle is never retracted.
- s9: `card_lock` is `CARD.lock()`, a blocking take (`sdhc.rs:4234-4235`) inside a preempt-off span
  (`:1510`, `:2746`, `:3596`). The holder cannot be preempted, so the spin is bounded by one transfer's deadlines,
  but no contender is ever told `Busy`.
- s10: polled; Signal Enable is written 0 (`sdhc.rs:4290-4294`).
- s11: writes are PIO; ADMA2 reads land in a driver-owned bounce (`sdhc.rs:72-74`, `:2685-2699`).
- s12: every failure path prints the raw interrupt status (`sdhc.rs:2789-2915`).

### emmc2 (`drivers/emmc2.rs`, Pi 4, the `Global` handle once `register_sd` runs)

- e1: published with count, block size 512 (`emmc2.rs:631-641`, `block.rs:987-998`). The posture line is
  compile-time only (`block.rs:990-997`). No cache or barrier field.
- e2: range check (`emmc2.rs:731-733`), checked argument (`:740`, `:903-929`), full drain; counted reads loop
  (`block.rs:1492-1499`).
- e3: CMD24, R1 check, data, programming-busy wait under 500 ms, CMD13 R1 error check (`emmc2.rs:798-865`). CMD13's
  CURRENT_STATE is not checked; the DAT0 release before it already means programming finished (spec), so the
  verdict holds, one check weaker than SDHC's.
- e4: `Busy` is distinct and correct (`emmc2.rs:309-344`). Every card failure is `Io`: WP_VIOLATION and
  OUT_OF_RANGE in R1 (`:430`, `:824`, `:863`). No `NoMedium`, no `WriteProtected`.
- e5: no barrier operation; synchronous writes (e3); `SdSectorDevice::flush` cites this driver as the reason its
  no-op is safe (`fs/unafs.rs:361-371`). No CMD48/CMD49 in the file (search).
- e6: one transfer per loan.
- e7: waits are bounded, but a failed data phase returns with no CMD/DAT reset and no card-side close
  (`emmc2.rs:758-760`, `:773-780`, `:827-829`, `:843-850`, `:857-860`); the next command meets whatever state the
  card was left in. `sdhc.rs:2736-2741` records this exact delta.
- e8: no card-detect read anywhere in the file (search).
- e9: private `CARD` mutex held only for O(1) masked take/put; the card is loaned by value; masked contenders spin
  on the claim with a CNTPCT bound, unmasked ones `hlt`-wait, both end in `Busy` (`emmc2.rs:129-344`).
- e10: polled, `IRPT_EN` = 0 (`emmc2.rs:517-519`).
- e11: PIO into kernel buffers, no DMA (`emmc2.rs:722-724`).
- e12: R1 errors and the programming-busy timeout print (`emmc2.rs:430`, `:858`); the READ_RDY, WRITE_RDY and
  DATA_DONE timeouts and controller error bits return `Io` with no line (`:758-760`, `:773-780`, `:827-829`,
  `:843-850`).

### Tegra SD/MMC (`arch/aarch64/sdmmc_tegra.rs`, handle `SdMmc`, the `sdwrite` block path)

- t1: published with count and addressing (`sdmmc_tegra.rs:1266-1277`, `block.rs:1912-1934`); posture is
  compile-time (`block.rs:2524-2526`). No cache or barrier field.
- t2: range check (`sdmmc_tegra.rs:1224`), checked argument (`:1157-1165`), full drain; counted reads loop
  (`:1249-1252`); short counted read is `Io` (`block.rs:1962-1964`).
- t3: CMD24, R1 check, data, DAT0 release under `DATA_TIMEOUT_MS` = 200 ms (`sdmmc_tegra.rs:3752-3811`, `:499`).
  No CMD13 afterwards, so a programming-phase failure (CARD_ECC_FAILED, ERROR, WP_ERASE_SKIP; reported only by a
  later SEND_STATUS, `sdhc.rs:2869-2872`) returns `Ok`. 200 ms is below the SD write-busy limit (250 ms, 500 ms for
  SDXC; spec), so a slow legal write is reported as a failure.
- t4: every failure is `false`, then `Io` (`sdmmc_tegra.rs:1228-1230`, `:3829-3831`); R1 WP_VIOLATION is `Io`
  (`:3778-3782`). No `Busy`, no `NoMedium`, no `WriteProtected`.
- t5: no barrier operation; the write path waits for DAT0, so completed writes are on the medium; the unafs device's
  no-op flush says so (`sdmmc_tegra.rs:2141-2151`). Errors from programming are not caught (t3).
- t6: one transfer under `SD_BLK`.
- t7: `send_command` returns the interrupt word on error with no CMD/DAT reset (`sdmmc_tegra.rs:564-581`); the write
  and read primitives return with no reset and no CMD12 (`:1169-1203`, `:3768-3809`). The SRST_CMD/SRST_DAT bits are
  defined (`:462-463`) and not used on these paths.
- t8: card-inserted is read at identify only (`sdmmc_tegra.rs:709`).
- t9: `SD_BLK` is a plain `Mutex` held across the whole transfer (`sdmmc_tegra.rs:1142-1146`, `:1222`, `:3822`), not
  masked, not preempt-off, no bound, no `Busy`. A preempted holder and a masked contender on the same core is the
  WEDGE-10 F2 shape emmc2 already closed (`emmc2.rs:129-169`). `tegra_sd_card_blocks` takes the same lock
  (`:1210-1212`).
- t10: polled, `IRPT_EN` = 0 (`sdmmc_tegra.rs:383`).
- t11: PIO.
- t12: every failure prints a `SDBLK:` line (`sdmmc_tegra.rs:1176-1201`, `:3775-3807`).

### USB mass storage (`drivers/xhci/mod.rs` BOT, `drivers/block.rs` USB entry points, `drivers/xhci/irqstorage.rs`)

- u1: published with READ CAPACITY(10)'s block size and count and the LUN (`mod.rs:11965-12008`,
  `block.rs:773-814`). MODE SENSE is never issued (the CDBs issued are 0x00, 0x03, 0x12, 0x25, 0x28, 0x2A:
  `mod.rs:11921-12042`), so the write-protect bit and the caching page are absent. READ CAPACITY admits 512..4096
  (`:11997`), but READ(10)/WRITE(10) size the data stage as `blocks * 512` (`:12022`, `:12037`) while the block
  layer sizes the copy from `block_size` (`block.rs:1467-1481`): a 4096-byte-sector stick is published with a
  geometry the transfer code does not honour.
- u2: range checks (`block.rs:695-697`, `:1467-1481`). The block layer checks only `res.status == Passed`
  (`block.rs:701`, `:1372`, `:1507`, `:1577`); the residue is ignored. The driver refuses a residue that disagrees
  with the transfer event (`mod.rs:9001-9024`) and any short OUT stage (`:8871-8876`), and admits a short IN whose
  residue agrees (`:8862-8870`). A Passed short READ(10) with an honest residue therefore returns `Ok(len)` with a
  stale buffer tail.
- u3: WRITE(10) Passed is `Ok` (`block.rs:744-750`, `:1423-1431`, `:1607-1613`).
- u4: `Busy` is distinct at the claim (`block.rs:68-90`). A CHECK CONDITION's sense is fetched and printed
  (`mod.rs:7835-7855`) and then returned as `Ok(failed)` (`:7852-7858`); the block layer turns any non-Passed CSW
  into `Io` (`block.rs:701-705`). NOT READY / MEDIUM NOT PRESENT (02/3A) and DATA PROTECT (key 7) are lost there.
  The bring-up census does decode 02/3A into `NO-MEDIUM` (`docs/dev/OS/07_USB_STORAGE/usb_xhci.md:1294-1296`); the
  runtime path does not. Retries: the driver recovers and retries a transport fault once (`mod.rs:7718-7757`) and
  retries UNIT ATTENTION / NOT READY once (`:7852-7858`); FAT does not retry `Io` (`fs/fat.rs:803-810`). For
  `Busy`, an unmasked caller waits up to `hw_wait_budget()` in the claim (`block.rs:77-89`) and then FAT's RMW wrapper
  waits again up to the same budget (`fs/fat.rs:1313-1333`): two layers wait in one chain.
- u5: no SYNCHRONIZE CACHE anywhere in the driver (no 0x35 CDB; search of the kernel for `SYNCHRONIZE`). No barrier
  entry point exists for `Global` (x86 xHCI) or `Usb`. UnaFS's barrier on these handles is `Ok(())`
  (`fs/unafs.rs:372-375`): a silent success on a device class that commonly has a volatile cache. Eject calls the
  state "safe" after re-reading FAT[1]'s clean bit (`fs/removable.rs:504-527`), a read the device can serve from its
  cache. FAT has no flush call at all (`fs/fat.rs`, search). No UAS driver exists (search).
- u6: one BOT transaction per loan; three awaited stages (`mod.rs:2227-2251`).
- u7: bounded budgets (`mod.rs:1184-1185`); every error exit resynchronises both bulk rings and the event ring
  through one chokepoint (`mod.rs:7413-7526`); a surrendered slot refuses every later transfer (`:7608-7610`).
- u8: disconnect retracts geometry by slot with a generation guard and bump (`block.rs:907-969`); in-flight
  commands fail (timeout or `NoDevice`, then `Io`); later calls answer `NotReady`; the VFS answers `-ENODEV`
  (BP-storage-20). The in-flight kind is `Io`, not `NoMedium` (counted under u4).
- u9: the block layer's loan is held preempt-off with the holder's CPU published; a masked contender spins at most
  `LOAN_MASKED_WAIT_MS` = 10 on a running holder on another CPU, else `Busy` (`block.rs:56-90`, `:4234-4297`). One
  loan serialises every USB disk and the other xHCI class drivers.
- u10: transfer events matched by TRB address and stage generation (`mod.rs:2744-2760`); the pump polls and `hlt`s.
- u11: per-slot 32 KiB staging buffer, 64 KiB aligned, driver-owned (`mod.rs:7246-7256`, `:2298-2303`); sense
  save/restore keeps a pending write payload intact (`:7799-7820`); `dma_coherency` maintenance on aarch64.
- u12: `io_cause_witness`, once per direction per boot (`block.rs:92-122`), plus the BOT lines.
- irqstorage (x86 `irqstorage` knob): every block or FAT failure, and a path that does not resolve, is `EIO`
  (`irqstorage.rs:398-412`, `:435-438`, `:444-476`). `resolve_path` turns the resolver's `Busy` into `None` with
  `.ok()` (`:437`), so a busy lookup reads as an absent file there too.

### FAILS and ABSENT counts

| driver | FAILS | ABSENT |
|---|---|---|
| NVMe | 2 (C1, C4) | 1 (C8) |
| AHCI | 3 (C1, C4, C9) | 1 (C8) |
| SDHC generic | 3 (C1, C4, C9) | 1 (C8) |
| emmc2 | 4 (C1, C4, C7, C12) | 1 (C8) |
| Tegra SD | 5 (C1, C3, C4, C7, C9) | 1 (C8) |
| USB mass storage | 4 (C1, C2, C4, C5; the double Busy wait is inside C4) | 0 |

### Flush, per driver, in one table

| driver | device flush command issued? | reachable from the block layer? | does any filesystem call it? |
|---|---|---|---|
| NVMe | yes, Flush 0x00 (`nvme.rs:720-727`) | yes, `flush_nvme` (`block.rs:4107`) | UnaFS pre- and post-flip (`fs/unafs.rs:373`); FAT no |
| AHCI | yes, FLUSH CACHE EXT 0xEA, `ahciroot` only (`ahci.rs:1017-1027`) | yes, `flush_ahci_port` (`block.rs:3718`) | UnaFS (`fs/unafs.rs:373`); FAT no |
| SDHC | not needed: per-write busy + CMD13 `tran` (`sdhc.rs:2869-2917`) | no entry point | UnaFS gets `Ok` (truthful); FAT no |
| emmc2 | not needed: per-write busy + CMD13 (`emmc2.rs:852-864`) | no entry point | UnaFS gets `Ok` (truthful); FAT no |
| Tegra SD | DAT0 release only, no CMD13 (`sdmmc_tegra.rs:3803-3810`) | no entry point | UnaFS gets `Ok` (completed writes landed; programming errors unseen); FAT no |
| USB | no SYNCHRONIZE CACHE(10) | no entry point | UnaFS gets `Ok` (silent success); FAT no; Eject reports "safe" without one |

This matches the bench seat's finding: no FAT source on any lane can answer "durable", because FAT never asks and
the block layer has no barrier for the FAT sources.

### One failing read, from controller status to `fs/`, and where the kind is lost

USB read of a card that was pulled from a multi-slot reader (the device stays on the bus):

1. The device answers READ(10) with CSW status 1 (Failed). `bot_transfer_once` decodes it (`mod.rs:9028-9030`).
2. `bot_transfer_body` routes Failed to `bot_check_condition` (`mod.rs:7680-7683`). REQUEST SENSE returns key 0x2,
   ASC 0x3A. It is printed: `:: BOT: sense key=0x2 asc=0x3a ascq=0x0 ::` (`:7850`). NOT READY earns one retry
   (`:7852-7858`); the retry fails the same way; the handler returns `Ok(BotResult { status: Failed, .. })`.
3. `read_block_usb_ix` sees `status != Passed`, prints the first-of-boot `io-cause` line, returns `BlockError::Io`
   (`block.rs:700-705`). **The kind (no medium) is lost here.** The sense never leaves `check_condition_inner`.
4. `fat::read_sector` maps `Io` to `FatError::Io` (`fs/fat.rs:803-810`); `fat_err` maps it to
   `VfsError::Backend("block I/O error")` (`fs/vfs.rs:1222-1228`, `fs/fat.rs:4693`); `errno_of` returns `-EIO`
   (`fs/attrsys.rs:31`).

The same trace for a busy controller on a counted read (the bench seat's data-loss class):

1. `claim_xhci_for_io` returns `BlockError::Busy` (`block.rs:68-90`); `read_blocks` passes it up (`:1504`).
2. `fat::read_sectors` matches `Ok(n) if n == take` and sends every other result, `Busy` included, to
   `FatError::Io` (`fs/fat.rs:907-910`). **Busy is lost here on every multi-sector read.** The single-sector
   `read_sector` keeps it (`:808`); `write_sectors` loses it the same way (`:958`).
3. Where it survives as `FatError::Busy`, `fat_err` has no arm for it and `fat_reason` answers `"mount failed"`
   (`fs/vfs.rs:1222-1228`, `fs/fat.rs:4689-4699`), so the VFS sees `Backend("mount failed")` and ring 3 sees `-EIO`.
   `VfsError` has no Busy variant (`fs/vfs.rs:68-92`). **Busy is lost a second time at the VFS seam.** Only the EL0
   locate path keeps it (`fs/vfs.rs:3310-3420`).
4. The UnaFS side keeps it: `note_sector_busy` latches it before the crate's opaque `SectorError::Io`
   (`fs/unafs.rs:286-291`, `:736-740`) and `with_unafs` restarts or answers `MountError::Busy` (`:391-400`).

Two more places turn a transient read failure into an absence: `volume_serials` returns an empty list on any read
error at LBA 0 (`fs/fat.rs:1829-1832`) and `pin_boot_medium_once` then latches "the boot volume is not on the card"
for the boot (`drivers/block.rs:3818-3822`); `removable.rs` reads an unreadable clean bit as "arrived clean"
(`fs/removable.rs:259`, `:466-470`).

## 4. The block-layer seam as it is, and the smallest additive change

### As it is

- Error: `pub enum BlockError { NotReady, Io, BadLba, Busy, Denied }` (`drivers/block.rs:37-54`).
- Geometry: `pub struct BlockDeviceInfo { slot_id: u8, block_size: u32, num_blocks: u64, vendor: [u8; 8], product: [u8; 16] }` (`:124-132`).
- A trait `BlockDevice { block_size, num_blocks, read_block, write_block }` is declared (`:134-140`); the only
  `impl BlockDevice for` found by search is `tests.rs:3707`, and which trait it names was not read. The real seam is
  not a trait.
- Handles: `pub enum BlockHandle { Global, Usb, Sdhc (x86 sdhcblk), SdMmc (tegra+sdmmc), Ahci { port } (x86 ahci), Nvme (x86 nvme) }` (`:562-590`).
- Free functions, one family per handle, all `fn(lba: u64, buf: &mut [u8]) -> Result<usize, BlockError>` for reads
  and `fn(lba: u64, buf: &[u8]) -> Result<(), BlockError>` for writes:
  `read_block` / `write_block` / `read_blocks` / `write_blocks` (`:1350`, `:1387`, `:1486`, `:1522`);
  `read_block_usb(_ix)` / `write_block_usb(_ix)` / `read_blocks_usb(_ix)` / `write_blocks_usb(_ix)` (`:679-751`,
  `:1562-1614`); `read_block_sdhc` / `read_blocks_sdhc` / `write_block_sdhc` / `write_blocks_sdhc` (`:1738-1827`);
  `read_block_tegra_sd` / `read_blocks_tegra_sd` / `write_block_tegra_sd` / `write_blocks_tegra_sd` (`:1942-2000`);
  `read_block_ahci_port` / `read_blocks_ahci_port` / `write_block_ahci_port` / `write_blocks_ahci_port`
  (`:2903-2925`); `read_block_nvme` / `read_blocks_nvme` / `write_block_nvme` / `write_blocks_nvme` and the 512 B
  view `read_sectors_nvme` / `write_sectors_nvme` (`:3900`, `:4036-4089`, `:4156-4226`).
- Flush exists for two handles only, as free functions: `flush_ahci_port(port) -> Result<(), BlockError>`
  (`:3718`) and `flush_nvme() -> Result<(), BlockError>` (`:4107`).
- Posture: `handle_write_veto(handle) -> Option<&'static str>` (`:2613`), BP-storage-5's one definition.
- Shared bounds: `span_blocks` (`:1467-1481`), `MAX_BLOCKS_PER_OP` (`:19`).
- The dispatch is written twice by consumers: `fs/unafs.rs` `handle_read` / `handle_write` (`:180-204`) and
  `fs/fat.rs` `read_sector` / `write_sector` / `read_sectors` / `write_sectors` (`:791-962`). Neither has a flush arm.
- UnaFS's only barrier call into the kernel is `SdSectorDevice::flush` (`fs/unafs.rs:372-375`), which dispatches to
  the two flush functions and answers `Ok(())` for every other handle.

### The smallest additive change

1. `BlockError` gains `NoMedium` and `WriteProtected`. Additive only after a census of exhaustive matches:
   `BlockError::NotReady =>` arms exist in `install/pi.rs`, `install/mod.rs` and `drivers/xhci/ptp.rs` (search),
   and the comment at `drivers/block.rs:1989-1991` records that adding a variant reshapes matches. The census is the
   first step of W0.2.
2. In `drivers/block.rs`, beside the two flush functions:
   `pub enum Barrier { Durable, IssueOrderOnly }` and
   `pub fn barrier(handle: BlockHandle) -> Result<Barrier, BlockError>`, dispatching to `flush_nvme`,
   `flush_ahci_port`, a new USB SYNCHRONIZE CACHE, and the SD answers. The two existing flush functions stay as they
   are; `barrier` calls them.
3. `pub struct AttachReport { block_size: u32, num_blocks: u64, read_only: Option<&'static str>, write_cache: Option<bool>, barrier: Barrier, removable: bool }`
   and `pub fn attach_report(handle: BlockHandle) -> Option<AttachReport>`. `BlockDeviceInfo` is not changed; the
   report is a second record each driver fills at registration, and `read_only` forwards `handle_write_veto`.
4. `SdSectorDevice::flush` calls `block::barrier(self.handle)` and records the answer in a per-mount
   "last barrier" word that the kernel's replace verb (SAFE-SAVE S3/S5) reads to choose Replaced or Unsure. It keeps
   returning `Ok(())` on `IssueOrderOnly` so the unafs crate is untouched.
5. FAT gains `fn barrier(source: BlockSource) -> Result<Barrier, FatError>` mapping the source to its handle; the
   chain swap (SAFE-SAVE S4) calls it after the data writes and after the directory-entry write.
6. The VFS keeps its shape: `fat_err` maps `FatError::Busy` to `VfsError::Backend("busy")`, and `errno_of` maps
   `Backend("busy")` to `-EAGAIN`, the same by-name pattern `"nospace"` already uses (`fs/attrsys.rs:30`). No new
   `VfsError` variant.

### What must not change

`BlockDeviceInfo`'s fields; the `BlockHandle` variants and their cfgs; every existing read/write function signature
and its refusal-not-truncation rule; `MAX_BLOCKS_PER_OP`; `handle_write_veto` as the one posture definition
(BP-storage-5); the NVMe and AHCI grants and their read-back (BP-storage-9); `flush_ahci_port` and `flush_nvme`
signatures (the installer and `GrantHold::drop` call them); the unafs crate's `SectorDevice` and `BlockDevice` trait
signatures (BP-storage-7, 13 consumers); `FatError::Busy`'s meaning and `with_fat_lock_src`'s retry-outside-the-mask
rule; `block::hold::with` and the CARD poison take (BP-storage-8); the USB retraction path (BP-storage-20);
`errno_of` as the one errno point (BP-storage-21).

## 5. The work list

Each item is one commit that builds (`./arroyo check`, both arches, which includes the tegra leg). Order inside a
driver is the order to cut. HOST-TESTABLE = `cargo test` on the host; QEMU = the named machine; METAL = the named
lane. Each names its observable.

### W0. Shared, first

| # | change | test kind | observable |
|---|---|---|---|
| W0.1 | `no_std` core with the kind enum, `Barrier`, and the four pure decoders (SCSI sense, ATA error register, SD R1, NVMe SCT/SC), table-driven tests including the negative controls (an unknown code maps to `Io`) | HOST-TESTABLE | `cargo test -p <core>`: one test per decoder row; a mutated row reds |
| W0.2 | census of exhaustive matches on `BlockError`; add `NoMedium`, `WriteProtected`; every match updated; no producer yet | CHECK only | `./arroyo check` both arches green; zero behaviour change (`knoboff` cannot certify an unconditional change, LAWS §5; the replay of each board's own legs is the proof) |
| W0.3 | `block::Barrier`, `block::barrier`, `AttachReport`, `attach_report`; initial answers: NVMe and AHCI flush then `Durable`; SD handles `Durable`; `Global` (x86 xHCI) and `Usb` `IssueOrderOnly` | QEMU q35 (`UNAOS_NVME=1`, `UNAOS_AHCI=1`, usb-storage) | `tests blockbarrier`: `[block] barrier handle=<h> kind=<durable|issue-order> issued=<0x00|0xea|none>` and the `[block] attach` line of C1, one per handle |
| W0.4 | `fs/fat.rs` `read_sectors` / `write_sectors` keep `Busy` (`:907-910`, `:958`) | QEMU q35 usb-storage, and raspi4b (emmc2 claim) | a fixture holds the controller loan (xHCI) or card claim (emmc2) and issues a counted FAT read from a masked span: `FatError::Busy`, never `Io` |
| W0.5 | `fat_err` maps `Busy` to `Backend("busy")`; `fat_reason` gains a Busy arm; `errno_of` maps `"busy"` to `-EAGAIN` | QEMU q35 | the same fixture through `SYS_PATH_*` returns `-EAGAIN`; a control on an absent path still returns `-ENOENT` |
| W0.6 | `SdSectorDevice::flush` calls `block::barrier` and records the kind per mount; `unafs` exposes it to the replace verb | QEMU q35 (NVMe lane: durable; usb-storage lane: issue-order) | `[unafs] commit barrier=<durable|issue-order> handle=<h>` once per mount |
| W0.7 | `fat::barrier(source)` for SAFE-SAVE S4 | QEMU q35 | the chain-swap fixture's line carries `barrier=` |
| W0.8 | `volume_serials` returns `Result`; `pin_boot_medium_once` does not latch on a read error, retries next pass | QEMU q35 with the sdhci card (`drivers/block.rs:3847-3850` records QEMU's Sdhc card) | forced `Busy` at LBA 0 then success: one `[block] boot medium=… retry` line, then the real verdict |
| W0.9 | `removable.rs`: an unreadable clean bit is "unknown", not "clean"; the mount says so | QEMU q35 usb-storage (`UNAOS_USB2=sf`, BP-storage-20) | `[storage] mount … arrived_dirty=?` on a forced read failure |
| W0.10 | irqstorage maps `Busy` to `-EAGAIN` and `NotFound` to `-ENOENT`, or the write half is removed (SAFE-SAVE ruling 9) | QEMU q35 `irqstorage` | `bx-blockreq` fixture line shows the three errnos distinctly |

### NVMe

| # | change | test kind | observable |
|---|---|---|---|
| N1 | IDENTIFY Controller VWC (byte 525 bit 0) into the attach report; `barrier` may answer `Durable` without a command when VWC = 0 | QEMU q35 `UNAOS_NVME=1` | `[nvme] ctrl … vwc=<0|1>`; `tests nvme` line gains `flush=<issued|skipped-vwc0>` |
| N2 | typed errors: `with_ctrl` refusal is `Busy`; SC 0x80 (LBA out of range) is `BadLba`; the namespace write-protected status is `WriteProtected` (W0.1 decoder); timeout and DEAD stay `Io` | QEMU q35 | a fixture holding `CTRL` gets `Busy`; an out-of-range command (bypassing `span_blocks` in the fixture) gets `BadLba` |
| N3 | C1 says `removable=0` | QEMU q35 | the attach line |
| N4 | Zenbook values | METAL (zenbook lane) | `vwc=` and `flush=` on the wire |

### AHCI

| # | change | test kind | observable |
|---|---|---|---|
| A1 | `flush_at` through `dongle::with_port` (bounded, preempt-off) | QEMU q35 `UNAOS_AHCI=1` `ahciroot` | `tests dongleboot` new leg: hold `PORTS`, flush answers `Busy` within `T_CMD_MS + T_PORT_MS`; a healthy flush still `ok` |
| A2 | IDENTIFY words 82/85 bit 5, 83 bit 13, 106/117 into the pure parse (W0.1) and the attach report; refuse a logical sector other than 512 at registration; `barrier` answers `IssueOrderOnly` when the cache is enabled and FLUSH CACHE EXT is unsupported | HOST-TESTABLE (parse) + QEMU q35 | host tests on captured IDENTIFY pages; `[ahci] port=<p> wcache=<0|1> flushext=<0|1> lss=<n>` |
| A3 | typed errors: `with_port` refusal is `Busy`; task-file IDNF is `BadLba`; others `Io` | QEMU q35 | `tests dongleboot` render/busy legs report `Busy` |
| A4 | the rMBP SSD's values and flush time | METAL (rmbp) | `[ahci] port=… wcache=… flushext=…` and `[ahci] flush port= ms=` |

### SDHC generic

| # | change | test kind | observable |
|---|---|---|---|
| S1 | `card_lock` becomes a bounded take that answers `Busy` (emmc2's claim/loan shape), keeping the poison recovery | QEMU q35 sdhci | a fixture holds `CARD` and reads from a second task: `Busy` within the bound; `tests lockreg` `card=registered` unchanged |
| S2 | typed errors: switch, CSD and R1 WP_VIOLATION are `WriteProtected`; R1 OUT_OF_RANGE / ADDRESS_ERROR are `BadLba`; Present State card-inserted = 0 at transfer start is `NoMedium` | QEMU q35 (BadLba); METAL rmbp (switch) | `[sdhc-w] REFUSED … kind=write-protected` on the bench with the slider locked |
| S3 | removal: check card-inserted at every transfer start; on removal retract the `Sdhc` handle with a generation bump, the USB shape | METAL (rmbp) | pull the card mid-copy: `:: BLK: removed … sdhc` then `-ENODEV` from the VFS |
| S4 | attach report: `write_cache=Some(false)`, `barrier=Durable`, `removable=1` | QEMU q35 | the attach line |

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
| T1 | `SD_BLK` becomes the claim/loan model (masked O(1) take, `Busy`, preempt-off transfer) | CHECK (tegra) + METAL (jetson) | `./arroyo check` tegra leg; on the flight, `tests lockreg` sees the claim and a contended read answers `Busy` |
| T2 | write: CMD13 after DAT0 release with the error-mask and `tran` checks; programming-busy bound 500 ms | CHECK + METAL (jetson) | a K4-style write fixture on the card: `cmd13=tran` on the wire |
| T3 | error paths reset CMD/DAT (`C1_SRST_CMD`, `C1_SRST_DAT`, already defined) and close the card's data state | CHECK + METAL (jetson) | a forced-error leg as E1 |
| T4 | typed errors through the W0.1 R1 decoder | CHECK + METAL (jetson) | fixture line |
| T5 | removal: card-inserted at transfer start, retract the handle | METAL (jetson) | pull the card: retraction line, `-ENODEV` |

### USB mass storage

| # | change | test kind | observable |
|---|---|---|---|
| U1 | the block layer refuses a Passed CSW with non-zero residue on READ(10)/WRITE(10) | QEMU q35 usb-storage, arm virt (the arm usb-write witness is pi's leg, LAWS §3) | a `botfaultinject` case that returns a short IN with an agreeing residue: `Io`, not `Ok` |
| U2 | CHECK CONDITION carries its sense to the block layer (a field on `BotResult`, constructed only inside the driver); 02/3A is `NoMedium`, key 7 is `WriteProtected`, 05/21 is `BadLba` | QEMU q35 usb-storage with a read-only drive (DATA PROTECT on WRITE; QEMU behaviour NOT MEASURED in this tree); METAL (bench card reader, empty slot) for 02/3A | `-EROFS` (or the O4 errno) on a write to the read-only drive; `NoMedium` from the empty slot |
| U3 | MODE SENSE(6) (0x1A, page 0x3F) at bring-up: the WP bit to `read_only`, caching page 0x08 WCE to `write_cache` | QEMU q35 usb-storage | `[usb] lun=<n> wp=<0|1> wce=<0|1|?>` |
| U4 | SYNCHRONIZE CACHE(10) (0x35) issued by `block::barrier` for `Usb`/`Global`-xHCI; Passed is `Durable`; ILLEGAL REQUEST (05/20) is `IssueOrderOnly` unless WCE = 0 (then `Durable`) | QEMU q35 usb-storage; METAL rmbp and pi4 with the bench sticks | `[usb] sync lun=<n> -> passed|unsupported|failed`; W0.6's `barrier=durable` on the usb-storage lane |
| U5 | Eject's "safe" requires `barrier == Durable` before and after the clean-bit write | QEMU q35 `tests unplug` | `[storage] eject … -> safe` only with `sync=passed` beside it |
| U6 | refuse publishing a block size other than 512 until READ(10)/WRITE(10) size the data stage from it (`mod.rs:12022`, `:12037`) | QEMU q35 usb-storage with a 4 KiB logical block (availability NOT MEASURED) | `[usb] lun=… bs=4096 refused` |
| U7 | one owner for the `Busy` wait (O3) | QEMU q35 | a contended unmasked write waits at most one `hw_wait_budget()`, measured on the wire |

## 6. Open points

- **O1. Where the shared types live.** BP-shape-2 speaks of a capability both rings need. Ring 3 needs the errno and
  the SAFE-SAVE answer codes (`una-abi`), not the decoders. Recommended: the decoders and the `Barrier`/kind enums in
  a `no_std` core under `unaos/libs/fs/` with host tests, `BlockError` staying in `drivers/block.rs` with a `From`
  mapping. Reason: the kernel crate cannot host unit tests, and the host unafs `FileDevice` and `tools/unafs` can use
  the same `Barrier` type for their own flush answer.
- **O2. What "Durable" means on SD.** Each SD write waits for programming and (SDHC, emmc2 after E2) CMD13 `tran`; the
  SD cache is never enabled. Recommended: SD answers `Durable`, with the stated residual that a power cut during the
  one 512 B root or directory-entry write may tear it (SAFE-SAVE "Not determined by reading", item 3; SECURITY.md:552-554
  states the same bound). Reason: there is nothing more a host can ask an SD card to do.
- **O3. Who waits on Busy for an unmasked caller.** Today the block layer's claim waits and then FAT's RMW wrapper
  waits again (u4). Recommended: the block layer's bounded claim is the only wait for an unmasked caller; FAT's retry
  loop runs only when the RMW closure was entered masked or preempt-off. Reason: C4's one-layer rule, and the
  wrapper's own comment says the x86 budget must not be multiplied (`fs/fat.rs:1268-1272`).
- **O4. Errnos for the two new kinds.** `una-abi` has no `EROFS` or `ENOMEDIUM` (search). Recommended: `EROFS` (30)
  for `WriteProtected`; `ENODEV` for `NoMedium`, the errno BP-storage-20 already uses for a departed volume. Reason:
  one meaning per errno on the wire; adding `EROFS` is a BP-shape-1 change in `una-abi`.
- **O5. What a volume whose barrier is `IssueOrderOnly` may hold.** UnaFS's guarantee (old tree or new tree) assumes
  the pre-flip barrier orders the medium; on a caching USB device without SYNCHRONIZE CACHE it does not. Recommended:
  the kernel does not seat `/system` stores on an `IssueOrderOnly` volume, and the replace verb on such a volume
  answers Replaced with the volume's attach report saying "not power-safe"; the person-facing wording is a glass
  question for Peter (LAWS §8). Reason: the engineering answer is the seat's; how it is shown is Peter's.
- **O6. emmc2 removal.** The Pi's microSD is the boot medium and the driver reads no card-detect. Recommended:
  `removable=0` in C1 for the Pi card, and a CMD13 timeout after an error reported as `NoMedium` once E1's reset
  also fails. Reason: removing the boot card is not a supported operation; the honest answer is still a kind, not a
  hang.
- **O7. Flush versus FUA.** Recommended: one barrier operation, no FUA. Reason: the two filesystems need ordering at
  two points per commit, which a flush gives; FUA adds a per-command flag to every driver for no consumer.
- **O8. Read-back after write on caching devices.** The NVMe and AHCI grants read back every write
  (`drivers/block.rs:3749-3757`, `:4080-4085`). Recommended: keep it as a protocol check and say in its comment that
  it does not prove the medium; durability comes from C5. Reason: LAWS §5 "Wire beats comment".
- **O9. eMMC.** No eMMC is driven today (the Orin's on-module eMMC, `sdmmc4`, is not; `sdmmc_tegra.rs:13-18`).
  Recommended: C5's eMMC clause stays in the contract so the first eMMC driver meets it from its first commit.

## 7. NOT MEASURED

- Whether QEMU's emulated usb-storage answers SYNCHRONIZE CACHE(10), MODE SENSE(6) with a WP bit for a read-only
  drive, and a 4 KiB logical block size (U2, U3, U4, U6 depend on it).
- Whether QEMU's NVMe controller reports VWC = 1 (N1).
- The rMBP SSD's write-cache state (IDENTIFY word 85 bit 5) and FLUSH CACHE EXT support; the Zenbook NVMe's VWC; the
  bench USB sticks' WCE and SYNCHRONIZE CACHE behaviour. No wire capture was read for any of them.
- Whether the SD cards in use tear 512 B sector writes (SAFE-SAVE's open item).
- Which `BlockHandle` the native UnaFS root rides at run time on the Orin and the Pi image lines (storage.md §2.1
  names the volume, not the handle).
- Which trait `impl BlockDevice for Sparse` at `tests.rs:3707` implements.
- Whether the three `BlockError::NotReady =>` matches in `install/pi.rs`, `install/mod.rs`, `drivers/xhci/ptp.rs` are
  exhaustive (W0.2's census).
- `drivers/block.rs` lines 250-555, 1005-1340, 2040-2500, 2940-3175, 4255-5519 (program source, boot-medium
  verdict, MBR decode, BLOCKSMALL fixtures, the loan's internals past its declaration).
- `drivers/sdhc.rs` identification, ADMA2, self-tests and the write census (outside the ranges in §0).
- `arch/aarch64/sdmmc_tegra.rs` identify, the armed ladders, the installer and UnaFS format paths (outside §0's
  ranges), including whether `write_blocks_at` (CMD25) waits for programming.
- `drivers/xhci/mod.rs` outside §0's ranges, including the pump, `recover_bot_full`, the rescue ladder and the
  disconnect handler.
- `drivers/xhci/irqstorage.rs` 80-355 and 490-831.
- `fs/fat.rs`, `fs/unafs.rs`, `fs/bootdisk.rs` outside §0's ranges; `fs/volumes.rs`, `fs/rootdisk.rs`,
  `fs/fatperf.rs`, `drivers/smart.rs` beyond the search hits quoted.
- `docs/dev/OS/07_USB_STORAGE/sdhc.md`, `usb_xhci.md`, `unaos/docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md`,
  `xhci_concurrency.md`, and `docs/SECURITY.md` beyond the lines quoted. No claim in this sheet rests on them except
  the `NO-MEDIUM` census decode (`usb_xhci.md:1294-1296`) and the K8a sector-atomicity bound
  (`docs/SECURITY.md:552-554`).
