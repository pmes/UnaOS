# Three changes asked for in `drivers/xhci/mod.rs`

That file is guarded: nothing in it was edited. Each diff is against 227eb2e6a and applies alone (`git apply --check`). None was compiled or
run. Findings: H1, D7 and D6 of the block-driver study. LEDGER SR10849.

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

For the owner: **"After saving to a USB stick and pressing Eject, the computer asks the stick to finish saving, so that 'You can remove it'
can be said and be true; the risk is that a few cheap sticks do not know the request, and a bad one may pause or restart itself when
asked, which can make that Eject take some seconds."**

What it does: adds one method that sends SYNCHRONIZE CACHE(10) for the whole disk, with no data, the shape of `scsi_test_unit_ready`. A
disk that refuses it answers `Ok(false)`: the kernel then keeps today's words, "may still be saving".

```diff
--- a/unaos/crates/kernel/src/drivers/xhci/mod.rs
+++ b/unaos/crates/kernel/src/drivers/xhci/mod.rs
@@ -12042,4 +12042,13 @@
     }
 
+    /// SCSI SYNCHRONIZE CACHE(10) (0x35), no data, LBA 0 and count 0: the whole medium. `Ok(true)`: the disk says its cache is
+    /// on the medium. `Ok(false)`: it refused the command.
+    pub fn storage_sync_cache_on(&mut self, slot: u8, lun: u8) -> Result<bool, BotError> {
+        if slot == 0 || slot as usize >= self.slots.len() { return Err(BotError::NoDevice); }
+        self.slots[slot as usize].bot_lun = lun;
+        let cdb = [0x35u8, 0, 0, 0, 0, 0, 0, 0, 0, 0];
+        Ok(self.bot_transfer(slot, &cdb, 0, 0, Direction::None)?.status == CswStatus::Passed)
+    }
+
     // ---- STORSLOT: the storage RECORDS — one per enumerated mass-storage device ---------------
     //
```

With it, in `drivers/block.rs` (not guarded), `barrier` for `Usb` and for a USB `Global` calls the method through `claim_xhci_for_io`:
`Ok(true)` is `Barrier::Durable`; `Ok(false)` is `Barrier::IssueOrderOnly`, remembered for that disk so it is not asked again; an error is
`BlockError::Io`. The sentences of Eject then need no change. The wait for one command here is the driver's own budget (about
6 s for a first try); a stick that takes longer to flush is reported as an error, not as safe.

## 3. D6: a faulty stick's old bytes returned as good data

For the owner: **"If a faulty USB stick sends only part of what was asked, the computer reports a read error instead of using leftover data
from an earlier read; the risk is that a stick which works today only by luck will show errors."**

What it does: two roads end a read with "passed" although the data did not all arrive: the disk skipped the data and sent only its
answer (the fold), and the data step stalled. Both now report the missing bytes in `residue`. The block layer (`drivers/block.rs`,
`usbshort::whole`) already finds a short read by a mark at the end of the buffer; this makes the driver say it itself, on aarch64 too,
where the mark is not laid (QUEUE USBSHORTARM).

```diff
--- a/unaos/crates/kernel/src/drivers/xhci/mod.rs
+++ b/unaos/crates/kernel/src/drivers/xhci/mod.rs
@@ -8523,5 +8523,6 @@
         }
 
-        Some(BotResult { status, residue })
+        // Nothing of the data arrived, whatever the disk claims.
+        Some(BotResult { status, residue: residue.max(data_len) })
     }
 
@@ -9039,4 +9040,6 @@
                 BOT_FAULT_CC_ACTIVE.store(true, Ordering::Relaxed);
             }
+            // A data stage that stalled or ran short left old bytes in the buffer: say how many.
+            let residue = if data_out { residue } else { residue.max(data_len.saturating_sub(data_moved)) };
             Ok(BotResult { status, residue })
         }
```

With it, the block layer's USB reads refuse `residue != 0` as an I/O error. Commands whose length is a maximum (INQUIRY, REQUEST SENSE,
READ CAPACITY) read `status` only and are not touched.
