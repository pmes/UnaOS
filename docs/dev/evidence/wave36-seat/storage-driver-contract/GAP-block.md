# GAP-block: drivers/block.rs ranges the sheet did not read, measured against STORAGE-DRIVER-CONTRACT.md

Tree: `/root/unaos-bench/scratch/cloud/wave36/rev-trunk` at `99a98dab6`. Read-only. Anchors are relative to
`unaos/crates/kernel/src/` unless they start with `unaos/` or `handlers/`. Nothing was built or run.

## 1. Ranges read in full (Read tool, consecutive chunks)

- The sheet `STORAGE-DRIVER-CONTRACT.md` 1-645, whole.
- `drivers/block.rs` 250-555, 1005-1340, 2040-2269, 2270-2500, 2940-3175, 4255-4574, 4575-4894, 4895-5214,
  5215-5519 (end of file at 5519). That is all five assigned ranges, with no gaps.
- `drivers/block.rs` 30-56 and 130-141 were also read, for the census and the trait question.
- Census sites, read around each match: `drivers/xhci/ptp.rs` 1850-1870; `fs/fat.rs` 800-812, 836-852;
  `fs/unafs.rs` 278-340, 2805-2822; `install/mod.rs` 232-256; `install/pi.rs` 90-114; `fs/exfat.rs` 50-58;
  `shell.rs` 6902-6912; `arch/aarch64/ga10b_fw.rs` 200-215 (alias check).
- Trait question: `tests.rs` 3688-3760; `unaos/libs/fs/unafs/src/storage.rs` 125-165.
- Searched only (grep): `BlockError::` and `Denied` across `unaos/crates/kernel/src`; `impl ... BlockDevice for`
  across the whole tree; `"unplug"` in the kernel crate.

Everything else is NOT MEASURED by this reader.

## 2. Sheet statements in sections 2 to 5 that these ranges confirm, contradict or complete

Count: CONFIRM 6, CONTRADICT 1, COMPLETE 12.

### CONTRADICT

**X1. Section 3, u9 (USB, C9 = M): "the block layer's loan is held preempt-off with the holder's CPU published; a
masked contender spins at most `LOAN_MASKED_WAIT_MS` = 10 on a running holder on another CPU, else `Busy`".**
This is true only on x86, and only for a loan that has not been shed and is not a PTP hold.
- aarch64 takes no preempt-off count and publishes no holder: `block.rs:4338-4342` "the aarch64 take is the plain
  claim (no preempt-off count there yet: PREEMPTOFF-ARM)". A masked aarch64 claimant gets `Busy` at once:
  `block.rs:4389-4393` "aarch64 keeps WEDGE-8's at-once refusal for a masked claimant (PREEMPTOFF-ARM owed)".
- On x86 a block loan held in a failing BOT wait gives up its preempt-off count and its publication once it is
  `LOAN_MASKED_WAIT_MS` old: `block.rs:4776-4796` (`xhci_loan_shed`), described at `:4736-4748`: "The holder KEEPS
  the claim and is preemptible as before Z62; a masked claimant answers `Busy` at once (unpublished holder)".
- PTP/MTP holds (camera, ptpfs, MTP transport) take the same loan claim-only, with no preempt-off and no
  publication, for "seconds to minutes": `block.rs:4471-4478`, `:4483-4497`.
- Verdict for the table: C9 for USB is M on x86 and F on aarch64 against C9's "preempt-off for the hold". The
  "masked caller never waits on a preemptible holder" half holds on both arches, since an unpublished holder
  gets `Busy` at once (`block.rs:4364-4367`).

### CONFIRM

- **C1. Section 3, u9: `LOAN_MASKED_WAIT_MS` = 10.** `block.rs:4297` `pub const LOAN_MASKED_WAIT_MS: u64 = 10;`.
- **C2. Section 3, u8: "a generation guard and bump"; "later calls answer `NotReady`".** `block.rs:2969-2973`: "a
  STALE retraction is refused and QUIET ... the retraction steps the counter"; the fixture checks this at
  `:3003-3008`. For later calls, `block.rs:2353-2356`: "if the disk goes away, (2) fails the next access with
  `NotReady`".
- **C3. Section 3, a3: "writes only through a grant".** `block.rs:3161-3168`: "[`write_sectors_granted`] is the ONE
  caller of `drivers::ahci::write_block_at` ... [`write_block_ahci`], [`write_block_ahci_port`] and
  [`write_blocks_ahci_port`] still return `NotReady`".
- **C4. Section 4, Handles: `Global, Usb, Sdhc (x86 sdhcblk), SdMmc (tegra+sdmmc), Ahci { port } (x86 ahci),
  Nvme (x86 nvme)`.** The exhaustive arms at `block.rs:2273-2285` and `:2407-2418` carry exactly these variants
  and cfgs.
- **C5. Section 4, item 1: "`BlockError::NotReady =>` arms exist in `install/pi.rs`, `install/mod.rs` and
  `drivers/xhci/ptp.rs`".** They exist at `install/pi.rs:98`, `install/mod.rs:241` and `drivers/xhci/ptp.rs:1861`.
  Section 3 below says which of them are exhaustive.
- **C6. Section 4: "A trait `BlockDevice` ... is declared (`:134-140`) ... The real seam is not a trait."**
  `block.rs:135-140` declares `pub trait BlockDevice { fn block_size ... fn write_block(...) -> Result<(),
  BlockError>; }`. A whole-tree search finds no implementor of this trait. All eight `impl ... BlockDevice for` in
  the tree implement the unafs crate's trait (section 3 below).

### COMPLETE

- **P1. Section 3, u9: "One loan serialises every USB disk and the other xHCI class drivers".** The holders also
  include the xhci-poll task, which takes the loan on every 1 ms tick: `block.rs:5038-5044` "the xhci-poll task is
  the block loan's ninth holder ... it takes controller 0 through Z62's ONE take" and `:5158-5159` "takes
  controller 0 every 1 ms tick". PTP/MTP is another holder (`:4483-4497`). Under `uvc`, a PTP data phase hands the
  loan back to block claimants only in 3 ms windows, every 128 TDs and 50 ms, or after 8 TDs once a masked claimant
  has been refused (`block.rs:4528-4539`).
- **P2. Section 2, C8 test ("`tests unplug` shape per removable driver") and section 3, u8.** `block.rs:2948-2950`:
  "QEMU cannot hot-unplug the `usb-storage` device on either the `test` or the `test-arm` leg". The only QEMU proof
  of retraction is a synthetic publish/retract through the real entry points (`:2951-2954`, `:2981-3033`). A
  `tests unplug` leg is registered (`tests.rs:491`, `register("unplug", unplug_selftest)`). What it drives is NOT
  MEASURED.
- **P3. Section 2, C4 table, row `NotReady` ("no device registered, or this build has no path").** These ranges
  show `NotReady` also covers write-posture refusals of a device that is registered:
  - the FRGUARD substitution refusal, `block.rs:1319` `Err(BlockError::NotReady)` after ":: BLOCK: Default WRITE
    refused" (`:1311`);
  - the aarch64 `sdw-ro` opt-out and the missing-SD-backend refusal, which share one guard (`block.rs:1322-1340`);
  - the AHCI plain write path (`block.rs:3165-3168`);
  - the Tegra card write path, per the comment at `block.rs:2432-2434` ("a one-shot witness + `NotReady`").

  None of these issued a command. The C4 table has no row for "registered, write refused by posture". Today these
  reach ring 3 as whatever `NotReady` maps to, so they cannot be told apart from "no device".
- **P4. Section 2, C2 ("`buf.len()` is a non-zero whole number of blocks ... `BadLba`, nothing issued") and the
  C4 `Io` row ("the command was issued and failed").** The shared partition gate returns `Io` for shape errors
  before anything is issued:
  - `block.rs:2379-2381` `if sectors == 0 { return Err(BlockError::Io); // a caller bug, not an I/O fault }`;
  - `block.rs:2483-2485` `if bs == 0 || len == 0 || len % bs != 0 { return Err(BlockError::Io); }`.

  Spans outside the partition return `BadLba` (`:2382-2386`). A missing device returns `NotReady` (`:2481`).
- **P5. Section 3, u1 and section 5, U6 (USB geometry).** No READ CAPACITY(16) exists. `block.rs:3056-3062`: "The
  USB geometry ... comes from `scsi_read_capacity10` (`drivers/xhci/mod.rs:11864`), whose `last_lba` is itself a
  `u32`, so `num_blocks` cannot exceed `0x1_0000_0000` ... `last_lba == 0xffff_ffff` is a 'ask me again with the
  16-byte form' sentinel". A device larger than 2 TiB is therefore published with a capped count. That is a C1
  geometry fault, separate from U6's block-size fault. READ(10)/WRITE(10) refuse any LBA above u32 with `BadLba`
  and one line: `block.rs:3067-3079`.
- **P6. Section 1, BP-storage-3 row and section 5, W0.8 (a read error latched as an absence).** There is a second
  latch with the same shape on x86 + `sdhcblk`. `evaluate_boot_medium_once` builds its verdict from
  `fat::volume_serials` (`block.rs:1224`, `:1238`). The sheet records that `volume_serials` answers an empty list on
  any read error. The verdict is stored once per occupant (`:1215-1217`): `BM_UNPROVEN` when neither list holds the
  serial (`:1248`), which disarms the guard ("writes ALLOWED (guard DISARMED)", `:1252`). It is reset only by
  `publish_usb_geometry` (`:1153-1155`). The function runs "from an unmasked, lock-free context" (`:1206`), so a
  Busy claim that exhausts its wait, or one I/O error at LBA 0, disarms FRGUARD for the rest of that occupant's
  stay.
- **P7. Section 1, BP-storage-5 row ("`read_only` must forward `handle_write_veto`, never a second policy") and C1
  read-only.** The `Default` handle has its own posture predicate, `default_writable`, in three cfg arms:
  `block.rs:1050-1053` (aarch64 baremetal: `!cfg!(feature = "sdw-ro") && BACKEND == BACKEND_SD`), `:1265-1279`
  (x86 sdhcblk: FRGUARD) and `:1285-1291` (constant `true`). By its own comment, on aarch64 it is enforced only on
  the single-sector path: `block.rs:1024-1028` "the guard below is called only from [`write_block`], never from
  [`write_blocks`], so a `Default` MULTI-SECTOR FAT write ... bypasses USBFALL F1 entirely on `aarch64 +
  baremetal`". Whether `handle_write_veto` (`:2613`) consults `default_writable` is NOT MEASURED. The body of
  `write_blocks` (`:1522`) was not read by this reader.
- **P8. Section 3, u12 (USB witness).** The loan has its own once-lines on x86:
  - `block.rs:4727-4732` `"[xhci] loan masked claim -> Busy who={} why={} waited_us={} ... first refusal, once"`,
    with why-words `holder-preemptible`, `same-cpu`, `masked-timeout(10ms)` and `claimant-long-hold`
    (`:4310-4317`);
  - `block.rs:4797-4803` `"[xhci] loan shed cpu={} rung={} waited_ms={}"`;
  - the census counters `xhci_loan_masked_census` (`:4397-4402`) and `xhci_loan_shed_count` (`:4809-4811`).

  On aarch64 the refusal is silent: `block.rs:4717-4719` "aarch64 keeps the silent at-once refusal".
- **P9. Section 2, C7 and section 3, u7 (timeouts) together with C4 `Busy`.** A failing BOT transfer holds the
  loan through its whole ladder: `block.rs:4739-4741` "a 3x `hw_wait_budget` first attempt (6 s on x86) plus a
  recovery and its rungs". The x86 `hw_wait_budget` is 2 s (`block.rs:4540` "~8 s at x86's 2 s budget"). An
  unmasked contender's bounded wait is therefore shorter than one failing holder's ladder, and it answers `Busy`
  while another context's transfer fails. `Busy` here means a held lock, not a fault of this call's device.
- **P10. Section 3, t1 and t3 (Tegra posture and writes).** `block.rs:2499-2500`: "`sdwrite` is DEFAULT-ON
  (`unaos/arroyo` composes it into every build unless `UNAOS_NOSDWRITE=1`)". The comments on the partition gate
  still say the Tegra card cannot be written: `block.rs:2432-2434` "TEGRA-SDBLK: REFUSES, in every cfg.
  `write_block_tegra_sd` is the refusal itself" and `:2462` "refuses, as the single-sector twin above does". The
  same claim appears at `fs/fat.rs:836-839`. `block.rs:2492-2497` says the A60 change made that refusal liftable,
  and the sheet's t3 measures a working CMD24 path. The comments and the measured wire disagree. The body of
  `write_block_tegra_sd` (`:1942-2000`) was not read by this reader.
- **P11. Section 1 / section 4, attach-report registry (C1).** A registry snapshot already exists:
  `SourceCensus { global, sdhc: Option<bool>, tegra_sd: Option<bool> }` (`block.rs:501-516`), produced by
  `source_census` (`:544-554`). It "takes each slot's lock briefly and changes nothing" (`:542-543`). It covers
  only three handles: no `Usb`, `Ahci` or `Nvme`. `program_source` must not read a sector and must not be callable
  into a masked deadlock (`:294-296`). It leaves `Usb` out on purpose (`:341-345`). `attach_report` has to keep
  that property: no sector I/O, only the slot lock.
- **P12. Section 3, trace "busy controller", step 3 (ring 3 sees `-EIO`) and section 5, W0.5.** The `BlockError`
  doc says the opposite: `block.rs:48-50` "the FAT layer retries OUTSIDE its masked span and surfaces `-EAGAIN` on
  exhaustion". The sheet measured `-EIO` (`fs/vfs.rs:1222-1228`, `fs/fat.rs:4689-4699`; outside this reader's
  ranges). Under LAWS section 5 "Wire beats comment", W0.5 must make this comment true; until then it is false.

## 3. NOT MEASURED items in section 7 that these ranges settle

- **"Which trait `impl BlockDevice for Sparse` at `tests.rs:3707` implements."** The unafs crate's trait,
  `unaos/libs/fs/unafs/src/storage.rs:132` `pub trait BlockDevice` (read_block, write_block, block_count, flush,
  write_sector_in_block). It is imported at `tests.rs:3693` `use ::unafs::{AttributeValue, BatchFile, BlockDevice,
  UnaFS, BLOCK_SIZE};`. Its `flush` returns `Ok(())` (`tests.rs:3747-3749`), and it is a RAM fixture. The kernel's
  `drivers::block::BlockDevice` (`block.rs:135-140`) has no implementor anywhere in the tree. The full list of
  `impl ... BlockDevice for` (all are the unafs trait): `handlers/holocron/src/unafs_store.rs:191`,
  `unaos/libs/fs/unafs/src/storage.rs:223`, `:328`, `adapter.rs:223`, `format.rs:77`, `tests/xts.rs:88`,
  `tests.rs:3707`, and `arch/aarch64/sdmmc_tegra.rs:2110` (`impl ::unafs::storage::BlockDevice for
  SdUnafsDevice`, a fully qualified path that a plain `impl BlockDevice for` search misses).
- **"Whether the three `BlockError::NotReady =>` matches ... are exhaustive."** Two are exhaustive and one is not:

  | site | exhaustive? | arms | must change for two new variants? |
  |---|---|---|---|
  | `install/mod.rs:239-251` `map_blk` | yes, no wildcard | NotReady, BadLba, Io, Busy->Io, Denied->NotBlank | yes, compile error otherwise |
  | `install/pi.rs:95-112` `map_blk` | yes, no wildcard | NotReady, BadLba, Io, Busy->Io, Denied->Io | yes, compile error otherwise |
  | `drivers/xhci/ptp.rs:1860-1864` `with_controller` | no: `_ => "USB error"` | NotReady, Busy, wildcard | no |

  The census found no other exhaustive match on `BlockError` in the kernel crate. Method: every exhaustive match
  has to name `Denied`. The only `BlockError::Denied` arms are `install/mod.rs:249` and `install/pi.rs:110`. The
  aliased `E::Denied` arms at `arch/aarch64/ga10b_fw.rs:212` and `video/facet.rs:730` are `VfsError`
  (`ga10b_fw.rs:206`, `facet.rs:724`). No glob import of `BlockError::*` and no `impl ... for BlockError` exist.
  The enum derives `Debug` (`block.rs:37`).

  The wildcard sites below compile unchanged but turn a new kind into `Io` or an opaque string. Each producer
  commit has to edit the one on its path, or the new kind is lost there:
  - `fs/fat.rs:803-810` (`read_sector`: Busy, else `FatError::Io`) and `:843-847` (`write_sector`: Busy, else
    `FatError::Io`);
  - `fs/exfat.rs:53-57` (Busy, else `Error::Io`);
  - `fs/unafs.rs:282-292`, `:308-318`, `:332-339`, `:2813-2820` (`BadLba` -> `OutOfBounds`, else
    `SectorError::Io(format!("block layer: {e:?}"))`, so a new variant shows by name in the string and nothing
    more);
  - `drivers/xhci/ptp.rs:1860-1864`;
  - `shell.rs:6906-6912` (Busy counted, else counted as io);
  - the loan KATs at `drivers/block.rs:4453-4463`, `:4598-4607`, `:4855-4860`, `:4955-4959`.

  Not exhaustive and needing no change: the `matches!` sites `drivers/nvme.rs:742`, `install/ahciroot.rs:164` and
  `fs/unafs.rs:737`.
- **"`drivers/block.rs` lines 250-555, 1005-1340, 2040-2500, 2940-3175, 4255-5519".** Now measured. The sheet's
  parenthetical description of them was partly wrong:
  - 250-555: the PSRC program-source rule and the source census.
  - 1005-1340: USBFALL F1 and FRGUARD (boot volume serial, boot-medium verdict, the two `default_writable` arms,
    the x86 refusal guard) and the start of the aarch64 guard. This is the boot-medium verdict as the sheet said.
  - 2040-2500: the MBR decode (pure, `block.rs:2191-2251`), the MBR census print, `PartitionRange`, and the head of
    the SDWRITE posture section.
  - 2940-3175: the USBUNPUB fixture, LBA32 `read10_lba32` and its KAT, and the AHCIWRITE preamble.
  - 4255-5519: the `BlockLoan` Deref/Drop, `take_block_loan`, `masked_loan_wait` and their KAT, PTP claim-only,
    the PTP yield, the loan shed and its KAT, the xhci-poll take, the PTP mark set and the yield KAT ordering.
    **There are no BLOCKSMALL fixtures in 4255-5519.**

Section 7 items these ranges do not settle: QEMU's answers to SYNCHRONIZE CACHE, MODE SENSE and a 4 KiB block; NVMe
VWC; metal cache states; SD sector tearing; which handle the native UnaFS root rides; and every non-block.rs item.

## 4. New facts the sheet does not have

Write:
- F1. AHCI write capability: there is one constructor call, `WriteGrant::new` in `install::partition::mint_grant`,
  and one caller of `ahci::write_block_at`, `write_sectors_granted` (`block.rs:3157-3164`). Grant fields are
  private (`:3154-3156`).
- F2. The aarch64 `Default` substitution and `sdw-ro` guard runs on `write_block` only, not `write_blocks`, by its
  own comment (`block.rs:1024-1028`). This is a posture hole on the Pi multi-sector FAT path, and the comment says
  it is recorded in `docs/SECURITY.md` USBFALL and `usb_xhci.md` section 11.

Flush and barrier:
- F3. None of the five ranges declares, calls or dispatches any flush or barrier function. No range contains a
  barrier path for `Global`, `Usb`, `Sdhc` or `SdMmc`. This is consistent with section 4 "Flush exists for two
  handles only".

Error kinds:
- F4. `NotReady` is used for posture refusals of registered devices (P3): `block.rs:1319`, `:1322-1340`,
  `:3165-3168`. `Denied` is used only on the granted SATA/NVMe paths (`block.rs:3746`, `:4075`, search).
- F5. Shape errors at `PartitionRange` are `Io` (P4): `block.rs:2380`, `:2484`.
- F6. An LBA above u32 on READ(10)/WRITE(10) is `BadLba` with a witness line (`block.rs:3067-3079`). Today it can
  be reached only through a future READ CAPACITY(16) (`:3054-3063`).
- F7. A PTP claim refused because all 8 mark slots are full is `Busy` at once (`block.rs:5330-5344`,
  `LOAN_PTP_MARKS` = 8 at `:5321`). A masked PTP claim is `Busy` at once (`:4488-4492`).
- F8. `yield_now` (PTP) returns `Err(Busy)` after 4 failed re-takes (`LOAN_YIELD_RETAKES` = 4, `block.rs:4542`,
  `:4596-4608`) and leaves the PTP loan EMPTY (`:4573-4575`). It returns `Err(Io)` when the re-taken controller is
  not the same heap object (`:4609-4612`). That `Io` is the only controller-identity check in these ranges, and it
  is a hot-removal or controller-reset signal reported as `Io`.

Timeouts:
- F9. A failing BOT ladder holds the loan for 6 s or more on x86 (`block.rs:4739-4741`). The shed releases
  preempt-off after `LOAN_MASKED_WAIT_MS` in a stage wait and at the ladder entry with gate 0 (`:4742-4744`). The
  masked spin bound is 10 ms (`:4297`). The PTP yield window is 3 ms (`:4539`).

Hot removal:
- F10. `unpublish_usb_geometry(slot, gen)` returns `true` and bumps `USB_PUBLISH_GEN` only when it removed
  something. A retraction against a superseded generation is refused and changes nothing (`block.rs:2968-2976`,
  `:3003-3012`). QEMU cannot hot-unplug usb-storage (`:2948-2950`).
- F11. A retraction does not reset `BOOT_MEDIUM_VERDICT`, on purpose (`block.rs:310-314`). `program_source`
  treats a verdict that names an empty slot as `verdict=stale-handle` (`:456-459`).

Locking:
- F12. On x86 the loan take enters preempt-off before `xhci::claim()` and releases it on refusal
  (`block.rs:4323-4335`). The holder's hold is kept in one static, `LOAN_HELD`, and given back at most once
  (`:5287-5306`). At most one block loan is live (`:4748`).
- F13. `psrc_witness` and `source_census` take each registry slot's lock briefly (`block.rs:377-378`,
  `:542-543`). `default_writable` (x86) is "pure reads of two atomics, no locks, no sector I/O" (`:1263-1264`), so
  it is safe from any `write_block` context.

Attach report:
- F14. `SourceCensus` already renders a per-handle presence census (`global=`, `sdhc=`, `tegra_sd=`) and is quoted
  verbatim by three docs (`block.rs:526-533`). Changing its Display breaks those quotes. An attach-report line
  belongs beside it, not inside it.
- F15. The MBR decoder `decode_mbr` is pure ("it reads no device and prints nothing", `block.rs:2164-2165`). It is
  a candidate for the open point O1 `no_std` core, which would make it host-testable as well.

## 5. Changes this forces in the work list (section 5), as row edits

- **Section 3 table, row C9, USB cell:** replace `M (u9)` with `M x86 / F aarch64 (u9)`. Replace u9's first
  sentence with: "On x86 the block layer's loan is held preempt-off with the holder's CPU published until it is
  shed (a BOT stage wait older than `LOAN_MASKED_WAIT_MS`, `block.rs:4776-4796`); a masked contender spins at most
  `LOAN_MASKED_WAIT_MS` = 10 on a published running holder on another CPU, else `Busy` (`block.rs:4344-4387`).
  PTP/MTP holds are unpublished (`:4483-4497`). On aarch64 there is no preempt-off and no publication; a masked
  contender gets `Busy` at once, silently (`:4338-4342`, `:4389-4393`, `:4717-4719`)." In the FAILS table, change
  USB to `5 (C1, C2, C4, C5, C9 on aarch64)`.
- **W0.2:** replace the change text with: "add `NoMedium`, `WriteProtected`; the census is done: the exhaustive
  matches are `install/mod.rs:239-251` and `install/pi.rs:95-112` only (`ptp.rs:1860-1864` has a wildcard); give
  each an arm (proposed: `install/mod.rs` `NoMedium -> InstallError::NotReady`, `WriteProtected -> InstallError::Io`
  until `InstallError` grows a kind; `install/pi.rs` both `-> InstallError::Io`, as its `Denied` arm is); list the
  wildcard sites in section 3 of GAP-block in the commit body for the producer rows". The observable is unchanged.
- **W0.3:** add to the change text: "`attach_report` takes only the registry slot lock and issues no sector I/O
  (the `source_census` property, `block.rs:542-543`); the `ro=` reason for `Global` names the `default_writable`
  cause (`opt-out`, `substituted` or `no-sd-backend`) when that predicate refuses". Add to the observable: "the
  `ro=` field on an `sdw-ro` raspi4b build reads `ro=opt-out`".
- **W0.5:** add "correct the `BlockError::Busy` doc at `block.rs:48-50` so it states the errno the wire shows".
- **W0.8:** extend it to "`volume_serials` returns `Result`; neither `pin_boot_medium_once` nor
  `evaluate_boot_medium_once` (`block.rs:1224`, `:1238`, `:1248`) latches a verdict on a read error; both retry on
  the next pass". Add to the observable: "forced `Busy` at LBA 0 on the Default slot: no `:: FRGUARD: ... found on
  NEITHER handle` line, then the real verdict".
- **New W0.11:** "`PartitionRange::map` (zero span, `block.rs:2379-2381`) and `span_sectors` (misaligned or empty
  length, `:2483-2485`) answer `BadLba`, not `Io`". Test kind QEMU q35. Observable: a fixture line with a zero-span
  and a 511-byte `read_blocks` through a `PartitionRange`, `kind=badlba` both, nothing issued (the `io-cause` line
  absent). Caution: `fs/unafs.rs` maps `BadLba` to `SectorError::OutOfBounds`, so the commit says which callers
  can produce these shapes.
- **New W0.12:** "the aarch64 `guard_default_write_backend` also runs in `write_blocks` (the gap `block.rs:1024-1028`
  records)". Test kind QEMU raspi4b with `sdw-ro`. Observable: a multi-sector FAT write on `Default` is refused
  with the `reason=opt-out` line. First step: read `write_blocks` (`block.rs:1522`) to confirm the gap is still
  live.
- **New W0.13 (C4 table edit, no code):** add the row "`NotReady` also answers a posture refusal of a registered
  device (FRGUARD substitution, `sdw-ro`, AHCI plain write, Tegra refusal stub); C1's `ro=` reason is what tells
  them apart", or move those four producers to `Denied`. That choice belongs to O4. Anchors: `block.rs:1319`,
  `:1322-1340`, `:3165-3168`, `:2432-2434`.
- **U6:** add "and on `last_lba == 0xffff_ffff` either issue READ CAPACITY(16) or refuse publishing (C1), since
  `num_blocks` is capped at 2^32 today (`block.rs:3056-3062`)". Add to the observable: `[usb] lun=... rc16=<n>|refused`.
- **U7:** add to the change text: "the one owner must also hold on aarch64, where the masked claimant answers
  `Busy` at once (`block.rs:4389-4393`), and under PTP/MTP holds, which are unpublished (`:4483-4497`); a failing
  holder keeps the loan 6 s or more (`:4739-4741`), longer than the 2 s unmasked wait (`:4540`)".
- **New U8:** "PREEMPTOFF-ARM for the block loan: aarch64 takes preempt-off and publishes the holder, as x86 does
  (`block.rs:4338-4342`), and the first masked refusal is said (`:4717-4719`)". Test kind QEMU arm virt
  usb-storage plus METAL pi4. Observable: the `tests preemptaudit` loan leg runs on aarch64 instead of skipping.
  This closes the C9 aarch64 F above.
- **C8 test and rows S3, T5 (and any QEMU removal leg):** QEMU legs prove retraction with the USBUNPUB synthetic
  shape (`block.rs:2946-2955`), because QEMU cannot hot-unplug usb-storage (`:2948-2950`). Real removal stays METAL.
  What `tests unplug` (`tests.rs:491`) drives is NOT MEASURED; read it before citing it as a removal test.
- **New T6:** "correct the 'REFUSES, in every cfg' comments at `block.rs:2432-2434`, `:2462` and `fs/fat.rs:836-839`
  to the SDWRITE posture (`block.rs:2490-2500`), or show on the wire that they still hold". Test kind CHECK.
  Observable: the comment matches `handle_write_veto(SdMmc)`'s answer on a default build. First step: read
  `write_block_tegra_sd` (`block.rs:1942-2000`).
