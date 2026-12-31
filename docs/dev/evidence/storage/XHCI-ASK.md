# Three changes asked for in `drivers/xhci/mod.rs`

**1 and 3 are applied** (95e7d4309; fc3b12488 with its half in the block layer), on the owner's yes of 2026-12-30, whiteboard question 1, as told
to this builder by the seat. **2 is not.** What follows is the text they were asked with.

That file is guarded: when this was asked nothing in it was edited. Diffs 1 and 3 are against 227eb2e6a and apply alone; 2 goes on top of them. Each alone and the three together were
type-checked in a copy of the tree outside it (x86_64; together also aarch64), and the kernel with all three and the block-layer half of 2
was built and run in QEMU there. Findings: H1, D7 and D6 of the block-driver study. LEDGER SR10849. Diffs 2 and 3 and their sentences were
corrected after the review of 40223f730, diff 2 again after the review of 63922b7f0 (resets are counted). The refusal in the block layer that goes with 3 was in three of its four reads in that build; no
short read was made in it.

## 1. H1: pulling a USB disk while it is being read or written

For the owner: **"Pulling a USB stick while it is being read or written gives an error for that file instead of a chance of stopping the
whole machine; the risk is small, because the new check runs only after each step of a transfer and does nothing while the stick is in."**

What it does: the wait for a transfer handles "a disk was unplugged" itself and frees that disk's two transfer rings. The code after the
wait takes the rings with `unwrap()`, which panics when they are gone. The four `unwrap()` answer `NoDevice` instead, and
`run_bot_stage` answers `NoDevice` when the rings went during its wait. The block layer already turns that into an I/O error.

```diff
--- a/unaos/crates/kernel/src/drivers/xhci/mod.rs
+++ b/unaos/crates/kernel/src/drivers/xhci/mod.rs
@@ -8720,5 +8720,5 @@
         self.bot_cbw_trb = 0;
         let (cbw_trb_phys, cbw_idx, cbw_wrapped) = {
-            let ring = self.slots[slot_id as usize].bulk_out_ring.as_mut().unwrap();
+            let ring = self.slots[slot_id as usize].bulk_out_ring.as_mut().ok_or(BotError::NoDevice)?;
             let base = ring.get_ptr();
             let idx = ring.push(Trb { parameter: cbw_phys, status: 31, control: (1 << 10) | (1 << 5) })
@@ -8752,7 +8752,7 @@
             let (data_dci, data_trb_phys, data_trb_idx) = {
                 let ring = if data_out {
-                    self.slots[slot_id as usize].bulk_out_ring.as_mut().unwrap()
+                    self.slots[slot_id as usize].bulk_out_ring.as_mut().ok_or(BotError::NoDevice)?
                 } else {
-                    self.slots[slot_id as usize].bulk_in_ring.as_mut().unwrap()
+                    self.slots[slot_id as usize].bulk_in_ring.as_mut().ok_or(BotError::NoDevice)?
                 };
                 let base = ring.get_ptr();
@@ -8919,5 +8919,5 @@
         // CBW was pushed — a refusal here would have stranded it.
         let csw_trb_phys = {
-            let ring = self.slots[slot_id as usize].bulk_in_ring.as_mut().unwrap();
+            let ring = self.slots[slot_id as usize].bulk_in_ring.as_mut().ok_or(BotError::NoDevice)?;
             let base = ring.get_ptr();
             let idx = ring.push(Trb { parameter: csw_phys, status: 13, control: (1 << 10) | (1 << 5) })
@@ -11475,4 +11475,9 @@
         }
         pump?;
+        // The pump handles a disconnect inline: the disk may have left while this stage was awaited.
+        let s = &self.slots[slot_id as usize];
+        if s.bulk_in_ring.is_none() || s.bulk_out_ring.is_none() {
+            return Err(BotError::NoDevice);
+        }
         let p = pending.ok_or(BotError::Timeout)?;
         // BPACE: the first BOT stage this boot ever completed. One-shot — this function runs
```

Not in it: `bot_transfer_chained_read` (9072, 9080, 9104) has the same `unwrap()`; it is a Pi experiment, not a road of the file system.

## 2. D7: a real flush for USB disks

For the owner: **"After saving to a USB stick, and again at Eject, the computer asks the stick to finish saving, so that 'You can remove it' is said only when the stick itself says it is done; the cost is that every save to a stick waits for the stick twice, about 5 thousandths of a second in the emulator and possibly seconds on a slow real stick, and a stick that pauses too long or restarts itself when asked shows a failed save instead of a false 'saved'; and when the computer had to restart a stick that still held unsaved data, the next save fails once, because that data may be gone."**

What it does: adds one method that sends SYNCHRONIZE CACHE(10) for the whole disk, with no data. `Ok(true)`: the stick says its cache is on
the medium. `Ok(false)` only when its sense says ILLEGAL REQUEST: it does not know the command. Every other failed answer is an error, and
so is a flush that needed a reset: what the cache held may be gone, and a second flush would say "passed" of an empty one (SR10861).
The driver's own reset, or its power cycle of the port, may also come earlier, in a write or a read that then succeeds. Each one that meets a
stick written since its last good flush is counted (`BOT_LOSSES`; one count for all USB disks, so a save on a second stick can fail once for
the first).

```diff
diff -ru a/unaos/crates/kernel/src/drivers/block.rs b/unaos/crates/kernel/src/drivers/block.rs
--- a/unaos/crates/kernel/src/drivers/block.rs	2026-12-30 16:56:02.593495322 -0700
+++ b/unaos/crates/kernel/src/drivers/block.rs	2026-12-30 16:56:02.659493179 -0700
@@ -6187,10 +6187,33 @@
         BlockHandle::Ahci { port } => crate::drivers::ahci::dongle::lost(port),
         #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
         BlockHandle::Nvme => crate::drivers::nvme::lost(),
+        #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
+        BlockHandle::Global if BACKEND.load(core::sync::atomic::Ordering::Acquire) == BACKEND_SD => 0,
+        BlockHandle::Usb | BlockHandle::Global => crate::drivers::xhci::BOT_LOSSES.load(core::sync::atomic::Ordering::Acquire),
+        #[allow(unreachable_patterns)]
         _ => 0,
     }
 }
 
+/// SYNCHRONIZE CACHE to USB disk 0. A disk that does not know it is not asked again until another is published.
+fn usb_barrier() -> Result<Barrier, BlockError> {
+    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
+    static UNKNOWN_AT: AtomicU64 = AtomicU64::new(u64::MAX);
+    let disk = usb_disk(0).ok_or(BlockError::NotReady)?;
+    if UNKNOWN_AT.load(Relaxed) == usb_publish_gen() {
+        return Ok(Barrier::IssueOrderOnly);
+    }
+    let at = usb_publish_gen();
+    match claim_xhci_for_io()?.storage_sync_cache_on(disk.info.slot_id, disk.lun) {
+        Ok(true) => Ok(Barrier::Durable),
+        Ok(false) => {
+            UNKNOWN_AT.store(at, Relaxed);
+            Ok(Barrier::IssueOrderOnly)
+        }
+        Err(_) => Err(BlockError::Io),
+    }
+}
+
 /// The one flush of the block layer: the device's own command, answered when it completed. `Busy`: nothing was sent.
 /// * SATA, NVMe: FLUSH CACHE EXT, Flush.
 /// * The SD hosts of the Mac and the Pi: a write there answers after the card finished programming and said so (CMD13), and
@@ -6208,7 +6231,7 @@
         },
         #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
         BlockHandle::Sdhc => sdhc_info().map(|_| Barrier::Durable).ok_or(BlockError::NotReady),
-        BlockHandle::Usb => usb_info().map(|_| Barrier::IssueOrderOnly).ok_or(BlockError::NotReady),
+        BlockHandle::Usb => usb_barrier(),
         BlockHandle::Global => {
             info().ok_or(BlockError::NotReady)?;
             #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
diff -ru a/unaos/crates/kernel/src/drivers/xhci/mod.rs b/unaos/crates/kernel/src/drivers/xhci/mod.rs
--- a/unaos/crates/kernel/src/drivers/xhci/mod.rs	2026-12-30 16:56:02.582495679 -0700
+++ b/unaos/crates/kernel/src/drivers/xhci/mod.rs	2026-12-30 16:56:02.643493698 -0700
@@ -1133,6 +1133,14 @@
 // reading is itself the finding.
 /// Recovery sequences ATTEMPTED (one per failed BOT transaction that was eligible for recovery).
 pub static BOT_RECOVER_COUNT: AtomicU64 = AtomicU64::new(0);
+/// FLUSHDOUBT (SR10861): the USB disks (bit = slot, 63 for all above) that were written since they last said that their cache is
+/// saved, and how often the driver reset one of them, or cut its power, while it was. `block::losses` answers it for every USB disk.
+static BOT_UNSAVED: AtomicU64 = AtomicU64::new(0);
+pub static BOT_LOSSES: AtomicU32 = AtomicU32::new(0);
+fn bot_bit(slot: u8) -> u64 { 1 << slot.min(63) }
+fn bot_loss(slot: u8) {
+    if BOT_UNSAVED.load(Ordering::Relaxed) & bot_bit(slot) != 0 { BOT_LOSSES.fetch_add(1, Ordering::Release); }
+}
 /// Recovery sequences that completed every step successfully (and therefore earned the one retry).
 pub static BOT_RECOVER_OK: AtomicU64 = AtomicU64::new(0);
 /// Post-recovery retries that SUCCEEDED — i.e. transactions this arc rescued from a terminal error.
@@ -6346,6 +6354,7 @@
             // doesn't match), which keeps the retraction correct even if some earlier path already
             // zeroed `storage_slot`. A replug enumerates as a NEW slot and republishes through the
             // normal attach path, so the entry is fresh rather than duplicated.
+            BOT_UNSAVED.fetch_and(!bot_bit(i as u8), Ordering::Relaxed); // the next disk in this slot is another one
             if crate::drivers::block::unpublish_usb_geometry(i as u8, crate::drivers::block::usb_publish_gen()) { #[cfg(feature = "login")] crate::fs::users::screen_notice(b"USB stick removed", b"the disk was unplugged\nsaving to it has stopped"); } // NOTICE
             // BOT-RESCUE: a slot that leaves takes its escalation state with it. Without this a
             // surrendered slot id, once recycled by the controller for the NEXT device, would
@@ -9699,6 +9708,7 @@
         let in_dci = ((in_ep & 0x0F) * 2) + 1;
         let out_dci = (out_ep & 0x0F) * 2;
         BOT_RECOVER_COUNT.fetch_add(1, Ordering::Relaxed);
+        bot_loss(slot_id);
         crate::bootlog_println!(
             "xHCI: [usbw] FULL BOT reset-recovery slot {} (intf {}, bulk in {:#04x}/out {:#04x})",
             slot_id, intf, in_ep, out_ep);
@@ -10114,6 +10124,7 @@
     /// Returns true if the port reports a device connected (CCS, bit 0) after the cycle.
     fn rescue_port_cycle(&mut self, slot_id: u8) -> bool {
         BOT_RESCUE_PORT_CYCLE.fetch_add(1, Ordering::Relaxed);
+        bot_loss(slot_id);
         let port = self.slots[slot_id as usize].port_id;
         let downstream = self.slots[slot_id as usize].is_downstream;
         // BOT-PARK: this rung is ABOUT to cause a disconnect and a re-enumeration. Say so, so the
@@ -12047,9 +12058,39 @@
         let cdb = [0x2A, 0,
             (lba >> 24) as u8, (lba >> 16) as u8, (lba >> 8) as u8, lba as u8,
             0, (blocks >> 8) as u8, blocks as u8, 0];
+        BOT_UNSAVED.fetch_or(bot_bit(slot), Ordering::Relaxed);
         self.bot_transfer(slot, &cdb, data_phys, len, Direction::Out)
     }
 
+    /// SCSI SYNCHRONIZE CACHE(10) (0x35), no data, LBA 0 and count 0: the whole medium. `Ok(true)`: the disk says its cache is
+    /// on the medium. `Ok(false)`: it does not know the command (ILLEGAL REQUEST). Everything else is an error, a flush that
+    /// needed a reset too: what the cache held may be gone, and the retry would say "passed" of an empty one.
+    pub fn storage_sync_cache_on(&mut self, slot: u8, lun: u8) -> Result<bool, BotError> {
+        if slot == 0 || slot as usize >= self.slots.len() { return Err(BotError::NoDevice); }
+        self.slots[slot as usize].bot_lun = lun;
+        let cdb = [0x35u8, 0, 0, 0, 0, 0, 0, 0, 0, 0];
+        let resets = BOT_RECOVER_COUNT.load(Ordering::Relaxed);
+        // The latch keeps the driver's own sense-and-retry out: the sense is read here, and a UNIT ATTENTION is not retried.
+        let was = BOT_SENSE_ACTIVE.swap(true, Ordering::Relaxed);
+        let sent = self.bot_transfer(slot, &cdb, 0, 0, Direction::None);
+        let sense = match &sent {
+            Ok(r) if r.status == CswStatus::Failed => self.bot_sense_fetch(slot),
+            _ => None,
+        };
+        BOT_SENSE_ACTIVE.store(was, Ordering::Relaxed);
+        if BOT_RECOVER_COUNT.load(Ordering::Relaxed) != resets { return Err(BotError::Timeout); }
+        // A flush without its "passed" may have cost what it was for: who wrote hears of it, not only who asked.
+        if !matches!(&sent, Ok(r) if r.status == CswStatus::Passed) && !matches!(sense, Some((0x5, _, _))) { bot_loss(slot); }
+        match (sent?.status, sense) {
+            (CswStatus::Passed, _) => {
+                BOT_UNSAVED.fetch_and(!bot_bit(slot), Ordering::Relaxed);
+                Ok(true)
+            }
+            (CswStatus::Failed, Some((0x5, _, _))) => Ok(false),
+            _ => Err(BotError::Stall),
+        }
+    }
+
     // ---- STORSLOT: the storage RECORDS — one per enumerated mass-storage device ---------------
     //
     // Every one of these is a lookup BY SLOT ID. The index a record happens to sit at is an
@@ -14920,6 +14961,7 @@
             // USB-UNPLUG: same retraction as the root-port teardown — a disk pulled from a HUB port
             // must leave the block registry too, or the installer keeps listing it. Slot-id matched,
             // so only the slot that actually published geometry is retracted.
+            BOT_UNSAVED.fetch_and(!bot_bit(i as u8), Ordering::Relaxed); // the next disk in this slot is another one
             crate::drivers::block::unpublish_usb_geometry(i as u8, crate::drivers::block::usb_publish_gen());
             // [usb41] PA38: mirror the root-port teardown — a slot that leaves takes its BOT
             // escalation state with it. Without this, a surrendered hub-downstream disk's slot id
diff -ru a/unaos/crates/kernel/src/fs/diskflush.rs b/unaos/crates/kernel/src/fs/diskflush.rs
--- a/unaos/crates/kernel/src/fs/diskflush.rs	2026-12-30 16:56:02.616494575 -0700
+++ b/unaos/crates/kernel/src/fs/diskflush.rs	2026-12-30 16:56:02.672401397 -0700
@@ -187,7 +187,7 @@
     }
     let usb = block::usb_disk_present(0);
     if usb {
-        note("usb_not_confirmed", run(Which::Of(BlockSource::Usb)) == Ok(Reached::Sent));
+        note("usb", run(Which::Of(BlockSource::Usb)) == Ok(Reached::Medium));
         note("all_not_confirmed", run(Which::All) == Ok(Reached::Sent));
     } else {
         note("all", run(Which::All).is_ok());
diff -ru a/unaos/crates/kernel/src/fs/unafs.rs b/unaos/crates/kernel/src/fs/unafs.rs
--- a/unaos/crates/kernel/src/fs/unafs.rs	2026-12-30 16:56:02.605494932 -0700
+++ b/unaos/crates/kernel/src/fs/unafs.rs	2026-12-30 16:56:02.669782232 -0700
@@ -388,12 +388,13 @@
 /// FLUSHDOUBT (SR10861): `block::losses` of a disk (an AHCI port, or the NVMe one) as the last failed flush of its mount left it.
 /// One for the mount and for the split commit's device: a block the operation wrote through the one may be lost before the flush
 /// of the other.
-static LOSSES_SEEN: [core::sync::atomic::AtomicU32; 33] = [const { core::sync::atomic::AtomicU32::new(0) }; 33];
+static LOSSES_SEEN: [core::sync::atomic::AtomicU32; 34] = [const { core::sync::atomic::AtomicU32::new(0) }; 34];
 
 fn losses_seen(handle: block::BlockHandle) -> &'static core::sync::atomic::AtomicU32 {
     match handle {
         #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
         block::BlockHandle::Ahci { port } => &LOSSES_SEEN[(port & 31) as usize],
+        block::BlockHandle::Usb | block::BlockHandle::Global => &LOSSES_SEEN[33], // one count for all USB disks
         _ => &LOSSES_SEEN[32], // the handles that are never reset count no loss
     }
 }
```

With it, in `drivers/block.rs` (not guarded), `barrier` for `Usb`, and for `Global` when that is a USB disk, calls the method through
`claim_xhci_for_io`: `Ok(true)` is `Barrier::Durable`; `Ok(false)` is `Barrier::IssueOrderOnly`, remembered until another disk is published;
an error is `BlockError::Io`. `block::losses` answers `BOT_LOSSES` for both handles, so UnaFS, the FAT replace, Eject and `fsync` hear of such a
reset as they do on an SSD; UnaFS keeps what it has heard for USB apart from the NVMe disk's (`LOSSES_SEEN`: 34 places, and
`BlockHandle::Usb | BlockHandle::Global => &LOSSES_SEEN[33]`). In `losses`, before its last arm:

```rust
        #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
        BlockHandle::Global if BACKEND.load(core::sync::atomic::Ordering::Acquire) == BACKEND_SD => 0,
        BlockHandle::Usb | BlockHandle::Global => crate::drivers::xhci::BOT_LOSSES.load(core::sync::atomic::Ordering::Acquire),
```

Ran in a copy with all three diffs (type-check x86_64 and aarch64 rc=0; one QEMU boot, AHCI): a stick saved and then reset counts 0, written and
then reset counts 1. The reset there was the driver's own full one (`recover_bot_full`), called by a probe on a healthy stick; the port's power cycle was not run.

The sentences of Eject then need no change. The barrier is also UnaFS's and the FAT replace's, so every save to
a stick pays for it, not Eject alone.

Cost, in headless QEMU with 2, 3 and this half in place (a copy of the tree): a flush after a 32 KiB write to the stick took 2.2 ms (20 writes: 9.8 ms
without, 53.8 ms with). A UnaFS save sends 2 flushes (counted on the SATA root: one save of 64 KiB), so about 4.4 ms for each save there (a second run, with the resets counted: 4.3 ms and 56.7 ms, so 5.2 ms); UnaFS on a
stick was not itself timed. QEMU's stick is a file on an SSD: a real one can take far longer, and nobody has measured one. `tests ejectsaid` then
says `written=safe`, and `tests diskflush` fails at `usb_not_confirmed`, which expects today's answer and is to be changed with the diff.

Open: one attempt has the driver's own budget, about 6 s. A stick that takes longer goes through the driver's reset, and the save or the Eject
is reported as failed, not as safe. Whether a stick that says "passed" has really saved is known only to the stick.

The two holes that the review of dd5ff79b2 found are closed in this form: a flush that did not end with "passed" is counted (`bot_loss`), and a stick that leaves takes its bit in
`BOT_UNSAVED` with it, on a root port and on a hub. **Ready, not applied, for review**: the diff above is the whole of it, for the tree with 1 and 3
in it: the driver, the block layer, UnaFS's count for USB, and `tests diskflush`, which then expects `usb=ok` (the stick's own flush) in place of
`usb_not_confirmed`. Ran in a copy of the tree: type-check for both arches; QEMU boots on AHCI and from a USB stick, `tests diskflush` PASS with `usb=ok`, `tests ejectsaid` PASS with `written=safe` (tests.txt, d7-ready-*). Not run: a flush that a stick answers with an error; a stick pulled with its bit set.

## 3. D6: a faulty stick's old bytes returned as good data

For the owner: **"If a faulty USB stick sends only part of what was asked and says it sent all, the computer reports a read error instead of using leftover data from an earlier read; the normal case where a stick may send less, such as when it is asked for its name, is still accepted, and the risk is that a stick which works today only by luck will show errors."**

What it does: two roads end a read with "passed" although the data did not all arrive: the disk skipped the data and sent only its
answer (the fold), and the data step stalled. In both, `residue` now says how many bytes did not come, by the controller's own count and not by
the stick's claim.

```diff
--- a/unaos/crates/kernel/src/drivers/xhci/mod.rs
+++ b/unaos/crates/kernel/src/drivers/xhci/mod.rs
@@ -8521,9 +8521,10 @@
                 if cycled { "device re-enumerates cold; bring-up re-runs on the fresh slot" }
                 else { "cycle refused/failed — the surrender path owns what remains" });
         }
 
-        Some(BotResult { status, residue })
+        // Nothing of the data arrived, whatever the disk claims.
+        Some(BotResult { status, residue: data_len })
     }
 
     /// [usb41] boot24 — drain the IN pipe of replayed CSWs after a fold. Evidence chain, one
     /// boot per link: boot22 proved the CSW's tail leaks into the next data buffer; boot23 proved
@@ -9037,8 +9038,11 @@
                 serial_println!(":: BOT: fault-inject synthetic Failed CSW (slot {}, once) ::", slot_id);
                 status = CswStatus::Failed;
                 BOT_FAULT_CC_ACTIVE.store(true, Ordering::Relaxed);
             }
+            // A read's missing bytes by the controller's count, not by the disk's claim: a data stage that stalled left old
+            // bytes in the buffer.
+            let residue = if data_out { residue } else { data_len.saturating_sub(data_moved) };
             Ok(BotResult { status, residue })
         }
     }
 
```

With it, the block layer's sector reads (`read_block`, `read_blocks`, the two `_usb` ones) refuse `residue != 0` as an I/O error. What the
protocol allows stays accepted: fewer bytes than asked, with a residue that says so, from a command whose length is a maximum (INQUIRY, REQUEST
SENSE, READ CAPACITY; Bulk-Only Transport 6.7.2, the device has less than the host asked). They look at `status` only and are not touched. A
sector read asks for an exact length, so any byte missing there is old data. A residue that a stick claims after a whole read never reaches this
rule: when no stall came before it the driver already refuses it today as a stick out of step (`bot_residue_phase_fault`), and the diff does not
change that; after a stall the controller's count is used and the claim is ignored.
