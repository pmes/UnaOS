# S3 design sheet: the kernel whole-file replace (SAFE-SAVE-PLAN step S3)

Author: read-only design seat, 2026-12-03. Nothing in any repository was changed for this sheet; nothing was built or run.

Source read: `/root/unaos-bench/scratch/cloud/wave36/rev-unafs`, detached at `211ecbe09` (`unafs: close the third S2
review's findings (SR10250)`), the tip of `origin/exec-unafsreplace`. Every `path:line` below is read at `211ecbe09`
unless another source is named. Kernel paths are under `unaos/crates/kernel/src/` when written `fs/...`, `arch/...`,
`drivers/...`.

Other sources read:
- SAFE-SAVE-PLAN.md is NOT in the `211ecbe09` tree. It was read at `/root/unaos-bench/scratch/cloud/wave36/SAFE-SAVE-PLAN.md`
  (md5 `3bc1f1c6...`, identical to `rev-trunk/docs/dev/evidence/wave36-seat/SAFE-SAVE-PLAN.md` at `99a98dab6`).
- `fatswap_core` (S4's core) is NOT in the `211ecbe09` tree. It is on `exec-rmbp-fatchainswap` at `260fccb5c`; read from
  the executor's copy `/root/unaos-bench/scratch/cloud/wave36/fatchainswap/seat-pristine-lib.rs` (361 lines) and its
  `design.md` (MEASURE: PASS, revision 2). Cited below as `fatswap lib.rs:<n>`.
- FOR-S3.md cites kernel lines "read at ab81964f8". The SR10250 kernel edits are line-neutral
  (`contract3-kernel-lines.txt`); every FOR-S3 kernel anchor this sheet re-read holds at `211ecbe09`: `fs/unafs.rs`
  :361, :372, :567, :792, :826, :829, :842, :895, :996, :1015, :3778, :3801, :4171, :4191, :4205, :4208, :4211, :4222,
  :4234, :4248, :4250, :4261, :4288, :4299; `fs/vfs.rs` :1801-1802, :1852, :1895, :1911, :1937. One FOR-S3 anchor moved:
  the `with_unafs_write` aliases are `fs/unafs.rs:3994` and `:3997` (FOR-S3 says :3996-3997).

Vocabulary. The crate answers `Landed / NotLanded / Unknown` (FOR-S3 §2). The kernel entry answers the plan's three
words, `Replaced / Kept / Unsure` (SAFE-SAVE-PLAN "What apps would call"; `fatswap lib.rs:208-217`), plus the device's
promise `Durable / IssueOrderOnly` (`fatswap lib.rs:91-99`). Section 3 gives the mapping.

---

## 1. ALIGN

**Handler.** Matrix (`docs/CODEX.md:35`, Files). The property is what a file is to a person: a save leaves the old file
or the new file, never half of one. This is the charter `fatswap_core` took (`fatswap lib.rs:19`,
`CHARTER: Matrix (a save never leaves half a file) - seam shared-core`). The new kernel file carries
`CHARTER: Matrix - fs-core` (BP-shape-8, `docs/dev/blueprint/shape.md:20`).

**The no_std cores and their callers.**
| core | the replace it owns | callers after S3 | callers after S4 |
|---|---|---|---|
| `unaos/libs/fs/unafs` | `UnaFS::replace_data` (`unaos/libs/fs/unafs/src/fs.rs:3000`), `UnaFS::replace_fresh` (`:3122`), answer `Replaced<T>` (`:884`), `commit_answer` (`:1641`), `stage_answer` (`:2005`), `flip_answer` (`:2069`), `resolve_doubt` (`:1481`), `standing` (`:1441`), `commit_stats` (`:1553`) | the kernel entry (this sheet) | unchanged |
| `unaos/libs/fs/fatswap_core` (branch `exec-rmbp-fatchainswap`) | `fatswap_core::replace` (`fatswap lib.rs:230`), answer `Answer { outcome, order }` (`:221`) | none (not linked) | the kernel FAT backend (S4) |

**Kernel-only, and why.** The entry (`MountTable::replace`, the `VfsBackend::replace` method and its UnaFS body), the
medium classification (which device promises what), the restart fence, the in-hold discard and the split-commit driver's
answer mapping are kernel-only. Each depends on things only ring 0 has: the one `MOUNT` lock (`fs/unafs.rs:567`), the
commit `TICKET` (`fs/unafs.rs:4006`), the block handles (`drivers/block.rs:563-590`) and what each driver does on a
failed write (FOR-S3 §1). No capability is copied out of a core: the transaction stays in the unafs crate and the swap
order stays in `fatswap_core`; the kernel resolves the name, authorises, calls the verb and maps its answer. The answer
vocabulary reaches ring 3 in S5 as una-abi codes (BP-shape-1), not through a core.

**BP-shape rows, one by one** (`docs/dev/blueprint/shape.md:13-25`).
| row | verdict | why |
|---|---|---|
| BP-shape-1 | kept | S3 adds no syscall and no una-abi number. |
| BP-shape-2 | kept | the replace logic stays in the two cores; the kernel maps answers only. |
| BP-shape-3 | not touched | |
| BP-shape-4 | kept | new names are subsystem names (`replace`, `Saved`, `Order`, `medium`); the medium table names block handles, the vocabulary `readarm::medium_irq_on` already uses (`fs/unafs.rs:5432-5443`). |
| BP-shape-5 | not touched | no experience-layer code. |
| BP-shape-6 | not touched | |
| BP-shape-7 | kept | the medium table keys on `BlockHandle` variants and on `emmc2::card_num_blocks()` (the predicate `open_on` and the read arm use), never on a board, slot or serial. |
| BP-shape-8 | applies | `fs/replace.rs` is a new file under `fs/`: its first line is the CHARTER line above; GATE-CHARTER (`unaos/scripts/charter-check.sh`) holds it. |
| BP-shape-9 | kept | the handler comes from CODEX §2. |
| BP-shape-10 | kept | no new dependency in S3. S4 adds the in-tree path dependency `fatswap_core`. |
| BP-shape-11 | kept | GPL-3.0-or-later header as the sibling `fs/` files. |
| BP-shape-12, -13 | not touched | jetson is compile-only for every leg below (section 7). |

**BP-storage rows, one by one** (`docs/dev/blueprint/storage.md:13-41`).
| row | verdict | what S3 does with it |
|---|---|---|
| BP-storage-1 | kept | the entry resolves through `MountTable::resolve` (`fs/vfs.rs:567`); no second name store. |
| BP-storage-2, -3 | not touched | |
| BP-storage-4 | kept | FAT volumes answer `Kept(NoReplace)` in S3 and write nothing (section 3); S4's FAT body passes `bootfat::refuse` through `FatBackend::authorize_write` (`fs/vfs.rs:1428-1450`). |
| BP-storage-5 | kept | the write posture is asked through the backend (`write_veto`, crate `ReadOnly`), never re-derived. |
| BP-storage-6 | kept | no on-disk change. |
| BP-storage-7 | kept | the kernel calls the one crate's verbs. |
| BP-storage-8 | CHANGED in C1 and C2 | the restart fence and the in-hold discard change the `with_unafs` attempt (`fs/unafs.rs:792-866`); a CHANGED clause is written into the row in the same commits. The lock, the ticket, the read arm and the death release are unchanged. |
| BP-storage-11 | CHANGED in C8 | prefs' `.new` + unlink + rename swap becomes one replace on UnaFS; the FAT-root store keeps the swap until S4. |
| BP-storage-12 | kept | |
| BP-storage-13 | CHANGED in C6 | `/system/USERS.DAT` is written by one replace, no `/system/USERS.NEW`; the FAT-root store keeps `/USERS.NEW` until S4. |
| BP-storage-14 | kept in S3 | Trash's `write_file` (`fs/trash.rs:135-137`) moves with the `put_file` group in C11. |
| BP-storage-21 | CHANGED in C4 | the row says a full volume is mapped at ONE place (`diskfull::write_or_full`, `fs/unafs.rs:3778`). The entry must not add a second mapping: C4 extracts the full-volume note (counter, `[fs] full` line, pending toast) from `write_or_full`'s `NoSpace` arm into one function both call, and the row names the replace verbs as its second caller. |
| BP-storage-24 | kept | every S3 caller passes `keep_version = false`; today's swap releases the old inode with its versions (`put_file` unlinks, `fs/vfs.rs:4004-4008`), so no caller loses a version it has today (open point 2). |
| BP-storage-25 | kept | a replace needs free data blocks for the whole new contents; a refusal is `Kept(NoSpace)`. |
| BP-storage-29 | CHANGED in C6 | its sentence "The kernel's whole-file writers still use the swap of BP-storage-11 until S3" is rewritten in the first commit that moves a writer. |
| §5 row `storage.md:152` | BUILT clause in C10 | `UNAFSREPLACE ... owed S3` gets its `BUILT by SR<n>` clause (the §5 grammar, `docs/dev/blueprint/INDEX.md:136-152`) in the commit that moves the last S3 writer. |

**LAWS sections that govern.**
- §0 Charter before code (`docs/dev/LAWS.md:35-38`): the new file's CHARTER line.
- §3 The blueprint is the front gate (`:107-114`): every CHANGED row above is edited in the commit that changes it.
- §3 one arc, each milestone green and committed (`:105-106`); commit on the executor branch (`:115-116`); never stash (`:127`).
- §4 an executor builds and proves its own fixture, runs no battery (`:308-312`).
- §5 verification comes from execution (`:375-378`); a check that cannot fire is absent (`:402-410`); a fixture lives on
  an entry point the gate's boot executes, proved by the verdict in the capture (`:493-506`); require a property, never a
  limitation (`:525-545`); a truncated run is never a pass (`:468-476`).
- §5 wire beats comment (`:379-396`): the comment at `fs/unafs.rs:361-371` asserts every write is synchronous to the
  medium; FOR-S3 §1 shows where that is false; C4 rewrites it.
- §3 R39, each board's legs are its owner's (`:142-177`); jetson certifies compile and link only (`:171-177`).
- §8 THE SECOND MEASURE, R131 (`:808`): the bench's executor builds from this sheet only after a measurer's `MEASURE: PASS`.
- §8 Peter is asked two things only (`:816-823`): section 8 carries no question for Peter.

---

## 2. Measured present state: every kernel path that rewrites a whole file

Two facts every row below depends on:
- **Busy is folded into I/O today.** A UnaFS `MountError::Busy` becomes `VfsError::Backend("unafs-mount")`
  (`fs/vfs.rs:1631-1633`), which `errno_of` makes `-EIO` (`fs/attrsys.rs:20-32`). A FAT `FatError::Busy`
  (`fs/fat.rs:96-101`) becomes `Backend(fat_reason(Busy))` = `"mount failed"` (`fs/vfs.rs:1222-1229`,
  `fs/fat.rs:4689-4699`), also `-EIO`. `VfsError` has no Busy variant (`fs/vfs.rs:68-90`).
- **Read errors are folded into "absent" today.** `sysleaf::read` answers `Absent` for any `stat` error
  (`fs/sysleaf.rs:76-79`); `put_file` treats any `stat` error as "no file" (`fs/vfs.rs:4004-4008`); the users FAT read
  answers `None` for any error (`fs/users.rs:510-521`); the native backend maps every `resolve_path` error to
  `NoSuchPath` (25 sites, first `fs/vfs.rs:1723`, e.g. `:1801-1802`). This is SAFE-SAVE-PLAN S1's work (the reading side).
  S1 is not in the `211ecbe09` tree. S3 must be built on a base that carries S1 (section 5, prerequisite P0).

What a cut does: "commit" means one UnaFS transaction (one root flip). The UnaFS VFS write ops each run one commit
through `with_unafs_write` (`fs/vfs.rs:1852-1890` create, `:1895-1908` write, `:1911-1940` truncate, `:1943-1957`
unlink). FAT ops write sectors in place under the order each primitive states.

| # | path | what it does (file:line) | a cut mid-write leaves | caller checks result |
|---|---|---|---|---|
| A | users table, FAT store (every boot whose `sysleaf::active()` is false: FAT-root boots, Pi and Orin native roots, `fs/sysleaf.rs:26-28`, `fs/rootdisk.rs:225-227`, `fs/bootdisk.rs:1531`) | `flush` `fs/users.rs:609-630`: `write_root_file(USERS.NEW)` (delete, `create_in_dir`, `write_grow`, `:538-549`), read back and parse (`:618-625`), `delete_root_file(USERS.DAT)` (`:627`), `rename_entry` (`:628`) | before the delete: `USERS.DAT` intact; between delete and rename: only a read-back `USERS.NEW`, adopted by the load (`:563-569`); a torn directory sector: SAFE-SAVE-PLAN finding 8 | yes: every caller (`:706`, `:814`, `:1566`, `:1602`, `:1656`, `:2024`, `:3402`) rolls the RAM row back on `Err`; `:3493` records `persisted`. Busy becomes `UsersError::Volume` (`map_fat`, `:500-505`) |
| B | users table, `/system` store (x86 native root) | `flush_unafs` `fs/users.rs:3651-3663` -> `sysleaf::publish` `fs/sysleaf.rs:132-141`: `write(tmp)` (stat `/system`, unlink an old tmp, `create`, owner stamp through `with_unafs_write`, `write`; `:107-128`), `read(tmp)`, `unlink(live)` (`:139`), `rename(tmp, live)` (`:140`): five or more commits | between `:139` and `:140`: only `/system/USERS.NEW`, adopted by `seat_with` (`fs/users.rs:3615-3618`) | yes: `[users] save ... FAILED` and the notice "changes were not saved" (`:3655-3658`); callers roll back. A seat read error is `Absent`, after which the FAT-loaded table is written over `/system/USERS.DAT` (`:3607-3647`): S1 |
| C | Bluetooth bonds, FAT store | `publish_store_file` `fs/holocron.rs:827-869`: stage `BTBOND.NEW` (`write_store_file`, delete, create, `write_grow`, `:737-772`), read back and parse, delete live (`:855-861`), `rename_entry` (`:864`) | between delete and rename: only the temp, adopted by `load_once` (`:950-966`) | yes: `flush_if_dirty` keeps `dirty` and retries, at most `HCRON_FLUSH_ATTEMPTS` = 8 (`:167`, `:1209-1228`). Busy becomes `HcronError::Io` (`:910-915`) |
| D | Bluetooth bonds, `/system` store (x86 native root) | `seat_publish` `fs/holocron.rs:1832-1835` -> `sysleaf::publish` (as row B) | between `sysleaf.rs:139` and `:140`: live leaf absent, `BTBOND.NEW` complete. The next boot's `seat_read(HCRON_FILE)` sees `Absent` and, when a FAT copy exists, publishes the FAT copy (`fs/holocron.rs:1786-1800`), whose first step rewrites `BTBOND.NEW` with the FAT bytes: the newer bonds are lost. Read from the code; NOT MEASURED by a run | as row C |
| E | preferences, one domain | `save_domain` `prefs.rs:482-505` under `SAVE_LOCK` (`prefs.rs:218`, taken `:484`) -> `put_file_atomic` `fs/vfs.rs:4038-4060`: `put_file(<d>.new)` (stat, unlink, create, `write_all_at` in 64 KiB writes, `:4003-4024`), `read_back` (`:4063-4078`), `unlink(path)`, `rename` | before the unlink: old file intact, a partial `.new`; between unlink and rename: only `.new`. The kernel's adoption of `.new` is stated in a comment (`fs/vfs.rs:4029-4031`); NOT MEASURED in `prefs.rs` | yes: `?` returns `Err("swap ...")` |
| F | machine settings mirror | `prefs.rs:1870`, `put_file_atomic` | as row E | yes: `.is_ok()` into `ok` |
| G | text editor save | `video/textedit.rs:479`, `put_file_atomic` | as row E | yes: `map_err(...)?` |
| H | hardware report (HWTAB2) | `video/settings.rs:4880`, `put_file_atomic` | as row E | yes: `map_err(why)?` |
| I | the generic whole-file writer | `MountTable::put_file` `fs/vfs.rs:4003-4011`: stat, unlink, create, `write_all_at` | on UnaFS: absent, then empty, then a 64 KiB-step prefix; on FAT: the same steps through `delete_located`, `create_in_dir`, `write_grow` (`fs/vfs.rs:1452-1520`) | per caller, from each call line: `shell.rs:572` match; `sonde.rs:823` bound to `put` (use NOT MEASURED); `fs/trash.rs:136` propagated; `drivers/hda_play.rs:430` `.is_ok()`; `drivers/ehci/bthid.rs:2489` bound to `file` (use NOT MEASURED); `bootwit.rs:176` ignored (`let _`), `:192` and `:216` `.is_ok()`; `selfdiag.rs:150`, `:239`, `:241`, `:302`, `:304`, `:323` propagated; `video/panicscreen.rs:386`, `:397`, `:581` `.is_ok()`, `:474` ignored; `video/quarry/ops.rs:1307` propagated; `video/quarry/columns.rs:1190` bound to `put` (use NOT MEASURED); `video/player.rs:863`, `:1360`, `:2030` `.is_ok()`; `video/export.rs:314` propagated; `prefs.rs:196` propagated |
| J | boot log | `bootlog.rs:124-157`: `write(path, 0, body)` then `truncate(len)` (`:149-151`) | UnaFS: `write_data` is one transaction unless a split write chunks (it chunks only a write that extends the file past 4 MiB, `docs/dev/evidence/wave36-local/unafsreplace/design.md` §1), so old or new contents; the truncate is a second commit | yes: any `Err` latches `FAILED` and the log stays in RAM (`:153-156`); Busy also latches |
| K | Copy to Apps | `apptrust.rs:229-240`: refuses an existing destination, then `create` + `write`, `unlink` on a failed write | after the create: an empty `/apps/<leaf>`; mid-write: a prefix | yes: `say("write")` |
| L | ring 3, `SYS_PATH_WRITE` with `PATH_W_TRUNC` (una-abi `unaos/crates/una-abi/src/lib.rs:1296-1301`) | `selfdiag::path_fulfil` `selfdiag.rs:142-148` -> `put_file` (x86 with `selfdiag`, `arch/x86_64/syscall.rs:30060`; aarch64 `arch/aarch64/syscall.rs:26102`, `:26832`); x86 default `path_write_as` `arch/x86_64/syscall.rs:30934-30945` (`truncate(0)` or `create`, then the write) | an empty file or a prefix; one call carries at most `PATH_IO_MAX` = 32 KiB (`una-abi lib.rs:1307`) | the errno reaches the program |
| - | not whole-file writers (excluded) | `fs/jobs.rs`: the kernel only reads `/jobs` (`fs/jobs.rs:10-13`; no write call in the file). `video/export.rs:289` + `:500` and `video/shotmask.rs:414` + `:424`: an empty file, then pieces appended (streamed output). x86 ring-3 `SYS_WRITE` on a File handle: an offset write into a staged buffer or, under `irqstorage`, through to FAT (`arch/x86_64/syscall.rs:9599-9720`), never a whole-file replace | | |

---

## 3. The entry

### 3.1 Where it lives and its signature

- New file `unaos/crates/kernel/src/fs/replace.rs` (`CHARTER: Matrix - fs-core`), declared in `fs/mod.rs` under the
  same cfg as `fs::vfs` (unconditional). It holds the vocabulary, the UnaFS body and the answer mapping.
- `fs/vfs.rs` gets three items, each a line-neutral fold or a tail-appended block (the file's panic `Location`s are
  line-pinned, `fs/vfs.rs:625` comment):
  1. a trait method with a default body: `fn replace(&self, rel: &str, data: &[u8], opts: &Opts, principal: &str) -> Saved`
     answering `Saved { outcome: Kept(NoReplace), order: IssueOrderOnly }` with no I/O;
  2. `NativeBackend::replace`, a one-line forward to `crate::fs::replace::native(self.volume_name(), rel, data, opts, principal)`;
  3. in a tail-appended `impl MountTable` block (the shape of `put_file`, `fs/vfs.rs:4002`):

```rust
impl MountTable {
    /// Replace the whole contents of `path` with `data`: Replaced, Kept or Unsure, and the device's promise.
    pub fn replace(&self, path: &str, data: &[u8], opts: Opts, principal: &str) -> Saved {
        // resolve (contract P1), machine_store_wall (P4), then the backend's own replace (P2, P3);
        // ns_bump on Replaced and on Unsure (a listing may have changed); never on Kept.
    }
}
```

- FAT: S3 implements no `FatBackend::replace`; the default answers `Kept(NoReplace)` and writes nothing. S4 implements it
  over `fatswap_core::replace` and maps `Answer` 1:1 (section 6).

### 3.2 What it takes

```rust
pub struct Opts { pub keep_version: bool, pub absent: Absent, pub owner: Owner }
pub enum Absent { Refuse, Create }   // what a missing name means
pub enum Owner { Caller, Kernel }    // the owner row of a NEW inode; Kernel is also a requirement on an existing one
```

The verb is the entry's choice, inside one hold:
- The name exists and is a file:
  - `owner == Kernel` and the inode's `owner` row is not `"kernel"`: `replace_fresh(parent, leaf, {owner: "kernel"}, data)`
    (a leaf at that name without `owner=kernel` is never adopted, `fs/sysleaf.rs:5-9`; the fresh inode drops its rows);
  - otherwise `replace_data(id, data, opts.keep_version)` (same inode id, same rows, same names, `fs.rs:2960-2963`).
- The name exists and is a directory: `Kept(IsADirectory)`.
- The name is absent (the crate's `resolve_path` answers `RootMissing` for a missing component, `fs.rs:3626-3629`):
  - `Absent::Refuse`: `Kept(NoSuchPath)`;
  - `Absent::Create`: `replace_fresh(parent, leaf, attrs, data)` with `attrs` = `{owner: "kernel"}` for `Owner::Kernel`;
    for `Owner::Caller`, `{owner: principal}` unless `principal == KERNEL_PRINCIPAL` or `rootacl::under_system(fs, parent)`
    (`fs/rootacl.rs:57`), the rule `NativeBackend::create` applies today (`fs/vfs.rs:1877`). The new file is never
    visible empty (`fs.rs:3101-3102`).
- Any other `resolve_path` error is not "absent": it is `Kept(Io("resolve"))` (or `Kept(Busy)`, section 3.4). The entry
  does its own parent resolve; it does not call `native_parent` (`fs/vfs.rs:1707-1725`), which folds every error into
  `NoSuchPath`.

**Path, not handle.** The entry takes a path. Every caller in section 2 holds a path; no ring-3 descriptor holds a UnaFS
inode across calls (aarch64 `SYS_OPEN` refuses other volumes, `fs/vfs.rs:3966-3972`; the x86 open path
`arch/x86_64/syscall.rs:12995-13460` contains no UnaFS or VFS call). Whether any other kernel path holds a UnaFS inode id
across a replace is NOT MEASURED.

**Authorisation: what the entry needs from `fs/vfs.rs`, as a contract.** The bench is fixing three path-authorisation
holes on `exec-pathauth` in `fs/vfs.rs`; this sheet depends on no line of today's resolver or evaluators, only on:
- P1 `MountTable::resolve(path)` returns the backend that owns the name and a `rel` that names the same object that
  backend's own walk reaches (no `..`, aliases collapsed as `rootdisk::redirect` does), or an error. It never returns
  another volume's backend.
- P2 the write right: for an existing file, the principal holds the write right on that object; for an absent name with
  `Absent::Create`, the principal holds the write right on the parent directory. Today these are `native_write_authz`
  (`fs/vfs.rs:1653`) and `FatBackend::authorize_write` (`fs/vfs.rs:1428-1450`).
- P3 the check and the act are on the same object with no window: on UnaFS the entry calls the write-authz function
  inside the same `MOUNT` hold that runs the verb, as `NativeBackend::write` does today (`fs/vfs.rs:1898-1899`); on FAT
  (S4) inside the swap's write exclusion.
- P4 the machine-store wall (`fs/vfs.rs:4094`) applies before any I/O, as for every mutating `MountTable` verb.
- P5 the entry calls the authorisation by name and never re-implements it, so `exec-pathauth`'s fixes apply to it. C5
  makes `native_write_authz` `pub(crate)` (a visibility change only).
- P6 the principal is the caller's: kernel stores pass `KERNEL_PRINCIPAL`; ring 3 (S5) passes the ATTRSURF principal.

### 3.3 The answer type

```rust
#[must_use = "a replace answers Replaced, Kept or Unsure, and the device's promise"]
pub struct Saved { pub outcome: Outcome, pub order: Order }

/// The device's promise, the same two values as `fatswap_core::BarrierKind` (fatswap lib.rs:91-99).
pub enum Order { Durable, IssueOrderOnly }

pub enum Outcome {
    /// The new contents are the file on the medium.
    Replaced,
    /// The old file is untouched; trying again is safe.
    Kept(KeptWhy),
    /// The medium holds the old file or the new one, each complete.
    Unsure(UnsureWhy),
}

pub enum KeptWhy {
    Busy,              // contention: nothing was written that can land (section 3.4)
    NoSuchPath,        // absent name with Absent::Refuse, or an absent parent
    NotADirectory,     // a parent is a file
    IsADirectory,
    Denied,            // P2 refused
    ReadOnly,          // write_veto, or the crate's ReadOnly
    NoSpace,           // also said through diskfull's one note (BP-storage-21)
    NoReplace,         // this backend has no whole-file replace (FAT until S4, exFAT, PTP/MTP)
    MustRemount,       // the instance refused before any write
    Io(&'static str),  // failed before any root-slot write, or a failed slot write the medium settled (N2 on a settling medium)
}

pub enum UnsureWhy {
    Doubt,       // the replace's slot write is in doubt and both resolves answered Unknown
    Unsettled,   // a failed slot write on a medium whose driver does not settle a failed write (FOR-S3 §1)
}
```

`Saved` is passed to the caller unchanged: `MountTable::replace` adds nothing and removes nothing. `Busy` is its own
`KeptWhy`, never `Io` and never `NoSuchPath`. `order` is copied from the medium row of the bound mount (section 3.5) and
never upgraded. `Replaced` with `IssueOrderOnly` means only that the device answered in that order (`fatswap
lib.rs:41-43`).

### 3.4 The UnaFS body and the mapping

`fs::replace::native` runs in one of two drives, chosen as `with_unafs_write` chooses today (`fs/unafs.rs:4171-4183`,
`:3994`, `:3997`):

**Autocommit drive** (aarch64; x86 without `wc`; x86 `wc` with no task id or with the ticket already this task's). One
`with_unafs` closure, autocommit on (the mount's default; `FreshHold` turns it back on, `fs/unafs.rs:4141-4144`):
1. `(i0, c0) = (commit_stats().slot_writes_issued, commit_stats().commits)`.
2. resolve, P3 authz, verb choice (3.2). A refusal here wrote nothing: `Kept(...)`.
3. The verb's `Replaced<T>`:
   - `Landed(_)` -> `Replaced`.
   - `Staged(_)` or `RunAgain` cannot occur with autocommit on (`fs.rs:2982-2987`); if one does, the open transaction is
     discarded in the hold (`request_mount_discard`, `fs/unafs.rs:996`) and the answer is `Kept(Io("staged"))`, which is
     then true.
   - `NotLanded { cause: MustRemount, .. }` -> `Kept(MustRemount)`: the replace did not run (a version-drop doubt is not
     this answer's, `fs.rs:902-904`).
   - `NotLanded { cause, .. }` with `d = (issued - i0) - (commits - c0)`: `d == 0` -> `Kept(map cause)`; `d > 0` (a
     root-slot write of this call did not land) -> `Kept(Io("slot-write"))` on a medium that settles a failed write,
     `Unsure(Unsettled)` on one that does not (3.5). A `d > 0` from a version drop's failed commit is mapped `Unsure` too
     on a non-settling medium: conservative, never false.
   - `Unknown { doubt, .. }` -> `resolve_doubt(&doubt)` in the same hold (`fs.rs:1481`). `Landed` -> `Replaced`;
     `NotLanded` -> as the `d > 0` row; `Unknown` -> on a volume with no cipher, a second resolve through a fresh device
     built as the write phase builds one (`SdSectorDevice::open_on`, `fs/unafs.rs:232`; `BlockAdapter::for_partition`,
     `fs/unafs.rs:451`) in the same hold, mapped the same way; still `Unknown`, or a ciphered volume -> `Unsure(Doubt)`.
   - `cause` mapping: `NoSpace` -> `NoSpace` (through the C4 diskfull note); `ReadOnly(_)` -> `ReadOnly`;
     `IsADirectory` / `NotADirectory` -> the same; `Storage(_)` with `TXN_BUSY` latched in this attempt
     (`fs/unafs.rs:731-738`) and `issued == i0` -> the fence restarts (C1), and exhaustion is `MountError::Busy` ->
     `Kept(Busy)`; any other -> `Kept(Io(<cause name>))`.
4. The standing is read after the closure by C2 (in the same hold, after the resolves above).

**Split drive** (x86 `wc` with a task id). The entry drives `splitwrite::run` (`fs/unafs.rs:4191`) through the C3 form
that returns the fate (`Fate`) instead of folding it into `MountError`:
- `ticket_take` fails (`fs/unafs.rs:4075-4089`, bound `TICKET_BOUND_MS` = 1500 ms, `:4033`) -> `Kept(Busy)`.
- HOLD 1 (`:4195-4219`): resolve, P3 authz and the verb under `FreshHold`. The verb answers `Staged`, `RunAgain` or
  `NotLanded` (a refusal: `Kept(...)`). `with_unafs` exhausted -> `Kept(Busy)` (with C1 an attempt restarts only when no
  slot write was issued).
- The stage (`:4205-4217`) uses `stage_answer` / `commit_answer` (FOR-S3 §4). `Stage::Whole(Err)` (`:4234`):
  `CommitFate::NotLanded` -> the `d > 0` rule; `Unknown(doubt)` -> the resolve chain above when the stage carried the
  replace; a stage that carried only a version drop -> `Kept(Io("drop"))`; `Refused` -> `Kept(MustRemount)`.
- `RunAgain` -> `again_after` (`:4315-4335`) lands the drop and reruns; the replace's answer comes from its rerun;
  `Next::Bound` -> `Kept(Io("drop-bound"))`; a drop flip that does not land -> `Kept(...)`: the replace never ran
  (FOR-S3 §4, `fs.rs:893-897`).
- HOLD 2 (`:4245-4262`): `flip_answer` / `commit_answer`. `Ok(Landed)` -> `Replaced`; `Ok(Restage)` -> the whole commit's
  answer; `Ok(Lost)` -> rerun as today, `LOST_RUNS` (= 2, `:4035`) exhausted -> `Kept(Busy)`; `Err` -> as the stage.
  `Flip::Err` (`:4288`, today "nothing landed") and `Some(Err)` (`:4299`) stop meaning "nothing landed".
- HOLD 2's `with_unafs` Busy (`:4258-4262`): with C1 it is reached only when no flip slot write was issued -> the staged
  RAM goes with `force_remount` (`:4261`) while the ticket is still held (the ticket is released at `:4182`, after `run`
  returns), so no reader sees the staged instance -> `Kept(Busy)`.

### 3.5 The medium row (Durable or IssueOrderOnly; settles a failed write or not)

C4 adds `fs::unafs::medium`, an exhaustive match on `BlockHandle` (no wildcard, the `readarm::medium_irq_on` discipline,
`fs/unafs.rs:5432-5443`), recorded at the three mount installs where `readarm::note_bound` / `splitread::note_bound`
already run (`fs/unafs.rs:807`, `:3624`, `:4582`) and read by the entry inside its hold. The values come from FOR-S3 §1:

| handle (cfg) | order | settles a failed write | FOR-S3 §1 source |
|---|---|---|---|
| `Global`, x86 (the xHCI BOT stick) | IssueOrderOnly | no | USB: no SYNCHRONIZE CACHE; flush is the no-op Ok (`fs/unafs.rs:374`) |
| `Global`, aarch64, `emmc2::card_num_blocks().is_some()` | Durable | no | Pi emmc2: W kept (DAT0 wait and CMD13 before Ok); F broken on the timeout and error paths |
| `Global`, aarch64, no card | IssueOrderOnly | no | USB |
| `Usb` | IssueOrderOnly | no | USB |
| `Sdhc` (x86 `sdhcblk`) | Durable | no | rMBP card: W kept; F broken on the CMD24/CMD25 failure paths |
| `Ahci { .. }` (x86 `ahci` with `ahciroot`) | Durable | yes | flush is FLUSH CACHE EXT (`fs/unafs.rs:373`); a timeout stops the port |
| `Ahci { .. }` (x86 `ahci` without `ahciroot`) | IssueOrderOnly | no | the flush arm at `fs/unafs.rs:373` is compiled only with `ahciroot` |
| `Nvme` (x86 `nvme`) | Durable | yes (for the boot) | NVM Flush; a timeout sets `DEAD` |
| `SdMmc` (aarch64 `tegra` + `sdmmc`, writes only with `sdwrite`, `drivers/block.rs:1979`) | IssueOrderOnly | no | Orin: W broken (no CMD13 after CMD24); busy bound 200 ms |

A driver fix from FOR-S3 §1 / §7 items 5 and 7 flips its row in the commit that lands it, and only then.

---

## 4. Locking and concurrency

**UnaFS, locks held across the replace.**
- Autocommit drive: `MOUNT` (`fs/unafs.rs:567`) for the whole closure (resolve, authz, verb, commit, resolves), taken
  masked by `with_unafs` (BP-storage-8, `storage.md:20`). No other caller runs a UnaFS op on the volume during it.
- Split drive: the `TICKET` (`fs/unafs.rs:4006`) from `ticket_take` to `TICKET.store(0)` (`:4182`); `MOUNT` only in
  HOLD 1 and HOLD 2; the write phase runs with `MOUNT` released, its blocks unreferenced by the committed root (K8a).
- Lock order, quoted: "`WROTE` is a leaf lock (TICKET ⊃ MOUNT ⊃ WROTE), taken masked" (BP-storage-8 F39UNAFSLOCK clause,
  `storage.md:20`). Callers that hold a lock across the entry, measured: the users `TABLE` (`fs/users.rs:364`) is held
  across `flush` (acquired `:697`, `:772`; `flush(&mut t)` at `:706`, `:814`), so TABLE ⊃ TICKET ⊃ MOUNT; prefs'
  `SAVE_LOCK` (`prefs.rs:218`, taken `:484`) is held across the save, so SAVE_LOCK ⊃ TICKET ⊃ MOUNT; holocron releases
  `STORE` before the write ("then write with the lock RELEASED", `fs/holocron.rs:1169-1170`). The
  entry adds no lock and keeps this order.
- The entry must never be called from inside a `with_unafs` closure: `MOUNT` is not reentrant, and on the split drive a
  task that already holds the ticket falls back to `with_unafs` (`fs/unafs.rs:4175-4177`), which would spin on its own
  `MOUNT`. Open point 5.

**What a reader sees.**
- Before: the old contents. During: every `with_unafs` and `with_unafs_read` attempt waits for a foreign ticket
  (`ticket_wait`, `fs/unafs.rs:4060-4073`, called before every attempt at `:900`) and serialises on `MOUNT`, so a reader
  never sees the open transaction; a wait past 1500 ms answers Busy, which the read side keeps distinct (S1).
- One VFS `read` call is one generation: the split read re-plans on a moved generation and the chunked fallback restarts
  on a generation that moved between its holds (`fs/unafs.rs:5244-5247`), at most `RESTARTS` = 3 then Busy (`:5200`,
  `:5276-5280`). A reader that assembles a file from several `read` calls (64 KiB at a time, e.g. `read_back`,
  `fs/vfs.rs:4063-4078`) can get a prefix of the old file and a suffix of the new; whole-file readers compare size and
  contents through S1's one whole-file read rule.
- After `Replaced` by `replace_data`: the same inode id holds the new contents; a holder of the id reads the new file.
  After `replace_fresh`: the old id answers `NotFound` (`fs.rs:3113-3115`); a holder re-resolves by path.

**A second writer.** Autocommit drive: it waits on `MOUNT` and runs after; split drive: it waits for the ticket up to
1500 ms, then `Kept(Busy)`. The last writer's bytes are the file; the entry merges nothing. Callers serialise their own
read-modify-write (TABLE, SAVE_LOCK, holocron's snapshot under STORE).

**A preempted caller.** Writers hold `MOUNT` masked (`fs/unafs.rs:782-788`), so the autocommit drive is not preempted
inside its hold. The split drive is preemptible between HOLD 1 and HOLD 2 while it holds the ticket; other UnaFS callers
wait at most 1500 ms and answer Busy.

**A killed caller.** A `MOUNT` holder that dies inside the hold is released by `lockowner`, the bound mount leaked and
re-bound from the medium by the next `with_unafs` (BP-storage-8 STACKGUARD3 clause). A ticket holder that dies is
released by `release_dead`, which leaks the bound mount first (`fs/unafs.rs:4098-4124`). The medium holds the old tree or
the new tree (the crate's guarantee under the device contract and S). The dead caller gets no answer. Whether the dead
task's caller-level locks (TABLE, SAVE_LOCK) are released and what RAM state they leave is NOT MEASURED.

**FAT (S4, stated here because S3 fixes the entry's contract).** `FAT_MUTATION` and `DIR_MUTATION` are real only on
aarch64 (`fs/fat.rs:987`, `:1026-1031`, `:1121`); on x86 both are passthroughs (`fs/fat.rs:1101-1103`, `:1144-1146`),
and consistency rests on the caller roster (`fs/fat.rs:1033-1097`). `fatswap_core` requires the implementation to hold
the file's write exclusion across the swap (`fatswap lib.rs:49-51`). S4 must add that exclusion on x86 for every FAT
writer of the volume (open point 6); S3 writes nothing on FAT.

---

## 5. Migration list

**P0 (prerequisite, not an S3 commit).** The S3 executor branch is cut from a base that carries S1 (the reading side:
a read error is never "absent"). Without it, rows B, D and E still decide "absent, create" on a read error before the
entry is reached (section 2). The bench checks P0 with the S1 witnesses on that base; which witnesses S1 lands is NOT
MEASURED here.

Each commit builds on both arches (`./arroyo check`) and is its own milestone.

| commit | change | anchors | sheet rows edited |
|---|---|---|---|
| C1 | the restart fence: read `slot_writes_issued` beside `commits` at the fence; restart only when `slot_writes_issued` did not move AND `standing()` is Settled (FOR-S3 §3) | `fs/unafs.rs:826`, `:829`, `:845-866` | BP-storage-8 CHANGED |
| C2 | the in-hold discard, once: after `f(fs)` in `with_unafs_attempt`, a non-Settled standing drops the instance (`*guard = None`) in the same hold. This covers every closure, HOLD 1 and HOLD 2 included, and a mount that answered Ok with a Poisoned instance | after `:827`, beside `:842-844` | BP-storage-8 CHANGED |
| C3 | `splitwrite::run` returns its fate (`Fate`: Landed, NotLanded, Unknown(doubt), Busy) with FOR-S3 §4's mapping; `with_unafs_write` keeps its signature and folds the fate as today, except that `Flip::Err` / `Some(Err)` no longer mean "nothing landed" | `fs/unafs.rs:4191-4310` | none |
| C4 | `fs::unafs::medium` (3.5), noted at the three installs; the comment at `fs/unafs.rs:361-371` rewritten to the table; the diskfull full-volume note extracted from `write_or_full` (`:3781-3792`) | `:807`, `:3624`, `:4582`, `:361-371`, `:3778-3797` | BP-storage-21 CHANGED |
| C5 | the entry: `fs/replace.rs`, the trait default, `NativeBackend::replace`, `MountTable::replace`, `native_write_authz` `pub(crate)`; the `[save]` wire line; the `tests safesave` fixture and its fault hook (section 7). No caller | `fs/vfs.rs:167`, `:1653`, `:1728`, file tail | none |
| C6 | users, `/system` store: `sysleaf::replace(leaf, data)` = `MountTable::replace(path(leaf), data, Opts { keep_version: false, absent: Create, owner: Kernel }, KERNEL_PRINCIPAL)` (creating `/system` first, as `sysleaf::write` does at `fs/sysleaf.rs:110-112`); `flush_unafs` and the seat migration call it | `fs/users.rs:3651-3663`, `:3639-3647`; `fs/sysleaf.rs` | BP-storage-13, BP-storage-29 CHANGED |
| C7 | holocron, `/system` store: `seat_publish` and the seat migration's publish call `sysleaf::replace`; `seat_read` runs its FAT migration only when both the live leaf and `BTBOND.NEW` are absent (closes row D's window for volumes an older kernel left mid-swap) | `fs/holocron.rs:1832-1835`, `:1786-1800` | none |
| C8 | prefs: `save_domain` and `machine_mirror` call `MountTable::replace(p, text, Opts { keep_version: false, absent: Create, owner: Caller }, KERNEL_PRINCIPAL)`; on `Kept(NoReplace)` (a FAT-root store) they call `put_file_atomic` as today | `prefs.rs:497`, `:1870` | BP-storage-11 CHANGED |
| C9 | text editor and hardware report onto `MountTable::replace` (`Owner::Caller`, the principal they pass today), `put_file_atomic` on `Kept(NoReplace)` | `video/textedit.rs:479`, `video/settings.rs:4880` | none |
| C10 | boot log (`bootlog.rs:149-151`: one `replace` with `Absent::Refuse` replaces the write + truncate pair; `Kept(Busy)` no longer latches `FAILED`); Copy to Apps (`apptrust.rs:237-240`: `replace` with `Absent::Create`, the existing-name refusal kept inside the hold) | as named | §5 row `storage.md:152` BUILT clause |
| C11 | after `exec-pathauth` merges: `VfsError` gains `Busy` (errno `-EAGAIN`) and the 25 `NoSuchPath` folds in `fs/vfs.rs` are split (FOR-S3 §7 item 4); `put_file`'s body calls the entry first and keeps its old body for `Kept(NoReplace)`; this moves the row I group | `fs/vfs.rs:68-90`, `:4003-4011`, `fs/attrsys.rs:20-32` | BP-storage-14 if Trash's wording changes |

Moved in S4, not S3: rows A and C (the FAT arms of users and holocron, `FatFs` direct), every `Kept(NoReplace)`
fallback above, `put_file_atomic` and `sysleaf::publish` (deleted when their last caller goes). Moved in S5: row L
(ring 3), because an `Unsure` answer has no errno before ruling 4 (SAFE-SAVE-PLAN rulings table).

**What each migrated caller does on each answer, and what the person sees.**
| caller | Replaced | Kept | Unsure |
|---|---|---|---|
| users (C6): create a user, set or change a password, delete a user, change a role, rehash | as today on Ok | as today on Err: the RAM row is rolled back; the notice "Storage error / changes were not saved" (`fs/users.rs:3657`). `Kept(Busy)`: the same notice; trying again is safe. The account change did not happen | the RAM row is NOT rolled back. The same image is replaced once more (identical bytes, so the retry converges the file); `Replaced` -> as Replaced. Otherwise the table is re-read from `/system/USERS.DAT` after the remount and adopted (the image's `seq`, `fs/users.rs:474`, says which generation it is); a failed re-read freezes account edits until one succeeds. Notice: "Storage error / the change may or may not have been saved". The person learns at the next login which password works |
| holocron (C7) | `seq` and `dirty = false` as today | `dirty` stays, retried, at most 8 failures (today). Busy counts as a deferral, not a failure | `dirty` stays and the next pass republishes RAM (the bonds in RAM are the authority); counted apart from failures. A pairing is lost only if every retry is Kept and the boot ends |
| prefs (C8) | `[prefs] saved ...` as today | `Err("swap ...")` as today; the setting holds for this session and is not on disk | one retry with the same text; else `Err` and `[prefs] save unsure settings/<d>`; RAM keeps the setting and the next save rewrites the domain |
| text editor (C9) | saved | "not saved; the file on disk is unchanged"; the buffer stays dirty | "may or may not be saved"; the buffer stays dirty so the person can save again |
| hardware report (C9) | written | logged | logged |
| boot log (C10) | `LAST_LEN` advances | Busy: retry next period; other: `FAILED` latch as today | `FAILED` is not latched; the next period replaces again |
| Copy to Apps (C10) | copied | `say("write")`; nothing at the destination (never visible empty) | `say("write-unsure")`; the next copy finds the name or not |

The words follow FOR-S3 §8. Showing `order` to a person is S5's (open point 3); S3 carries it on the wire.

---

## 6. What each answer means on each lane's storage today

| lane, medium | stores the entry writes in S3 | order | Replaced | Kept | Unsure |
|---|---|---|---|---|---|
| rMBP, UnaFS on the card (`Sdhc`) | users and bonds in `/system` (x86 native root), prefs, editor, boot log | Durable | the new file is on the card (every write returned Ok after DAT0 and CMD13) | true for N1 (no slot write issued); N2 is never reported Kept here | a failed slot write (`Unsettled`) or an unresolved doubt |
| rMBP, UnaFS on the SSD (`Ahci`, `ahciroot`) | as above | Durable (rests on the drive honouring FLUSH CACHE EXT) | durable | N1 and N2 both true (the port is stopped on a timeout) | an unresolved doubt only |
| Zenbook, NVMe | as above | Durable | durable | N1, N2 true | an unresolved doubt only |
| x86 boot stick, UnaFS (`Global`, USB) | as above | IssueOrderOnly | issue order only: an Ok write can be lost at a cut | N1 true | N2, doubt |
| Pi, UnaFS on the card (`Global` + emmc2) | prefs, editor, home files; NOT users or bonds (`sysleaf::active()` is false off x86, `fs/rootdisk.rs:225-227`) | Durable | on the card | N1 true | N2, doubt |
| Pi, UnaFS on USB (`Usb`) | as above | IssueOrderOnly | issue order only | N1 true | N2, doubt |
| Orin, UnaFS on the card (`SdMmc`, `sdwrite`) | as above | IssueOrderOnly (W broken) | issue order only; an Ok write can be absent from the card | N1 true | N2, doubt |
| any FAT volume (the boot FAT, sticks, every FAT-root store) | none in S3 | IssueOrderOnly | not produced | `Kept(NoReplace)`, nothing written; the caller's old path runs | not produced |

FAT in S4: no FAT source can answer Durable today: `fs/fat.rs` has no flush (its only flush functions are the deferred
directory entry's, `fs/fat.rs:6921-6943`), and the SD card's directory publish is deferred (`publish_dirent`,
`fs/fat.rs:6956-6975`), which `fatswap_core` forbids for its commit (`fatswap lib.rs:148-149`). Until S4 wires a real
barrier per source, every FAT answer carries `IssueOrderOnly`. The x86 FAT mutation lock is a passthrough (section 4),
so S4's x86 body needs its own write exclusion before `publish_if` can be the conditional commit it claims.

QEMU: each lane's emulated handle maps to the row of its handle; the host image file's durability is not observed by
any leg. Which handle the x86 `./arroyo test` root rides is NOT MEASURED.

---

## 7. Tests the bench can run

**Host (cargo).**
- `cargo test -p unafs --no-fail-fast`: S3 changes no crate source; every test that passes at `211ecbe09` passes.
- New crate test file, no crate source change: `unaos/libs/fs/unafs/tests/kernel_contract.rs`, on the existing harness
  `tests/common/replace_harness.rs` (the fault device that records slot writes, NOTES.md SR10245; `split_drive`). It pins
  the two crate facts S3 rests on, over the 48 `replace_logic` cases, every write k, five modes:
  - F1: under autocommit, `NotLanded` with a cause other than `MustRemount` and `(Δslot_writes_issued - Δcommits) >= 1`
    if and only if the harness recorded a failed root-slot write issued by this call.
  - F2: `Δslot_writes_issued == 0` and `standing() == Settled` after a faulted call implies the remount shows the old tree
    and a rerun of the same verb on the same instance answers `Landed` with the new tree (the fence's restart is sound).
  - F3: F1 on the split path through `split_drive`.
  - Go-red: mutation ME of SR10246 (`slot_writes_issued` counted after the slot write returns Ok) must make F1 red; a
    mutation that skips `write_gate`'s standing check must make F2 red.
- S4: `cargo test -p fatswap_core` (12 tests at `260fccb5c`, per its commit message) after the kernel link lands.

**QEMU and gates** (owners per LAWS R39, `docs/dev/LAWS.md:142-177`).
- `./arroyo check` (both arches; every seat) and `./arroyo gates` (rows `charter` and the blueprint row) after every commit.
- Fixture `tests safesave` (C5), on the boot path the battery executes, proved by its verdict line in the capture, not by
  the string in the image (`docs/dev/LAWS.md:493-506`). It replaces `/var/tmp/safesave/f` (3 blocks + 100 B) with both
  verbs, on a fault hook compiled only under `witness` (an always-false atomic armed only by the fixture, the
  `TEST_FAIL_MIDSTAGE` idiom, `fs/unafs.rs:1004-1006`), at every device write k of the call, in four modes: ErrBefore
  (refused, nothing written), ErrAfter (written, answers Err), LateLand (refused now, written at the next flush: the
  card of FOR-S3 §1), Busy (refused as a contention claim before issue). Reads of the instance device can be failed from
  write k on (to reach `Unknown`). After each run it remounts (`force_remount`, outside any hold) and reads the file.
  Verdict line:
  `:: SAFESAVE: drive=<autocommit|split> medium=<row> order=<durable|issue-order> runs=<n> replaced=<a> kept=<b> unsure=<c> resolved2=<r> busy=kept fence=ok stuck=0 wrong=0 -> PASS ::`
  - `wrong=0`: every `Replaced` reads the new bytes, every `Kept` the old bytes, every `Unsure` one of the two.
  - `busy=kept`: every Busy injection answered `Kept(Busy)`, never `Io`, never `NoSuchPath`.
  - `fence=ok`: a VFS `create` with ErrAfter at its slot write, the read-back failing and Busy latched, never answers
    `Backend("exists")` for the file it created itself.
  - `stuck=0`: no run answered `MustRemount` because of an earlier run's instance (C2).
  - `resolved2>=1`: a doubt with the instance device's reads failed and the fresh device's reads working ends `Replaced`
    or `Kept` through the second resolve.
- Legs: x86 `UNAOS_WITNESS=1 UNAOS_WC=1 ./arroyo test` (`drive=split`) and `UNAOS_WITNESS=1 ./arroyo test`
  (`drive=autocommit`), owner x86; Pi `./arroyo kernel8-test` (`drive=autocommit`, emmc2 row: LateLand must answer
  `Unsure`), owner pi; `./arroyo test-arm` (virt), owner pi; jetson `./arroyo check` (tegra) compiles and links only.
  Whether `./arroyo test`'s default knobs arm `wc` and which spec scores the fixture are NOT MEASURED; the bench adds the
  fixture's REQUIRE row to the spec each leg replays and proves it red by a mutation.
- Mutations that must go red, each applied, the leg run, the red line quoted, reverted:
  - MS1 the fence keyed on `commits` (today's `fs/unafs.rs:829`): `fence=` fails.
  - MS2 `Flip::Err` read as "nothing landed" (today's `:4288`): split drive, ErrAfter at the flip's slot write with the
    read-back failing, the remount shows the new file: `wrong>=1`.
  - MS3 `MountError::Busy` mapped to `Kept(Io)`: `busy=` fails.
  - MS4 a failed slot write mapped `Kept` on a non-settling medium: LateLand at the slot write, the remount shows the new
    file: `wrong>=1` (Pi leg, and x86 on a `Global` root).
  - MS5 C2 removed: `stuck>=1`.
  - MS6 the second resolve removed: `resolved2=0`.
- Wire, every non-Replaced answer and every Replaced over 20 ms (the `[unafs] commit` threshold, `fs/unafs.rs:4037`):
  `[save] vol=<v> path=<p> verb=<data|fresh> answer=<replaced|kept|unsure> why=<w> order=<durable|issue-order> drive=<d> ms=<n>`.

**Metal** (Peter runs it, LAWS §8). rMBP on the card: create a user at the glass, reboot, log in; the wire carries
`[save] ... path=/system/USERS.DAT ... answer=replaced order=durable` and the login succeeds. Pi: change a setting,
reboot; `[prefs] saved ...` and `[save] ... answer=replaced order=durable`; users stay on FAT (the `[users] seat
store=fat:/USERS.DAT` line, `fs/users.rs:3603`). No fault injection on metal: `witness` is off on boot media.

---

## 8. Open points (not settled by the code or the written rules), each with a recommendation

1. **Where the answer vocabulary lives.** Recommended: in `fs/replace.rs` now; S5 declares its codes in una-abi
   (BP-shape-1). A new core would have one caller until S5, and the ring-3 side needs codes, not the kernel's mapping.
2. **`keep_version` for the migrated callers.** Recommended: `false` for every S3 caller. Today's swap releases the old
   inode and its versions, so `false` keeps today's behaviour; SAFE-SAVE-PLAN ruling 5 (one version for a person's file,
   none for `/system`) changes it in its own commit when ruled.
3. **Showing `IssueOrderOnly` to a person.** Recommended: wire only in S3 (`order=` on `[save]`); the words are S5's,
   where the plan puts the app-facing answer, so the glass does not change twice.
4. **The conservative `Unsure` for a version drop's failed commit** on a non-settling medium (3.4). Recommended: keep it.
   Telling it apart needs the crate to say which commit's slot write failed, a crate API change outside S3; `Unsure` is
   never false.
5. **A call to the entry from inside a `with_unafs` closure deadlocks** (section 4). Recommended: a tripwire that answers
   `Kept(Io("reentrant"))` and prints once when the current task already holds `MOUNT`, if `lockowner` can answer "this
   task holds UNAFS" without taking `MOUNT`; whether it can is NOT MEASURED. Otherwise the rule is written on the entry's
   rustdoc and checked in review.
6. **S4's x86 write exclusion.** Recommended: one kernel `Mutex` per mounted FAT volume, not masked, held by
   `FatBackend::replace` across the whole swap and by every FAT write, truncate, unlink and rename on that volume, so
   `publish_if`'s compare is a real compare on x86 (`fatswap lib.rs:49-51`). Masking is excluded on x86 for the reason
   `fs/fat.rs:1096-1098` gives.
7. **The order of C11 against `exec-pathauth`.** Recommended: C11 after `exec-pathauth` merges, since both edit
   `fs/vfs.rs` around the same folds; C1-C10 touch `fs/vfs.rs` only at the trait, `NativeBackend::replace`, the tail and
   one visibility change.

---

## 9. Where this sheet differs from FOR-S3.md, and why

1. FOR-S3 §6 says the whole-file writers move onto `replace_data` / `replace_fresh`. This sheet adds one entry
   (`MountTable::replace`, `VfsBackend::replace`) that every writer calls, and the entry chooses the verb (3.2). Reason:
   the plan's S3 is "one replace through the mount table".
2. FOR-S3 §5 reads `standing()` in the same hold on every mutating path, path by path. This sheet does it once, in
   `with_unafs_attempt` after the closure (C2), which covers every closure including HOLD 1, HOLD 2 and a mount that
   answered Ok with a Poisoned instance. Same rule, one site.
3. FOR-S3 §5 carries an `Unknown` doubt out and resolves it before any remount through a device built the same way. This
   sheet resolves it inside the same hold (the instance's device, then a fresh device on a non-ciphered volume) and hands
   no `Doubt` to callers. Reason: inside the hold is the only place certainly before a remount, and no caller builds a
   device.
4. FOR-S3 §1 and §7 items 5 and 7 (driver waits, tegra CMD13, USB SYNCHRONIZE CACHE) are not in S3: FOR-S3 §1 says
   driver work needs metal. Instead the entry reports `Unsure(Unsettled)` for a failed slot write on every medium whose
   driver does not settle one, and `IssueOrderOnly` on USB and tegra (3.5). FOR-S3 states today's false answers; this
   sheet stops the entry from giving them before the drivers change.
5. FOR-S3 §7 item 4 (split `MustRemount` / I/O from `NoSuchPath` in `fs/vfs.rs`) moves to C11, after `exec-pathauth`;
   the entry does its own resolve and never folds (3.2).
6. FOR-S3 is silent on FAT. This sheet has the entry answer `Kept(NoReplace)` on FAT in S3 and keeps the FAT arms of
   users, holocron and prefs on their current code until S4.
7. FOR-S3 is silent on ring 3. `SYS_PATH_WRITE` with `PATH_W_TRUNC` (row L) moves in S5: an `Unsure` answer has no
   errno before ruling 4.
8. FOR-S3 does not mention BP-storage-21. The entry's `NoSpace` goes through diskfull's one note (C4), so the row's "ONE
   mapping" stays true.
9. FOR-S3 does not mention S1. This sheet makes S1 a prerequisite (P0): at `211ecbe09` a read error is still "absent" at
   the callers it migrates.
10. Kept as FOR-S3 says, with no difference: the fence rule (§3), the split driver's mapping (§4) with Busy kept as
    `Kept(Busy)`, "never resolve anything for an answer that carried no doubt" (§5), the words (§8), and the correction of
    the comment at `fs/unafs.rs:361-371` (§1).

---

## 10. NOT MEASURED in this sheet

- SAFE-SAVE-PLAN is not in the `211ecbe09` tree (read from the wave36 scratch copy and `rev-trunk` at `99a98dab6`).
- `fatswap_core` was read from the executor's scratch copy, not from `exec-rmbp-fatchainswap` in a checkout.
- Row D's loss of newer bonds is read from the code, not produced by a run.
- The kernel's adoption of `<d>.new` in `prefs.rs` (row E) was not located.
- Row I: how `sonde.rs:823`, `drivers/ehci/bthid.rs:2489` and `video/quarry/columns.rs:1190` use the result.
- Whether any kernel path other than those read holds a UnaFS inode id across a replace.
- Whether a dead task's TABLE or SAVE_LOCK is released by `lockowner`, and the RAM it leaves.
- Which witnesses S1 lands (P0).
- Which handle the x86 `./arroyo test` root rides; whether `./arroyo test`'s default knobs arm `wc`; which spec scores
  `tests safesave`.
- Whether `lockowner` can say "this task holds UNAFS" without taking `MOUNT` (open point 5).
- The three `exec-pathauth` holes themselves (that branch is not in this tree).
- Every crate count in the host suite at `211ecbe09` (no cargo was run).

## Seat addendum (2026-12-03): three NOT MEASURED items settled, tree 211ecbe09

Anchors relative to `unaos/crates/kernel/src/`. Read by the seat at the lines given.

1. **Where prefs adopts a leftover `<d>.new`.** `prefs.rs:303-316`, `read_domain`. `read_all(&p)` answering `None`
   falls to `read_all(&tmp)`, and a parseable `.new` is adopted with the line `[prefs] adopted <tmp> (the swap was
   interrupted)` (`prefs.rs:311`). `read_all` answers `None` for every failure of the primary, so a primary that could
   not be read (Busy, I/O) is treated as absent and a stale `.new` beside it is adopted. This is the read-error-as-absent
   class (S1) on the prefs path: the migration row for prefs must not ship before `read_all` distinguishes absent from
   unreadable. `domains_on_volume` lists a `.new` alone as a domain (`prefs.rs:286-294`), and `prefs.rs:370` unlinks the
   `.new` after a publish.
2. **The three other `put_file` callers.** All check the result.
   - `sonde.rs:823-830`: a failure returns `fail(.., "write(..)")`; the size is read back with `stat` and a mismatch is
     `short-write`. It writes a NEW name (`/probe-<n>.prb`, the first `n` whose `stat` errs, `sonde.rs:818`), so it is
     a create, not a replace. A `stat` that errs for a reason other than absence picks a name that may exist.
   - `drivers/ehci/bthid.rs:2489-2493`: a failure is printed and the bond stays in RAM for the session.
   - `video/quarry/columns.rs:1190-1192`: a self-test fixture; the error is propagated.
   None of the three belongs in the S3 migration list: sonde and the quarry fixture create new names, and the bthid
   record is one small line whose loss is reported. They move with C11 when `put_file` itself goes through the entry.
3. Anchors of the sheet re-read by the seat and found to hold: `fs/holocron.rs:1786-1800` (the FAT generation
   republished over `/system` on `Leaf::Absent`), `fs/sysleaf.rs:76-79` (a `stat` error returns `Leaf::Absent`),
   `fs/users.rs:510-521` (`read_root_file` answers `None` for every failure).
