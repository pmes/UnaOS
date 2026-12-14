# FATREPLACE — the kernel half of the FAT chain swap (LEDGER SR10253)

**Every replace shown here answered `Order::IssueOrderOnly`.** No FAT device on any lane can answer
Durable today. AHCI under `ahciroot` and NVMe have a real flush, but both refuse FAT writes.

What IssueOrderOnly promises: the device answered the writes in the order they were issued, and
Replaced / Kept / Unsure describe what the next reader gets while power stays on.

What it does not promise, on a device with a volatile write cache and no flush (USB BOT has no
SYNCHRONIZE CACHE; the SD paths are covered in FOR-S3 §1). After a power cut, any write the device
had not yet settled may be missing:
- (i) The publish sector can be lost while the old chain's free writes landed. The entry then names
  the old chain, and that chain's FAT entries read free.
- (ii) The publish can land while some data or claim writes did not. The entry then names a chain
  holding stale bytes.

A write that failed or timed out may also land later on every one of these devices. So a publish
that answered Unsure could land after a retry answered Replaced, and revert it.

None of this can be closed cheaply and correctly here:
- Deferring the old chain's free until a later successful barrier needs a barrier, and these devices
  have none.
- Never reusing freed clusters within the boot does not help either. The bad state is on the medium
  after the cut, and the next boot reuses free clusters anyway.

The fix is driver work: SYNCHRONIZE CACHE for USB, plus the SD timeout rules FOR-S3 lists. Both need
hardware.

## The lane

Command: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300` (x86 QEMU). The FAT-root stick on usb-storage
is `BlockSource::Default`. The fixture `tests replace` is registered on `fat::probe_once` and runs
there under tests-at-boot.

Base defect fixed first: CENSUSBANNER, LEDGER SR10260. Before it, the lane stopped at banner-cert
before QEMU. The baseline capture, with the census fix only and none of this code, is
`base-testfat-sf-serial.log`. It reaches QEMU (`:: CENSUS: armed=all knob=UNAOS_CENSUS bits=131071 ::`)
and carries six FAIL lines that are already on the base:
- `VERDICTS`
- `HELPVERB` (`nle`, `vid`)
- `TSTE vfsroute.refuse`
- `X86BIND kernel-not-found`
- `zeolite`
- `TESTF`

The run with this code (the 34dac8f03 copy of `fatreplace-testfat-sf-serial.log`) carries the same six FAIL lines and nothing else.
An earlier run also printed the registered flakes `S5DRAIN` / `SINKDRAIN` (docs/dev/FIXTURE_FLAKES.md), early in
the boot and before the fixture.

## The witness (the committed tree, with create)

This witness is the capture committed at 34dac8f03: `git show 34dac8f03:docs/dev/evidence/wave36-local/fatreplace/fatreplace-testfat-sf-serial.log`.
c870661f6 overwrote the working copy of that file with the R12 capture at a08e83b94, so the file as it is now
does not carry this line.

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=102 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=54 barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

The x86-fat.spec replay (`x86-fat-spec-replay.txt`): the FATREPLACE REQUIRE is green and both FATREPLACE FORBIDs
have 0 hits. The spec's other REQUIREs stay red on this capture. That is the base condition: the stick arrives
about 120 s into the boot, so the U-chain battery skips. Its FORBIDs fire on the base FAIL lines.

The create sweep, `create_*`, uses the core's `fatswap_core::create` (SR1307) on an absent 8.3 name,
`/FRPLC.TXT`. It covers every one of the 5 device writes (claim 2, data 2, the short-entry sector 1), each under
the 4 modes. Each Kept observed the name absent, and each Created or Unsure observed absent or the whole new
bytes (`create_mixed=0`). `create_lost` counts the chains that the cut and Unsure cases left behind, named by
nothing.

Field by field:
- **writes=13**: the device-write calls of one clean replace. A 1700-byte file goes to 2600 bytes,
  on 512-byte clusters with 2 FAT copies:
  - claim: 2 calls
  - data: 2 calls
  - publish: 1 call (index 4)
  - free of the old chain: 8 calls
- **cases=52**: 4 fault modes x 13 indices. The modes are:
  - err: the write refused, nothing written
  - err-after: the write lands, then reports an error
  - cut: every write from index k refused, which models power loss on a write-through medium
  - busy-once
- **mixed=0**: for every case, the answer was checked against what the next reader finds by itself.
  The checker resolves the entry, requires its chain to be allocated with exactly ceil(size/512)
  clusters, and requires the bytes to be OLD or NEW. Kept had to read OLD, Replaced had to read NEW,
  and Unsure could read either. All 52 agreed.
- **reader_mixed=0**: in the reader leg there is no fault. After each of the 13 writes, a mount-table
  read (`FatBackend::read`, behind the sequence fence) read OLD or NEW whole.
- **desc_mixed=0**: a descriptor opened before the swap read OLD whole at every index and after the
  swap. It holds the old chain through the fixture's hold, which stands in on x86 for aarch64's
  open-file table. Its "last close" then freed that chain, and `reader_leg_lost=0` records that.
- **desc_reverts=0, stale_refused=1**: right after the publish, a grow of the stale descriptor was
  refused `FatError::Stale`, and the entry still names the new chain.
- **clobbered=0**: a descriptor-style grow that lands before the publish (after write 0, and right
  before the publish) makes the swap answer Kept, and the grow's bytes stay intact.
- **lost_clusters=102, lost_max=6**: lost clusters over all 52 cases, measured as the delta in free
  clusters against the expected value. They come from the cut cases, where the abandon or free writes
  were refused, and from Unsure, where nothing is freed. The most in one case was 6, which is one
  chain. All are named by nothing and freed by a checker. None was handed to another file:
  `mixed=0` checks the named chain is allocated, and every case's reset re-reads it.
- **barrier / order=issue-order-only**: the device's answer and the answer the replace returned.
- **caller=trash:ok**: `fs::trash::write_whole` (the trash index writer) wrote an absent 8.3 file, which the
  core's create made (answer `replace`). It then replaced that file through the chain swap (answer `replace`).
  Reading it back gave the second bytes. The real trash index name, `.index`, is a long name: it stays on
  `put_file` for its first write and takes the swap for every later one.

## Mutations (each must turn the witness red)

See `mutations.md`.

## What is not shown here

- **aarch64 is compile-checked only.** None of it is shown by a run:
  - the NAMESPACE hold across publish and the free decision
  - the deferred free through the open-file table
  - `bus_rm` / `bus_write` / `sys_unlink` taking the chain from the slot
  - the owner-row zero-then-rekey
  - the `FatBackend` delete and rename row hooks
- **The x86 internal SD card with `sdw` (the PEND publish) is not exercised by this lane.** The
  lane's source is `Default`.
- **Direct x86 `FatFs` writers are outside the volume lock.** These are roster rows 3, 4/5, 7 and 9,
  plus fs/users.rs, video/prtscr.rs, selfhost/extract.rs, fs/holocron.rs and the shell's own writers.
  The fixture's concurrent grows are writers of this kind, run deliberately inside the swap.

## R12 (the review round on 34dac8f03): the witness at a08e83b94

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=102 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=54 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

The new legs:
- `contended=blocked`: at the publish index, a task on another CPU starts a `FatBackend::create` through its own
  mount table. It stays blocked on the volume lock for the callback's 50 ms, then finishes after the replace.
- `nametie=true`: at write 0, a direct `rename_entry` renames FRPL.TXT to FRPLN.TXT. The swap answered Kept,
  FRPL.TXT is absent, and FRPLN.TXT holds OLD.
- `fence=true fence_attempts=2`: this reader's first attempt resolved the old entry. The swap then published and
  freed it, and the freed clusters were overwritten with `#`. The fence re-ran the read and returned NEW.
- `xclaim=ok xclaim_claims=800 xclaim_dup=0`: two CPUs each ran 400 one-cluster claims. No claim found its
  cluster in the other side's hand or not EOC in both copies. Every touched cluster reads 0 afterwards.
- `spacer=true`: the scratch directory FRSPC has slot 14 as a live long-name component and slot 15 as the
  terminator. On 512-byte clusters, the spacer is placed in the old cluster and the entry in a grown one, and
  the answer is Replaced, not dir-full.

The capture also carries one `:: FATRACE: SECOND CONCURRENT x86 directory-sector MUTATOR DETECTED` line. The
fixture causes it: the reader leg's stale `write_grow` runs inside the swap's publish RMW, from the fixture's own
callback in the same task. It is a deliberate nested write, not a second CPU, and the base capture has no such
line. The same line was in the earlier FATREPLACE captures.

## R13 (PUBLISH USES THE STAGE'S CHOICE, fatswap_core 077a0197c): the witness at 336ba82a5

The merge 05d765b4e brought in the clause. At c870661f6 the kernel did not obey it:
`fs/fat/replace.rs:846` re-ran `choose()` inside `publish_staged`. 336ba82a5 removes the re-run. The
publish reads back only the recorded slots under the directory lock.

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at 336ba82a5. The run reached its completion
marker (wall 300.7 s); the FATREPLACE PASS is line 1967 of the capture (line 1752, cited here before, is a
zeolite metrics line, not a marker). Full capture: `r13-testfat-sf-serial.log`.

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=102 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=54 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

- `stagechoice=true`: the scratch directory FRSCH is set up like FRSPC. A write callback waits for the stage's
  spacer write (slot 15 reads 0xE5), then frees the EARLIER slot of F00.TXT with a raw sector write. The answer is
  Replaced at slot 0 of the grown cluster, which is the slot the stage recorded, and the file reads NEW.
- Run rc=1. The red gates are the six base reds listed under "The lane" (VERDICTS, HELPVERB, TSTE
  vfsroute.refuse, X86BIND, zeolite, TESTF). There is still one FATRACE line, from the same nested fixture write
  described above. The stagechoice callback writes the raw sector and takes no directory lock.
- Mutation C1 puts the re-run back. It goes red on `stagechoice=false … -> FAIL` alone; see mutations.md and
  `r13-mutation-C1-excerpt.log`.
- These lane runs did not hold to one QEMU at a time on this machine. The pre-commit run started while another
  seat's QEMU was running. The wait loop before the tip and C1 runs used `pgrep -x` with a name longer than 15
  characters, which matches nothing. The witness line is a property of this kernel's own run; timing-sensitive
  legs (contended, xclaim) answered the same as at a08e83b94.
- aarch64: compile-only, unshown.

## R14 (review2 D1 / D2 / B / A / E): the witness at 9a7300fc9

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at 9a7300fc9 (the README commit after it is docs
only). Full capture: `r14-testfat-sf-serial.log`; the FATREPLACE PASS is its line 1963.

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

What changed in the code (design scratch §24-§29, measured PASS before code):
- **D1, the x86 directory lock is real.** `DIR_MUTATION` is taken on both arches: preempt-off, interrupts as the
  caller had them, re-entrant by owner (the task id, or `cpu | 1<<63` outside a task). Every direct FAT directory
  writer runs under it and re-checks the bytes it overwrites, answering `Stale` when they moved: the two 8.3
  creates and the LFN create (free re-check, bounded retry), `write_dir_entry_name`, `delete_located`,
  `move_entry`, `create_dir`, `rename_lfn_in_dir`, and the PEND defer and flush paths. The swap reads its slot
  back under the lock before it frees the old chain. If the slot still names the old first cluster, the answer is
  `Unsure("publish-lost")`; if the read fails, `Unsure("readback-failed")`. In both the old chain is kept.
- **D2.** The volume lock slot is keyed by `source_unit`: two names for one card share one slot.
- **B.** `claim_run` and `set_fat_entry_inner` put the written FAT copies back when a copy write fails (the tail
  link included). removable.rs `fat1_set` runs under the FAT-table lock with the same rollback; it has no leg.
- **A.** `contended=blocked` needs the contender to be seen WAITING on the slot (`VOL_WAITER`), not a timer; a
  contender that never waited is `nowait` → FAIL. A fixture skip is FAIL (the spec FORBIDs `-> SKIP`).
- **E.** A refused post-publish rekey is logged (`[fatreplace] owner row left at 0 (rekey refused)`).

The new legs:
- `dirrace=ok`: just before the publish (at `publish_if`'s entry, before the lock), a racer task on another CPU
  starts ONE read-modify-write of the directory sector that holds FRPL.TXT and FRPLR.TXT, under the directory lock,
  holding it 200 ms between its read and its write (it flips a byte of FRPLR.TXT's last-write time). The publish
  waits for it: the answer is Replaced, FRPL.TXT reads NEW, and FRPLR.TXT carries the racer's byte. The racer's
  `[lock]` held-too-long / spin-wait diagnostics in the capture are expected. The leg shows that the lock orders two
  holders on two CPUs; that every real writer takes it is D1.1's write-site table in the design, not this leg.
- `lostpub=ok`: right after the publish's write, a RAW write (outside the lock) puts the pre-publish sector back.
  The read-back keeps the old chain: the answer is Unsure, FRPL.TXT reads OLD whole, the new chain is the only loss,
  and the capture carries `[fatreplace] old chain kept: publish-lost`.
- `stalewriters=ok,ok,ok`: a directory write whose located facts went stale answers `Stale` and writes nothing.
  (a) the create slot write into a slot taken since the scan (the occupant stays); (b) a delete whose located name
  or first cluster moved (`delete_located_named`); (c) `move_entry` after a raw write bumped the source slot's size
  between its locate and its source re-check: the destination entry is withdrawn.
- `claimfault=ok`: a claim whose copy-1 write fails (case 1), and a claim whose tail link's copy-1 write fails
  (case 2), each answer Err and leave both FAT copies byte-identical to before: no copy-0 claim, no diverged copy.
  The allocator's hint is pinned so the claim lands where the leg looks.
- `alias=same`: `Default` and the `Usb` unit it names map to one volume slot.

The capture has no `:: FATRACE:` line (the spec now FORBIDs it). The R12/R13 captures had one, from the fixture's
nested write inside the publish; since R14 the tripwire counts only at the lock's depth 0, inside the lock.

Red on this run, none from this code: the six base reds under "The lane", plus `PWRDRAIN`, a registered flake
(docs/dev/FIXTURE_FLAKES.md). The spec replay (`r14-x86-fat-spec-replay.txt`): the FATREPLACE REQUIRE is green and
its three FORBIDs (FAIL, SKIP, `:: FATRACE:`) have 0 hits; the other rows are as described under "The witness".

The lane run started with no other `qemu-system` running and 16 GB available; whether another seat's QEMU started
during it was not recorded. Mutations: `mutations.md` (R14): 16 of 17 red on their own fields; M4's run truncated
before the fixture and was not re-run.

Not done in this round: C (the TRASH / RESTORE bus verb) stops before its una-abi lines. Every live FAT mount has
the kernel as its mounting principal, so a move "as the calling principal" (`FatBackend::authorize_write`) answers
-EACCES for every ring-3 caller on every FAT home; which check counts on FAT is the seat's to rule (readings in
exec scratch `fatreplace/design.md` §30). The move-entry crash window found in review: `move-window.md`.

aarch64: compile-only (x86 and aarch64 witness builds type-check), unshown.

## R15 (move window items 1-4; R14 review items 1-9): the witness at 1bdb6fe2d

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at 1bdb6fe2d, run once. It started with no other
`qemu-system` running. Excerpts (awk): `r15-testfat-sf-excerpt.log`; the FATREPLACE line is line 1969 of the full capture (kept in exec scratch `fatreplace/r15-lane-serial.log`, not committed).

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

Red on this run, none from this code: the same six base reds as R14 (VERDICTS, HELPVERB, TSTE vfsroute.refuse,
X86BIND, zeolite, TESTF) plus `PWRDRAIN`, a registered flake. Spec replay (`r15-x86-fat-spec-replay-excerpt.txt`):
- the FATREPLACE REQUIRE is green, and its three FORBIDs (FAIL, SKIP, `:: FATRACE:`) have 0 hits;
- the other rows are as in R14 (26/41 required, the same shortfalls).

The move window, items 1-4 of the seat's ruling:
- **Same sector, one write** (c77dfff2f). When both short entries are in one directory sector, `move_entry` names
  the chain at the destination and retires the source in ONE sector write. `rename_lfn_in_dir` folds the old
  entry's retire into its new run's last write when that write is the old short entry's sector.
  Leg: `movewin` same = `one`.
- **A step-2 error withdraws the stub** (c77dfff2f). Leg: `movewin` stub = `withdrawn`.
- **The comment at fat.rs:3667** no longer calls two entries on one chain a benign duplicate.
- **The cross-sector cut, red-first** (b18d6d605): the `movewin` cross leg cuts between the two writes. The lane
  asserts today's state plainly (`dup`: two names on one chain). The design that closes it is `move-window.md`, ONE
  design to the seat's requirements (a)-(e), not built.

The R14 review (PASS WITH CONDITIONS), item by item:
1. **aarch64, two exclusions on one volume** (1bdb6fe2d).
   - The ten EL0 callers use `mark_dir_deleted_if` with the chain the slot names under their NAMESPACE hold.
   - The six `FatBackend` mutators take NAMESPACE after the volume lock (`replace::ns_hold`, EL0 FAT volume only).
   - Order: volume slot, NAMESPACE, DIR/FAT. No NAMESPACE holder calls a `MountTable` composite or a mutator.
   - replace.rs's header says so. aarch64 compile-only, no leg.
2. **`move_entry` after a write answers Io** (1bdb6fe2d). After a write was tried, it never answers Busy or Stale.
   A failed withdraw on the source-changed path answers Io. The "idempotent" comment is corrected.
3. **Every FAT copy is read before any is written** (1bdb6fe2d), in `set_fat_entry_inner` and `removable::fat1_set`.
   No leg separates it (`claimfault=ok` still holds).
4. **The first-save 8.3 duplicate scan runs inside the DIR hold** (1bdb6fe2d, `publish_staged`). No leg of its own;
   `stagechoice` and `spacer` still hold.
5. **The empty-old read-back runs in `FatSwapVol::lost`**, before the volume and its aarch64 NAMESPACE hold are
   dropped (1bdb6fe2d).
6. **FSInfo, ONE place.**
   - `FatFs::fsinfo_unknown` (fat.rs tail): before a FAT32 volume's first FAT-table write of the boot, it sets the
     primary FSInfo's `FSI_Free_Count` to `0xFFFFFFFF` ("unknown").
   - It is called from `set_fat_entry`, `alloc_cluster` and `claim_run`.
   - Once per (source, partition, volume id) per boot. A failed write is retried at the next FAT write and never
     fails that write.
   - The backup FSInfo and `FSI_Nxt_Free` are not written.
   - Residual: a volume pulled, written by another OS and re-inserted in the same boot is not re-marked.
   - No leg reads FSInfo.
7. **M4**: one run at the code tip 1bdb6fe2d (`mutations.md` R15).
8. **Comments.** "by construction" (twice, the `DIR_MUTATION` docs) and the "seat-…" tag the review named (replace.rs, vfs.rs) are
   removed.
9. **QUEUE rows** for what stays: QUEUE §5, the R15 line.

C (the trash door): the seat ruled that a removable FAT volume admits the active session's user. The design is
`trash-door-security.md`, with the proposed `docs/SECURITY.md` text. No code was written for it.

aarch64: compile-only. The x86 (witness) and aarch64 (witness, virt_el0) builds type-check with 0 errors at
1bdb6fe2d. Unshown.
