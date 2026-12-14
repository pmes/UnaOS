# PATHAUTH2 design — branch exec-pathauth at 25624bb35 (second owner); LEDGER SR10251 corrected, SR10257 new

## ALIGN

**(a) Handler.** Kernel `fs-core` / fulfiller (CHARTER headers of `fs/pathauth.rs`, `fs/vfs.rs`); the trash is Matrix's
(Files) core `trash_core`, linked by the kernel (`fs/trash.rs`) and by UNA.ELF (ring 3). What it is FOR: the kernel's
answer to "may this principal do this to this path" — one answer for every ring-3 door, never the kernel's authority lent.

**(b) THE ONE CORE: `unaos/libs/sys/pathauth_core` (no_std, forbid(unsafe), host-tested), extended.** The rule every fix
below is an instance of — a ring-3 program acts as its own principal on every door; the kernel never acts on a path,
name or value a program supplied or could have written with more authority than that program; the kernel's own
directories and files carry the kernel's owner so the ordinary ACL protects them; on doubt, refusal — is decided there:
1. `boot_fat_read` (exists): the boot FAT's read posture.
2. NEW `boot_fat_write(vol_path, row)`: an existing boot-FAT file is written / replaced / unlinked / renamed by a
   non-kernel principal ONLY when the descriptor owner row admits it for that right (`Row::Admits`); kernel-only set,
   no row (`Row::None`: "no owner row" never means "anyone"), another's row, doubt: Deny.
3. NEW `boot_fat_create(vol_path, principal)`: where a non-kernel principal may CREATE on the boot FAT: inside its own
   home `/HOME/<n>/…` (user principal, name compared case-insensitively); with or without a session, a ROOT-LEVEL leaf
   whose extension is in the scratch set {BIN, TXT, CFG, DAT, MD, LOG} and whose name is not one the boot chain or the
   kernel reads (`BOOT_LEAVES`: CONFIG.TXT, CMDLINE.TXT, BOOTCODE.BIN, any ARMSTUB*, FIXUP*.DAT, START*.ELF prefix rule,
   USERS.*, UNAFS.ATR, KERNEL.*, FLIGHTID*, TESTS.*); everything else (any directory: APPS, SYSTEM, LIB, EFI, BOOT,
   HCRON, another home, an unnamed tree; any other extension: ELF, IMG, EFI, DTB, PEM, …) Deny. Why the root scratch
   set: SECURITY.md U10 names the volume root as where `SYS_OPEN O_CREAT` creates (`create_in_root`), and the no-session
   fixtures (K2OWN `K2PRIV.BIN`, MIDDEN.BIN's `MIDTXT.TXT MIDCPY.TXT WRT.TXT MVA.TXT MVB.TXT BUSPRIV.BIN`, ABIPROBE
   `ABIPROBE.CFG`) create there; the extension allow-list keeps it fail-closed (an absent `kernel8.img`, `*.dtb`,
   `KERNEL.NEW`, `/APPS/X.ELF` cannot be planted).
4. NEW `MACHINE_OWNER = "machine"` and `owner_reads_public(row)`: the owner value of the kernel's own directories and
   the kernel's own files in them: READ by everyone, WRITTEN (create under, write, truncate, unlink, rename, rmdir,
   attribute set) by the kernel principal only — not the administrator. `unafs::read_authz` treats it as public (as it
   treats `system`); `native_write_authz` needs no new arm (no principal string is `machine`: principals are
   `user:<n>#<uid>`, `anon`, `kernel`), so the ordinary owner rule refuses everyone but the kernel short-circuit.
5. NEW `KERNEL_TREES = ["/", "/home", "/var", "/var/log"]` (stamped `machine` every boot, any other row replaced: a
   squatted `/home` on an old volume is taken back; its homes are then judged one by one, item 7) and
   `PUBLIC_SCRATCH = "/var/tmp"` (the one kernel-made directory with NO row: the public scratch, like `/tmp`; the lane
   fixtures that drive a program over kernel-laid files lay them there). The full list of directories the kernel
   creates and their rows after this arc: `/` machine; `/home` machine; `/home/<n>` `user:<n>#<uid>`; `/var` machine;
   `/var/log` machine; `/var/tmp` none (public scratch); `/var/nixtx` + `dNN` machine (create-inherit, item 6);
   `/system` `system` (ROOTACL, unchanged), `/system/filetypes` and `/system/types` (`system` by walk; types stamped);
   `/settings` `system` (+ the machine-store wall); `/apps`, `/lib` `system` (host-made); `<home>/settings`,
   `<home>/.Trash`, `<home>/.config/unaos[/bt]`, `<home>/Desktop` — the home owner's row (create-inherit, item 6).
6. NEW `create_row(parent_row)`: the row an object the KERNEL creates takes = its parent directory's own row, except
   `system` (the walk already covers that tree) and none (stays none). So everything the kernel makes under `/var/log`
   is `machine`, and everything it makes in a home is the home owner's (closes `.Trash` and the prefs files being
   ownerless after a kernel save). Called by `NativeBackend::create` (and its batch twin) for `KERNEL_PRINCIPAL` only;
   a non-kernel creator keeps the existing rule (its own principal; nothing under a system tree).
7. NEW `home_verdict(row, want) -> Adopt | Keep | Hold`: an existing `/home/<n>` whose row is `want`
   (`user:<n>#<uid>`) is Keep; no row, or `machine` (made by the kernel before the row landed) is Adopt (the row is
   written); ANY other row (a program's, another uid's) is Hold: never adopted — the kernel renames it to
   `/home/.held-<n>-<k>` (first free k < 100, kernel authority, its owner row and contents untouched, so the squatter or
   the deleted uid keeps its own files and the new user cannot read them) and creates a fresh home with `want`.
   `[users] home=<n> held=<new> row=<old>`. (HOMEPRIV's "a recycled name is refused its old home" becomes: the
   recycled name gets a NEW home; the old one is held under its old owner — nothing is reclaimed.)
8. NEW `nearest_existing(path, exists)` + `write_gate(...)`: the path door authorizes FIRST: the target is the path
   when it exists, else its nearest existing ancestor; the caller must hold WRITE there (`MountTable::authorize_write`,
   new pass-through: resolve → machine-store wall → backend `authorize_write`) before any other answer; every refusal
   is `-EACCES` whatever the path holds (existence and size are learnable only inside a directory the caller can write,
   where `create` answers EEXIST anyway). Reads: on `NoSuchPath` from `open_read`, the caller must be able to LIST the
   nearest existing ancestor, else `-EACCES` (no ENOENT/EACCES oracle for another home's files).
9. NEW `panic_log_path(path)`: the only path the "Last session" notice acts on is `/var/log/panic-<n>.txt` (decimal n),
   and only when the marker `/var/log/panic.last` carries owner `machine` (kernel-written under item 6); anything else
   is ignored with `[panic] marker refused reason=`. `fileview::open_as(path, principal)` reads through `open_read` as
   the logged-in person (the session's ATTRSURF principal), never the kernel; the notice is shown only after a login
   (unchanged: `next_boot_service` returns with no session).
10. NEW `under_home(path, home)` and `origin_stamp_ok(target, value)`: a trashed item is restored only to a path under
   the restoring person's home (normalized: no empty / `.` / `..` component; the index store's `name` is a single
   component), and a ring-3 principal may set `una:trash-origin` on an object ONLY to that object's own current path
   (the value `trash_core::trash` writes immediately before its rename). `trash_core::restore` calls `under_home`
   (both callers: kernel `fs/trash.rs`, and any ring-3 user of the core); `attrsys::do_set` calls `origin_stamp_ok` for
   every non-kernel principal (the one attribute fulfiller of both rings: SYS_ATTR_SET and BUS_VERB_ATTR_SET).

**Every door that calls the core after the arc (both arches unless named):**
- x86 `sys_pathio`, aarch64 `sys_pathio` → `fs::pathauth::fulfil` → `write_as`/`read_as` (8; and through the VFS: 4, 6).
- `FatBackend::authorize_read` (boot posture) → `boot_fat_read` (1) — every VFS surface (path door, ATTRSURF, SYS_SPAWN_PATH, list_as).
- aarch64 `sys_open` (`open_locate` callers), aarch64 bus verbs `bus_cat`/`bus_cp`/`bus_write`/`bus_rm`/`bus_mv` (and so
  SYS_RENAME, which forwards to `bus_mv`) → `boot_fat_read` / `boot_fat_write` / `boot_fat_create` (1-3), with the row
  answered by the arch's own `owned_access_ok` / `owned_unlink_permitted` turned into a `Row` (new `desc_row`).
- `NativeBackend::create` → `create_row` (6); `NativeBackend::unlink` / `remove_dir` → ALSO the parent's write ACL for
  a non-kernel principal (the leaving directory, as `ring3_rename_inner` already asks for rename): an entry inside a
  `machine` (or another's) directory is removed by nobody but the kernel/owner. `MountTable::rename` already asks the
  receiving directory; the leaving directory is added there too (not only in the ring-3 rename wrapper).
- `unafs::read_authz` → `owner_reads_public` (4).
- `fs::pathauth::stamp_trees` (new, called beside `rootacl::stamp` at the registry build and before the first users pass)
  → `KERNEL_TREES` / `PUBLIC_SCRATCH` (5).
- `users::ensure_home_native` → `home_verdict` (7).
- `panicscreen::next_boot_service` / `show_log` → `panic_log_path` (9); `fileview::open_as`.
- `trash_core::restore` → `under_home`; kernel `fs/trash.rs` restore runs its renames AS THE PERSON on a native root
  (session principal; refused with no session) and at kernel authority only on a FAT root (no ACL there; `under_home`
  is the guard) (10). `attrsys::do_set` → `origin_stamp_ok` (10).
- x86 linuxabi (`sys.rs`, `sys3.rs`, `vm.rs`): every file op runs as the Linux program's principal = the session's
  ATTRSURF principal at the op (`user:<n>#<uid>`, `anon` with no session): reads through `open_read` / `list_as`,
  writes / creates / unlinks / renames / truncates / mkdirs through the `MountTable` verbs with that principal; the
  lexical `may_write` (session home, or all of `/home/` with no session) is DELETED — the ACL decides, as for a native
  app of that user. With no session the program is `anon`: no home authority (every home is its user's, `/home` is
  `machine`).

**Lines outside the core, and why:** each arch's descriptor owner tables (`OWNED_FILES` keyed by directory slot on
aarch64, by created-name on x86) — arch data, read under their own locks; the volume ACL evaluators
(`unafs::read_authz`, `vfs::native_write_authz`, `rootacl::write_verdict`, `machine_store_wall`) — they evaluate rows,
the core decides what rows the kernel writes and what the boot FAT means; the arch spawn/exec image read (already
`open_read` as the caller). No una-abi change, no new syscall, no new errno.

**(c) Rows kept / changed.** SECURITY.md PATHAUTH section rewritten to what captures show; new section PATHAUTH2 with
one row per door; ROOTACL row (the `/` and `/home` rows, the `machine` value), HOMEPRIV row (held homes),
MACHINE-STORE unchanged, BOOTFATSEAM "Not claimed" corrected. Blueprint: the storage sheet's PATHAUTH row (read at
the cut; edited in the commit that changes the rule).

**(d) LAWS:** §0 (rules name enforcers), §3 (arcs, commits on the executor branch), §5 (verification by execution:
mutations, captures to completion markers, awk on serial, a truncated run is never a pass), §6 never /tmp,
§8 measured twice (this design + measurer).

## Part One — repair the evidence

- **Real stores.** The witness, before probing, has the kernel make the stores through its own code when absent: with
  `login`, `users::create_user(b"pawitu", …)` (the kernel's store writer: `/system/USERS.DAT` on a native root via
  sysleaf, `/USERS.DAT` on a FAT root) and `delete_user` after; with `holocron`, `holocron::put` of one BTBOND-class
  record + `flush_if_dirty` (`/system/BTBOND.DAT` / `/HCRON/BTBOND.DAT`) and `remove` + flush after. The probes then
  read the REAL files (`users`, `bond`, `fat-users`, `fat-bond`), and the line says `made-by=kernel` beside each. Lanes:
  FAT `UNAOS_SELFDIAG=1 UNAOS_LOGIN=1 UNAOS_HOLOCRON=1 ./arroyo test 260`, native
  `UNAOS_UNAFS=1 UNAOS_SELFDIAG=1 UNAOS_AHCI=1 UNAOS_AHCI_WRITE=1 UNAOS_AHCIROOT=1 UNAOS_LOGIN=1 UNAOS_HOLOCRON=1
  ./arroyo test 260`, both `UNAOS_QEMU_FULL=1`, at the committed tip, clean tree, to the completion marker.
- **PREEMPTAUDIT switched=1.** Reading: `sched::audit_selftest` counts context switches on the CPU of a task holding
  the block hold preempt-off (and in `sdhc_audit_leg` after it); PATHAUTH's only scheduling change is the witness's
  `pathauth-wait` task, spawned on `meter_current_cpu()` and sleeping 1 s at a time for up to 240 s — it can be woken on
  the CPU the audit runs on. Runs: three native-lane runs each at 99a98dab6 and 25624bb35 (same knobs as the old
  captures), running now. If the tip shows it and the base never does, the witness task's wake is the cause: it is
  then spawned on a CPU other than the auditing one / polls without a per-second wake on the audit CPU (the fix
  decided by the runs), and the native lane is rerun.
- **1e.** Item 8 above; host tests of `nearest_existing` / `write_gate`; witness probes `oracle-size` (a non-TRUNC
  write past the end of `/system/USERS.DAT` / `/USERS.DAT`), `oracle-empty` (an empty write), `oracle-mkdirs`
  (`MKDIRS` under `/HCRON/x/y` and another home), `oracle-absent` (same verbs on a path that does not exist) — every
  one must answer the same `-EACCES` for `anon` and the stranger, and the line prints the errno pair.
- **Docs.** SECURITY.md PATHAUTH: only what a tip capture shows on x86; "not claimed" states every door below that is
  still open after this arc. LEDGER SR10251 corrected in place (captures at the tip, real stores, the PREEMPT verdict,
  the aether diff honestly: faces/font_kib/painted differ), SR10257 new (this arc).

## Part Two — the doors, each: measurement, rule, fix, what must keep working, how shown

### 1a. aarch64 descriptor surface and bus verbs on the boot FAT
Measured (reading, aarch64 syscall.rs at 25624bb35): `sys_open` (:9012) → `open_locate` (:24705; kernel-only set and
the ACL/credential leaves only) → `owned_access_ok` (:5541) which returns `true` for a row-less file; RW and O_CREAT
opens therefore write any row-less file on the volume `fat::mount()` opens, and O_CREAT creates anywhere `el0_locate`
reaches. `bus_write` (:22789) deletes and recreates an existing file when `owned_unlink_permitted` (:5659) passes —
true for row-less — and re-owns it to the caller; `bus_rm`/`bus_mv` the same check; `bus_cat`/`bus_cp` read row-less
files with no posture. `fat_owner_row` (:27878) returns `Row::None` for any source but `BlockSource::Default`; its
locks: `OWNED_FILES` is held only for the two 64-row scans (IRQs masked for each), NOT across `fat::mount()` and the
walk (the review's "under the lock" is corrected by reading); cost per non-kernel boot-FAT read while any row is live:
one `fat::mount()` (boot sector + FSInfo reads) and one walk of ≤ path-component directory reads.
Rule: items 1–3. Fix: `sys_open` — an existing file: `boot_fat_read` for a read-only open, `boot_fat_write` (row for
CAP_READ|CAP_WRITE) for RW/O_CREAT-of-existing; a missing name with O_CREAT: `boot_fat_create` BEFORE `open_locate`
creates (a non-creating locate first, under the same `ns_lock`); kernel (asid 0) exempt as today. Bus verbs:
`bus_cat`/`bus_cp` source → `boot_fat_read`; `bus_write`/`bus_cp` destination and `bus_rm`/`bus_mv` source → existing:
`boot_fat_write` with the OWNER-only row (`owned_unlink_permitted` semantics: replace and delete are the owner's);
new destination → `boot_fat_create`. `fat_owner_row` for a source other than `Default`: `Row::Unknown` (deny) for a
root-level leaf while any row is live (rows can now exist only on root scratch leaves and home files; homes are
private by name anyway); `Row::None` elsewhere. Cost bounded and stated (above) in SECURITY.md.
Keeps working: K2OWN (`K2PRIV.BIN` private create at root: scratch set, own row → write admitted), K2IMP (read refused:
row refuses), MIDDEN.BIN bus fixtures (root scratch `.TXT`/`.BIN` creates; `CP`/`MV`/`RM`/`WRITE` of its OWN files;
`BUSPRIV.BIN` denial unchanged), ABIPROBE (`ABIPROBE.CFG` root `.CFG`; EACCES also accepted), every app's public reads
(`boot_fat_read` public trees: APPS, LIB, SYSTEM fonts/doc/trust, SRC), a session program's home files (EL0HOME:
relative names resolve to `/HOME/<n>/…`: create admitted, own rows admit writes).
Shown: host tests (each rule + mutations); compile (`./arroyo check`, aarch64 legs); NOTHING aarch64 run. QUEUE line
for the pi lane with the witness lines: `[pathauth] desc probe=apps-elf op=w path=/APPS/<x>.ELF -> refused`,
`probe=own-file op=w -> served`, `probe=other-home op=r path=/HOME/<other>/… -> refused`, `probe=boot-create
path=/KERNEL8.IMG -> refused`, `probe=rowless-write path=/CONFIG.TXT -> refused` (a new aarch64-only witness leg
`tests pathauth` drives `sys_open`'s decision function `desc_verdict` directly with a fixture row).

### 4a. Home hijack (native) and FAT homes
Measured: `/home` is created as the kernel (users.rs:3289, `home_creator` → kernel for `HOME_ROOT`) with no row; `/`
has no row; create authorizes only the parent (vfs.rs:1892) → a row-less parent admits anyone: `PATH_W_MKDIRS
/home/<future>` makes a program-owned home; `home_owner_row` (users.rs:3724) never rewrites an existing row → the new
user's home stays the program's; `PATH_W_RENAME /home → /x` is admitted (ring3_rename asks `/`'s ACL: row-less).
Rule: items 5, 6, 7 and the parent check on unlink/rmdir/rename-source. Fix: `stamp_trees`; `ensure_home_native`
creates `/home/<n>` as the kernel and writes `want` (Adopt/Keep/Hold); `home_creator` deleted.
FAT root: ring-3 path-door writes are refused on every FAT mount (`FatBackend::authorize_write`: kernel only) and the
descriptor surface's creates are confined by item 3 to the caller's OWN home and root scratch leaves — no program can
make `HOME/<future>`. A user recreated under the same NAME reads the old user's FAT home (no owner attribute on FAT,
SO35): STATED, not closed (closing needs a uid on the FAT home: `delete_user` holding the FAT home aside — owed, QUEUE).
Keeps working: login (homes created/adopted), HOMEPRIV fixture (`tests users`), prtscr (Desktop stamped with the home
owner, unchanged), prefs (`<home>/settings` now the user's at creation), Aether/Lumen/Midden/Holocron session-home
writes (owner's own home). `tests una` no-session trash leg: its kernel-laid `/home/.una-trashfix` and `/home/.Trash`
would now be `machine`; the fixture lays them and REMOVES the row it inherited (kernel authority, fixture-local, said in
the fixture's line) so the no-session drive keeps exercising UNA's trash; the anon program itself still cannot create
in `/home`.
Shown: witness probes on the native lane, before/after: `home-squat` (anon MKDIRS `/home/pawitf/x`), `home-rename`
(anon RENAME `/home` → `/pawit-h`), `root-create` (anon TRUNC `/pawit.txt`), `home-held` (the kernel's
`ensure_home` on a name whose dir carries a stranger's row → held + fresh, row printed); host tests of `home_verdict`.

### 1c. `/var/log/panic.last` and the "Show log" viewer
Measured: marker and log written by `put_file` as the kernel (panicscreen.rs:397, :389) → row-less → any program
writes `/var/log/panic.last` (public object in a public directory); `next_boot_service` (:487, with a session, native
root) parses `<n> <path> <reason>` and `show_log` (:531) → `fileview::open` → `read_capped` (`mt.stat` + `mt.read`, no
ACL). `/var` and `/var/log` kernel-made row-less (bootwit.rs:147, bootlog.rs:51, panicscreen.rs:429).
Rule: items 5, 6, 9. Fix: marker trusted only with owner `machine`; path only `panic_log_path`; viewer `open_as` the
session principal. Bound: `/var/log` is `machine` so no program creates or appends there; the kernel's own logs are
bounded by rotation already (bootwit `KEEP`) and panic logs gain the same rotation (`panic-<n-KEEP>.txt` unlinked).
user-diag's record moves to `<home>/.local/state/diag/diag.<n>.md` (its own, created as itself with MKDIRS); with no
session it prints that it has no place to write the record and skips that step (no grant added); the kernel's
`bootwit::fill_next_boot` (which appended the next boot's outcome into `/var/log/diag.<n-1>.md` at kernel authority) is
retired — the kernel no longer writes into a file a program wrote; said in diag's note and SECURITY.md.
Keeps working: bootwit, bootlog, panic logs (kernel), DIAG.ELF reads of `/var/log/boot.*` (public reads of `machine`).
Shown: witness probes `varlog-plant` (anon TRUNC `/var/log/panic.last`), `varlog-append` (anon write into
`/var/log/boot.last`), and `panic-marker` (the kernel's `next_boot_service` parse on a planted row-less marker naming
`/system/USERS.DAT` → refused; on a kernel-written marker → accepted path) via a pure `marker_verdict` the service
and the witness both call; host tests.

### 1d. Trash restore and every kernel action that takes a target from a file or attribute
Measured: `trash_core::restore` (lib.rs:348) renames `<home>/.Trash/<name>` → `una:trash-origin` with only "parent is a
dir, target absent, id matches" checks, as KERNEL (`fs/trash.rs` `P = KERNEL_PRINCIPAL`); the key is not reserved
(`attr_key_reserved`: owner, grants:*). Rule: item 10. Fix as stated; also `name` single-component on the index store.
Judged (Explore sweep, then read at the cited lines):
| site | target from | verdict |
|---|---|---|
| trash restore | `una:trash-origin` / `.Trash/.index` | FIXED (item 10) |
| `panic.last` → Show log | marker file | FIXED (1c) |
| APPRES `sight_in` → `write_signature` / `publish_doctypes` (appres.rs:263-306) | an ELF's own resource note, the spawner's path; `apptrust::is_root` counts homes as root | HOLE, kernel writes into `/system/filetypes` as KERNEL for any ELF a program spawns from its home; fix: the sight publishes (signature, doc types) only for an image under `/apps` or `/lib` (the `system` trees: put there only by the kernel or the administrator); a home image is sighted for its own window (name, icon) only. `[appres] publish refused path= reason=not-system-tree` |
| a document's `una:preferred` | attribute | fine alone (registrants only, assoc.rs:94); fixed with APPRES |
| `/var/log/boot.last` → bootwit rotation | number in a file | fine after 1c (machine-owned; template path) |
| login items, dock pins | pref names into a static table | fine |
| `display.wallpaper`, `display.icc`, quarry favorites | pref path, read with no ACL | display-only deputy: wallpaper decode reads as the session principal (`open_read`); icc prints only; favorites only list on a human click (Quarry already ambient) — wallpaper FIXED, others stated |
| apptrust decisions pref | pref | trust bypass within the same user's prefs; stated |
| clipboard file ref | set only by Quarry Copy (ring 3 `SYS_CLIP_SET` clears it) | fine |
| launcher recency | ranking only | fine |
| screenshots | kernel-computed path, owner stamped | fine |
| `TESTS.LIST` | boot FAT (R99) | fine |
| update staging `abimage::stage_image` | operator path / stick, admin session | fine as a path (trust is the administrator's word; stated) |
| `vein.key_file` | pref, fixture stat only | fine |
Shown: witness probes `trash-forge` (anon/stranger `SYS_ATTR_SET una:trash-origin=/apps/PAWIT.ELF` on its own file →
refused; `=its own path` → admitted), `trash-restore` (kernel restore of an item whose origin was forged into the
index / attribute to `/apps/PAWIT.ELF` → refused, nothing moved; a legitimate item → restored as the person),
`appres-publish` (sight of a home image declaring a signature → not published); host tests of `under_home`,
`origin_stamp_ok`, and trash_core's restore with the rule (trash_core has host tests: extended).

### 4b. The administrator's programs and `/system`
Measured: `/system` is `system`-owned (admin writes, rootacl.rs:74) and its parent `/` has no row, so an admin's
program renames `/system` away (ring3_rename asks `/`: public) → `sysleaf` reads the stores absent → first-user form.
ROOTACL's admin entries one by one: `/apps`, `/lib`, `/system/types` — written by the kernel's own Copy to Apps
(`apptrust::copy_to_apps`, as the admin's principal) and the installer/updater (kernel); KEPT for the administrator
(R100). `/system` contents with no row of their own (trust roots, doc, fonts, test media, filetypes) — no ring-3
program in the tree writes them (inventory: none of the 20 user-* crates); ROOTACL's admin admission there is kept
(R100's updater) and stated. The kernel's ALONE after the arc: `/system` itself (its name and place: the parent `/` is
`machine`, so no principal but the kernel renames or removes it), its stores (`owner=kernel` rows, sysleaf adopts no
other), `/home`, `/var`, `/var/log`, `/` (machine). `/settings`: the machine-store wall admits kernel and admin; no
ring-3 program writes it and no kernel caller writes it as the admin (checked by grep at implementation; if none, the
admin arm is removed from `machine_store_wall` and `store_open_refused` so the store is the kernel's alone; if one
exists, kept and named).
Shown: witness probe `admin-rename-system` (an administrator principal's RENAME `/system` → `/pawit-s`, and UNLINK of
`/system/USERS.DAT`, both refused; `tests rootacl` admin_write=ok still).

### 1b. Linux-ABI (x86)
Measured: linuxabi sys.rs:140-235, sys3.rs:216-241, vm.rs:520-540: reads `mt.read`/`read_dir` (no ACL); writes as
KERNEL_PRINCIPAL fenced by lexical `may_write` (session home, or `/home/` with no session). Launch: shell `linux` verb
and `tests linuxabi*` / `selfbuild*` (operator / tests-at-boot, no session). Rule: the program is its session's
principal; the ACL decides. Fix: as stated above; the fixtures that write (`TCC.LNX`, `SYSKAT2..5`, `LLD`, rustc
probe) take their output directory from a new `linuxabi::scratch_prefix()` = the session home, else
`/var/tmp/linux/` (public scratch); `HELLO.LNX`, `PIPE.LNX`, `LS.LNX` (lists `/`), `SSE.LNX`, `SYSKAT.LNX` (reads argv0,
lists `/`), `PROBE.LNX`/`RUST.LNX` (read `/apps`, `/lib`) need nothing (public reads). No lane in this arc's set runs
them (no lane image carries `linuxabi` + `tests-at-boot`): compiled; the image line (twoboot) carries `linuxabi`.
Shown: compile; host test none (no pure rule beyond the ACL); witness probe `lnx-read` drives the linuxabi read helper
as `anon` on `/system/USERS.DAT` and another home → refused (x86 lanes with `UNAOS_LINUXABI=1` added to the native lane
after-run only if the build allows; else compile-only, said).

## Legitimate use — every program (20 user-* crates) and lane fixture, and what this arc does to it
| program | reads | writes | after |
|---|---|---|---|
| ABIPROBE | — | `ABIPROBE.CFG` (SYS_OPEN RW/O_CREAT) | root scratch .CFG admitted; EACCES also passes |
| AETHER | `/system/doc`, `/system/fonts`, trust, any page | `<home>/.local/share/aether/*`, `<home>/Desktop/*` | own home: unchanged |
| BIG, BLOB(main), BLOB-X86, ELF, MICRING3, PULSE, STAT, VUG* | — | — | none |
| K2OWN / K2IMP (blob) | `K2PRIV.BIN` | `K2PRIV.BIN` private create | root scratch, own row: unchanged |
| MIDDEN.BIN (blob) | own scratch | `MIDTXT/MIDCPY/WRT/MVA/MVB.TXT`, `BUSPRIV.BIN` | root scratch; own files: unchanged |
| DIAG | `/var/log/boot.*`, witness-owners, SRC | `/var/log/diag.<n>.md`, patch into SRC | record → `<home>/.local/state/diag/`; no session: skipped; patch refused as before |
| HOLOCRON | `<home>/.holocron` | same, legacy unlink | own home: unchanged |
| LINUX-HELLO / RUST (Linux) | see 1b | see 1b | scratch_prefix |
| LUMEN | conversations, keys, fonts, trust | `<home>/.config/unaos/lumen/*`, `<home>/.Trash/lumen-*` (rename) | own home; `.Trash` now the user's: unchanged for its owner |
| MIDDEN | any path (read/list), `/apps` | `<home>/.midden_history` | own home: unchanged; no-session reads of other homes now EACCES (were EACCES: HOMEPRIV) |
| NET | trust | — | none |
| PREFS | bus | — | none |
| STRIA | test media, argv clip | — | none |
| UNA | workspace, git, fonts | editor saves anywhere it may write; new file/folder; rename; trash (attrs + rename) | trash-origin only its own path (what it writes); a no-session `/` workspace can no longer create root-level files (anon at `/` was the hole) |
Lane fixtures: `tests pathauth` (extended), `tests rootacl` (anon refused, admin ok: unchanged), `tests una` (no-session
trash leg: fixture-laid rows removed, said), `tests midden`, `tests aether`, `tests stria`, `tests abielf`, `tests
selfdiag` (kernel), `tests users` (HOMEPRIV), linuxabi fixtures (scratch_prefix).

## How it is shown (all at the committed tip, clean tree)
- `cargo test -p pathauth_core` and `-p trash_core` (CARGO_TARGET_DIR=…/target-pathauth2) with a mutation per rule
  that must go red (logged).
- Witness `tests pathauth` extended (one probe per door, each `refused` / `served`), before (25624bb35 + the witness
  commit only) and after, x86 FAT-root and native-root lanes with the real stores present.
- Base comparison at 99a98dab6, same knobs: FAT, native, aether lanes; FAIL lines diffed; twoboot at the tip.
- `cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` whole; `./arroyo gates` before each commit.

## REVISION 1 — answers MEASURE: FAIL (measurer a39b9ef653d818175), finding by finding

1. **Root create is an ALLOW-LIST of names, not of extensions.** `boot_fat_create` admits: (a) inside the caller's own
   home `/HOME/<n>/…` (user principal); (b) at the volume root ONLY the named fixture leaves
   `FIXTURE_LEAVES = [K2PRIV.BIN, MIDCPY.TXT, WRT.TXT, MVA.TXT, MVB.TXT, BUSPRIV.BIN, ABIPROBE.CFG, MIDTXT.TXT]` (every
   no-session create the tree's programs and fixtures make; no firmware or loader reads these names); everything else
   Deny (RECOVERY.BIN, DT-BLOB.BIN, VL805.BIN, AUTOBOOT.TXT, TRYBOOT.TXT, anything `config.txt` names, kernel images,
   `/APPS/*`). Litter: an anonymous owner's row is wiped at exit and path-created rows are not persisted, so a root
   fixture file left behind becomes `Row::None` = kernel-only; bounded by the eight names (≤ 8 files, each fixture
   deletes its own); stated. **Own-home writes after a reboot:** `boot_fat_write` admits `Row::None` inside the
   caller's OWN home (the same by-name home rule the read posture uses), so a session program rewrites its own home
   file after its row is gone; another's row there still refuses.
2. **`/acl-<lba>-<off>` records** (aarch64 K1 persist, unafs.rs:1053/1171, owner = the FAT file's owner as DATA):
   new core predicate `kernel_record(vol_path)` (a root-level leaf `acl-*` on the native root); `MountTable`'s path
   wall (the one `machine_store_wall` already runs on every mutating verb: create, write, truncate, unlink, rename both
   ends, rmdir, set_attr, set_attrs, remove_attr) refuses a non-kernel principal on it, administrator included. With `/`
   `machine`, no program creates one either. So `name`/`fc` cannot be retargeted.
3. **x86 `irqstorage`** (`sys_open_dynamic`/`open_dynamic_ondisk`, irqstorage `service_mkdir`/`service_rmdir`): in no
   image line and no lane; NOT routed; stated open in SECURITY.md PATHAUTH2 and QUEUE (route through items 1–3 when the
   feature is wired into a line).
4. **Existence oracle beyond the path door:** one helper `fs::pathauth::hide_absent(mt, path, who, err)` (on
   `NoSuchPath`: `-EACCES` unless `who` may LIST the nearest existing ancestor, decided by `pathauth_core::
   nearest_existing`) is called by the path door's read and write gates AND by attrsys `do_get`, `do_set`, `do_list`,
   `do_stat` (ATTRSURF on both rings). `SYS_SPAWN_PATH` (an image path) keeps ENOENT vs EACCES: stated (a program can
   probe whether an executable path exists in another home — named open, QUEUE).
5. **Legacy row-less objects:** `home_kernel_rows` extended: a bounded walk (depth 3, ≤ 512 entries) of the home gives
   every row-less entry the home owner's row (was: `settings` and `.holocron` only); `stamp_trees` gives every row-less
   direct entry of `/var/log` the `machine` row. Residual stated in PATHAUTH2 "Not claimed": the ACL is per object; a
   row-less object deeper than the walk, or written by a direct `with_unafs` writer (unafsgrow, nameindex, geodew, the
   unafs fixtures), stays public until stamped.
6. **Trash at kernel authority:** `fs/trash.rs` `trash`, `restore`, `empty` all REQUIRE a session and run AS THE PERSON
   on a native root (the session's ATTRSURF principal); with no session they refuse (`[trash] … reason=no-session`;
   `home_base`'s `/home` fallback is deleted). On a FAT root they run as the kernel with `under_home` as the guard (no
   ACL there). Quarry's other operations at kernel authority are the human at the console of the machine, not a
   program's request (the kernel's own UI, `ops.rs:21`): stated, not changed.
7. **`/var/tmp`:** `create_row(path, parent_row)` is path-aware: `PUBLIC_SCRATCH` itself takes NO row; its children
   inherit none. `stamp_trees` runs at the native root's mount (`boot80_root_and_seed`, every build) and again beside
   `rootacl::stamp`; it creates `/var` and `/var/tmp` if missing and removes any row on `/var/tmp`.
8. **Adopt:** only a home whose entries (bounded walk, depth 3, ≤ 512) carry no row or `want`; any other row inside,
   or the walk overflowing, is Hold. Hold with no free `.held-<n>-<k>` (k < 100) refuses the home
   (`UsersError::Volume`, said).
9. `rootacl::store_file_refused` accepts `machine` beside `system`. Principal list corrected: `user:<n>#<uid>`, `anon`,
   `kernel`, and aarch64 `prog:<NAME>`, `sha256:<hex>` — none can be `machine` (no colon-less principal but `anon`
   and `kernel`).
10. **APPRES:** `appres::cache`'s `write_attrs` and the publish (`write_signature`, `publish_doctypes`) run only for an
   image under `/apps` or `/lib` (the `system` trees); any other image is sighted in RAM only (`[appres] cache
   skipped path= reason=not-system-tree`). One core predicate `system_image(path)`.
11. **ALIGN (c) rows:** BP-storage-29 (the path door: CHANGED — "authorizes first; every refusal one answer"),
   BP-storage-30 (the boot FAT read posture: KEPT, extended by write/create beside it: CHANGED text), BP-storage-14
   (trash: CHANGED — restore only under the home, as the person; no session refuses), BP-storage-11 (prefs: KEPT — the
   store's swap is unchanged; its files now carry the home owner's row at creation, which BP-storage-11 does not
   constrain). New row BP-storage-31: the kernel's directories `machine`, the create-inherit rule, the parent check.
   **(b) why the core's callers are kernel-only:** `pathauth_core` decides KERNEL policy (what the kernel lets ring 3
   do); a ring-3 ELF or a host handler enforcing it on itself would be advice, not a wall, so the second face that
   links shared policy is `trash_core` (UNA.ELF and the kernel), which calls `pathauth_core::under_home` — the one
   piece of this rule a ring-3 program also applies to itself; the wall stays in the kernel.

## REVISION 2 — answers the re-measure (MEASURE: FAIL, findings 1-4 + the Linux-ABI FAT note)

1. **Root scratch set = every EL0 fixture name in the tree.** `FIXTURE_LEAVES` (case-insensitive, exact) =
   SCRATCH.BIN, GROW.BIN, FRESH.BIN, DELME.BIN, A11.BIN, B11.BIN, DEFER.BIN, DEFER2.BIN, OWNED.BIN, S2MVA.BIN,
   S2MVB.BIN, S2MVC.BIN, S2MVD.BIN, LONGNAMEVIASYSRENAME.TXT (the SYS_RENAME LFN destination), K2PRIV.BIN, MIDTXT.TXT,
   MIDCPY.TXT, WRT.TXT, MVA.TXT, MVB.TXT, BUSPRIV.BIN, STOLEN.BIN, ABIPROBE.CFG. For these root names ONLY:
   create is admitted (item 3) and a ROW-LESS existing file is writable (`boot_fat_write` admits `Row::None` for a
   root fixture leaf — the U9/U10 host-planted public scratch `SCRATCH.BIN`/`GROW.BIN` and the `O_PUBLIC` creates);
   an owned one follows its row. No firmware, loader or kernel reads any of these names. Enforcer: a host test in
   `pathauth_core` `include_str!`s `arch/aarch64/syscall.rs`, `user-blob/src/{midden,owner,imp}.rs` and
   `user-abiprobe/src/main.rs`, extracts every 8.3 / `.ascii` file name, and asserts each is in `FIXTURE_LEAVES` or in
   `READ_ONLY_LEAVES` (HELLO.BIN, MIDDEN.BIN: read/exec only) — a new EL0 fixture name reds the host test until it is
   listed (go-red recorded).
2. **`stamp_trees` runs on every build:** `fs::pathauth::stamp_trees_once(mt)` (an AtomicBool, kernel authority) is
   called at the end of `bootdisk::bind_root` when it mounts a native root with `announce` (every build with a native
   root; `bind_root` is the unconditional root-bind step), beside `rootacl::stamp`, AND at the top of every ring-3
   MUTATING door before it acts (path door `write_as`, attrsys `do_set`, linuxabi writers): a door never acts on an
   unstamped root. No `login` dependency.
3. **The kernel Trash keeps working with and without a session, on both arches.** With a session it runs AS THE
   PERSON on a native root: `session_principal()` = `user:<n>#<uid>` from `arch::syscall::session_name` (BOTH arches;
   the aarch64 arm added — today `session_user()` is x86-only) and `users::id_of`. With no session it stays what it is
   today: the CONSOLE's Trash (the human at the machine's own UI: Quarry, the shell's `rm`, the Dock), home `/home`,
   kernel authority — and that is no longer a door for a program: `/home` and the kernel-made `/home/.Trash` are
   `machine`, so no program plants an item there, and a program may stamp `una:trash-origin` only to its object's own
   path; restore still requires `under_home(dest, home)`. `tests trash`, TRASHRM and the Quarry undo fixtures keep
   their no-session `/home` paths unchanged. Stated: the no-session console Trash is kernel authority over `/home`.
4. **Stated in PATHAUTH2:** a session program writes any row-less file in its OWN FAT home, the kernel's prefs and
   `.INDEX` there included (same-user trust; the FAT has no owner attribute). `under_home` compares ASCII
   case-insensitively and by WHOLE component; host-tested (`/home/alicex/a` is not under `/home/alice`;
   `/HOME/ALICE/a` is).
5. **Linux-ABI on a FAT root:** every FAT mount refuses ring-3 writes through the VFS (`FatBackend::authorize_write`:
   kernel or the mount principal), so a Linux program on a FAT root writes nothing (before: as the kernel under
   `/home/`). Changed behaviour, stated (the FAT has no ACL to judge the person by; the descriptor surface is the
   FAT's ring-3 write door). Its read fixtures keep working (public trees).

## REVISION 3 — answers the third measure

1. `FIXTURE_LEAVES` gains GRNT.BIN (BANDY-GRANT, aarch64 syscall.rs:23314, bus WRITE/CAT/RM under scratch ASIDs).
   The enforcer is defined over three sources and three lists: it extracts (a) every `.ascii "<8.3>"` operand and
   (b) every `const <X>: &str = "<8.3>"` in `arch/aarch64/syscall.rs`, and (c) every quoted 8.3 name in
   `user-blob/src/*.rs` and `user-abiprobe/src/main.rs`; each must be in `FIXTURE_LEAVES` (a ring-3 create/write at
   the root), `READ_ONLY_LEAVES` (HELLO.BIN, MIDDEN.BIN, K2OWN.BIN, K2IMP.BIN: images, read/exec), or
   `KERNEL_SIDE_LEAVES` (UNAFS.ATR, PERSF.BIN, PERSPUB.BIN, CORRF.BIN, K3REV.BIN, K9PA.BIN, K9PB.BIN, K5LCK.BIN, FDF.BIN,
   FDFT.BIN, FMA.BIN, FMB.BIN, FMC.BIN, FMD.BIN, FME.BIN, CLK3.BIN: fixtures that run as the kernel through
   `create_in_root` / `create_in_dir` / `open_locate`, where the rule does not apply). A new name in any source reds
   the test until it is classified; go-red recorded by deleting GRNT.BIN from the list.
2. `tests una`'s no-session trash leg: after the drive it RE-STAMPS `machine` on the `/home/.Trash` and
   `/home/.una-trashfix` it unrowed (kernel authority) and says `rows=restored` in its line; the window is the leg's
   own duration on a lane boot, stated.
3. The stamp site is `bootdisk::bind` (fs/bootdisk.rs:1350) after BOTH native-root mount arms (`sdwrite` and not),
   via `bind_root`'s tail, once per boot (AtomicBool), plus the backstop at every ring-3 mutating door.

## MEASURE: PASS (round 4, measurer a39b9ef653d818175), and what the cut changed
The measurer's four non-blocking fixes, as cut: (1) the extractor skips names holding a `/` (DIRNS's paths are
kernel-side) and the test's doc comment states the convention "fixture names are consts or `.ascii` operands";
(2) `tests una`'s re-stamp runs on every exit (`trash_leg` wraps `trash_leg_inner`); (3)/(4) the stamp site: NOT
`bootdisk::bind` after all — the per-verb table builder must touch no disk and may run under a `with_unafs` hold — so
`stamp_trees_once` runs before the kernel's own first writes under the trees (bootwit, bootlog, the panic log,
`ensure_home`) and at every ring-3 mutating door (path door, attribute set, the Linux ABI's writers via the path door's
helpers). Also cut beyond the text: `home_inside_rows` does not count depth as overflow (a legitimate home's
`.local/share/aether` would otherwise be held); the inside walk runs only when the home's own row is not the user's;
`create_files_batch` keeps an owner row the kernel names itself; the witness gained `home-held`; the aarch64
witness leg `pathwit_desc` drives `desc_core`.

## STATUS AT HAND-BACK (2026-12-14), branch exec-pathauth
Every door this design decides is coded, one commit per door: 1e (authorize first, `hide_absent`), 4a and `/var/log`
(`machine` trees, `create_row`, the leaving-directory check, the held-aside home), 4b (no administrator arm on the
kernel's trees and the machine store), 1c (the marker verdict, the viewer as the person, user-diag in its own home),
1d (restore under the person's home, the origin stamp, APPRES), 1a (aarch64 `desc_core` on `SYS_OPEN` and the bus
verbs), 1b (the Linux ABI as its caller). Added in round 2, beyond the design: the kernel-only set on EVERY FAT mount
(the users store pinned to the SD card was world-readable at `/volumes/UNAOS SDHC4`), found by making the real stores.
Shown on x86 QEMU before and after (`round2/`): 1e, 4a, `/var/log` (plant), 1d, the foreign-mount store. Compiled,
not run: every aarch64 half (the pi lane's line is in QUEUE §3), 1b, the 1c viewer half, 4b (`probe=admin-* skip`).
Host: pathauth_core (14 mutations red, `../core-mutations2.log`) and trash_core (`round2/trash-mut.log`).
