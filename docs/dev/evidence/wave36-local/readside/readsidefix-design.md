# READSIDEFIX (LEDGER SR10249) — design, before any edit

Branch exec-readside @ 7c63df7d8, worktree /home/pmes/src/github.com/pmes/exec/readside.
Review: scratch/fold/NOTES.txt "READSIDE REVIEW" (F1..F5). Every line re-measured at 7c63df7d8.

## ALIGN

**The ONE absence test.** A store probe's answer is classified once, into a neutral `Answer`, and ONE pure function
decides what the answer means: `wholefile_core::presence::presence(Answer) -> Presence` (new no_std module
`unaos/libs/fs/wholefile_core/src/presence.rs`; the crate already is the shared read-rule home, zero deps, host tested in
GATE-HOSTTESTS, a path dep of the kernel and ring 3).

```
Answer   = Read | NoDevice | NoVolume | Busy | Failed | Keyed | Foreign
Presence = Present | Absent | Doubt { busy } | Foreign
presence: Read -> Present; NoDevice, NoVolume -> Absent; Busy -> Doubt{busy}; Failed, Keyed -> Doubt{!busy};
          Foreign -> Foreign
```

Rule in words: **absence is never a hold; only a real read error (or busy, or a key not yet given) on something that
exists is doubt; a volume that is there in a form this build cannot read (Foreign) is said for what it is and is not
held, because asking again cannot change it this boot.**

The error -> `Answer` mappings (each written once):
- `unafs::presence::of_part(&PartError)` and `unafs::presence::of_fs(&FileSystemError)` in the UnaFS crate (host
  tested there; `unafs` gains the zero-dep path dep `wholefile_core`):
  `PartError::{NoSignature, BadGptSignature, Malformed, OutOfBounds}` -> NoVolume (a parser that cannot read a
  partition table found no UnaFS volume there: a superfloppy FAT, an installer stick, a blank disk); `Device` -> Failed.
  `FileSystemError::Superblock(InvalidMagic)` -> NoVolume (unchanged rule from `store_absent`: SECURITY's whole-volume
  doubt rule); `Superblock(InvalidVersion)`, `Incompatible`, `ReadOnly` -> Foreign; `KeyRequired`, `KeySlot` -> Keyed;
  `NotFound`, `RootMissing` -> NoVolume ONLY for the probe that asks "is there a volume" (not used for a file; files
  keep `native_miss`); everything else (storage, codec, CorruptVolume, geometry, block-size) -> Failed.
- kernel `fs::unafs::answer_of(&MountError)`: `NoStorage` -> NoDevice, `BadSectorSize`/`NoVolume` -> NoVolume,
  `Busy` -> Busy, `Part(p)` -> `of_part(p)`, `Fs(f)` -> `of_fs(f)`. `store_absent(e)` becomes
  `presence(answer_of(e)) == Absent` (same set it has today plus nothing new: the set is unchanged, it is now SHARED).
- kernel `fs::fat::answer_of(&FatError)`: `NoDisk` -> NoDevice, `NotFat` -> NoVolume, `Busy` -> Busy,
  `Unsupported` -> Foreign, everything else -> Failed. `fat::store_absent(e)` = `presence(answer_of(e)) == Absent`.

**Every caller of the one test** (after the change):
1. `fs::unafs::store_absent` (native ACL row read, scan, clear, persist fallbacks; 7 existing call sites unchanged).
2. aarch64 `atr_maybe_boot_rebuild` / `acl_reask` -> through `wholefile_core::presence::AclStore` (F1).
3. `fs::bootdisk::native_probe_absent` (the native probe of the bound FAT root; F2).
4. `fs::unafs::ensure_nvme_root_grant` + `nvme_absence_conclusive` (F2).
5. `install::ahciroot::absence_conclusive` (F2; a declined SATA port answers Failed: see F2).
6. `fs::users::acct_mount_err` (the FAT accounts store's R77 no-store rule: was its own `NotFat | NoDisk` match).

**Lines outside it, and why** (they classify FILES, not stores, or are another layer):
- `fs::vfs::native_miss` / `sysleaf::stat_absent` / `El0LocateError::NotFound`: "is this NAME absent" inside a volume that
  is there. Absence of a name is `NoSuchPath`; F4 moves "name present, inode missing" out of absence at the crate.
- `ahciroot::ours_unafs_part_r` per-disk "ours" verdict, `nvme_root_one` two-volume refusal: content verdicts about a
  volume that IS there (not absence questions).
- `fs::unafs::is_absent(&FileSystemError)` (ACL row file missing = no row): a name question, kept.
- `fs::unafs::bind_mount`'s probe-walk admission (unafs.rs:688-695) asks a DIFFERENT question ("may another handle be
  probed past Global without binding an impostor"): it calls the one test and keeps ONE stated exception, `Fs(_)`
  (a volume WAS located on Global and refused, incl. InvalidMagic): `absent(e) && !matches!(e, Fs(_))`.

**Busy at a probe.** Outside `with_unafs` a block-layer Busy reaches `locate_on` as
`Part(Device(Io("block layer: Busy")))` (unafs.rs:286-291). The kernel's `answer_of` recognises exactly that form
through one helper `sector_busy(&SectorError)` written beside the formatter, so the probe answers Busy (Waiting), never
Failed.

## F1 — aarch64 native ACL hold (design)

Faults at 7c63df7d8: `atr_maybe_boot_rebuild` (arch/aarch64/syscall.rs:18066) holds on `block::info().is_none()`
(:18070) and on every `fat::mount()` error (:18075) incl. `NotFat`/`NoDisk`; `sys_pathio` (:26166) returns `-EIO` for
every `SYS_PATH_WRITE` while held; `sys_pathio` never calls `acl_reask` (:27977); `bus_cp` (:22739) and `bus_write`
(:22837) refuse every call at entry while held; `open_locate` (:24757) refuses every new name while held.

The decision moves into `wholefile_core::presence::AclStore` (pure; the kernel holds one in a `sync::Mutex` and mirrors
"held" into the existing `ACL_HELD_ALL` atomic for the hot path under `OWNED_FILES`):

```
AclState = Unasked | Rows(n) | NoStore | NoDevice | Held { busy } | Foreign
AclStore::answer(now, Answer, rows) -> Said     // the boot rebuild or a re-ask answered
AclStore::ask_due(now, device_present) -> bool  // Held: the Deferred is due; NoDevice: a device is present now
AclStore::held() -> bool
hold_refuses(held, Target { governed, exists, has_row }) -> bool = held && governed && exists && !has_row
```

answer(): Present -> Rows (release if held; Deferred reset); Absent with NoDevice -> NoDevice (no hold; the rebuild is
owed when a device appears); Absent otherwise -> NoStore (no hold, settled); Doubt -> Held, paced by the existing
`wholefile_core::Deferred` (BUSY_BUDGET from the first busy, then every 1000 ms; never a new retry); Foreign -> Foreign
(no hold, said once: `[acl] native store foreign (<what>) -> not readable by this build; its owner rows are not
enforced this boot`).

Kernel wiring (aarch64 only; compile-checked only — no aarch64 runtime lane can run from this job):
- `atr_maybe_boot_rebuild` = `acl_ask(now)`: probe -> Answer (`block::info()` none -> NoDevice; `fat::mount()` err ->
  `fat::answer_of`; `native_acl_scan()` err -> its Answer (AclUnreadable gains `answer: Answer`, `busy` derived);
  `acl_install_rows` fat-dir err -> `fat::answer_of`); `AclStore::answer`; wire line per change.
- `acl_reask()` (already first in sys_open, sys_unlink, sys_fgrant, bus_cat, bus_cp, bus_write, bus_rm, bus_mv) becomes:
  `if AclStore::ask_due(now, block::info().is_some()) { acl_ask(now) }` — so it covers BOTH the held re-ask and the
  late device (a USB disk that registers after the launcher: the first ACL syscall after it registers runs the rebuild
  BEFORE that syscall consults OWNED_FILES). Added first in `sys_pathio` too.
- Hold width (exactly the doubt): the per-file verdict `owned_access_ok`/`owned_unlink_permitted` keep their existing
  "no row + held -> refuse (-EIO via acl_refused)" (that IS `hold_refuses(held, {governed, exists, !has_row})`; it now
  calls the core fn). REMOVED: `bus_cp` and `bus_write` entry refusals (an existing destination is checked by its own
  row like every file; a new name is not a file whose owner is unknown), `open_locate`'s new-name refusal, `sys_pathio`'s
  blanket `SYS_PATH_WRITE` refusal. ADDED in `sys_pathio` while held (read or write, every flag, and a rename's
  destination; a DIRECTORY or a name the EL0 walk calls `Invalid` (e.g. `/`) is never refused: directories have no
  OWNED_FILES rows, as `sys_open` exempts them at syscall.rs:9085): resolve the path through `vfs::el0_resolve`-equivalent naming (`MountTable::resolve` + `same_storage`
  with the EL0 FAT `Default` source — the volume OWNED_FILES governs); off that volume -> not governed, proceed; on it,
  `el0_locate(create=false)`: `Ok(slot)` with no row -> `-EIO`; `NotFound` -> a new name, proceed; any other error ->
  `-EIO` (cannot tell). Note (pre-existing, not widened): the path surface does not consult OWNED_FILES in normal state
  (FatBackend's volume posture); the held refusal keeps the hold's promise ("a file whose owner is unknown is handed to
  no program") on that surface too; the gap itself goes to QUEUE as a finding.
- AclStore remembers a store shown to exist: Read, Keyed, Foreign, or a Failed/Busy the caller marks `located` (the
  kernel's AclUnreadable gains `located`: true for a failure after the native volume was located — `Fs(_)` at mount,
  the root listing, a row, the FAT directory after rows were scanned; false for NoStorage/Part/Busy at mount and every
  `fat::mount()` error). A busy or a mount error at boot proves nothing (Busy then NoVolume -> NoStore, not held).
  Shown to exist: a later NoVolume is Failed (stays held; a zeroed sector from
  a flaky disk never ends a hold); NoDevice from Held (unplug) is NoDevice (owed, rebuilt on replug).
- The `by_name_spawn_multivalued()` gate moves INSIDE `acl_ask`: gated off, the answer is NoVolume -> NoStore (settled,
  never re-asked), so Unasked never loops.
- Read-only native volume: mounts (crate `fs.rs:798-801`: read-only mounts, reads work), so its rows are READ -> Rows, no
  hold. If a mount ever answered `ReadOnly`, it is Foreign (said), never held.
- Doc: SECURITY.md line 511 rewritten to what the code does, `[ ]` with "not yet shown on a running aarch64 system";
  QUEUE pi-lane line naming the witness lines for: healthy boot (NO `[acl] ... held` line; `[acl] native store rows=N`
  or `no native store`), late disk (`[acl] native store owed: no block device at boot` then `[acl] block device
  appeared -> rebuilt rows=N` before the first ACL verb on it), injected unreadable store (the fixture below: held, then
  released; no new knob).
- Injection for the pi lane: a witness-only fixture `tests aclhold` (aarch64, `witness`) that drives the REAL kernel
  `acl_ask` path with a forced Answer (Failed, then Read) through a test seam in `acl_probe` (`ACL_INJECT` atomic, set and
  cleared only by the fixture) and prints `:: ACLHOLD: held=1 refused_norow=1 allowed_row=1 allowed_new=1
  allowed_other_volume=1 released=1 -> PASS ::`. Compile-checked here; the QUEUE line asks the pi lane to run it.

### F1 table (aarch64; "sees" = what a person sees)

| boot shape | probe answer | state | refuses | person sees |
|---|---|---|---|---|
| healthy: FAT root + native store readable | Read | Rows(n) | nothing beyond owners' own rows | normal |
| healthy: FAT root, no native volume (QEMU aarch64 usb.img with no FAT; Pi card with only FAT) | NoVolume / fat NotFat | NoStore | nothing | normal, no hold line |
| healthy: no block device yet at the launcher (USB disk registers late) | NoDevice | NoDevice -> rebuild at first ACL verb after the device appears | nothing (no FAT files exist until then) | normal; owners' rows enforced from the first verb that can reach the disk |
| read-only native volume (unknown ROCOMPAT bits) | Read (crate mounts read-only) | Rows(n) | nothing | normal |
| incompatible native volume (unknown INCOMPAT / version) | Foreign | Foreign | nothing; said on the wire | normal; the wire says the rows are not enforced this boot. **FAILS OPEN BY DESIGN (the brief's order: "not a hold forever: say what it is")**: an older kernel on a newer card makes owned FAT files public for that boot. This reverses SECURITY.md:511's "incompatible ... is no answer"; written in SECURITY.md as an open decision for Peter, not hidden. |
| keyed native volume, key not given | Keyed | Held, re-asked | FAT files with no row in RAM (-EIO) | apps cannot open files whose owner is unknown until unlock; saves of new files and files with known owners work |
| store busy at boot | Busy | Held (Waiting, then Unreadable after 2 s), re-asked every 1 s | same | same, ends by itself when it reads |
| real I/O error on the store | Failed | Held, re-asked every 1 s | same | same |
| paths on another volume (native `/home`, `/volumes/X`) | — | any | never | normal |

## F2 — the accounts seat (design)

Faults at 7c63df7d8: `native_probe_absent` (fs/bootdisk.rs:3189) is conclusive only for `NoVolume|NoStorage`, so a
FAT root whose partition sector the parser rejects (`PartError::{OutOfBounds,Malformed,NoSignature}`) is inconclusive
forever; `nvme_absence_conclusive` (fs/unafs.rs:6424) needs `NVME_ROOT_NONE`, never set with no namespace
(`ensure_nvme_root_grant` :5061 returns before) nor on a blank namespace (`Err(_) => return false` :5069);
`ahciroot::absence_conclusive` (install/ahciroot.rs:256) is never conclusive once a SATA port declined (DMA, IDENTIFY
or zero size; ATAPI never counts, ahci.rs:723-729) — that stays Doubt, now with a cause on the screen. Unsettled = `AcctErr::Read{busy:true}` -> Deferred -> Unreadable after 2 s, forever. Also measured
(serial-login-n2.log, the plain login lane): the seat latched `fat` BEFORE the root's disk (USB global) enumerated —
`PENDING` matched a fingerprint of the disks present then; on a machine whose native root is on the late disk that
latches the FAT copy (the installer copy, users=0 -> first-user form over existing accounts).

Change: ONE pure decision `wholefile_core::presence::settle(Inputs) -> Settle` and `root_settled` calls it:

```
Inputs { walk_busy, root: Bound { probe: Answer } | NoneCurrent | Unknown, pass_verdict: bool, readers: [Answer] }
Settle = Settled | Wait | Doubt { busy }
- walk_busy -> Doubt{busy:true}
- Bound{probe}: probe Present -> Settled (native); Absent|Foreign -> readers all Absent|Foreign -> Settled, any reader
  Doubt -> Doubt; probe Doubt -> Doubt
- NoneCurrent: pass_verdict ? Settled : Wait        (x86: the root pass verdict, bound or settled-none after 30 s;
                                                     aarch64 has no root pass: pass_verdict = true)
- Unknown -> Wait
```

`users::seat_pass`: Settled -> seat; **Wait -> a new `AcctErr::Wait` that publishes nothing and is never handed to the
Deferred** (the splash keeps "Waiting for the disk"; bounded by the root pass's 30 s); Doubt -> `AcctErr::Read` (the
Deferred decides Waiting / Unreadable, as today). The reader answers: AHCI `root_port` -> Read; `ROOT_NONE` /
prefer-sdhc / (no disk registered AND no port declined) -> NoDevice (Absent); a DECLINED port (a SATA disk seen whose
DMA, IDENTIFY or size failed — ATAPI never counts, ahci.rs:723-729) -> Failed (Doubt: a disk that exists and cannot be
read; the screen says "A disk did not start."); any registered disk unread or an installer holding the slot ->
Failed/Busy. NVMe: grant live -> Read; `NVME_ROOT_NONE` / prefer -> NoVolume; no controller found (nvme.rs:585) ->
NoDevice (probe synchronous at pci.rs:1072, before any storage pass); a controller found and not brought up
(nvme.rs:590-598, a new `nvme::DECLINED` flag) -> Failed (Doubt, same words); `locate_on(Nvme)` error -> `answer_of`
(absent caches `NVME_ROOT_NONE`: the blank-disk case).
`unafs_state`'s "present-on-other-handle" arm (bootdisk.rs:1300-1304, `_ =>` after `bind_now()`) is SPLIT and the
native probe stores an `Answer` (not 1/2): `mount_bound_handle() == Some(other)` -> Doubt with the cause "Two disks hold
a system volume. Remove the one you did not start from." (only when a second disk really holds the mount);
`None` -> the boot disk's OWN verdict, never `bind_now()`'s error (that is Global's when the boot disk is not Global:
bind_mount :696-715). NO extra mount (no throwaway instance, no drain, no K4 hazard, no per-pass cost): `bind_mount`
records each handle it tried and that handle's `answer_of` in a small table reset at the start of each bind (Global's
attempt and each walk candidate's, inside the bind it already runs under the BIND latch / ticket); `unafs_state` reads
it: `bind_now` Err(Busy) -> Busy; the boot handle was tried -> its answer, where Absent is FAILED (contradicts the
`locate_on(handle) = Ok` just read on the same disk); the boot handle was NOT tried (the walk stopped at Global's
`Fs(_)` or `Part(Device)`) -> Global's answer if Busy, else a new cause `OtherVolume`: "Another disk holds a system volume
this build cannot open. Remove it." ONLY when the walk stopped at Global's `Fs(_)` / `Part(Device)` (recorded); the
boot handle not tried because it is never bound lazily (`bind_probe_admitted` refuses `Ahci`/`Nvme`, unafs.rs:590-603:
an AHCIBOOT/NVMe FAT root with no root grant) -> Other::Policy: the grant readers decide (a reader in Doubt is Doubt; else Settled, not native), said `[vfs] native volume on
<handle> is not bound without a root grant -> the FAT is /`; an admitted handle not tried with the walk run to its end
cannot happen: `debug_assert!`, answered Failed. (Pi booting from USB with a refused old UnaOS card in the slot; Orin from its card
with such a stick). A Busy from the boot handle's own attempt arrives through `sector_busy` (Part(Device(Io("block
layer: Busy")))) or MountError::Busy. Then: Busy -> Doubt{busy}
(Waiting; `seat_pass` re-runs the bind through `vfs_mount_table()` every pass), Foreign -> settled exactly as F1 calls the
same volume (FAT seat; said `[vfs] native volume foreign -> not the root this boot`), Keyed / Failed -> Doubt with that
cause ("The system disk is locked." is never reached: keyboot holds earlier; "The system disk could not be read.").

The Unreadable screen gets the cause in words a person can act on (`users` hands `login::open_unreadable` a short why):
busy -> "The disk is busy."; read -> "The disk reported a read error."; damaged (parse/CorruptVolume) -> "The accounts
file is damaged."; native-probe -> "The system disk could not be read."; keyed -> none here (keyboot holds earlier).

### F2 table (both arches; "accounts" = the store this boot reads)

| boot shape | before (7c63df7d8) | after | no accounts yet | accounts exist |
|---|---|---|---|---|
| FAT root, no native volume (UnaFS parser: NoVolume) | settled | Settled | first-user form | login screen |
| FAT root, partition sector rejected (superfloppy / installer stick: NoSignature, Malformed, OutOfBounds) | **never settled -> Unreadable forever** | Settled (NoVolume) | first-user form (installer: its stage) | login screen |
| FAT root + a native volume present on the same disk | Bound probe Present | Settled native | first-user form (fresh /system/USERS.DAT) | login screen |
| native root | sacred -> settled | same | first-user form | login screen |
| nvme build, no NVMe controller / namespace | **never settled** | Settled (NoDevice) | first-user form | login screen |
| nvme build, blank NVMe (no MBR) | **never settled** | Settled (NoVolume, cached) | first-user form | login screen |
| ahciroot build, a declined SATA port (DMA / IDENTIFY / zero size) | never settled, Unreadable with no cause | Doubt: Unreadable, "A disk did not start." | Unreadable (cause) | same, never the form |
| ahciroot build with an ATAPI drive (never declined) | settled | Settled | first-user form | login screen |
| nvme build, controller found, not brought up | never settled | Doubt: Unreadable, "A disk did not start." | Unreadable (cause) | same |
| boot disk carries UnaFS while another disk's UnaFS holds the shared mount (Pi USB boot + UnaFS card in the slot) | never settled, no cause | Doubt, "Two disks hold a system volume..." | Unreadable (cause) | same |
| boot disk's one native volume bound nothing: busy | never settled | Doubt{busy}: Waiting, re-bound each pass | first-user form once it binds | login screen once it binds |
| boot disk's one native volume bound nothing: foreign (newer card, older kernel) | never settled | Settled (FAT seat), said | first-user form on the FAT store (said: the native volume is not readable by this build) | the FAT copy's accounts; the native accounts are not readable by this build (said) |
| boot disk's one native volume bound nothing: corrupt / I/O | never settled, no cause | Doubt, "The system disk could not be read." | Unreadable (cause) | same |
| AHCIBOOT / NVMe FAT root on its one disk with a UnaFS partition, no root grant | never settled | Settled (Policy), said | first-user form on the FAT store | login screen (the FAT store's accounts) |
| boot disk healthy, Global carries a UnaFS volume this build refuses (Pi USB boot + old/keyed/incompat card in the slot) | never settled, no cause | Doubt, "Another disk holds a system volume this build cannot open. Remove it." | Unreadable (cause; pulling the card ends it) | same |
| ahciroot build, a registered disk that cannot be read | Unreadable | Unreadable (Doubt) | Unreadable screen, "The system disk could not be read." | same |
| root disk appears late (x86 unafs build) | seat latched on the disks present then | Wait until the root pass verdict (bound, or none after 30 s) | first-user form after the root binds | login screen |
| root disk appears late (x86 build without unafs: the login lane's image) | settled at once | same | first-user form | login screen if the accounts are on the volume the store pinned; RESIDUAL (pre-existing, STOREMOVE users.rs:2779): on an sdhcblk machine whose accounts are on a slow USB boot stick, the store pins the card's FAT before the stick enumerates (serial-login-n2.log: `store pinned via=sdhc`, root later `source=global`) and the first-user form shows on the card's empty store. QUEUE line. |
| root disk appears late (aarch64) | store_ready waits for the store disk; root on the same disk | same | first-user form | login screen |
| store there, unreadable (busy past 2 s, I/O, bad image) | Unreadable | Unreadable with the cause | Unreadable screen (cause) | same, never the form |

Correction to the first cut: serial-login-n2.log is a unafs-UNBUILT image (`unafs=unbuilt`), where `root_settled` is
true at once and correctly so; the late-disk Wait matters only on unafs builds.
Residual (said, not closed): a native root disk that arrives AFTER the x86 root pass settled none (30 s) finds the seat
already latched; QUEUE line.

## F3 — create decided by a failed stat

`user-una/src/tree.rs` `new_file` :245, `new_dir` :258: `vein_ring3::files::exists` (Ok(false) only for ENOENT);
`Ok(true)` or `Err(EISDIR)` -> EEXIST; `Ok(false)` -> create; any other `Err(e)` -> refuse with e, and the status line
says "could not tell whether <name> exists (<errno word>); nothing was created". Survey every `user-*` crate and the
kernel shell/file verbs for "create/truncate decided by a failed stat/open/exists/read"; table of every site judged
goes to evidence `f3-sites.txt`.

## F4 — directory entry whose inode is not in the map

`unafs` crate `resolve_path_via` (fs.rs:2664): after a component's entry is found, `imap.get(id) == 0` ->
`CorruptVolume("directory entry names an inode not in the map")` (no I/O; covers the leaf AND every intermediate
directory, which today reads `NotFound` from `ls_via -> read_inode` and becomes absence too). The one place: every
caller (kernel `native_miss`, sysleaf, ACL, snapshot view) resolves through it. Host test in the crate: build a volume,
zero the leaf's imap slot in RAM through a `#[cfg(test)]` seam, `resolve_path` -> CorruptVolume, not NotFound/RootMissing;
and `native_miss`'s caller sees `Backend("unafs-damaged")` (kernel word for the screen; compile-checked).

## F5

(a) BUSYREAD skips on the plain login lane because it runs on the root pass's NONE verdict (38.7 s, the USB global disk
not yet enumerated) — serial-login-n2.log: `[tests] release n=7 verdict=none` then `:: BUSYREAD: -> SKIP reason=no-root ::`
and the root binds afterwards. It is a timing skip, not the retry. The mutation is re-run on the aether lane (native
root, BUSYREAD PASS unmutated on a1); run-login-m1.txt and the LEDGER clause are corrected to say the m1 capture shows
nothing.
(b) `files::append` replay on -EAGAIN: every request is offset-addressed (TRUNC at 0, chunks at `offset+done`), so a
replay after a write that landed rewrites the same bytes at the same offset: idempotent. Callers read: Midden
main.rs:486 (TRUNC 0), :536 (`hist_size`, TRUNC iff 0), :1262 (TRUNC empty), Lumen main.rs:1378/1435/1457/1498 (same
shape). Keep; the Path loop is factored to take its writer so a host test proves replay identity (request bytes equal,
the modeled file equal to a single landing, including "landed then EAGAIN"); disclosed in sites.txt.
(c) `put_file_said`: `put_cut`'s line names what happened: "after the old file was removed" only when `had`; a
create/write failure on a NEW file says "a new file was begun: it may be absent or cut".
(d) aarch64 `SpinMutex` IS `crate::sync::Mutex` (syscall.rs:28 `use crate::sync::Mutex as SpinMutex;`), so NAMESPACE
and OWNED_FILES guards are already counted by `span_hold_take`. The IRQ mask is not: each permit slot records the DAIF.I
state at `pausable` entry; `busy_pause` refuses when IRQs are masked now and were not at entry (an `IrqGuard` taken
inside the span); `debug_assert!` on both terms before the sleep.
(e) hunks.md's added section gains the vein_ring3 append retry + Midden write_at rows; the "IDENTICAL (27 lines)" count
in login-compare.txt is recounted from the captures and corrected.

## Not touched
player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, text.rs, audio_core; no save-side mechanism.

## MEASURE (seventh pass): PASS
Residuals the measure named, stated: (R1, fails closed) `seen` lasts the boot: pulling the disk whose rows were read and
plugging a different disk with no native volume holds the store until reboot. (R2, fails open, narrow) a
`MountError::Busy` from `with_unafs` after the volume mounted is marked `located=false`; a store answering that, then
one flaky "no volume", releases to NoStore.

# ADDENDUM — the second review (scratch/fold/NOTES.txt "READSIDE SECOND REVIEW", D1..D6, H3), at 3ef602173

## ALIGN (unchanged root, three additions)
The ONE absence test stays `wholefile_core::presence::presence`. Additions to the pure core, each tested:
1. `Answer` gains `Damaged` (a structure that read and is corrupt: CorruptVolume, geometry, codec, a bad FAT chain) and
   `NotStarted` (a device seen and not brought up: AHCI DECLINED, NVMe DECLINED). Both are Doubt. `Failed` is now only a
   read error. `Foreign` keeps "this build cannot open it" (unknown INCOMPAT/version, an unsupported FAT, a grant whose
   layout this build cannot address).
2. **Foreign is HELD, never public, never re-asked** (D4, the seat's decision): `AclStore` Foreign -> `held() == true`,
   `ask_due == false`; the `[acl]` line says files without a row are refused for this boot and why. `settle`: a Foreign
   boot-disk probe or grant reader is `Doubt { Foreign }` (Unreadable screen, "written by a newer UnaOS"), never the
   FAT seat. SECURITY.md says this is the seat's decision.
3. `Why` carries the `Answer` it came from: `SystemDisk(Answer)`, `Reader(Answer)`, `OtherVolume(Answer)`,
   `TwoVolumes`, `Store(Answer)` (the accounts store's own read), `StoreDamaged`, `Binding` (a grant live and the root
   not bound yet). ONE pure `words(Why) -> (&str, &str)` gives the screen's two lines; a table test asserts every
   (state, string) pair (D5): keyed -> "needs its key"; cannot open -> Foreign only; did not start -> NotStarted only;
   read error -> Failed only; damaged -> Damaged only; busy -> Busy only.
4. **The walls** (D1): ONE pure `may_publish_no_store(NoStoreIn { wall: Wall, fat_store: Answer, accounts: Accounts,
   settle: Settle, native_bound: bool }) -> bool`. `Accounts = Unasked | Waiting | Unreadable | Known`. True ONLY when
   the FAT store is Absent, accounts are Unasked (nothing found, nothing waiting), no native root is bound, and the seat
   is `Settled { native: false }`. Every Desktop/no-store publisher calls it: `desktop_allowed`'s 30 s wall and the
   `MOUNT_REFUSAL_BOUND` (R77 NotFat/NoDisk) path. The first-user form is opened only by `stage_resolve` after a
   SUCCESSFUL read of the seat (try_load Ok) — stated and tested as `may_open_first_user(Accounts::Known, users==0)`.
   Kernel: `AcctErr::Wait` sets ACCT_STATE "waiting" (it was never set: the D1 regression).

## D2 — grant readers carry the bind's own answer
AHCI `absence_answer` / NVMe `nvme_root_answer`: a live grant is no longer "Read". With the grant live: the root bound
on that handle -> Read; else the answer `bind_try` recorded for that handle (Foreign / Damaged / Failed / Keyed / Busy);
no record yet -> Busy ("binding"). NVMe grant not made: `nvme_grant_lbas` None (4Kn misaligned) -> Foreign (a layout this
build cannot address) recorded in NVME_ANSWER; `hold_nvme_root_grant` refused -> Busy; nothing left at 0 meaning Failed.

## D3 — keyboot probe never latches PASS on a failed read
`keyboot_probe` -> `KbProbe { Keyed(h), Unkeyed(h), NoRoot, Undecided(Answer) }`: a locate that is absent skips the
handle; a locate busy/failed, or a slot read that failed, is Undecided. `keyboot_hold`: Keyed/Unkeyed/NoRoot latch as
before; Undecided latches NOTHING, is paced by a `Deferred` (busy: hold inside the budget; after it, or a read error:
the boot goes on and the probe is asked again every second); a later Keyed takes the Unreadable screen down and opens
the unlock form.

## H3 — the store ladder's NVMe rung
`store_ready_from(global, sdhc, ahci, nvme)` / `store_via_from(.., nvme)`: Global > Sdhc > Ahci > Nvme; `StoreVia::Nvme`
mounts `fat::BlockSource::Nvme` (read-only FAT: on an NVMe native root the seat is /system/USERS.DAT). Also R77 on a
native root: when the FAT store rung answers absent but a native root is bound (`sysleaf::active`), the FAT copy is
taken as empty and the seat is read (it was the no-store Desktop).

## D6 — new rows (each a pure test): granted root Foreign / damaged / misaligned; Wait against each wall; NoneCurrent +
pass verdict with a grant reader holding the accounts (consulted: readers run in NoneCurrent too); aarch64 root disk late
and on another disk than the store; a keyed root the probe missed (Undecided -> re-asked).

## ADDENDUM, measure 1 answered
1. `Other::Policy` (a native volume on the boot disk this build does not bind: no root grant, two volumes, a beside
   partition of another type, root-prefer-sdhc) is `Doubt { NotOpened }`, never the FAT seat: "This disk's system volume
   is not opened by this build." (fails closed: a person never becomes administrator over accounts this build did not read).
2. D2's named shape (a newer UnaOS on the internal disk, an older stick booted): the chosen trade, stated in the tables and
   SECURITY: the Unreadable screen with "This build of UnaOS cannot open the system disk." for that boot — never the first-
   user form over the newer accounts. Boot the newer medium. (Fails closed by the seat's decision.)
3. A read-only store seat: `may_open_first_user(accounts, users, writable)`: Known, 0 users AND the seat writable. A FAT seat
   on a read-only rung (AHCIBOOT, NVMe FAT: their write veto) with no users is the Unreadable screen "The disk that holds the
   accounts is read-only here.", never a form that cannot save (pre-existing on AHCI; H3 does not copy it to NVMe).
4. `RootSeen::Unknown` honours the pass verdict: before it, Wait; after it (and always on aarch64), `Doubt { busy: true,
   Searching }` ("Still looking for the system disk."): Waiting inside the busy budget, then the screen with that cause, which
   closes by itself when the root settles. Wait is therefore bounded on every arch.
5. No FAT store: `try_load` asks the seat decision before answering NoVolume: Doubt -> `AcctErr::Read` (the Unreadable screen
   with the seat's cause), Wait -> `AcctErr::Wait`, native root bound -> the FAT copy is empty and the native seat is read,
   `Settled { native: false }` -> NoVolume (R77's no-store rule, through `may_publish_no_store`).
6. Words: Foreign is neutral ("This build of UnaOS cannot open the system disk." / for the store: "The accounts disk uses a
   format this build cannot open."); an over-long or directory store file is `Store(Damaged)`; `Leaf::Error` words map
   busy->Busy, damaged/oversize->Damaged, read/owner->Failed; Keyed with no form: "The system disk is locked and its unlock
   form could not be opened." Each (state, string) pair in the table test.

## ADDENDUM MEASURE: PASS (second pass). Taken into the cut: the writable term is asked EVERY pass (a read-only seat is
`AcctErr::Read { StoreReadOnly }` handed to the Deferred, re-asked every second, the screen closes when the seat becomes
writable); writability comes from the SEAT (native seat: writable; FAT seat: the store volume's write veto), never from the
FAT copy's veto on a native root. The aarch64 lane should confirm no `Searching` UNREADABLE line on a healthy boot (QUEUE).
