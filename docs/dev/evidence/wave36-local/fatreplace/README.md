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
`qemu-system` running. Full capture: `r15-testfat-sf-serial.log` (committed in R16); the FATREPLACE line is its line 1969. Excerpts (awk): `r15-testfat-sf-excerpt.log`.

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
2. **`move_entry` errors** (1bdb6fe2d; R16 corrects this line). At 1bdb6fe2d the destination fields write and the
   source retire answered Io and the source-changed withdraw answered Io when it failed; but a Busy before the hold's
   first write, a failed same-sector write, and a failed source retire still left a second name (R16 review item 2).
   What the code does after R16 is under "R16" below. The "idempotent" comment is corrected.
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

## R16 (the review of 90e7db0a1..8159bf127: one blocker, six findings): the witness at f54755190

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at f54755190, run once (rc=1, run to its end, not
truncated: 2739 lines). No other QEMU of this seat ran; three other seats' `qemu-system` were running at its start
(the runner waited over an hour for an empty machine, then ran under the round's "no other QEMU of yours" order).
Full capture: `r16-testfat-sf-serial.log`; the FATREPLACE PASS is its line 1959. Excerpts (awk):
`r16-testfat-sf-excerpt.log`.

Red on this run, none from this code: the six base reds (VERDICTS, HELPVERB, TSTE vfsroute.refuse, X86BIND, zeolite,
TESTF) plus `S5DRAIN` and `SERWIRE`, both registered serial-drain flakes (docs/dev/FIXTURE_FLAKES.md); `PWRDRAIN`
passed this time. Spec replay (`r16-x86-fat-spec-replay-excerpt.txt`, rc=1): the FATREPLACE REQUIRE green, its three
FORBIDs at 0 hits; 26/41 required and 12 forbidden hits overall, as in R14 and R15.

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup,withdrawn,withdrawn barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

Commits: 8096b2bdd (item 1), cee6f1762 (item 5), 6fc714930 (item 6), 480d5645d (item 3), f54755190 (items 2 and 7,
the legs). Type-checks once at f54755190: x86 (witness) and aarch64 (witness, virt_el0), 0 errors.

1. **NAMESPACE span (the blocker).**
   - On the aarch64 EL0 FAT volume the six `FatBackend` mutators take NAMESPACE after `mount_source` and only over
     their directory writes. NAMESPACE is IRQ-masked.
   - unlink, truncate(0) and remove_dir hold it over the compared `0xE5` write (remove_dir from its locate), then
     free the chain after it drops.
   - create holds it from the locate to the directory write.
   - rename holds it over `rename_entry` / `move_entry` only.
   - write and a zero-extend hold it only around `write_grow`'s publish (`FatFs::ns_pub`, read by
     `publish_dirent_if`), never across the free of a refused chain.
   - **Worst-case masked span, by reading the code (not measured):**
     - **Create of a directory in a full parent.** It costs:
       - the parent walk and slot scan (directory sector reads);
       - growing the parent by one cluster, then the child's own cluster. Each is a claim (one FAT RMW per copy),
         zeroing `sec_per_clus` sectors (64 sector writes at 32 KiB clusters) and a link (one FAT RMW per copy);
       - the entry RMW and the `.`/`..` write;
       - on the boot's first FAT write only, `fsinfo_unknown`'s two reads and one write.
       In total, about 2 x 64 sector writes plus about 10 RMWs, polled.
     - A move whose destination directory must grow costs the same, less the child cluster.
     - An unlink, truncate(0) or publish is ONE sector RMW, plus the prior-sector LFN retire.
     - remove_dir adds a read of the child directory and a walk of its chain in the FAT.
     - No chain free and no data write is under it.
2. **`move_entry`** (f54755190).
   - A changed source answers Stale only when the stub's withdraw landed.
   - Every other error after the stub answers Io, with one live name:
     - a hold that never wrote (read error, Busy exhausted), or a failed same-sector write: the stub is withdrawn;
     - a failed destination write: the destination is withdrawn;
     - a failed source retire: the source is re-read. Still live on the head: the destination is withdrawn. Gone: it
       is kept.
   - Residual: both names stay when the source retire failed AND its re-read failed.
   - New `movewin` legs on the fault-index harness:
     - the same-sector commit write refused (ERR 1): `withdrawn`;
     - the cross-sector source retire refused with no cut (ERR 2): `withdrawn`.
   - The spec requires `movewin=one,withdrawn,dup,withdrawn,withdrawn`.
   - 2(a), Busy before the hold's first write, has no leg: the hook faults writes, not reads.
3. **`rename_lfn_in_dir`** (480d5645d).
   - Busy or Stale only before its first write. After `write_lfn_run` was tried: Io.
   - When the old short entry still reads as located, the new short entry is withdrawn.
   - The comment at the hold is corrected.
   - No leg: the run's write indices across sectors did not fit the harness cheaply.
4. **QUEUE R15 item (4)** is reworded: a stale first cluster in `write_grow` can overwrite and extend another file's
   clusters.
5. **FSInfo.**
   - Io or Busy is retried at the next FAT write.
   - Any other refusal marks the volume done after one `[fat] fsinfo not markable` line. Residual: its free count
     stays as found.
6. **The duplicate-scan comment** now says "no second entry with this 8.3 field". The case-variant long-name gap and
   the longer DIR hold over the whole-directory walk are queued.
7. **Evidence.**
   - claimfault now runs FIRST in the fixture, before any leg changes files.
   - Why it read `tail` under M4 at 1bdb6fe2d was not shown. No mutation was run this round. One reading, not
     established: a later leg's FAT layout moved the sector case 2 picks.
   - The two `E0133` notes are in the UN-mutated build too: the R15 lane build log has them, from
     `crates/bootloader/src/main.rs` (`read_volatile` outside an `unsafe` block). They are warnings and are not
     from this branch's files.
   - The R15 full capture is now committed (`r15-testfat-sf-serial.log`), so its "line 1969" reference stands.
   - The R15 over-claim "answers Io after any write" is corrected here and in the LEDGER row.

Not run: the whole `./arroyo check`, any aarch64 run, mutations, a leg for 2(a) and for 3, legs for R15 items 1, 3,
4, 5, 6, a rename fold leg.

## R17 (the R16 review's conditions): the witness at fde95351f

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at fde95351f, run once (rc=1, run to its end, not
truncated: 2739 lines). No other QEMU of this seat ran; three other seats' `qemu-system` were running at its start.
Full capture: `r17-testfat-sf-serial.log`; the FATREPLACE PASS is its line 1974. Excerpt (awk):
`r17-testfat-sf-excerpt.log`. Red on this run: the six base reds only (VERDICTS, HELPVERB, TSTE vfsroute.refuse,
X86BIND, zeolite, TESTF).

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup,withdrawn,withdrawn,dst barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

Code commit: fde95351f. Type-checks once at fde95351f: x86 (witness) and aarch64 (witness, virt_el0), 0 errors.

1. **The reopened window on the aarch64 EL0 volume** (`FatBackend` write locates F, EL0 `sys_unlink` frees F's chain,
   an EL0 create claims it, `write_grow` writes into it before its compare answers Stale).
   - (a) Done. `FatBackend` unlink and truncate(0) ask `fat_swap_defer_old` (via `replace::defer_old`) inside the
     NAMESPACE block of the compared `0xE5` write. When an EL0 descriptor still has the file open, the chain is left
     to its last close and not freed here (the same defer the replace's old-chain free uses).
   - (b) Done for the reaper only. The orphan reaper takes the FAT volume lock (slot of `BlockSource::Default`)
     before its chain free. It runs at EL1 with IRQs enabled and holds no NAMESPACE, so the lock is never held
     masked. A busy lock requeues the head and yields.
   - (b) NOT done for `sys_unlink`'s inline free, nor for the other inline EL0 frees (close, teardown). The SVC
     handler runs IRQ-masked from exception entry to its epilogue: `__vec_svc` calls `aarch64_svc_handler` with
     DAIF masked and nothing on the path unmasks (syscall.rs header; the `sys_spawn` race note). `drop(ns)` restores
     the masked state it found, so the free after it is still masked. Taking the volume lock there would hold it
     masked, which its rule forbids, and its waiter would spin masked for up to 4 x `hw_wait_budget`. Per the round's
     order this was not forced. Shape for measurement: route those frees through the reaper queue
     (`deferred_free_push`), which already takes the lock.
   - Lock order: `FatBackend` takes the volume slot, then NAMESPACE. The reaper takes the volume slot with no
     NAMESPACE held, then FAT_MUTATION (inside `free_chain`). NAMESPACE is never held while the volume lock is
     taken. The order is stated at the reaper.
2. **truncate(0)'s create** re-locates under NAMESPACE and creates only on NotFound. An entry that appeared in the
   window answers `Backend("exists")`. A failure between the free and the create leaves the file absent (comment
   at the site).
3. **The movewin fixture.**
   - samefail checks the leg was same-sector. The withdrawn stub leaves no name, so an unfaulted move after the leg
     takes the same first free slot and its sector is compared; a different sector reports `nosector`.
   - A new leg, `sameafter`: the same-sector commit write lands but reports an error (ERR_AFTER at write 1). The
     stub's compared withdraw (first == 0) refuses, so the destination alone holds the chain, answered Io: `dst`.
   - retirefail requires `Err(Io)`, not any error.
   - The spec requires `movewin=one,withdrawn,dup,withdrawn,withdrawn,dst`.
4. **Both-names residuals of `move_entry`.** No mount-time duplicate resolve exists in fat.rs today. These cases are
   covered only by the Io answer and the QUEUE row:
   - the source retire fails AND its re-read fails;
   - the re-read passes (the source is still live), then the destination withdraw fails.

**aarch64 lane.** `./arroyo kernel8-test 300` (QEMU raspi4b; the `baremetal` build implies `aarch64_el0`, and its
U9/U10/U11 EL0 demos write, grow, create and unlink on the FAT32 card) was run once at fde95351f, clean tree, two
other seats' QEMUs at start. It did NOT boot. It stopped at the pre-boot banner-cert:
`feature=tests-at-boot witness=:: TESTS: deferred= hits=0 -> MISSING`, "the banner and the artifact DISAGREE", rc=1
(`r17-kernel8-test-excerpt.txt`). The banner-cert does not read this branch's files. No QEMU ran, so no EL0 unlink or
write executed. The `virt_el0` lane (`UNAOS_GICV3=1 UNAOS_VIRT_EL0=1 ./arroyo test-arm`) spawns only `el0-hello`
(and `el0-spin`) with no FAT volume, so it does not qualify.

Not run: the whole `./arroyo check`, mutations, a spec replay, any aarch64 boot.

## R17b (seat decision: every EL0 chain free through the reaper): the witness at 83aac1e34

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at 83aac1e34, run once (rc=1, run to its end, not
truncated: 2723 lines; two other seats' QEMUs at its start). FATREPLACE PASS at line 1972 of
`r17b-testfat-sf-serial.log`, unchanged from R17 (`movewin=one,withdrawn,dup,withdrawn,withdrawn,dst`); excerpt
`r17b-testfat-sf-excerpt.log`. Red: the six base reds only. Type-checks once at 83aac1e34: x86 (witness) and
aarch64 (witness, virt_el0), 0 errors. The aarch64 one adds two `fetch_update` deprecation warnings.

**The aarch64 change has run on NO lane.** x86 does not compile it, so the x86 lane above does not reach it. The one
aarch64 lane that mounts the EL0 FAT volume and runs unlink/close (`./arroyo kernel8-test`) stopped at its pre-boot
banner-cert at fde95351f (R17: `tests-at-boot` MISSING, a base red not from this branch). It was not run again this
round. Everything below is by reading the code.

1. **Routing** (all `arch/aarch64/syscall.rs`). These no longer free a chain inline; they call `queue_chain_free`
   (`deferred_free_push`), and the orphan reaper frees the chain under the volume lock (5293ff):
   - `sys_revoke`, `sys_close`;
   - the two `sys_open` unwinds;
   - `sys_unlink`;
   - `bus_write`'s truncate and `bus_rm`.
   Teardown (`clear_files_row`) already pushed. Left inline, by design: the EL1 fixture `u11defer_check_double_orphan`
   (it frees what it marked itself and checks it at once).
2. **Capacity, and a full queue.**
   - `NDEFERFREE` is 32 (5164).
   - `FREE_WORK` (27999) counts chain units: rows marked `unlink_pending` with a head, queued heads, and the reaper's
     head in hand. A unit is admitted by compare-and-swap below 32 (`FreeAdmit::take`) by the operation that creates
     it, BEFORE that operation's first mutation:
     - `sys_unlink` 9331 (before the ACL clear);
     - `bus_write` 22848;
     - `bus_rm` 22964;
     - `FatBackend` unlink/truncate(0): vfs.rs 1549, 1519;
     - the replace's publish: replace.rs 523.
     The last two reserve only when an EL0 opener holds the slot (`fat_swap_admit` 28050).
   - With no room: EL0 answers EAGAIN, and the kernel FAT backend and the replace answer Busy, with nothing written.
     Why refuse rather than block: the SVC handler is IRQ-masked, so a wait there either spins masked or must yield,
     and yielding unmasks mid-syscall. EAGAIN is the retryable "nothing mutated" answer these paths already give for a
     busy driver loan (WEDGE-8).
   - A row becoming a queued head is the same unit, so queued <= FREE_WORK <= 32, and a push of an admitted unit cannot
     find the queue full. If it ever did (the bound broken), `queue_chain_free` (28035) logs a `U11-defer ... leak`
     line and leaves the chain allocated. It is never freed inline and never dropped silently.
   - The reaper returns the unit when its head is freed or orphaned (5326), not when a Busy arm requeues it.
3. **Cadence.**
   - Each push `post()`s `REAPER_SEM` (5244), so the reaper is made ready at once, with no timer.
   - It frees one dispatch later, unless the volume lock is held. Then it waits up to 4 x `hw_wait_budget`, requeues
     and yields, and the next pass retries.
   - Until then the clusters stay allocated: they are not lost, but not yet free. A nearly full volume can answer
     ENOSPC for a create in that window.
   - U10-delete (21237) and U11-defer (21677) wait for `FREE_WORK` to drain (2 s) before their freed-chain checks.
4. **Create right after an unlink of the same name.**
   - The unlink's `0xE5` lands under NAMESPACE before the syscall returns, so the create's locate answers NotFound.
   - The create takes a slot and new clusters from the free set, which does not yet include the old chain. The old
     chain is named by no entry, so nothing can reach it.
   - The only difference from before is the ENOSPC window in 3.
5. **Teardown with many open-unlinked files.**
   - Teardown pushes only rows already marked pending, and each was admitted when marked. So its pushes are inside
     FREE_WORK and cannot overflow the queue, whatever their number.
   - The structural bounds also hold: 4 descriptors per process (`NFILE`) and 16 open-file rows (`NOPENFILE`).

Not run: kernel8-test (base red, as above), the whole `./arroyo check`, mutations, a spec replay.

## R18 (the R17/R17b review's conditions; the last round on this branch): the witness at 2ff025888

Lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, clean tree at 2ff025888, run once (rc=1, run to its end, not
truncated: 2727 lines; one other seat's QEMU at its start). FATREPLACE PASS at line 1969 of
`r18-testfat-sf-serial.log`, the same fields as R17 and R17b; excerpt `r18-testfat-sf-excerpt.log`.

Red: the six base reds plus `SERIALTX`, which is not in FIXTURE_FLAKES:
`masked_b=135 (want 0) ... residue=7 dropped=0` (serial line 1095). It is not from this round: R18's diff reaches x86
only as one constant `false` argument to `defer_old`, which answers `false` off aarch64 EL0, and SERIALTX passed at
fde95351f and 83aac1e34. It was not re-run.

Type-checks once at 2ff025888: x86 (witness) and aarch64 (witness, virt_el0), 0 errors, and no warnings beyond R17b's.

**The aarch64 changes of R15, R16, R17, R17b and R18 have run on NO lane.** x86 does not compile them. The one
aarch64 lane that mounts the EL0 FAT volume (`./arroyo kernel8-test`) stops at its pre-boot banner-cert base red
(R17). They are owed ONE kernel8-test run once that lane's base red is fixed (another worker is on it).

All references are `arch/aarch64/syscall.rs` unless named.

1. **The reaper acts on what a pass did.**
   - `free_orphan_chain` (5060) returns `Reap::{Freed, Requeued, Orphaned}` (28036). The reaper (5338) returns the
     FREE_WORK unit on Freed or Orphaned, never on Requeued. The global flag is gone.
   - The double-orphan fixture admits its two pending rows (21810 and the next mark) and frees through
     `queue_chain_free` (21832). It then waits for FREE_WORK to drain before its fresh-mount check, so the count
     cannot drift.
2. **Zero-wait lock.** The reaper takes the volume lock with `replace::vol_try_lock` (fs/fat/replace.rs:177: one
   compare-and-swap, re-entrant by owner) at 5329. On busy, and on a Busy mount or free inside `free_orphan_chain`,
   the head goes to the queue's TAIL (`deferred_free_push_tail`, 28046; the pop takes the last), then the reaper
   yields. There is no 4 x `hw_wait_budget` spin.
3. **No reaper.** The reaper marks itself live (5312). `FreeAdmit::take` prints one loud `U11-defer: WARNING` line
   (28073) when no reaper task runs. QUEUE REAPEREVERYWHERE is filed.
4. **Empty files.** `FatBackend` unlink and truncate(0) (fs/vfs.rs:1549, 1519) call `defer_old` with no
   `first != 0` short-circuit, so an EL0 opener of an empty file gets its row marked. A pending head of 0 is never
   queued and holds no admission.
5. **sys_unlink after slot recycling. BUILT, with one field.**
   - `OpenFileRow.name_gone` (4923) is set when a NAME is deleted:
     - `sys_unlink`'s own row (27956);
     - every live row of the slot when `openfile_mark_pending_or_none_by_dir` is called with `gone`: from
       `sys_unlink`'s other-row mark, `bus_rm`, `bus_write`'s truncate, and `FatBackend` unlink/truncate.
   - A replace passes `gone = false` (its name stays), so a replace's defer is told apart from an unlink by that one
     field.
   - `sys_unlink` through a row whose name is gone answers ENOENT: before the ACL clear (9346; the field only ever
     turns true) and again under NAMESPACE before the `0xE5` (9387).
   - The reviewer's sequence: A and B share F's row; A unlinks (the row gets `name_gone`); G reuses the slot on a new
     row; B's `sys_unlink` answers ENOENT and G stays.
   - Not covered: a descriptor's other paths (read, write, grants) on a recycled slot. That is QUEUE (16), with the
     0-cluster compares.

### R18 closing (mechanical, no review round)

- **SERIALTX.** It failed once at 2ff025888 (`masked_b=135`) and passed at fde95351f and 83aac1e34. It is not in
  FIXTURE_FLAKES, and the reviewer read no x86 serial path in the diff. One sighting does not register a flake.
- **Reaper.** When the volume lock is held, the head goes back to the tail WITHOUT a `REAPER_SEM` post. The reaper
  then asks for the volume-released event (`replace::vol_release_wanted`; `VolGuard::drop` posts through
  `reaper_kick`), re-tries once, and parks on `REAPER_SEM`. It cannot spin when the head is the only entry, and the
  permit count does not grow.
- **The double-orphan fixture** admits each row only after its descriptor exists.
- **`sys_unlink`'s doc** now gives `-ENOENT` as "the handle's file was deleted or overwritten; re-open by name",
  and `-EAGAIN` for the queue.
- **QUEUE (17) MOVERECYCLED** is filed.
- Type-checks only. No QEMU this step, so none of this has run.
