# GAP-usb: USB mass storage gaps in the storage driver contract sheet

Read-only reading of `exec-keeper-trunk` at `99a98dab6` (`/root/unaos-bench/scratch/cloud/wave36/rev-trunk`).
Anchors are `path:line` relative to `unaos/crates/kernel/src/`. `mod.rs` means `drivers/xhci/mod.rs`. Statements
marked (spec) come from USB MSC BOT 1.0 / SPC-4 / SBC-3 knowledge, not from the tree. Nothing was built or run.

## 1. Line ranges read in full (Read tool, consecutive chunks)

- `drivers/xhci/irqstorage.rs` 1-832 (the whole file).
- `mod.rs` 2700-2799 (Direction, CswStatus, BotError, BotResult, BotPending).
- `mod.rs` 3179-3253 (`DeviceSlot::reset_soft_state`).
- `mod.rs` 4180-4479 (event dispatch: Port Status Change arm, Transfer Event arm, the BOT claim).
- `mod.rs` 6160-6419 (`handle_port_status`, `dispose_disconnected_slots`, head of `start_next_port`).
- `mod.rs` 7340-9059 contiguous (`build_cbw`, `bot_transfer`, `bot_clean_rings`, strand witnesses,
  `bot_transfer_body`, `bot_check_condition`, `bot_sense_fetch`, `check_condition_inner`, `ep_state_of`,
  `ep_ctx_deq`, `bot_doorbell`, `bot_ring_guard`, `bot_deqprobe`, `recover_cmd`, `resync_bulk_ep`,
  `bot_fold_zero_data_csw`, `bot_drain_stale_csw`, `bot_transfer_once`, head of `piusb36_read10_two_trb`).
- `mod.rs` 9600-10379 contiguous (`recover_bulk_stall`, `recover_bot_full`, `cycles_per_ms`, `spin_for_event`,
  `settle_ms`, `rescue_ring_rebase`, `rescue_port_cycle`, `rescue_hub_port_cycle`, head of `bot_timeout_witness`).
- `mod.rs` 10660-11918 contiguous (`bot_ident`, `bot_park_gate`, pass budget, `bot_park_charge`,
  `bot_park_note_*`, `bot_park_device`, `bot_park_census`, `bot_surrender`, `bot_rescue_clear`,
  `bot_rescue_retry`, `bot_rescue_escalate`, `run_bot_stage`, `pump_until_bot_done`, `note_bot_pump`).
- `mod.rs` 11918-13560 contiguous (`scsi_*` wrappers, STORSLOT records, storage API, `bot_get_max_lun`,
  `ep0_resync`, `usblun_probe`, `usblun_census`, `bring_up_storage`, `publish_extra_luns`, `space_report`,
  `service_storage`, `storage_diag_matrices`, `usbw_keepout_ceiling`, `mission_write_selftest`,
  `restore_sector`).
- `mod.rs` 14850-14939 (`disconnect_hub_port`).
- `mod.rs` 17090-17169 (`bot_residue_phase_fault`, `bot_residue_disagrees`).

Searched only (grep, not read line by line): every CDB literal in `mod.rs` (hits at 9065, 9360, 9379, 9388,
9408, 9451, 9526, 9558, 11923-12038, 12406, 12427); `SYNCHRONIZE`, `MODE SENSE`, opcodes 0x35/0x1A/0x5A in
`drivers/xhci/` and `drivers/block.rs` (no storage hit).

NOT MEASURED (not read): `mod.rs` 9060-9599 (PIUSB-36/37/38 aarch64 diagnostic matrices), 10380-10659 (tail of
`bot_timeout_witness`, `bot_event_necropsy`), 1184-1185 and every other constant definition (budget values,
`BOT_RESCUE_N_CONSEC`, `BOT_PARK_*`), `drain_event_ring_once` body (3956), `sync_control` (13884),
`run_command_sync`, `TransferRing`. `drivers/block.rs` was not in this brief: how it maps each `BotError` and each
non-Passed CSW to a `BlockError` is NOT MEASURED here and is taken from the sheet where cited.

## 2. Sheet statements in sections 2 to 5, verdicts

### CONTRADICT

1. **§3 table, C8 USB = M, note u8** ("in-flight commands fail (timeout or `NoDevice`, then `Io`)"). CONTRADICT.
   A root-port disconnect can be disposed of in the middle of a BOT transaction, and one ordering of events then
   reaches an `unwrap()` on a ring that disposal has removed. The chain, all read:
   the pump drains the event ring while a stage is pending (`mod.rs:11623` "if self.drain_event_ring_once()");
   a Port Status Change is dispatched inline (`mod.rs:4217-4220` "34 => { // PORT STATUS CHANGE EVENT ...
   self.handle_port_status(port_id);"); a CCS=0 edge on a port not being enumerated disposes the slot
   (`mod.rs:6311` "let disposed = self.dispose_disconnected_slots(port_id);"); disposal calls
   `reset_soft_state` (`mod.rs:6376`), which takes the bulk rings and buffers (`mod.rs:3185-3186`
   "if let Some(r) = self.bulk_in_ring.take() { core::mem::forget(r); }", `mod.rs:3202-3204` "self.cbw_buffer = None;
   ... self.scsi_data_buffer = None;", `mod.rs:3246-3247` "self.bulk_in_ep = 0;"); `bot_pending` is a controller
   field that disposal does not clear, and the BOT claim matches by TRB address independently of the ring
   (`mod.rs:4374` "let is_match = param == p.wait_trb_phys;", `mod.rs:4418` "if is_match || unaddressed_error {").
   If the awaited TRB's completion (success, short packet, stall or babble) is drained after the disposal,
   `bot_transfer_once` continues to the next stage and unwraps the missing ring: `mod.rs:8754-8756`
   "self.slots[slot_id as usize].bulk_out_ring.as_mut().unwrap()" (data stage after the CBW) or `mod.rs:8921`
   "let ring = self.slots[slot_id as usize].bulk_in_ring.as_mut().unwrap();" (CSW stage). That is a kernel panic,
   not a failed command. If no completion arrives, the command waits out its whole pump budget
   (`mod.rs:11642-11643`) and then enters recovery, which finds `in_ep == 0` (`mod.rs:9694` "if in_ep == 0 ||
   out_ep == 0 { return false; }") and the escalation ladder, returning `Err(Timeout)` after a back-off settle
   (`mod.rs:11401-11406`). Whether a real controller posts the TD's completion after the Port Status Change event is
   NOT MEASURED. The hub-downstream path does not dispose inside the pump (see COMPLETE 13). Proposed cell: C8 USB
   F (panic hazard on root-port removal during a transfer).

2. **§3 note u10** ("transfer events matched by TRB address and stage generation (`mod.rs:2744-2760`)").
   CONTRADICT. The generation is not a matching criterion: `mod.rs:2760-2762` "The generation cannot travel on the
   wire ... so it is not a wire tag; it is (a) the log key ... and (b) the identity the first-write latch below is
   defined against." The claim at `mod.rs:4369-4438` matches slot, DCI and TRB address, refuses an error that names a
   TRB in this slot's rings but not ours (`mod.rs:4379-4384`), and latches on `done` (`mod.rs:4419-4422`). The C10 M
   verdict stands; the anchor's description does not.

3. **§3 note u4** ("the driver recovers and retries a transport fault once (`mod.rs:7718-7757`)"). CONTRADICT.
   One block-layer call can issue up to four attempts of the same CDB. After the first attempt fails, Reset Recovery
   plus one retry runs (`mod.rs:7718`, `mod.rs:7734`); if that retry fails, `bot_rescue_escalate` runs
   (`mod.rs:7757`), and once the per-device streak reaches `BOT_RESCUE_N_CONSEC` it issues one retry after the ring
   rebase rung (`mod.rs:11421` "self.bot_rescue_retry(slot_id, cdb, data_phys, data_len, dir, \"ring-rebase\")") and
   one after the port power cycle (`mod.rs:11437`), each through `bot_transfer_once` (`mod.rs:11330`). When
   `recover_bot_full` fails, the post-recovery retry is skipped and the ladder is entered directly (`mod.rs:7718-7722`).

4. **§3 irqstorage bullet** ("every block or FAT failure, and a path that does not resolve, is `EIO`").
   CONTRADICT for the path half. Block and FAT failures are `EIO` everywhere (see CONFIRM 19). An unresolved path is
   `EIO` only for `ReadFile`, `WriteFile` and `Grow` (`irqstorage.rs:448`, `:471`, `:508` "... else { return EIO };").
   `Stat` answers `ENOENT`, `ENOTDIR`, `EINVAL` (`irqstorage.rs:560-563` "Err(crate::fs::vfs::El0LocateError::NotFound)
   => ENOENT"); `MkDir` the same (`:578-580`); `Delete` answers 0 for a missing path (`:534` "Err(...NotFound) => 0,
   // already gone"); `RmDir` 0 (`:595`); `Rename` `ENOENT`/`EEXIST`/`EISDIR`/`EINVAL` (`:810-828`); `Create` `ENOTDIR`
   (`:494`). A resolver `Busy`, if `el0_locate` produces one (NOT MEASURED), falls into `Err(_) => EIO` on these arms.

### CONFIRM

5. **§3 u1** MODE SENSE is never issued. The CDB sweep of `mod.rs` finds only 0x00, 0x03, 0x12, 0x25, 0x28, 0x2A and,
   in the aarch64 diagnostic matrix, 0xA8 and 0x88 (see COMPLETE 7). `mod.rs:11923-12040`.
6. **§3 u1** READ CAPACITY admits 512..4096: `mod.rs:11997` "if !(block_size.is_power_of_two() &&
   (512..=4096).contains(&block_size)) {".
7. **§3 u1** READ(10)/WRITE(10) size the data stage as `blocks * 512`: `mod.rs:12022` and `mod.rs:12037`
   "let len = (blocks as u32) * 512;".
8. **§3 u2** the driver refuses a residue that disagrees with the transfer event: `mod.rs:9011`
   "if !data_stalled && bot_residue_disagrees(data_len, data_moved, residue) {" with the fault gated on a Passed CSW
   (`mod.rs:17133` "if data_len == 0 || bstatus != 0 { return false; }").
9. **§3 u2** a short OUT stage is refused: `mod.rs:8871-8875` "if data_out && moved != data_len { ... return
   Err(BotError::TransferError(...".
10. **§3 u2** a short IN whose residue agrees is admitted and returned `Ok` with the residue: `mod.rs:8863`
    "IN is deliberately NOT a fault", then `mod.rs:9041` "Ok(BotResult { status, residue })".
11. **§3 u3** (driver half) a Passed WRITE(10) returns `Ok(BotResult { Passed, .. })`: `mod.rs:9028-9041`.
12. **§3 u4** a CHECK CONDITION's sense is fetched and printed, then the original result is returned:
    `mod.rs:7835` "let sense = match self.bot_sense_fetch(slot_id) {", `mod.rs:7850` "serial_println!(\":: BOT: sense
    key={:#x} asc={:#x} ascq={:#x} ::\"", `mod.rs:7852-7854` "if key != 0x6 && key != 0x2 { ... return Ok(failed); }".
13. **§3 u4** UNIT ATTENTION and NOT READY earn one retry: `mod.rs:7852` and `mod.rs:7863`
    "let again = self.bot_transfer(slot_id, cdb, data_phys, data_len, dir);".
14. **§3 u4 / trace step 3** NOT READY 02/3A and DATA PROTECT are lost at the driver boundary: `BotResult` carries only
    status and residue (`mod.rs:2739-2742` "pub struct BotResult { pub status: CswStatus, pub residue: u32, }").
15. **§3 u4** the bring-up census decodes 02/3A into NO-MEDIUM. Code anchor (the sheet cited only the doc):
    `mod.rs:12442-12443` "Some((0x02, 0x3A, q)) => { verdict = \"NO-MEDIUM\";". The runtime path does not.
16. **§3 u5** no SYNCHRONIZE CACHE: no 0x35 CDB in `mod.rs` (sweep) and no `SYNCHRONIZE` in `drivers/xhci/` or
    `drivers/block.rs` (search).
17. **§3 u6** three awaited stages, CBW with IOC: `mod.rs:8724` "control: (1 << 10) | (1 << 5) })", `mod.rs:8742`
    (CBW pumped), `mod.rs:8817` (data), `mod.rs:8944` (CSW).
18. **§3 u7** bounded budgets, one error chokepoint that resynchronises both bulk rings and drains the event ring,
    and a surrendered slot refused: `mod.rs:7431-7432` "if !matches!(cause, BotError::NoDevice | BotError::BadRequest)
    { self.bot_clean_rings(slot_id, cause); }", `mod.rs:7507-7512`, `mod.rs:7608-7609` "if slot_id != 0 &&
    self.bot_surrendered_slot == slot_id { return Err(BotError::NoDevice);".
19. **§3 irqstorage** every block or FAT failure is `EIO`: `irqstorage.rs:402-411` "Err(_) => EIO," for raw ops,
    `:450-455`, `:473-476`, `:510-513`, and `Err(_) => EIO` on every file op.
20. **§3 irqstorage** `resolve_path` turns the resolver's error into `None` with `.ok()`:
    `irqstorage.rs:437` "crate::fs::vfs::el0_locate(fs, name, false, &mut created).ok()".
21. **§3 trace steps 1-2** `bot_transfer_once` decodes the CSW status (`mod.rs:9028-9030`); `bot_transfer_body`
    routes Failed to `bot_check_condition` (`mod.rs:7680-7682`); the retry's own Failed comes back through the latch
    without a second sense (`mod.rs:7783-7785` "if BOT_SENSE_ACTIVE.swap(true, Ordering::Relaxed) { return
    Ok(failed); }") and is returned as the handler's answer (`mod.rs:7887` "again"). The sense never leaves
    `check_condition_inner` on the runtime path; its only other consumer is the bring-up census (`mod.rs:12418`,
    `:12439`).
22. **§3 u11** per-slot staging, sense save/restore that keeps a pending write payload: `mod.rs:7806-7807` (save 18
    bytes), `mod.rs:7819` "Restore the caller's bytes before anything can re-send them."; cache maintenance at
    `mod.rs:8770`, `:8900`, `:8962`.
23. **§3 u12** BOT failure lines exist: sense (`mod.rs:7850`), CSW bytes (`mod.rs:8978`), pump timeout
    (`mod.rs:11697-11699`), SURRENDER (`mod.rs:11249-11250`).
24. **§3 u8** (driver half) disposal retracts the block registry entry by slot: `mod.rs:6349`
    "crate::drivers::block::unpublish_usb_geometry(i as u8, crate::drivers::block::usb_publish_gen())" (root port)
    and `mod.rs:14901` (hub port).
25. **§3 u10 / C10** the interrupt is only a hint and no ISR touches the BOT state: the MSI-X handler "still only acks
    + EOIs to wake the pump's `hlt`" (`irqstorage.rs:33-35`); the pump decides from the claimed transfer event
    (`mod.rs:11600-11613`) and the CSW (`mod.rs:8960-9041`).
26. **§4 "Flush exists for two handles only"** the xHCI driver has no flush command for USB (sweep, item 16).

### COMPLETE

1. **§3 u2** two more paths return `Ok(Passed)` for a READ without a full payload. (a) The zero-data CSW fold returns
   before CSW validation and without any residue check, with the CSW bytes sitting in the data buffer:
   `mod.rs:8825-8830` "if let Some(folded) = self.bot_fold_zero_data_csw(...) { return Ok(folded); }",
   `mod.rs:8443` "0 => (CswStatus::Passed, \"Passed\", res),". (b) An IN data-phase stall followed by a Passed CSW
   skips both the buffer invalidate and the residue check: `mod.rs:8888-8889` "self.recover_bulk_stall(slot_id,
   !data_out); data_stalled = true;", `mod.rs:8899`, `mod.rs:9011` "if !data_stalled && ...". A block layer that
   reads only `status == Passed` returns `Ok(len)` on both.
2. **§3 u3 / §5 U1** for WRITE(10) the residue is already enforced in the driver. An OUT stage must move every byte
   (`mod.rs:8871`), so `data_moved == data_len`, and `bot_residue_disagrees(dl, dl, r)` is true for any `r != 0`
   (`mod.rs:17148-17149`); on a Passed CSW that is a fault (`mod.rs:9019-9024` "return
   Err(BotError::TransferError(13));"). A Passed WRITE(10) with a non-zero residue is `Err` today.
3. **§3 u1** `scsi_inquiry` and `scsi_read_capacity10` ignore the CSW status: `mod.rs:11939`
   "self.bot_transfer(slot, &cdb, data_phys, 36, Direction::In)?;" and `mod.rs:11971` "Ok(_) => {}"; the code says so
   itself at `mod.rs:12391-12392` "both ignore the CSW status". READ CAPACITY is protected only by the 0xA5 poison
   (`mod.rs:11968`) and the geometry clamp (`mod.rs:11997`).
4. **§3 u1** the removable bit is available and unread. INQUIRY byte 1 bit 7 (RMB, spec) is not decoded:
   `mod.rs:11944-11945` copies bytes 8..32 only.
5. **§3 u1** READ CAPACITY(16) is never issued: a device answering last LBA 0xFFFFFFFF (spec: capacity too large for
   10-byte CDBs) is published with `num_blocks = 2^32` (`mod.rs:11990`, `mod.rs:12741` "let num_blocks = last_lba as
   u64 + 1;").
6. **§3 u1** two more publish paths share the same 512-byte assumption: `publish_extra_luns` (`mod.rs:12848-12868`)
   and the bring-up write self-test (`mod.rs:13500` "let mut orig = [0u8; 512];", `mod.rs:13358-13362` "let is_bpb =
   bps == 512 && ...").
7. **§3 u1** the file-wide CDB set also contains READ(12) 0xA8 and READ(16) 0x88, in the aarch64 PIUSB-37 diagnostic
   matrix (`mod.rs:9379`, `mod.rs:9388`, grep hits; the enclosing function was not read).
8. **§3 u4** `BotError::NoDevice` is overloaded with deferrals that issued nothing: park refusal (`mod.rs:10730`),
   park verdict (`:10761`), pass exhausted (`:10770`), back-off not due (`:10792`), desktop pump throttle (`:7639`
   "return Err(BotError::NoDevice);" after "no transfer is started"), mid-ladder disposal (`:11317`, `:11413`,
   `:11429`). A transient "come back later" and "the device is gone" share one variant.
9. **§3 u4** three more paths return the original cause without having retried: post-recovery retry deferred
   (`mod.rs:7727-7732` "return Err(cause);"), ladder yield (`mod.rs:11387-11393`), streak below
   `BOT_RESCUE_N_CONSEC` (`mod.rs:11402-11406`). The caller sees `Timeout` (or the first cause) for a command whose
   retry was postponed, not failed.
10. **§3 u7** Phase Error and Unknown CSWs get no Reset Recovery: `mod.rs:7684-7693` returns `Ok(r)` for any status
    other than Failed and clears the rescue streak. BOT 1.0 requires Reset Recovery after a Phase Error (spec).
11. **§3 u7** the chokepoint is skipped, by design, for `NoDevice`/`BadRequest` (`mod.rs:7431`) and for a slot with
    no output context or a surrendered slot (`mod.rs:7485-7490`). The zero-data fold is the one `Ok` path that runs
    full Reset Recovery, a stale-CSW drain, and on a second fold a port power cycle (`mod.rs:8485`, `:8500`,
    `:8512-8517`).
12. **§3 u7 / C7** state after each recovery rung, as the code states it:
    `recover_bot_full`: Bulk-Only Mass Storage Reset (`mod.rs:9720`), CLEAR_FEATURE(HALT) on both pipes (`:9744`),
    `resync_bulk_ep` on both (`:9764-9765`); true only if all succeeded (`:9774`), else the endpoints are left
    wherever the failed step left them and an evidence line prints (`:9807-9811`).
    `rescue_ring_rebase`: Stop/Reset Endpoint, `TransferRing::reset` only for a pipe proven stopped, Set TR Dequeue to
    base with DCS=1 (`mod.rs:10031-10070`); no command that can disable an endpoint or change slot state
    (`:10005-10009`).
    `rescue_port_cycle`: PORTSC PP off, settle, PP on, settle; the settles drain the event ring, so the disconnect and
    reconnect are handled by `handle_port_status`, the slot is disposed and the device re-enumerates on a fresh slot
    (`mod.rs:10097-10102`, `:10142-10152`). Hub twin: ClearPortFeature/SetPortFeature(PORT_POWER) on the recorded hub
    port after two cross-checks, re-enumeration via the hub status-change path (`mod.rs:10239-10335`).
    Surrender: `bot_surrendered_slot = slot`, registry retraction against the ladder's entry generation, record
    released (`mod.rs:11239-11246`); every later transfer to that slot id is `NoDevice` until `bot_rescue_clear`
    (`mod.rs:11298-11300`) at disposal or the next bring-up (`mod.rs:12553`). Park: an identity-keyed account that
    refuses transfers and bring-up until a physical replug, with one automatic re-probe for a dead-ring park
    (`mod.rs:10712-10743`, `:11138-11140`).
13. **§3 u8** only the root-port path can dispose a slot inside a transfer. Hub-downstream teardown runs from the main
    loop's hub-change service, not from the pump (`mod.rs:10187-10193` "the main loop's `service_hub_changes` ->
    `service_one_hub_change` does the disconnect teardown"; body at `mod.rs:14860-14937`). Disposal during a recovery
    settle or resync is caught by the ladder abort latch (`mod.rs:11080-11087`, `:11411-11414`).
14. **§3 u8** a medium change inside a multi-slot reader is not a disconnect and is not re-probed. The census runs only
    at bring-up (`mod.rs:12630-12631`); a card inserted into an empty LUN is never published. A swapped card answers
    UNIT ATTENTION, which earns a plain retry (`mod.rs:7852`, `:7863`), and the retry reads the new card through the
    old published geometry; nothing in the driver retracts or republishes on 06/28 (spec: not-ready-to-ready, medium
    may have changed).
15. **§3 u11 / C11** disposal leaks rather than frees the rings, so a DMA after removal lands in driver-owned memory
    (`mod.rs:3185-3186` "core::mem::forget(r)"). The staging, CBW and CSW buffer fields are cleared
    (`mod.rs:3202-3204`); whether those allocations are freed is NOT MEASURED.
16. **§3 u12 / C12** the sense line prints on every CHECK CONDITION, not once per kind (`mod.rs:7850`); there is no
    first-of-kind latch in the driver.
17. **§3 irqstorage** `BlockOp` has no flush or barrier op (`irqstorage.rs:65-116`); a raw `Write` reports `req.len` on
    `Ok` (`irqstorage.rs:410` "Ok(()) => req.len as i32,").

## 3. NOT MEASURED items of §7 settled by these ranges

- "`drivers/xhci/mod.rs` outside §0's ranges, including the pump, `recover_bot_full`, the rescue ladder and the
  disconnect handler." Settled. Pump: `mod.rs:11503-11832` (budget = `hw_wait_budget() * bot_budget_scale`, cut by
  the dead-ring cap and clamped to the pass's remaining pump budget with a floor of `hw_wait_budget()`; returns
  `Err(Timeout)` at expiry and charges the device account). `recover_bot_full`: `mod.rs:9689-9817`. Ladder:
  `mod.rs:11358-11448` with rungs at `:10012`, `:10111`, `:10196`. Disconnect: `mod.rs:6302-6313` and
  `mod.rs:6327-6384` (root), `mod.rs:14860-14937` (hub). Device state after each rung: COMPLETE 12. In-flight
  transfer on removal: CONTRADICT 1.
- "`drivers/xhci/irqstorage.rs` 80-355 and 490-831." Settled: read whole. New facts in section 4 (FatFs cache, errno
  shape per op, no barrier op).
- Residue (implicit in u2): checked on every Passed CSW in the driver (`mod.rs:9011-9025`) except the fold path and the
  data-stall path (COMPLETE 1).
- Write-protect and SYNCHRONIZE CACHE: neither MODE SENSE nor SYNCHRONIZE CACHE is ever issued (CONFIRM 5, 16).
- Sense mapping: decoded to (key, ASC, ASCQ) at `mod.rs:7816`, printed, used only to choose retry or not, then dropped;
  the block layer sees only `CswStatus` (CONFIRM 12, 14, 21).

The QEMU, metal-value, SD, Orin/Pi handle, `tests.rs:3707`, `BlockError` census and `block.rs` items of §7 are not
touched by these ranges.

## 4. New facts the sheet does not have

**Write.**
- Every boot runs a WRITE(10) read-modify-write-restore on the primary USB disk, on both arches, from the deferred
  diagnostics pass: `mod.rs:13309-13311` "self.mission_write_selftest();". It is not gated on `handle_write_veto`
  (BP-storage-5) or on any knob in the lines read (`mod.rs:13398-13545`); it is gated only on a keep-out ceiling parsed
  from sector 0 (`mod.rs:13427-13446`). The restore is itself a WRITE(10) (`mod.rs:13550-13553`), and the "byte
  identical" verdict is a read-back the device may serve from its cache (`mod.rs:13534-13541`).
- A retried WRITE(10) re-sends the identical staged bytes; the sense fetch saves and restores the 18 bytes it overwrites
  (`mod.rs:7394-7405`, `:7804-7820`). After any `Err` the device may hold the first attempt's partial write; the
  contract's "Err means the range is unknown" (C3) matches this.

**Flush / barrier.** No flush, barrier or cache command exists in the driver or in irqstorage (CONFIRM 16, COMPLETE
17). A future SYNCHRONIZE CACHE is a no-data command and fits the existing `Direction::None` shape used by TEST UNIT
READY (`mod.rs:11922-11924`).

**Error kinds.**
- Driver-level vocabulary: `BotError { Timeout, Stall, BadCswSignature, TagMismatch, TransferError(u8), NoDevice,
  BadRequest, RingFull }` (`mod.rs:2717-2735`) plus `Ok` with `CswStatus { Passed, Failed, PhaseError, Unknown }`
  (`mod.rs:2713`).
- `BadRequest` is raised before anything is queued for `blocks == 0`, `blocks > STORAGE_MAX_BLOCKS`
  (`mod.rs:12018-12019`) or a CDB outside 1..=16 (`mod.rs:7422-7423`): a natural `BadLba`-class producer.
- `RingFull` is a transport refusal before anything is pushed (`mod.rs:8700-8704`, `:7983-8020`).
- Deferrals spelled `NoDevice` (COMPLETE 8) are the Busy class of C4 in substance: nothing issued, retry later.
- Out of range (05/21) and DATA PROTECT (key 7) skip the retry and return `Ok(Failed)` (`mod.rs:7852-7854`); 02/3A
  (empty slot) takes a pointless retry because key 0x2 is retried regardless of ASC (`mod.rs:7852`).
- A sense fetch that fails returns `Ok(failed)` with no sense at all (`mod.rs:7822-7825`, `:7837`).

**Timeouts.** Pump budget per wait as composed at `mod.rs:11513-11572`; the code's own comments give the first-attempt
budget as `budget=450000000` cycles, 8.34 s, and the clamped wait as 2.78 s on boot11 (`mod.rs:11543-11546`), and the
desktop pump throttle as "Two seconds" per pass (`mod.rs:10850`). The constant values were not read. A timed-out
expiry spends up to `BOT_EXPIRY_REPEEK_MS` more peeking before printing (`mod.rs:11662-11690`). Rescue back-off is
`BOT_RESCUE_BACKOFF_MS << min(streak-1, 3)` capped at `BOT_RESCUE_BACKOFF_MAX_MS` (`mod.rs:11397`), spent in a settle
that drains events (`mod.rs:11401`, `:9918-9927`).

**Hot removal.**
- Root-port removal mid-transfer: CONTRADICT 1 (panic hazard or full-budget timeout).
- Removal between transfers: the next addressed call meets `scsi_data_buffer = None` and returns `NoDevice` before
  anything is built (`mod.rs:11917-11918` via `mod.rs:12021`, `:12036`).
- irqstorage caches the mounted FAT geometry for the life of the service task and never drops it
  (`irqstorage.rs:358-361` "Cache the mounted volume's GEOMETRY across requests (the BPB fields are stable for the
  boot ...)", `:387-392`). After an unplug and a replug of a different stick, file ops (including `write_at`,
  `write_grow`, `delete_located`) run with the first stick's BPB against the second stick's sectors. Only a failed
  first mount leaves the cache empty and retried (`irqstorage.rs:389`).

**Locking.**
- Every BOT entry is `&mut self` on the controller; events, including Port Status Change and hub interrupt
  completions, are dispatched inline by whichever caller is pumping (`mod.rs:11623`, `:4217-4220`). Disposal therefore
  runs inside the context of whichever block-layer call holds the controller, and calls `unpublish_usb_geometry`
  from there (`mod.rs:6349`); how `block.rs` locks its registry against that is NOT MEASURED.
- The addressed API mutates `bot_lun` before issuing (`mod.rs:12222`, `:12234`); correctness relies on the caller's
  loan serialising the whole transaction (`mod.rs:12205-12207`).
- The recovery path sheds the block loan's preempt-off count before the ladder (`mod.rs:7717` "self.loan_shed_hook(true);")
  and at each pump wake (`mod.rs:11641`); the hook body was not read.
- irqstorage: one service task is the only submitter; `REQ_QUEUE` holds are IRQ-masked and O(1)
  (`irqstorage.rs:242-244`, `:373`); the service task is spawned only on a core free of other preemptible
  `XHCI_CONTROLLER` takers, else declined (`irqstorage.rs:619-626`).
- `BOT_SENSE_ACTIVE` and `USBLUN_CENSUS_ACTIVE` are driver-global atomics, not per slot (`mod.rs:7783`,
  `:12493-12497`).

**Attach report.**
- Bring-up order: SET_CONFIGURATION, up to 16 TEST UNIT READY attempts that proceed even if none passes
  (`mod.rs:12588-12606`), LUN census, INQUIRY, READ CAPACITY(10), publish (`mod.rs:12533-12777`).
- Data available today for C1 without new commands: block size and count (`mod.rs:12751-12753`), LUN
  (`mod.rs:12756`), vendor/product. Absent: removable (RMB unread, COMPLETE 4), write protect and cache (no MODE SENSE),
  capacity above 2 TiB (COMPLETE 5).
- Extra LUNs publish through the same decode (`mod.rs:12828-12877`).

## 5. Work list changes (§5), exact row edits

- **§3 table row C8**: USB cell `M (u8)` becomes `F (u8)`; note u8 gains: "a root-port disconnect consumed by the pump
  while a stage is pending disposes the slot under the transaction; a later completion for the awaited TRB reaches
  `unwrap()` on the dropped ring (`mod.rs:8754-8756`, `:8921`)". FAILS/ABSENT row for USB becomes `5 (C1, C2, C4, C5,
  C8)` / `0`.
- **§3 note u10**: replace "matched by TRB address and stage generation" with "matched by slot, DCI and TRB address,
  with a ring-membership check and a first-write latch (`mod.rs:4369-4438`); the generation is a log key only
  (`mod.rs:2760-2762`)".
- **§3 note u4**: replace "retries a transport fault once (`mod.rs:7718-7757`)" with "retries a transport fault once
  after Reset Recovery and up to twice more from the rescue ladder (`mod.rs:7718-7757`, `:11421`, `:11437`)".
- **§3 irqstorage bullet**: replace "and a path that does not resolve, is `EIO`" with "and an unresolved path on
  `ReadFile`/`WriteFile`/`Grow`, is `EIO`; `Stat`/`MkDir`/`RmDir`/`Delete`/`Rename`/`Create` already distinguish
  `ENOENT`/`ENOTDIR`/`EINVAL`/`EEXIST`/`EISDIR` (`irqstorage.rs:528-598`, `:801-830`)".
- **U1** change: "the block layer refuses a Passed CSW with non-zero residue on READ(10) (WRITE(10) is already refused
  in the driver, `mod.rs:8871`, `:9011-9025`), including the zero-data fold (`mod.rs:8825-8830`) and the IN
  data-stall-then-Passed path (`mod.rs:8888-8901`)". Observable gains a second `botfaultinject` case for the fold.
- **U2** change: append "`BotResult`'s fields are `pub` (`mod.rs:2739-2742`); make them private or add a constructor so
  the sense field is set only by the driver. The field is `Option`: a failed sense fetch (`mod.rs:7822-7825`) and the
  latched nested Failed (`mod.rs:7783-7785`) carry none. Skip the NOT READY retry when ASC = 0x3A (`mod.rs:7852`)."
- **U3** change: append "inserted in `bring_up_storage` after READ CAPACITY (`mod.rs:12693-12741`) and in
  `publish_extra_luns` (`mod.rs:12848`), under `BOT_SENSE_ACTIVE` as the TEST UNIT READY loop does
  (`mod.rs:12587`), so a device that refuses MODE SENSE is recorded `wp=? wce=?` and the bring-up continues".
- **U4** change: append "depends on U2: without it an ILLEGAL REQUEST answer is `Ok(Failed)` with the sense printed and
  dropped (`mod.rs:7852-7854`). A SYNCHRONIZE CACHE refused by the park or throttle (`NoDevice`, COMPLETE 8) answers
  `Busy`, never `Durable`."
- **U6** change: append "and the 512-byte constants in `publish_extra_luns` (`mod.rs:12848-12868`),
  `usbw_keepout_ceiling` (`mod.rs:13358-13362`) and `mission_write_selftest`/`restore_sector`
  (`mod.rs:13500-13553`)".
- **W0.10** change: append "and drop the cached `FatFs` when the USB publish generation changes
  (`irqstorage.rs:358-361`, `:387-392`)".
- **New U8** | a slot disposed while `bot_pending` names it ends the transaction with `NoDevice` instead of continuing:
  check the slot's rings after each `run_bot_stage` (replacing the `unwrap()`s at `mod.rs:8722`, `:8754-8756`,
  `:8921`) or defer disposal of the pending slot to the pump's exit | QEMU q35 usb-storage | `device_del` during a
  32 KiB READ(10) loop: no panic; the in-flight call returns `NoMedium` (after W0.2) or `Io`; `tests unplug` stays PASS |
- **New U9** | split `BotError::NoDevice`: a distinct variant for park, back-off, pass and throttle refusals
  (`mod.rs:7639`, `:10730`, `:10761`, `:10770`, `:10792`) mapped to `BlockError::Busy`; a gone device (no buffers,
  disposed, ladder abort) maps to `NoMedium` | QEMU q35 usb-storage with `botwedge` | a throttled read answers
  `Busy`/`-EAGAIN`; an unplugged one `NoMedium` |
- **New U10** | a Phase Error CSW runs `recover_bot_full` before returning (BOT 1.0, spec) instead of `Ok(r)`
  (`mod.rs:7684-7693`) | QEMU q35 with a `botfaultinject` phase-error case | `:: BOT: recover begin cause=PhaseError`
  then the next command passes |
- **New U11** | READ CAPACITY(16) when READ CAPACITY(10) answers last LBA 0xFFFFFFFF, or refuse publication
  (`mod.rs:11990`, `:12741`) | QEMU q35 usb-storage with a >2 TiB sparse image (availability NOT MEASURED) |
  `[usb] lun=… rc16 blocks=<n>` or `refused` |
- **New U12** | gate `mission_write_selftest` on `handle_write_veto` for the USB handle (BP-storage-5) or behind a
  default-off knob (`mod.rs:13311`) | QEMU q35 usb-storage with the read-only posture | `[usbw] scratch skipped:
  posture=<why>`; no WRITE(10) on the wire |
- **New U13** | UNIT ATTENTION 06/28 on a published LUN retracts that LUN and re-runs its probe instead of retrying into
  the new medium (`mod.rs:7852`, `:12396-12466`) | METAL (bench multi-slot reader, card swap) | `:: BLK: removed …`
  then a fresh `USBREG: publish` with the new geometry |
