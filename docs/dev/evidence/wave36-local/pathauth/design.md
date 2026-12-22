# PATHAUTH design (LEDGER SR10251) — base exec-keeper-trunk 99a98dab6, branch exec-pathauth

## ALIGN

**The ONE place.** After this arc, the question "which principal does this path request act as, and may it" for the
ring-3 path syscalls (`SYS_PATH_READ` 59, `SYS_PATH_WRITE` 60) is answered in ONE function both arches call:
`crate::fs::pathauth::fulfil(nr, req, caller, cap)` (new file `unaos/crates/kernel/src/fs/pathauth.rs`, compiled on
every build, both arches). Its answer to "which principal" is a constant: the CALLER's principal, the ATTRSURF string
the arch hands it (`user:<name>#<uid>` or `anon`). It holds no second principal and no path prefix that changes it.
"May it" is the volume's own ACL, asked through the `MountTable` verbs with that principal and nothing else:
native UnaFS `unafs::read_authz` / `vfs::native_write_authz` (owner and `grants:` rows, ROOTACL `system`),
`MountTable::machine_store_wall`, and for FAT `FatBackend::authorize_read` / `authorize_write`. The boot-FAT read
posture that `FatBackend::authorize_read` asks is ONE pure function, `pathauth_core::boot_fat_read`, host-tested.

**Every caller of `fs::pathauth::fulfil` / `fs::pathauth::write_as` (after the arc):**
1. x86 `sys_pathio` (`arch/x86_64/syscall.rs`, the `SYS_PATH_READ | SYS_PATH_WRITE` dispatch arm, now unconditional),
   `caller = attrsurf_principal(caller_row())`.
2. aarch64 `sys_pathio` (`arch/aarch64/syscall.rs`, its dispatch arm, now unconditional like x86's),
   `caller = attrsurf_principal_of(&current_principal())`.
3. x86 `arch::syscall::path_write_as` and aarch64 `arch::syscall::path_write_as` — one-line forwarders to
   `fs::pathauth::write_as`, kept because the kernel fixtures `fs/rootacl.rs` (MACHINESTORE leg) and `unaapp.rs` (ACL
   probe) drive the door's body as `anon` through that name.
4. `fs/pathwit.rs` (`tests pathauth`, the witness) — through `fulfil`, as `anon` and a stranger user.

**Lines that today decide the same question OUTSIDE the one place, and what happens to each:**
- `selfdiag::principal_for` (selfdiag.rs:45) — the installer's path-prefix grant (KERNEL over `/SRC`, `/boot/SRC`,
  `/system`, `/boot/system`, `/var/log/diag.*`). DELETED. Nothing replaces it (see "who used it" below).
- `selfdiag::path_fulfil` (selfdiag.rs:81) — the selfdiag body (reads as KERNEL skip the ACL with `mt.stat`; TRUNC is
  `put_file` = unlink + create, which drops owner/grants rows). MOVED into `fs::pathauth::fulfil` and corrected: every
  read is `mt.open_read(path, caller)` first; TRUNC truncates in place (x86 default's UNAMETAL2 semantics).
- x86 `sys_pathread` / `sys_pathwrite` / `path_write_as` body (`#[cfg(not(feature = "selfdiag"))]`, syscall.rs
  ~:30703-:30998) — the second copy of the same door on x86 kernels without selfdiag. FOLDED into the one function;
  the dispatch line's three cfg arms become one arm.
- `selfdiag::list_dir` — moved with the body (it already ran as the caller).
- `video::text::resident_read` (LUMENFAST; text.rs is not edited) — it was served only when `principal_for` said
  KERNEL. It is now served only for a path `pathauth_core::public_face` admits (`/system/fonts/…`,
  `/boot/system/fonts/…`: public trees by ROOTACL on a native root and by the boot-FAT posture below on a FAT); every
  other read goes to the volume as the caller. Still cfg `selfdiag`, as text.rs gates it.
- `fs::vfs::ring3_rename` — unchanged, already the caller's; called from the one function only.
- `SYS_SPAWN_PATH` (`spawn_path_checked`), ATTRSURF (`attrsys.rs:214`), `MountTable::list_as` — not path-syscall
  bodies, but they read through `open_read` as the caller, so the FatBackend change reaches them too (that is the
  point of putting the FAT read posture in the backend: "any surface").
- `SYS_OPEN` (descriptor surface) — has its own resolver (`fs::vfs::el0_locate`, aarch64 `open_locate`) and its own
  owner-row check (`owned_access_ok` on each arch). Its no-row guard (`users::kernel_owned_leaf`) is widened to the
  same principal-independent kernel-only set (`pathauth_core::kernel_only`: the accounts file, `UNAFS.ATR`, the
  `HCRON` holocron tree), so the pairing store on a FAT root is not readable through the other door either.

**SECURITY.md rules that govern it** (read in full at 99a98dab6):
- The model: every program is a principal; handles are capabilities; "apps start with zero permissions".
- RING3EXEC (B521) row: `SYS_PATH_READ` "caller's principal only"; it states that `principal_for`'s installer grant
  (kernel authority over `/SRC`, `/system`, `/var/log/diag.*`) stayed behind `selfdiag` — this arc removes it.
- SECLOGIN M4: the credential file is kernel-owned; no EL0 open resolves it. (The path door never asked.)
- ROOTACL (B456): `/system`, `/system/types`, `/apps`, `/lib` on the UnaFS root are `system`-owned: written only by
  kernel and the administrator, READ BY EVERYONE. An object with its own owner row (the sysleaf leaves, `owner=kernel`)
  follows that row.
- BOOTFATSEAM (B453) / R99: the boot FAT is read-only for every principal; on a native root `USERS.DAT` and
  `BTBOND.DAT` are kernel-owned leaves of UnaFS `/system` and the FAT copies are left for the installer's bare boot.
  A FAT-root boot keeps its stores on the FAT (`/USERS.DAT`, holocron `/HCRON/BTBOND.DAT`).
- MACHINE-STORE (B1174): `/settings` writes kernel/admin only; "reads stay public"; states "every FAT mount is
  kernel-principal" (true for writes; this arc makes the read side explicit).
- HOMEPRIV (B528): a native home is its user's (read refused to others, administrator included); "the FAT fallback is
  unchanged (no owner attribute, SO35)" — this arc gives the boot FAT's homes the same rule on the read side.
- U6 / U6gx / K-series: a descriptor-created FAT file is owned-by-default; an open of an existing owned file is
  admitted only for the owner or a grantee (`owned_access_ok`, both arches).
- VFS doc §5 foreign-volume posture: one mount capability per foreign volume (a removable stick stays world-readable).

## The holes, as measured by reading (step 1 is in `findings` below; QEMU lines in evidence)

H1 is real. `selfdiag::principal_for` returns `KERNEL_PRINCIPAL` for any path under `/system`, `/boot/system`, `/SRC`,
`/boot/SRC`, `/var/log/diag.`; `path_fulfil` then reads with `mt.stat` + `mt.read` (no ACL at all) and writes
(`put_file`, `write_all_at`, `unlink`, `mkdirs`) as KERNEL. Reached by `SYS_PATH_READ`/`SYS_PATH_WRITE` on x86 and
aarch64 whenever the kernel has feature `selfdiag`. `aether = ["selfdiag"]`, `stria = ["selfdiag"]`, and all four
image lines (`image-line.env`, `-pi.env`, `-orin.env`, `-zenbook.env`) also set `UNAOS_SELFDIAG=1` explicitly, so
every shipped image on all four boards carries it. On a native root: any program reads `/system/USERS.DAT` and
`/system/BTBOND.DAT`; an in-place write (flags 0, off 0) keeps the inode and its `owner=kernel` row, so
`sysleaf::read` ADOPTS the forged bytes (a TRUNC write, put_file, makes a new rowless file that sysleaf refuses as
Foreign — but it destroys the real one first); unlink deletes the accounts file; `/system/trust/roots.pem` can be
replaced. On a FAT root: `/system/**` and `/SRC/**` on the FAT are writable (the FAT's write ACL admits KERNEL; the
R99 gate arms only beside a native root) — the trust roots and the welcome page included. `/USERS.DAT` on a FAT root
is not under a granted prefix (H1 does not write it), but H2 reads it.

H2 is real, and wider than reported. Every boot-FAT mount is `FatBackend::new_source(.., KERNEL_PRINCIPAL, true, ..)`
(bootdisk.rs:1516 `/` FAT root, :1529 `/boot`, :1535 `/apps`, :1623 `/volumes/data`, rootdisk.rs:120 `/lib`; the
other `new`/`new_source` calls in vfs.rs:2458/2603/2694/3948 and shell.rs:3916-3926/3985/4530 are fixtures' own
local tables at kernel authority and are left alone; bootdisk.rs:1398 is a removable home-soil volume), `authorize_read` admits everyone when world-readable and never consults
`OWNED_FILES`. Reached by `SYS_PATH_READ` on the DEFAULT x86 kernel (no selfdiag needed: `sys_pathread` reads as the
caller, and the caller is admitted), by the selfdiag body on both arches, by ATTRSURF and by `SYS_SPAWN_PATH`'s image
read. So any program reads: on a FAT root `/USERS.DAT` (the accounts file: names, salts, PBKDF2 digests) and
`/HCRON/BTBOND.DAT` (link keys sealed by Holocron); beside a native root the stale FAT copies `/boot/USERS.DAT` and
`/boot/HCRON/BTBOND.DAT` that BOOTFATSEAM's migration leaves; another program's descriptor-private file (aarch64 home
files created through SYS_OPEN, x86's created-name table). It is also reachable through `SYS_OPEN` for the
pairing store (the descriptor guard names only `USERS.DAT`/`USERS.NEW`/`UNAFS.ATR`).

## Who used the kernel-principal route, and what each gets

- **user-diag (`APPS/DIAG.ELF`)** — reads `/var/log/boot.last`, `/var/log/boot.<n>.witness` (bootwit writes them as
  the kernel, ownerless under `/var/log`: public), `/system/witness-owners.txt` (ROOTACL `system`: public), the tree
  `/boot/SRC` or `/SRC` (boot FAT `SRC`: public below). Writes `/var/log/diag.<n>.md` (create in the ownerless,
  therefore public-writable, `/var/log` — admitted as the caller; the file is then the caller's, and bootwit's
  next-boot append is kernel authority) and the patched tree. The patch can never land with or without the grant:
  beside a native root `/boot/SRC` is the sacred boot FAT (R99 refuses every principal, kernel included, unless
  `fat_unlock`); on a FAT root there is no boot log (bootwit writes on a UnaFS root only), so the program SKIPs before
  step 3. **Needs no grant. None is added; apptrust is not extended.** The patch step stays what it already was on
  every root: refused (owed to SH-5, with an admin-authorized writer when one exists).
- **Aether** — pages `/system/doc/welcome.html` (+ `/boot/system/...`), faces `/system/fonts/`, trust roots
  `/system/trust/roots.pem`: public reads. Bookmarks/history/downloads/settings under the caller's home
  (`<home>/.local/share/aether`, `<home>/Desktop`): the caller's own (HOMEPRIV). Writes as the caller. No grant.
  Why `aether` implied `selfdiag`: when AETHERMETAL landed, `SYS_PATH_READ` existed only on selfdiag kernels (both
  arches). x86's default kernel gained READ (RING3EXEC B521) and WRITE (UNAMETAL2 SR98) since; aarch64 never did.
  **Replace the implication with what it needed: the path door on every build, both arches** (aarch64's dispatch arm
  becomes unconditional, matching x86). `aether = []`.
- **Stria** — `/system/test-f/TEST.WEBM` and the user's media: reads. Same reason, same replacement. `stria = []`.
- **Lumen** — faces, conversations under the home. **Holocron** — its store under the caller's home. **Midden**,
  **Una** — the caller's files. None used a granted prefix.
- **LUMENFAST** (kernel resident faces) — keyed on `principal_for`; now on `public_face` (above).
- **Kernel fixtures**: `tests selfdiag` uses `MountTable` at kernel authority directly (not the door): unaffected.
  `tests rootacl` and `tests una` drive `path_write_as` as `anon`: unchanged answers (they already expected refusals).

## /system is the machine store

Rule implemented (SECURITY.md ROOTACL + BOOTFATSEAM, both read): no ring-3 program WRITES `/system` (native: ROOTACL;
FAT: the FAT write ACL; boot FAT beside a native root: R99) except the administrator's principal where ROOTACL says
so; ring 3 READS `/system`'s public trees (types, doc, fonts, trust, test-f, witness-owners) because ROOTACL says
`system` reads for everyone, and is refused the accounts file and the pairing store on every root (native: their
`owner=kernel` row through `read_authz`; FAT: `pathauth_core::kernel_only`).

## H2: the boot FAT's read posture (one function, both surfaces' owner rows)

`FatBackend` gains a `boot` posture (`.boot_volume()`), set on the five boot-FAT mounts listed above (bootdisk.rs `/` on a FAT root,
`/boot`, `/apps`, `/volumes/data`; rootdisk.rs `/lib`). A removable stick (`/volumes/<name>`, `/usb`)
keeps the foreign-volume posture (world-readable mount capability; no owner rows can exist there).
`FatBackend::authorize_read(rel, principal)` on a boot volume, for any principal other than the kernel:
1. `row = fs::pathauth::owner_row(source, vol_path)` — the descriptor surface's OWN check, for the current task:
   x86 `owned_access_ok(nameid, caller_row(), slot_gen(caller_row()), CAP_READ)` when the path is a created name
   (`/<NAME>` in `U10_NAMES`) whose row is not public; aarch64, when the backend's source is the descriptor surface's
   volume (`BlockSource::Default`, what `fat::mount()` opens), `el0_locate` → `(dir_lba, dir_off)` → the row, then
   `owned_access_ok(.., current asid, ASID_GEN, CAP_READ, current_principal())`. `Row::{None, Admits, Refuses}`.
   A kernel task with a user principal (no ring-3 identity) is neither owner nor grantee: an owned file is refused.
2. `pathauth_core::boot_fat_read(vol_path, is_dir, principal, row)`:
   - `Refuses` → Deny. `Admits` → Permit (the owner or a grantee reads its own file).
   - `kernel_only(vol_path)` → Deny: leaf `USERS.DAT` / `USERS.NEW` / `UNAFS.ATR` anywhere, anything under `/HCRON`.
   - `/HOME/<n>/…` → Permit only `user:<n>#<uid>` (name compared case-insensitively: FAT 8.3 upper-cases); `/HOME`
     itself → Permit (the roster is on the glass by policy, SECLOGIN M6).
   - first component in `APPS LIB SYSTEM SRC EFI BOOT FIRMWARE FW DATA SETTINGS` → Permit. Why each: APPS/LIB —
     programs and libraries every launch reads as the caller (RING3EXEC opens the image AS THE CALLER); SYSTEM — the
     public system trees (welcome page, faces, trust roots, types, test media, witness owners); SRC — the selfhost tree
     the diagnosis program reads (GPL source); EFI/BOOT/FIRMWARE/FW — loader, kernel and pinned firmware images (not
     secrets; FWPIN reads them as the kernel); DATA — the `/volumes/data` tree; SETTINGS — MACHINE-STORE: "reads stay
     public".
   - `/` itself → Permit (a listing of names). A root-level regular file (kernel image, `config.txt`, `TESTS.LIST`,
     the U2 fixture programs) → Permit. A root-level DIRECTORY not named above, and anything below one → Deny: an
     unknown tree on the boot FAT is the kernel's until SECURITY.md names it (fail closed on doubt).
   - doubt (a path that is not absolute, an empty component) → Deny.
The kernel principal short-circuits before all of this (unchanged).

Fail-closed and the three-answer reads: `exec-readside`'s three-answer read type is not on this base. This arc's
verdicts are two-valued (Permit / Deny with a reason string for the wire); an unknown is Deny. Where they meet: the
new `FatBackend::authorize_read` boot arm and `pathauth_core::Verdict` — when exec-readside lands, its "unknown"
answer maps onto `Deny` here, and its read fns receive `boot_fat_read`'s Deny as their refusal; no shared line is
edited by both (this arc does not touch the read call sites readside rewrites beyond `fulfil`'s own body, which is
new).

## Shape of each change (commits, in order)

1. (done, d489b234d) the witness `tests pathauth`.
2. `pathauth_core` (unaos/libs/sys/pathauth_core, no_std, forbid(unsafe), zero deps; root-workspace member; kernel
   path dep; `-p pathauth_core` in GATE-HOSTTESTS) with `parse_request`, `path_ok`, `kernel_only`, `public_face`,
   `user_name_of`, `boot_fat_read`, `Row`, `Verdict` and its host tests.
3. H1: `fs/pathauth.rs` (`fulfil`, `write_as`, `owner_row`), selfdiag.rs loses `principal_for` / `path_fulfil` /
   `list_dir` / `path_ok`, both arches' dispatch arms become one unconditional arm into `fulfil`, the x86 duplicate
   bodies go, `path_write_as` forwards. Cargo.toml `aether = []`, `stria = []` with their comments; arroyo's two comment
   lines; lib.rs/sonde/text-comment references. SECURITY.md RING3EXEC row + new PATHAUTH section; blueprint storage
   row. Witness `door` → `fs::pathauth::fulfil` on every build.
4. H2: `FatBackend::boot` + `.boot_volume()` at the boot mounts; `authorize_read`'s boot arm; the two arch hooks;
   `el0_locate` / `open_locate` guard → `pathauth_core::kernel_only`. SECURITY.md (BOOTFATSEAM "Not claimed", MACHINE-
   STORE's FAT sentence, HOMEPRIV's FAT sentence) + blueprint row.
5. LEDGER SR10251 row, QUEUE line for the pi lane, evidence.

What it will not duplicate: no second ACL evaluator (native verdicts stay `read_authz`/`native_write_authz`; FAT write
stays `authorize_write`; owner rows stay each arch's `owned_access_ok`); no new principal kind; no new syscall; no
una-abi change (the request layout and errnos are unchanged; a refusal is `-EACCES` as today).
Data and locks: `OWNED_FILES` is read under its own lock exactly as `SYS_OPEN` reads it (x86 `without_interrupts`,
aarch64 `IrqGuard`); aarch64 `owner_row` mounts the FAT the way `sys_open` does (no lock held across).

## Open, said here and in SECURITY.md

- SYS_STAT on a path still answers existence/size for a kernel-only leaf (no content). Owed.
- x86 path-created FAT files have no descriptor owner row (SO35); a FAT home is now private by the path rule, but
  x86 `SYS_OPEN` of another user's FAT home file is the descriptor surface's own gap (SO35 owns it).
- `/var/log` is kernel-made and ownerless, so any program may write the boot witness logs there (pre-existing
  ownerless-is-public posture, ROOTACL's open). Owed.
- aarch64: compile-checked only from this bench; the pi lane line is in QUEUE.

## REVISION 1 (answers the measurer's MEASURE: FAIL of round 1, item by item)

- **FAIL item — `/volumes/boot`** (fs/volumes.rs:77, bound by `bind_aliases` from bootdisk.rs:1447): the alias IS the
  boot FAT; it gets `.boot_volume()` too. The boot posture's list is now SIX mounts: bootdisk.rs `/` (FAT root),
  `/boot`, `/apps`, `/volumes/data`; rootdisk.rs `/lib`; volumes.rs `/volumes/boot`. The class rule reads the
  VOLUME path (`on_volume(rel)`), so every alias of the volume reaches the same verdict.
- **1. aarch64 root-leaf bus verbs** (`bus_cat`/`bus_cp`/`bus_write`/`bus_rm`/`bus_mv`, aarch64 syscall.rs:22646-22980):
  each gets one added line before its mount: `if asid != 0 && (pathauth_core::kernel_only(<each name>)) { return
  EACCES; }` — the accounts file, `UNAFS.ATR` and the `HCRON` tree are refused to every EL0 caller on that surface
  too. The ALIGN list of "lines outside the one place" now names this surface (it decides for its own verbs, with the
  same principal-independent predicate).
- **2. aarch64 SYS_OPEN** — the kernel-only predicate guards it (below). Its two further gaps are NOT closed here and
  are said in SECURITY.md and QUEUE as owed, with the reason: (a) a row-less FAT home file (kernel-written, e.g. the
  prefs domain files) is readable through SYS_OPEN by any EL0 program on a FAT root — the descriptor surface has no
  user principal in `el0_locate`, its user identity is the `PrincipalRecord` of the slot, and mapping that to the home
  rule is a descriptor-surface change (the SO35 family, both arches); (b) on a FAT root an EL0 program may RW-open an
  existing row-less file under the public trees (`/system/**` included): the U9/U10 "public file" posture of the
  descriptor surface. Both are descriptor-surface postures that predate and are independent of the path door; this
  arc does not widen them, and the claim "no ring-3 program writes /system" is restated as "through the path door,
  ATTRSURF and the bus verbs; the descriptor surface on a FAT root is owed (named)".
- **3. order**: `boot_fat_read` checks `kernel_only` FIRST, then the owner row, then the classes.
- **4. identity**: the hook is handed the `principal` `authorize_read` received. It consults the current task's owner
  row ONLY when the current task's own ATTRSURF principal equals that `principal` (x86 `attrsurf_principal(caller_row())`,
  aarch64 `attrsurf_principal_of(&current_principal())`); when they differ (the kernel acting for someone, a fixture,
  the bus attr surface) and the file carries a row, the answer is `Refuses`. So the one decision has one identity: the
  principal; the task is used only to find out whether that principal IS the row's owner process.
- **5. hook failures** → `Row::Unknown` → Deny (fail closed): `fat::mount()` Busy/I/O, `el0_locate` I/O error.
  `el0_locate`'s `NotFound` → `None` (no file, no row). Cost (item 14): before any mount or walk, the hook asks whether
  `OWNED_FILES` holds any row at all (x86: is the path a created name with a non-public row; aarch64: one scan of the
  64-row table under its lock); with no row on the volume, nothing is mounted.
- **6. SYS_OPEN guard on the full path**: `pathauth_core::kernel_only(path)` splits on `/`, drops empty components
  (so `//HCRON/X` and a relative `HCRON/X` are both rooted, matching `el0_walk_from`'s own filter and EL0HOME's
  volume-root resolution of a relative name with no session), compares case-insensitively. Called from
  `fs::vfs::el0_locate` and `el0_locate_in` (full path) beside the existing leaf guard, and from aarch64 `open_locate`.
  `el0_locate_in` with a base is a home-relative walk; `..` is refused there, so it cannot reach `HCRON`; the leaf
  guard still covers the accounts file wherever it is named.
- **7.** Corrected: x86 `path_write_as` is an unconditional `pub fn` (syscall.rs:30899); only `sys_pathread`/
  `sys_pathwrite` are cfg'd. It becomes a forwarder.
- **8.** Dropped the false SYS_STAT item: `do_stat` goes through `open_read` (attrsys.rs:212-214), so it inherits the
  FAT boot arm and native `read_authz`.
- **9. FAT home by name only**: stated as a limit in SECURITY.md (a FAT home carries no uid; a user recreated with the
  same name reads it — HOMEPRIV's own open "a recycled name is refused its old home — reclaiming it is Peter's call"
  covers the native side; the FAT side has no row to compare). Owed.
- **10.** Every comparison in `pathauth_core` is ASCII case-insensitive (components, the allow-list, `HOME`, the user
  name, the leaves).
- **11. user-diag's record**: `/var/log/diag.<n>.md` is the first caller's file; a second run in the same boot under a
  DIFFERENT principal now fails `stage=record` where the kernel grant used to overwrite it. Same principal: works. This
  is the honest posture (one principal's record is not another's to replace); said in SECURITY.md; no grant added.
- **12. LUMENFAST on aether-only lanes**: resident faces stay keyed on `selfdiag` because text.rs (not editable on this
  arc) gates them so; an aether/stria build without `selfdiag` reads faces from the volume (correct, slower). Every
  image line sets `UNAOS_SELFDIAG=1` explicitly, so shipped images keep them. `lumen.rs:479`'s comment is corrected;
  text.rs's comment ("a build without SYS_PATH_READ carries none of it") becomes stale and is written as an owed line
  in QUEUE for the next arc allowed to touch text.rs.
- **13. fold reconcile**: the one body takes x86's stricter request rules (READ: `n == hdr + plen`, flags only
  `PATH_R_LIST`; UNLINK: `flags == PATH_W_UNLINK` exactly, empty data, off 0) and x86's `[pathwrite] … -> ok=|errno=`
  wire line, on both arches.
- **(c) Midden/Una browsing an unlisted root directory on the boot FAT** (e.g. the Pi firmware's `overlays/`): refused
  by design (fail closed: an unnamed tree on the boot FAT is the kernel's); the listing of `/` still names it.

## Round 2: MEASURE: PASS (measurer ad70ab7e7383ef133). Residuals folded into the owed text:
1. Owed 2(a) widened: aarch64 SYS_OPEN reads EVERY boot-FAT tree the class rule refuses (homes and unlisted root
   directories, on a FAT root and `/boot/<other>/…` beside a native root); `kernel_only` still guards the secrets.
2. A stale slot-keyed owner row (a file removed by a kernel unlink / `put_file`, so no `owned_clear`) whose slot a
   kernel-written file in another home reuses admits the stale owner — the exposure SYS_OPEN already has; said.
3. Cost: one live descriptor row anywhere on the volume brings the per-read mount and walk back for every boot-FAT
   read by a non-kernel principal (aarch64).
4. `kernel_only` on the full path runs in `el0_locate` BEFORE the walk and `create_in_dir`, so O_CREAT `/HCRON/X` makes
   nothing.
5. bootdisk.rs:1398 (home-soil) — checked below in the implementation: it binds only non-root disks.

## REVISION 2 (after the aether lane, measured): `aether` / `stria` KEEP `selfdiag`
Dropping the implication lost LUMENFAST's resident faces on aether-only builds: the x86 `UNAOS_WC=1 UNAOS_AETHER=1`
lane read faces=3 / font8x8 / font8x8 on its three launches (justify-paint FAIL) against faces=4 / font8x8 / faces=2 on
the base (`aether-diff.txt`). `video/text.rs` keys the resident faces on `selfdiag` and is not this arc's to edit, so
"what they actually need" can only be spelled `selfdiag` today. After H1 `selfdiag` lends no authority (it adds the boot
log tap, `tests selfdiag` and the resident faces), so the implication is harmless; it stays, said in Cargo.toml and
SECURITY.md, with a QUEUE line: put LUMENFAST on its own feature, then `aether = []`, `stria = []`.
