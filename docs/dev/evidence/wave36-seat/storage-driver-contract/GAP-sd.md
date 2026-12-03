# GAP-sd: the two SD drivers read whole, against STORAGE-DRIVER-CONTRACT.md

Tree: `/root/unaos-bench/scratch/cloud/wave36/rev-trunk` at `99a98dab6`. Anchors are `path:line` relative to
`unaos/crates/kernel/src/`. Nothing was built, run or changed. Only this file was written.

## 1. Ranges read in full

Read line by line with the Read tool, in consecutive chunks, nothing skipped:

- `STORAGE-DRIVER-CONTRACT.md` 1-645 (the whole sheet; it is 645 lines, not 644).
- `drivers/sdhc.rs` 1-450, 451-900, 901-1350, 1351-1800, 1801-2250, 2251-2650, 2651-3050, 3051-3500,
  3501-3950, 3951-4341. That is the whole file (4340 lines of text plus the final newline line).
- `arch/aarch64/sdmmc_tegra.rs` 1-450, 451-900, 901-1350, 1351-1800, 1801-2250, 2251-2700, 2701-3150,
  3151-3550, 3551-3862. That is the whole file.

Nothing else was read. Every statement below about `drivers/block.rs`, `fs/`, `install/` or any other file is
NOT MEASURED unless it quotes one of the two driver files.

## 2. Sheet statements, verdict by verdict

Counts: CONFIRM 25, CONTRADICT 4, COMPLETE 16.

### 2.1 CONTRADICT

**C-1. §3 note s7 (SDHC C7 = M): "every failed data phase runs `abort_data_transfer`".** The single-block
read `read_block_512` does not. Its two data-phase timeouts return with no reset and no abort, and its R1
refusal returns with no abort:
- `drivers/sdhc.rs:1550-1554`: `if !wait_ms(DATA_TIMEOUT_MS, || { ... INT_BUF_READ_READY | INT_ERR_ANY ... }) { return Err(BlockError::Io); }`
- `drivers/sdhc.rs:1578-1582`: the Transfer Complete timeout, the same bare `return Err(BlockError::Io);`
- `drivers/sdhc.rs:1544`: `r1_check(base, "cmd17 read").map_err(|_| BlockError::Io)?;`
The error-bit exits do call `reset_cmd_dat` (`:1556-1559`, `:1585-1588`), not `abort_data_transfer`. The
controller is not left wedged forever: the next `send_command` meets a busy line, resets CMD/DAT and fails
(`drivers/sdhc.rs:803-809`, `reset_cmd_dat(base); return Err(0);`), so one timeout costs the next command too.
The multi-block PIO, ADMA2, CMD24 and CMD25 paths do match the sheet. Whether `drivers/block.rs` reaches
`read_block_512` (via `read_block_sdhc`) is NOT MEASURED; the driver's own comment says the handle is
"reached through `read_block_sdhc`" (`drivers/sdhc.rs:978-980`). If it is, the C7 cell for SDHC is M only for
the counted paths.

**C-2. §3 note s12 (SDHC C12 = M): "every failure path prints the raw interrupt status
(`sdhc.rs:2789-2915`)".** True of the write paths, false of `read_block_512`, which prints nothing on any exit
except the R1 line inside `r1_check`:
- `drivers/sdhc.rs:1534-1540`: `send_command(...).map_err(|_| BlockError::Io)?;` (the raw word is dropped unprinted)
- `drivers/sdhc.rs:1553`, `:1559`, `:1581`, `:1587`: four `return Err(BlockError::Io);` with no line.
If the block layer reaches `read_block_512` (NOT MEASURED), the SDHC C12 cell is F.

**C-3. §3 note s11 anchor: "ADMA2 reads land in a driver-owned bounce (`sdhc.rs:72-74`, `:2685-2699`)".** Lines
2685-2699 are the write-path rationale for choosing PIO, not the bounce. The bounce is
`drivers/sdhc.rs:1818-1826` ("DMA lands **only** here and is then copied to the caller") and the copy-out is
`drivers/sdhc.rs:2196`: `dma_copy_out(bounce, &mut buf[..n]);`. The cell (M) stands; the anchor is wrong.

**C-4. §5 row T5 ("removal: card-inserted at transfer start, retract the handle").** On this controller
Present State bit 16 (Card Inserted) is a constant 1, so a transfer-start check of it can never fire:
- `arch/aarch64/sdmmc_tegra.rs:720-721`: "On THIS controller bit 16 is a constant 1 (see `ST_CARD_DETECT_PIN`), so step 4 has never once refused"
- `arch/aarch64/sdmmc_tegra.rs:430-435`: the render12 capture with bit 16 = 1 and bit 18 = 0 on an empty slot.
Bit 18 (Card Detect Pin Level) is "UNPROVEN" with a card seated (`:441`), and the board's own detect is the
DTB `cd-gpios`, which "needs a Tegra GPIO driver this kernel does not yet have" (`:443-444`). T5 as written
cannot be cut; see §5 for the edit.

### 2.2 CONFIRM

1. §1 LAWS paragraph, the Tegra no-op flush comment at `sdmmc_tegra.rs:2141-2148`. `arch/aarch64/sdmmc_tegra.rs:2141`: "LOAD-BEARING NO-OP ... every write below is SYNCHRONOUS-TO-MEDIUM"; body `Ok(())` at `:2149-2151`.
2. §3 s1, SDHC published with count and addressing. `drivers/sdhc.rs:3406`: `crate::drivers::block::register_sdhc(num_blocks, block_addressed);` (only those two values cross the seam).
3. §3 s2, range checks and full drain. `drivers/sdhc.rs:1513-1514` `if lba >= card.num_blocks { return Err(BlockError::BadLba); }`; `:1708-1709`; drain of all 128 words even for a short caller buffer at `:1563-1576`.
4. §3 s3, CMD24/CMD25 then busy wait then CMD13 with error mask and `tran` + READY_FOR_DATA. `drivers/sdhc.rs:2873-2916` and `:3746-3790`; `:2909` `if r1_state(r1) != R1_STATE_TRAN || r1 & R1_READY_FOR_DATA == 0 {`.
5. §3 s4, write-protect switch, CSD and R1 WP_VIOLATION/OUT_OF_RANGE all `Io`, no `Busy`, no `NoMedium`. `drivers/sdhc.rs:2762`, `:2771`, `:3631`, `:3640` each `return Err(BlockError::Io);` after the REFUSED line; R1 at `:2799-2802`; CMD13 error mask at `:2900-2905`, `:3772-3778`. The file produces only `NotReady`, `BadLba` and `Io`.
6. §3 s5, no SD cache enable. No CMD48, CMD49 or CMD6 appears anywhere in `drivers/sdhc.rs` (read whole); high speed via CMD6 is "not attempted this milestone" (`:284-285`).
7. §3 s6, one transfer under `CARD`. Every data path takes `card_lock()` once and issues one command sequence (`drivers/sdhc.rs:1511`, `:1678`, `:2205`, `:2624`, `:2747`, `:3597`).
8. §3 s8, card-detect only at bring-up, `INT_CARD_REMOVE` never handled, handle never retracted. `drivers/sdhc.rs:222` declares it and no other line uses it; `CARD` is set once at `:3357` and never set to `None`.
9. §3 s9, `card_lock` is a blocking `CARD.lock()` inside preempt-off spans; no `Busy`. `drivers/sdhc.rs:4235`: `let guard = CARD.lock();` with no try-path; spans at `:1510`, `:1677`, `:2204`, `:2611`, `:2746`, `:3596`.
10. §3 s10, polled, Signal Enable 0. `drivers/sdhc.rs:553`: `w32(base, REG_INT_SIGNAL_EN, 0x0000_0000);` (the sheet's `:4290-4294` is the comment that says so).
11. §3 t1, Tegra published with count and addressing. `arch/aarch64/sdmmc_tegra.rs:1272`: `register_tegra_sd(card.num_blocks, card.block_addressing)`.
12. §3 t2, range check, checked argument, counted reads loop. `arch/aarch64/sdmmc_tegra.rs:1224-1225`, `:1157-1165`, `:1249-1252`.
13. §3 t3, CMD24 then DAT0 release under 200 ms, no CMD13. `arch/aarch64/sdmmc_tegra.rs:3806`: `if !wait_clear(base, STATUS, ST_DAT_INHIBIT, DATA_TIMEOUT_MS) {` with `DATA_TIMEOUT_MS: u64 = 200` at `:499`; no CMD13 follows (`:3810` `true`).
14. §3 t4, every failure `false` then `Io`; R1 WP_VIOLATION `Io`. `arch/aarch64/sdmmc_tegra.rs:1228-1230`, `:3829-3831`, R1 at `:3778-3782`.
15. §3 t5, no barrier operation; DAT0 wait means completed writes landed; programming errors unseen. `arch/aarch64/sdmmc_tegra.rs:3803-3810`.
16. §3 t6, one transfer under `SD_BLK` (block paths). `arch/aarch64/sdmmc_tegra.rs:1222`, `:3822`.
17. §3 t7, `send_command` returns the interrupt word with no reset; read/write primitives return with no reset and no CMD12; SRST_CMD/SRST_DAT defined and unused on those paths. `arch/aarch64/sdmmc_tegra.rs:565-577` (three `return Err(...)` with no reset), `:1174-1202`, `:3773-3808`; bits at `:462-463`.
18. §3 t8, card-inserted read at identify only. `arch/aarch64/sdmmc_tegra.rs:708-709`.
19. §3 t9, `SD_BLK` is a plain `Mutex` held across the transfer; `tegra_sd_card_blocks` takes it. `arch/aarch64/sdmmc_tegra.rs:1146`, `:1211`.
20. §3 t11, PIO. Every Tegra data path moves words through `DATA` (`arch/aarch64/sdmmc_tegra.rs:1189-1193`, `:3788-3792`); no DMA register is written in the file.
21. §3 t12, every block-path failure prints an `SDBLK:` line. `arch/aarch64/sdmmc_tegra.rs:1159`, `:1176`, `:1181`, `:1185`, `:1195`, `:1201`, `:3758`, `:3775`, `:3780`, `:3784`, `:3794`, `:3800`, `:3807`.
22. §3 flush table, SDHC row. `drivers/sdhc.rs:2869-2917`; no flush entry point exists in the file.
23. §3 flush table, Tegra row. `arch/aarch64/sdmmc_tegra.rs:3803-3810`.
24. §6 O2, the SD cache is never enabled. Neither file contains CMD6, CMD48 or CMD49 (both read whole).
25. §4 handle list, `Sdhc (x86 sdhcblk)` and `SdMmc (tegra+sdmmc)`. Registration of the first is `#[cfg(feature = "sdhcblk")]` at `drivers/sdhc.rs:3403-3406`; the Tegra file is `#![cfg(feature = "sdmmc")]` (`arch/aarch64/sdmmc_tegra.rs:70`) and registers under `tegra` (`:359-360`, `:1272`).

### 2.3 COMPLETE

1. §3 s1 (C1). The driver already holds two attach-report fields it never reports. The CSD write-protect bits are decoded and stored (`drivers/sdhc.rs:1332-1333`, kept in `SdCard` at `:957-959`); the slot type is decoded from Capabilities[31:30] as `removable` / `embedded` / `shared-bus` (`:478-483`) and only printed (`:484-491`). `register_sdhc` receives neither (`:3406`).
2. §3 s1 posture name. The driver's own header names the posture function `drivers::block::sdhc_write_veto` (`drivers/sdhc.rs:107-109`); the sheet names `sdhc_rw_gate`. Which name exists in `block.rs` is NOT MEASURED.
3. §3 s2 shape cases. `read_blocks_512` answers `Ok(0)` for `count == 0` (`drivers/sdhc.rs:2612-2614`); `write_block_512` accepts a buffer shorter than 512 and zero-pads the block (`:2832-2835`, "Bytes past a short `buf` are zero"), which C3's "same shape rules as C2" forbids. The Tegra write refuses a short buffer instead (`arch/aarch64/sdmmc_tegra.rs:3819-3821`).
4. §3 s4 shape errors. Count and short-buffer refusals are `Io` with nothing issued (`drivers/sdhc.rs:1691-1707`, `:2616-2622`, `:3600-3616`, ADMA `:2119-2130`); C4 reserves `Io` for "the command was issued and failed". Same on Tegra (`arch/aarch64/sdmmc_tegra.rs:1219-1221`, `:1246-1248`).
5. §3 s7 recovery limits. `reset_cmd_dat` discards its own completion result (`drivers/sdhc.rs:538-543`, `let _ = wait_ms(...)`), and `abort_data_transfer` discards the CMD12 result (`:1662`, `let _ = send_command(...)`). After a programming-busy timeout the abort's CMD12 meets a still-busy DAT line, so its `send_command` fails at the inhibit wait and resets the host (`:803-809`); the card is left in whatever state it was programming in. The sheet's "card's data state closed" holds for a data-phase abort, not for a busy timeout.
6. §3 s9 hold length. The spin bound is the holder's deadlines, and for a counted write those are large: every wait in `write_blocks_512` uses `mb_write_budget_ms(count) = PROG_BUSY_TIMEOUT_MS * count` (`drivers/sdhc.rs:3552-3554`), applied per block to Buffer Write Ready (`:3680`), then to Transfer Complete (`:3716`) and DAT0 (`:3746`). At `MB_MAX_BLOCKS = 64` (`:1605`) each wait may run 32 s. Contenders include nine one-field reads that take `CARD.lock()` masked (`:982`, `:987`, `:993`, `:999`, `:1013`, `:2215`, `:3357`, `:3405`, `:4281`), and the file records them as owed (`:4296`, "PREEMPTOFF-SDHCFIELDS (the nine one-field CARD reads)").
7. §3 s10 anchor. The Signal Enable write is `drivers/sdhc.rs:551-555` (`arm_polled_status`), called once at bring-up (`:3319`).
8. §3 t1 (C1). The DTB `non-removable` property and `cd-gpios` presence are decoded per candidate (`arch/aarch64/sdmmc_tegra.rs:2906-2907`) and printed (`:2910-2919`), then dropped (`:2951`, `let _ = (pick.enabled, pick.removable);`). That is the source for C1's `removable`.
9. §3 t3 scope. Every Tegra writer has the same shape: the armed CMD24 `write_block_at` waits DAT0 for 200 ms with no CMD13 (`arch/aarch64/sdmmc_tegra.rs:1419`); only the `sdmmcwrite` probe uses a 500 ms programming bound (`:3400`, `:3630`), and it also has no CMD13. See §3 below for CMD25.
10. §3 t4 collapse point. The Tegra primitives return `bool` (`arch/aarch64/sdmmc_tegra.rs:1151`, `:3752`) and print, then drop, the R1 or interrupt word; the kind is collapsed to `Io` inside the driver at `:1228-1230` (read) and `:3829-3831` (write), before `drivers/block.rs` sees it. The install path collapses to `InstallError::Io` (`:1822`, `:1845`) and then to a formatted `unafs::storage::Error::Io` string (`:2119-2121`, `:2132-2134`). Only `write_block_probe` returns the step and the register (`:3583`, `Result<u64, (&'static str, u32)>`).
11. §3 t5. The flush comment's "synchronous to medium" rests on a 200 ms DAT0 bound and no CMD13 (`arch/aarch64/sdmmc_tegra.rs:2142-2146`, `:1419`, `:1770`). The SD cache function is also never enabled on Tegra: no CMD6, CMD48 or CMD49 in the file.
12. §3 t7. A working CMD/DAT reset already exists in the file: `reset_cmd_dat` (`arch/aarch64/sdmmc_tegra.rs:3200-3220`) sets both SRST bits, waits under `RESET_TIMEOUT_MS`, clears status, and witnesses a bus left non-idle (`:3214-3218`). It is used by the identification ladder (`:820`, `:3251`, `:3273`) and by `write_block_probe` (`:3596`, `:3605`, `:3611`, `:3621`, `:3627`), not by the block or install paths.
13. §3 t8. Bit 16 is a constant 1 on this controller (`arch/aarch64/sdmmc_tegra.rs:720-721`), so the identify check at `:709` never refuses; an empty slot is detected only by CMD8 silence when bit 18 reads 0 (`:766`, `:827-833`).
14. §3 t9 coverage. The install and UnaFS-format writers take no lock: `SdInstallTarget` holds a `base` and a `&Card` (`arch/aarch64/sdmmc_tegra.rs:1783-1786`) and its `write_sectors` calls `write_blocks_at` / `write_block_at` directly (`:1836-1843`), while the block backend was already published (`:3139`, before the install is stashed at `:3157`). The `sdmmcwrite` probe holds `SD_BLK` across its whole run (`:3643`). The counted block read takes and drops `SD_BLK` once per sector (`:1249-1252` calling `:1222`).
15. §3 t10 anchor. `IRPT_EN` is written 0 at `arch/aarch64/sdmmc_tegra.rs:692` (`:383` is the constant).
16. §6 O9. `resolve_microsd` prefers an enabled removable node and falls back to the first enabled one, removable or not (`arch/aarch64/sdmmc_tegra.rs:2931-2944`, "Fall back to the first enabled instance"). On a DTB with no enabled removable node it would run the SD ladder against `sdmmc4`; an eMMC does not answer ACMD41 and the ladder stops (`:891`). "No eMMC is driven" holds in effect, by the ladder, not by the selection.

## 3. NOT MEASURED items of §7 that these ranges settle

**"`arch/aarch64/sdmmc_tegra.rs` identify, the armed ladders, the installer and UnaFS format paths, including
whether `write_blocks_at` (CMD25) waits for programming."** Settled:
- `write_blocks_at` (CMD25, `install_target` only) waits for DAT0 release once, after the auto-CMD12, under
  `DATA_TIMEOUT_MS` = 200 ms for the whole run, not scaled by block count
  (`arch/aarch64/sdmmc_tegra.rs:1770`: `if !wait_clear(base, STATUS, ST_DAT_INHIBIT, DATA_TIMEOUT_MS) {`). It
  issues no CMD13, so a programming-phase failure returns `true`. Between blocks it waits Buffer Write Ready
  under the same 200 ms (`:1745`), so a card that holds busy between blocks for a legal 250 ms is convicted.
- On any failure it returns `false` with no CMD12 and no CMD/DAT reset (`:1735-1773`). A failure before the
  block count is reached means the auto-CMD12 never fires, so the card is left in `rcv`; nothing in the install
  path closes it.
- Callers: `SdInstallTarget::write_sectors` (`:1829-1850`), which serves the GPT writer, the ESP zero pass
  (`:2497-2499`), the FAT32 format (`:2506`), the tree clone (`:2526-2549`) and the UnaFS format through
  `SdUnafsDevice::write_block` / `write_sector_in_block` (`:2124-2182`, format at `:2279`). Every failure
  becomes `InstallError::Io`.
- Identify: CMD0, CMD8 (timeout is the v1.x branch, with a CMD/DAT reset, `:815-835`), CMD55/ACMD41 with up to
  8 unanswered rounds inside 1000 ms (`:873-911`), CMD2, CMD3, CMD9 through the pure CSD decode (`:935-941`),
  the CSD v2 with byte-addressing refusal (`:973-979`), CMD7, CMD16, 25 MHz. Every rung failure is named and
  resets CMD/DAT (`:3259-3276`).
- The armed CMD24 ladder (`sdmmc_arm`, `:1458-1561`) stashes, writes, verifies and restores the last LBA,
  refusing on GPT; its writer waits DAT0 200 ms, no CMD13 (`:1419`).

**"`drivers/sdhc.rs` identification, ADMA2, self-tests and the write census (outside the ranges in §0)."**
Settled:
- Identification (`drivers/sdhc.rs:1043-1497`) refuses rather than publishes on every unresolved read: CMD8 echo
  mismatch, CCS versus CSD structure, CMD8 versus CSD v2, zero blocks, unknown CSD structure.
- ADMA2 is read-only, allocated once and never freed (`:2003-2017`), refused by name above 4 GiB (`:2030-2036`),
  latched `Faulted` on the first live failure with a printed PIO fallback (`:2642-2652`). Writes never use it
  (`:2685-2710`).
- Self-tests run at bring-up before registration (`:3361-3375`); the write self-tests write only a proven-blank
  scratch sector outside every partition and restore it (`:3148-3304`, `:3911-4031`).
- The write census (`:4043-4146`) counts calls, blocks, CMD25s, errors and busy time; `ERRS` counts failed writes
  (`:4090`) and `:: SDHCWR: ... -> PASS|FAIL ::` prints once per burst (`:4127-4131`).

## 4. New facts the sheet does not have

**Write and durability**
- N1. SDHC programming bound scales with the transfer: `mb_write_budget_ms(count)` = 500 ms x count
  (`drivers/sdhc.rs:3552-3554`), and `wait_prog_busy_ms` measures the DAT0 window (`:3568-3575`), returned as
  `Ok(busy_ms)` (`:3791`). Tegra has no scaled bound anywhere.
- N2. Two comments inside `drivers/sdhc.rs` disagree about the block-layer write: `:3467-3469` says
  "`drivers::block::write_blocks_sdhc` still LOOPS `write_block_512`", while `:4036-4038` says "the counted write
  already rides ONE CMD25 per 32 KiB (SDHCPOST)". Which is true is a `block.rs` fact, NOT MEASURED. One of the two
  comments is stale.
- N3. Two Tegra comments say the block layer's Tegra write "REFUSE[S] unconditionally, in every cfg"
  (`arch/aarch64/sdmmc_tegra.rs:1120-1122`, `:1864-1866`); the `sdwrite` section says
  "`drivers::block::tegra_sd_write_through` calls" `tegra_sd_write_block_512` (`:3813`). The first two are stale
  under `sdwrite`, or the third names a caller that does not exist; `block.rs` decides (NOT MEASURED).
- N4. Both drivers set the controller's own data timeout to maximum so software bounds decide:
  `drivers/sdhc.rs:646` (`w8(base, REG_TIMEOUT_CONTROL, 0x0E);`), `arch/aarch64/sdmmc_tegra.rs:620`
  (`c1 |= 0xe << 16; // DATA_TOUNIT = max`).

**Error kinds**
- N5. SDHC collapses every card and controller verdict to `Io` inside the driver: `send_command` returns the raw
  interrupt word and every data-path caller maps it with `map_err(|_| BlockError::Io)` or prints it and returns
  `Io` (`drivers/sdhc.rs:1540`, `:1544`, `:1729`, `:2794`, `:2802`); `r1_check` returns the R1 word
  (`:854-860`) and no caller keeps it. A typed-error change (S2) must thread `Err(r1)` and `Err(int)` out, not
  re-read registers after the fact.
- N6. Tegra waits for Buffer Read/Write Ready without the error mask on the block and armed paths, so a
  controller error during that phase is seen only as a 200 ms timeout: `arch/aarch64/sdmmc_tegra.rs:1184`
  (`wait_set(base, INTERRUPT, INT_READ_RDY, DATA_TIMEOUT_MS)`), `:1395`, `:1680`, `:1745`, `:3783`. The probe
  includes the mask (`:3603`), and SDHC always does (`drivers/sdhc.rs:1551`, `:2810`).
- N7. Neither driver produces `Busy`, `NoMedium` or `WriteProtected`. SDHC produces `NotReady`, `BadLba`, `Io`;
  Tegra the same.

**Timeouts and controller state**
- N8. Tegra block paths never reset after a failed data phase, and `send_command` does not reset when its entry
  wait finds the lines inhibited (`arch/aarch64/sdmmc_tegra.rs:565-567`). Reading the code, an abandoned data
  phase that leaves DAT Inhibit set is cleared by nothing on the block path, so every later block command fails
  at that entry wait until a reboot. This is an inference from the code, not a measurement.
- N9. SDHC timeout constants: `CMD_TIMEOUT_MS` 100, `DATA_TIMEOUT_MS` 200 (reads), `PROG_BUSY_TIMEOUT_MS` 500,
  `RESET_TIMEOUT_MS` 100, `ACMD41_TIMEOUT_MS` 1000 (`drivers/sdhc.rs:258-279`). Tegra: 100, 1000, 100, 100, 200
  (`arch/aarch64/sdmmc_tegra.rs:495-499`), plus `PROG_TIMEOUT_MS` 500 in the probe only (`:3400`). Every wait in
  both files is bounded.

**Hot removal**
- N10. On SDHC every Status Enable bit is set (`drivers/sdhc.rs:552`), so a card removal latches
  `INT_CARD_REMOVE` in Interrupt Status, but every command first writes `0xFFFF_FFFF` to clear stale status
  (`:812`, `:1527`, `:1716`, `:2152`, `:2776`, `:3647`), erasing the latched removal before anything reads it.
  Present State bits 16 and 17 are the usable signal, and bit 16 is "Only defined while `PS_CARD_STABLE` reads 1"
  (`:178-181`).
- N11. Tegra Present State bit 16 is constant, bit 18 unproven, and the board detect is a GPIO
  (`arch/aarch64/sdmmc_tegra.rs:428-449`). `SD_BLK` is set at `:1267` and cleared only when registration is
  refused (`:1275`).

**Locking**
- N12. `CARD.lock()` in `drivers/sdhc.rs` can never answer `Busy`: the only take is the blocking `CARD.lock()`
  (`:4235` for data paths and the nine field reads listed in §2.3 item 6); the poison check after it recovers a
  dead holder with `abort_data_transfer` and still hands back the guard (`:4236-4245`). The data spans are
  preempt-off with interrupts as the caller had them (`:4290-4295`); the field reads are masked.
- N13. Tegra has three lock regimes for one controller: `SD_BLK` per sector for block reads and writes
  (`arch/aarch64/sdmmc_tegra.rs:1222`, `:3822`), `SD_BLK` for the whole probe (`:3643`), and no lock for the
  install and UnaFS-format writers (`:1783-1851`), which run after the block backend is published (`:3139`).
  Whether a block-layer reader can run while the deferred install writes is NOT MEASURED (boot ordering lives
  outside these files).

**Attach report**
- N14. Inputs for C1 that already exist: SDHC CSD write-protect (`drivers/sdhc.rs:957-959`), the live switch
  (`card_write_protected`, `:1012-1016`), the Capabilities slot type (`:478-483`); Tegra DTB removable flag
  (`arch/aarch64/sdmmc_tegra.rs:2906`). Tegra decodes no write-protect at all: no CSD WP bits and no switch read
  in the file.

## 5. Changes this forces in the work list (§5), as row edits

**S1** (replace the change cell): "`card_lock` and the nine one-field `CARD.lock()` reads
(`drivers/sdhc.rs:982-1015`, `:2215`, `:3357`, `:3405`, `:4281`) become one bounded take that answers `Busy`
(emmc2's claim/loan shape), keeping the poison recovery (`:4234-4246`); the contender bound is stated against
the holder's worst case, which for a 64-block write is 32 s per wait (`:3552-3554`)." Observable unchanged.

**S2** (replace the change cell): "typed errors, carrying the raw word out of `send_command` / `r1_check` instead
of `map_err(|_| Io)` (`:1540`, `:1544`, `:2794-2802`, `:3659-3671`): switch, CSD and R1 WP_VIOLATION are
`WriteProtected`; R1 OUT_OF_RANGE / ADDRESS_ERROR are `BadLba`; count and short-buffer refusals
(`:1691-1707`, `:2616-2622`, `:3600-3616`) are `BadLba`, never `Io`; `write_block_512` refuses a short buffer
instead of zero-padding (`:2832-2835`); Present State card-inserted = 0 with card-stable = 1 at transfer start
is `NoMedium`."

**S3** (append to the change cell): "Detection reads Present State bits 16 and 17 before the stale-status clear;
`INT_CARD_REMOVE` cannot be used as latched because every command clears it first (`:812`, `:1527`)."

**S4** (replace the change cell): "attach report: `write_cache=Some(false)`, `barrier=Durable`,
`read_only` from `handle_write_veto` plus the CSD bits (`:957-959`), `removable` from Capabilities slot type
(`:478-483`: removable = 1, embedded = 0)."

**New S5** | `read_block_512`'s timeout and error exits (`:1550-1559`, `:1578-1588`) run `reset_cmd_dat` and print
the raw interrupt word once per kind, as the counted paths do | QEMU q35 sdhci with a forced-timeout knob |
the forced CMD17 timeout prints `[sdhc] cmd17 ... TIMEOUT int=` and the next read succeeds without a failed
command between.

**T1** (append): "The install and UnaFS-format writers (`SdInstallTarget`, `arch/aarch64/sdmmc_tegra.rs:1783-1851`)
and the `sdmmcwrite` probe (`:3643`) take the same claim; today the installer takes no lock."

**T2** (replace the change cell): "every writer, not only `write_block_rw`: `write_block_rw` (`:3806`),
`write_block_at` (`:1419`) and `write_blocks_at` (`:1745`, `:1770`) gain CMD13 after DAT0 release with the
error-mask and `tran` checks; the DAT0 and between-block bounds become 500 ms per block, scaled by the block
count for CMD25 (SDHC's `mb_write_budget_ms` shape, `drivers/sdhc.rs:3552-3554`); the no-op flush comment
(`:2141-2148`) is updated to cite CMD13."

**T3** (replace the change cell): "error paths call the existing `reset_cmd_dat` (`:3200-3220`, already used by
identify and the probe) and, for CMD18/CMD25 failures before the block count is reached (`:1680-1682`,
`:1745-1747`), issue CMD12 first; `send_command`'s inhibit-timeout exit (`:565-567`) resets as SDHC's does
(`drivers/sdhc.rs:803-809`); the Ready waits include `INT_ERR_ANY` (`:1184`, `:1395`, `:1680`, `:1745`, `:3783`)."

**T4** (append): "Precondition: the primitives return the step and register (`write_block_probe`'s
`Result<u64, (&str, u32)>` shape, `:3583`) instead of `bool`, so the decoder has an input."

**T5** (replace the row): change: "removal: blocked on a Tegra GPIO driver for `cd-gpios`
(`:443-444`); Present State bit 16 is a constant 1 on this controller (`:720-721`) and bit 18 is unproven
(`:441`). Interim, as O6: a command timeout after T3's reset also fails is `NoMedium` and retracts the handle." |
test kind: METAL (jetson) | observable: "one seated boot prints bit 18 = 1 (`:731-739`) before any bit-18 gate
is cut; pull the card: `NoMedium`, retraction line, `-ENODEV`."

**New T6** | attach report: `removable` from the DTB `non-removable` flag (`:2906`), `read_only` from
`handle_write_veto` (Tegra decodes no CSD write-protect today), `write_cache=Some(false)`, `barrier=Durable`
only after T2 | CHECK + METAL (jetson) | the attach line.

**Table note** (§3 SDHC column): C7 and C12 stay M only if `drivers/block.rs` does not reach `read_block_512`;
otherwise both become F until S5 lands. Which function `read_block_sdhc` calls is NOT MEASURED.
