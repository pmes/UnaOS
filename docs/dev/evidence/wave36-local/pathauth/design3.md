# PATHAUTH3 design (LEDGER SR10257, round 3)

Branch `exec-pathauth` at 549030772. Builds on `design2.md` (PATHAUTH2, MEASURE: PASS) and SECURITY.md's PATHAUTH and
PATHAUTH2 sections, and uses their words: the `machine` owner, `create_row`, `home_verdict`, the path door
authorizing first, `hide_absent`, `boot_fat_read`, `desc_core`, `stamp_trees_once`. Line numbers are at 549030772.

THE RULE (owner's words, binding): a ring-3 program acts as its own principal on every door; the kernel never performs
a file operation on a path, name or attribute value a program supplied or could have written with more authority than
that program has; the kernel's own files carry the kernel's owner; on doubt, refuse. R142: identity ENFORCEMENT at
the syscall boundary is the kernel's; every pure decision below is a new function in `unaos/libs/sys/pathauth_core`
(no_std, forbid(unsafe), host-tested), and the kernel calls it. No policy table and no app behaviour enters the kernel.

Out of this design (fixed in round 3 code, in parallel; no row here beyond that): aarch64 `SYS_OPEN` `desc_open_ok`
ENOENT/EISDIR difference (item 4); x86 `irqstorage` dynamic `SYS_OPEN` (syscall.rs ~13074 / ~13268, item 8); x86
`spawn_path_checked` open_read / launch_gate / read check-use gap (syscall.rs:30763-30777, item 10); `SYS_SPAWN_PATH`
ENOENT vs EACCES (item 11a).

## 1+2. The Linux ABI (x86): a captured principal, and descriptors bound to objects

### Measured (reading)

`LinuxProc` (linuxabi/mod.rs:417-430) holds `asp, brk, fds, cwd, umask, exe` — no principal. Every file op asks
`sys::who()` (sys.rs:94), which reads the LIVE session (`fs::pathauth::session_principal`, pathauth.rs:248) at the
moment of the op: a program started as `anon` becomes the next person to log in, and one started by alice keeps acting
after she logs out — as whoever is at the console next. Fourteen call sites (sys.rs:151,154,165,203,375,698,711,717,
728,750; exec.rs:57; vm.rs:520; sys3.rs:220).

A descriptor is a PATH: `Kind::File { path, pos, read, write }` (fd.rs:27). It is authorized once at `do_open`
(sys.rs:201-252: `stat_full` → `open_read` as `who()`, `authorize_write` for a write) and then every read goes back to
the VFS by that path with NO principal: `file_read` (sys.rs:192 → `mt.read`), `fsize` (sys.rs:187 → `mt.stat`), fstat
(sys.rs:288, sys3.rs:159). A file mapping is a path too (`Vma.file: Option<Arc<String>>`, vm.rs:76): the page-in
(vm.rs:423-430) does `mt.stat(path)` and `mt.read(&path, off, PAGE)` with no ACL; MAP_SHARED writeback (vm.rs:520-540)
writes by path as the live `who()`. The exec image is opened as `who()` (exec.rs:57) and then read by path (exec.rs:62,
:73, and the eager page reads at :175). The loader opens with no principal at all: `KSpace::open` (ldso.rs:87) is a bare
`mt.stat`, `read_file` (ldso.rs:98) a bare `mt.read`, `wants` (ldso.rs:174) a bare head read, and the trampoline gate
`SYS_DLOPEN` (ldso.rs:237) hands a program-supplied path to `l.dlopen(&mut sp, …)`, which ends in those two.

Concrete hole (no race window needed): program A opens its own `/var/tmp/x`, unlinks it, waits; program B (another
person, or the kernel) creates a private `/var/tmp/x`; A's `read(fd)` and A's page-in of an earlier mapping read B's
bytes (`file_read` re-resolves the path and asks no ACL). And `dlopen("/home/<other>/lib.so")` maps a file the caller
may not read.

What the VFS gives: `Stat { kind, size, id: Option<u64>, mtime }` (vfs.rs:104-115). Native UnaFS fills `id` with the
inode id (vfs.rs:1852-1859); ids come from `imap.len()` (unafs fs.rs:1912, :2619) and are never reissued on a volume;
unlink frees the inode (fs.rs:2864-2905), after which `read_inode(id)` fails. The crate reads and writes by id
(`read_data`, `write_data`); `MountTable` does not: `open_read` returns a `Stat` and every data verb takes a path
(vfs.rs:603-640). FAT has no id (`id: None`, vfs.rs:107-110); its identity is the directory slot `(dir_lba, dir_off)`
the aarch64 descriptor surface already keys `OWNED_FILES` by, plus the first cluster; `FatFs::read_at(first_cluster,
size, …)` (fat.rs:2834) and `write_at` (fat.rs:3091) read and write by cluster, but there is no "entry at slot" read.
The x86 `wc` native read leaves MOUNT through `splitread::read(&path, …)` (vfs.rs:1865), path again.

### Decisions

1. **The principal is captured into `LinuxProc` at exec and never re-read.** New field `principal: String`, set where
   the root process is made (mod.rs:849) from `session_principal()` at launch, else `anon`; `fork` copies it
   (proc.rs:224); `execve` keeps it. `who()` is deleted; every site above takes `p.principal` (the process lock is
   held on every syscall path, sys.rs `handle`). A descriptor carries the principal it was opened as (below), so
   `write_desc` (sys.rs:374), which has no `LinuxProc`, needs no live lookup.
2. **Every descriptor and every file mapping is bound to the OBJECT authorized at open.** New
   `crate::fs::vfs::ObjRef { mount: <volume identity>, obj: Obj }`, `Obj::Native(id) | Obj::Fat { dir_lba, dir_off,
   first_cluster } | Obj::Frozen(path)`. New `MountTable::open_obj(path, principal, want) -> (Stat, ObjRef)` —
   resolve, authorize (read, and write when `want` asks), bind, in ONE backend call, under one hold on native — and
   `read_obj(&ObjRef, off, len)`, `write_obj(&ObjRef, off, data, principal)`, `stat_obj(&ObjRef)`, `truncate_obj`.
   `Kind::File { obj, principal, pos, read, write }`; `Vma.file: Option<(ObjRef, String /* principal */)>`. The path
   is kept only for `readlink("/proc/self/exe")` and the serial line, never for I/O.
3. **The decision of how to bind** is pure: `pathauth_core::bind_kind(has_id, has_slot, volume_immutable) ->
   Bind::Object | Bind::Frozen | Bind::Refuse`. A backend with an object id binds by id; FAT binds by slot; a backend
   with neither (exFAT, the PTP camera) binds by path ONLY when its `write_veto()` is `Some` (no principal can change
   its namespace, so the path cannot be swapped); otherwise `-EACCES` at open (doubt).
4. **The loader opens as the process principal.** `KSpace` gains `who: &str` (from `p.principal` in `gate`,
   ldso.rs:233, and in `load`); `open` → `open_obj(path, who, Read)` (a directory still `None`); `type File = ObjRef`;
   `read_file` → `read_obj`; `wants(&ObjRef)` reads the head of the object exec already bound (exec.rs's `Image` keeps
   the `ObjRef`). `SYS_DLOPEN` (ldso.rs:237) thus never maps a file the program could not `open(2)`.
5. **An open file after unlink and rename.** It stays the same object. Rename (any directory on native; in place on
   FAT): the descriptor keeps reading and writing that object. Unlink on native: UnaFS frees the inode at unlink
   (there is no open count), so `read_obj` finds no live inode and answers `-EIO` (a mapping's page-in: SIGBUS,
   `Refuse::Bus`); the path is never re-resolved, so a new object at the old name is never reached. On FAT a
   cross-directory move or an unlink empties the slot: `fat_obj_live` (pure, below) sees a different or absent entry
   and the descriptor answers `-EIO`. Ids are never reissued on a volume, so a freed id cannot alias a later object.
6. **Log out ends the closing person's Linux processes; the captured principal never changes.** `users::logout`
   (users.rs:995) already ends a session's programs before the epoch bump (`session_end_processes`, x86
   syscall.rs:28655, SECLOGIN M3: "a program cannot outlive the session that started it"). New
   `linuxabi::end_for(closing_principal, root)` trips the `KillSwitch` of every Linux process whose captured principal
   is the closing user's; a process captured as `anon` is ended only by the ROOT session's Log Out (the same rule the
   slot table follows). Pure: `pathauth_core::logout_ends(captured, closing, root) -> bool`. Why kill and not keep: a
   process kept past its person's session holds that person's authority with no one present to stop it, and the
   desktop's own programs do not outlive the session; why never re-read: re-reading gives a program the authority of
   whoever logs in next.
7. **x86 and aarch64 path door and spawn reads use the same primitive.** Round 3 code (item 10) already moved
   `fs::pathauth::read_as`, both arches' `spawn_path_checked` and fileview `open_as` onto `MountTable::read_as`: on a
   native volume authorize, stat and read are one inode id under one hold; on FAT and every other backend the trait
   default still composes `open_read` then `read` by path. With this design they move to `open_obj` / `read_obj`, which
   closes the FAT residual by slot.

### What the VFS lacks, and the minimal kernel change

`VfsBackend` gets `open_obj`, `read_obj`, `write_obj`, `stat_obj`, `truncate_obj` with a default of `Unsupported`
(so a backend opts in, the VFSROUTE rule). NativeBackend: `resolve_path` → `read_authz` / `native_write_authz` →
`Obj::Native(id)` in one `with_unafs_read` hold; the data verbs call the crate's `read_data(id)` / `write_data(id)` and
`read_inode(id)` for size; the `wc` split read gains `splitread::read_id`. FatBackend: `FatFs::entry_at(dir_lba,
dir_off) -> Option<DirEntry>` (one sector read; new, the only FAT change) and `read_at` / `write_at` by the entry's
cluster. Every other backend keeps the default and binds `Frozen` only when its volume is immutable (decision 3).

### Cost

One extra field per descriptor (an enum, 24 bytes) and a principal `String` per process. Reads by id skip the path
walk, so a native `read(fd)` is cheaper than today's resolve-per-call. FAT pays one directory-sector read per
`read_obj` to check the slot (cached by the block cache). No new lock: the native verbs run in the existing MOUNT hold.

### Host tests, mutations

`bind_kind` (four rows; mutation: return `Frozen` for a writable id-less volume → red); `fat_obj_live(recorded,
now)` (same slot, same cluster → live; cluster differs, slot empty, name differs while the cluster is 0 → gone;
mutation: drop the cluster compare → red); `logout_ends` (closing user ends; another user's stays; `anon` only on root;
mutation: end `anon` on a user's logout → red).

### Witness probes (x86, `tests pathauth`, the native lane with `UNAOS_LINUXABI=1`)

`lnx-fd-swap` and `lnx-map-swap` (the kernel drives the linuxabi helpers: as `anon` open `/var/tmp/pawit-x`, unlink,
make `/var/tmp/pawit-x` private as `user:pawitu#<uid>` holding a marker, read the fd / page the mapping → `-EIO` /
SIGBUS and no marker byte → refused); `lnx-dlopen-home` (`KSpace::open` as `anon` on an ELF in pawitu's home →
refused); `lnx-ldso-store` (`KSpace::open` on `/system/USERS.DAT` as `anon` → refused); `lnx-rename-keep` (open own
file, rename it, read → served, same bytes); `lnx-captured` (a process captured `anon`; the fixture sets a session;
its next create in that home → refused); `lnx-logout` (`end_for` on the closing user ends the fixture's process →
ended). If the lane build does not carry `linuxabi`, the probes compile and print `skip reason=no-linuxabi`.

Not covered: Linux `open(2)` keeps POSIX semantics of authorizing at open only (a grant revoked after open still
admits that descriptor's reads, as on Linux; writes re-ask the volume with the captured principal and may fail); an
unlinked file is not kept alive for its open descriptors (a Linux program that unlinks a temp file and keeps using it
gets `-EIO`; stated, it is the price of no open count in UnaFS); `/proc/self/exe` still answers the launch path.

## 6. Row-less objects on the native root: the nearest ancestor's row, and `/var/tmp`

### Measured

`unafs::read_authz` (unafs.rs:1402-1436) reads the object's OWN `owner` row; none → `Permit` (public).
`vfs::native_write_authz` (vfs.rs:1705-1747) asks `rootacl::write_verdict` (which walks the parent chain, but only to
ask "is it `system`?", rootacl.rs:29-53, WALK_MAX 64, an overflow answering "not system"), then the object's own row;
none → writable by anyone. `query` gates each hit by `native_read_gate(fs, id, …)` (vfs.rs:2233), the same per-object
rule; `list_as` (vfs.rs:3767) asks `open_read` on the directory. So a row-less object inside a private home — made by
the kernel before HOMEPRIV, by a direct `with_unafs` writer, or deeper than `home_kernel_rows`' depth-3 walk
(users.rs:3834) — is readable and writable by every program. PATHAUTH2 stated this open.

### Decisions

1. **One walk for every evaluator: the nearest row up the parent chain.** New kernel helper
   `unafs::effective_row(fs, ino, path_hint) -> Eff` returning the owner (and that same inode's `grants:*` rows) of
   the object itself or of its nearest ancestor that carries an `owner` row. The ROW is the unit: owner and grants
   come from one inode, never mixed. The pure part is `pathauth_core::nearest_row(rows: impl Iterator<Item =
   Option<&str>>, max) -> Eff::Row(&str) | Eff::None | Eff::Doubt`. `read_authz`, `native_write_authz`,
   `native_read_gate` (query hits) and `list_as` (through `open_read`) all use it; `rootacl::system_owned` becomes
   `effective_row == system` (one walk, not two).
2. **Read, write, query and listing all inherit.** A row-less object in `/home/alice` is alice's for every verb.
   A row-less object whose chain ends in `machine` (`/`, `/var`, `/var/log`) is public to read, the kernel's to write.
   `Eff::None` (no row anywhere up to the root) keeps today's public meaning; on a stamped volume it cannot occur,
   because `/` is `machine` and `stamp_trees_once` runs before any ring-3 mutating door.
3. **Doubt refuses.** A walk that exceeds `WALK_MAX` (64), meets a cycle, or fails to read an inode answers `Doubt`:
   deny for every non-kernel principal, read and write. (This changes rootacl's overflow from "not system", which then
   fell through to the public rule, to deny.)
4. **Pre-v6 volume (no parent chain: `ino.parent == 0` for a non-root inode, inode.rs:142-151).** The walk goes by
   PATH instead: every caller has the path (`authorize_read` / `authorize_write` / `open_obj` take `rel`; query hits
   carry `(id, path)`; `snapshot_read` has its path), so `effective_row` resolves each ancestor prefix, nearest first.
   A caller with only an id on a pre-v6 volume (none today; `read_obj` was authorized at open) gets `Doubt`.
5. **Cost and cache.** Per call: one `read_inode` per level up to the nearest row. On a stamped root the chain ends at
   the home (depth of the file inside the home), at `/system`, `/apps`, `/lib` (ROOTACL stamps), or at `/` — typically
   1-6 reads, at most 64. Pre-v6: one `resolve_path` per prefix, O(depth^2) directory reads, same bound. Cache: a
   64-entry direct-mapped table `id -> (holder id, root generation)` beside the mount, read and written only inside
   the MOUNT hold. An entry is used only when its generation equals `fs.root_generation()` and no staged transaction
   is open in the hold. Every committed change (rename, `set_attr`, `remove_attr`, unlink, a direct writer's commit)
   flips the root generation, so the cache needs no per-verb invalidation and cannot be bypassed by a direct writer;
   a read-only run (a listing, a query, a launch) hits it.
6. **`/var/tmp` carries an explicit row: `scratch`** (`pathauth_core::SCRATCH_OWNER`; no principal is spelled
   `scratch`: principals are `user:<n>#<uid>`, `anon`, `kernel`, aarch64 `prog:` / `sha256:`). Its rule, one pure
   function `pathauth_core::owner_write(row, principal, want)` with `want ∈ {Modify, Enter, Leave(entry_owner)}`:
   read and list: everyone; Enter (create an entry): any principal; Leave (unlink or rename an entry out): the kernel,
   or the principal equal to the ENTRY's own `owner` row — not a grantee, not anyone else; Modify of the scratch
   directory itself (write, rename, remove, attribute set): the kernel only. `native_write_authz` gains the `want`
   argument at its three call shapes (object, parent-on-create = Enter, leaving parent on unlink / rmdir / rename source
   = Leave, vfs.rs:1909, :2004, :2075, and `MountTable::rename`'s receiving side = Enter).
7. **Where the creator is recorded: the entry's own `owner` row.** `NativeBackend::create` already writes
   `owner=<principal>` for a non-kernel creator (vfs.rs:1925-1928); `owner` is a reserved key (`attr_key_reserved`),
   so no program can forge or move it. `create_row` (pathauth_core) changes for the scratch tree: a kernel create
   directly under a `scratch` directory takes `machine` (public read, the kernel's to remove), except the named
   scratch directories `SCRATCH_TREES = ["/var/tmp", "/var/tmp/linux"]`, which take `scratch`. `stamp_trees_once`
   (pathauth.rs:200) creates both every boot and stamps `scratch`; any other row on either (a program's squat made
   before this) is HELD, as `home_verdict` holds a home: renamed at kernel authority to `/var/tmp/.held-<leaf>-<k>`
   under its own rows, then recreated. So `/var/tmp/linux` cannot be renamed away (Modify: kernel only) and its
   entries are removed only by their creators. `linuxabi::scratch_prefix` (sys.rs:80-88) stops creating the tree
   itself and relies on the stamp.
8. **The direct `with_unafs` writers** (grep `with_unafs(` / `with_unafs_write(` outside unafs.rs and vfs.rs, at
   549030772), each judged:

| writer | site | what it writes | verdict |
|---|---|---|---|
| unafsgrow `persist` | fs/unafsgrow.rs:35-50, :79 | `/var/tmp/unafsgrow.img`, unlinking an old one | kernel-only fixture data; MUST NOT unlink a program's file at that name: it unlinks only an entry with no own row (the kernel's), else keeps the image in RAM (`why=squatted`); the new file is row-less → inherits `scratch` → kernel's to remove |
| geodew restore | fs/geodew.rs:216-275 | a home archive from a removable volume into `<home>/Restored <stem>`, every attribute verbatim (:265) | MUST filter: the archive is program-writable data, so reserved keys (`owner`, `grants:*`, and `una:trash-origin`) are dropped (`pathauth_core::restore_attr_ok(key)`); restored objects carry no row of their own and inherit the home owner's (decision 1) |
| geodew backup | fs/geodew.rs:193 | reads the session's home | kernel-computed target; fine |
| nameindex | fs/nameindex.rs:73, :122 | the crate's name index | kernel-only data, no objects |
| sysleaf | fs/sysleaf.rs:43 | the kernel's stores, stamped `owner=kernel` | kernel-only; unchanged |
| users key slot | fs/users.rs:3982, :4040 | the superblock key slot | no objects |
| hidstall | hidstall.rs:1077 | an empty hold | nothing written |
| shell verbs | shell.rs:3566, :7729, :7743 | `setfattr` fixture, `snap create/drop` | the console (kernel UI), kernel authority; unchanged |
| aarch64 K1/K5B persisters | aarch64 syscall.rs:9566, :17939, :17956, :17995, :19002 | `/acl-<lba>-<off>` records via `native_acl_write_on` (unafs.rs:1087) | kernel records; writes already walled for every non-kernel principal (`kernel_record`, PATHAUTH2 rev1 item 2); a named owner's record reads only for that owner, an anonymous one inherits `/`'s `machine` (public read of "row-less"); no change |
| unafs fixtures | unafs.rs k3..k8c, f2, unafsx86, splitwrite, poison, kat, death, bind | test objects at kernel authority, boot lanes | kernel-only; under inheritance their objects take their parent's row, nothing to call |
| Quarry restore | unafs.rs:3909 ← quarry/ops.rs:1201 | a file version's bytes | the console (kernel UI), no rows touched; unchanged |

### Host tests, mutations

`nearest_row` (own row wins; first ancestor row wins; none → `None`; over `max` → `Doubt`; mutation: overflow →
`None` → red); `owner_write` (scratch: Enter for anyone; Leave only for the entry owner or kernel; a grantee's Leave
refused; Modify kernel only; `machine` kernel only; mutation: admit Leave by grant → red; admit Modify of scratch →
red); `create_row` (kernel under scratch → `machine`; `SCRATCH_TREES` → `scratch`); `restore_attr_ok` (mutation:
admit `owner` → red).

### Witness probes (x86, native lane)

`rowless-home-read`, `rowless-home-write` (the kernel makes `/home/pawitu/.deep/a/b/c/d/f` through a direct
`with_unafs` create, no row; the stranger and `anon` read and write it → refused; pawitu → served); `rowless-query`
(SYS_QUERY by the stranger for a tag on that file → no hit); `rowless-list` (list `/home/pawitu/.deep` as the
stranger → refused); `scratch-create` (`anon` TRUNC `/var/tmp/pawit-s` → served); `scratch-rm-other` (the stranger
UNLINK / RENAME of it → refused); `scratch-rm-own` (served); `scratch-rename-linux` (`anon` RENAME `/var/tmp/linux` →
`/var/tmp/pawit-l` → refused); `scratch-squat` (a pre-made `/var/tmp/linux` owned by the stranger is held at the next
stamp, line `[pathauth] scratch held=/var/tmp/.held-linux-0 row=…`); `geode-rows` (restore of a fixture archive
whose entry carries `owner=machine` and `grants:anon=r` → keys dropped, `anon` read → refused).

Cost: the walk above; the cache table 64 x 24 bytes; one `want` argument. Not covered: a listing of a readable
directory still shows the names of private entries in it (as on POSIX); the cache is per mount and cold after every
commit (a write-heavy load pays the full walk each call, bounded at 64 reads).

## 11b. FAT homes: bound to the uid, and foreign homes to the session's user

### Measured

`pathauth_core::boot_fat_read` (lib.rs:182-219) admits `/HOME/<n>/…` to any `user:<n>#<uid>` whose NAME matches
(`user_name_of`, lib.rs:170), whatever the uid; `delete_user` (users.rs:1582) frees the row and never touches the FAT
home; `ensure_home` (users.rs:904-934) adopts an existing `HOME/<NAME>` as "exists". So a user recreated under a
deleted user's name reads the old files. A foreign FAT volume is mounted `FatBackend::new_source(.., KERNEL_PRINCIPAL,
true, ..)` (removable.rs:127; shell.rs:3916-3926; volumes.rs:77 for the boot alias) and `authorize_read`
(vfs.rs:1451-1471) admits everyone when `world_readable`, past only the kernel-only set — so another UnaOS card's
`/volumes/<label>/HOME/*` reads for every program. On the QEMU FAT-root lane the users store is pinned to the SD card
(`[users] store pinned via=sdhc`), mounted foreign at `/volumes/UNAOS SDHC4`: its `HOME` holds THIS machine's live homes.

### Decisions

1. **A deleted user's FAT home is held aside at `delete_user`, under the kernel-only tree.** `delete_user` renames
   `HOME/<NAME>` on the store volume to `HCRON/HOMES/<uid>` (decimal uid, 8.3-safe; `HCRON` is already kernel-only
   on every FAT mount, `pathauth_core::kernel_only`, so no program and no later user reads it, and nothing new is
   added to any posture). If the home exists and the move fails (write veto, I/O), `delete_user` refuses
   (`UsersError::Volume`, said `[users] delete refused name= reason=home-not-held`): on doubt, the account stays.
2. **The uid is bound by a kernel record, so a home made before this change is judged too.** `ensure_home` on FAT
   writes `HCRON/HOMEUID/<NAME>` holding the uid when it creates a home. Pure: `pathauth_core::fat_home_verdict(
   record_uid: Option<u32>, live_uid: u32, migrated: bool) -> Keep | Adopt | Hold`: record equals → Keep; record
   differs → Hold (move to `HCRON/HOMES/<record uid>`) and a fresh home; no record → Adopt only during the one-time
   migration (`migrated == false`: at the first boot of this change, every home whose NAME is a LIVE row in the users
   store gets its record; a home with no live row is held), after it → Hold. The migration's own flag is a kernel
   file `HCRON/HOMEUID/.DONE`. `boot_fat_read` keeps its name match: the hold makes the name-to-uid binding true.
3. **A foreign (non-boot) FAT volume's homes read only for the ACTIVE SESSION'S USER.** Pure:
   `pathauth_core::foreign_fat_read(vol_path, principal, session: Option<&str>) -> Verdict`: kernel-only set → Deny;
   under `/HOME` (any case) → Permit iff `Some(principal) == session` (the exact `user:<n>#<uid>`), else Deny
   `reason=foreign-home`; elsewhere the mount's own posture answers. Names are NOT compared: a name on another card
   names another machine's user. FatBackend's non-boot arm (vfs.rs:1455-1471) calls it with
   `fs::pathauth::session_principal()`. This is the same predicate as the rule another job is designing for removable
   FAT ("removable FAT admits the ACTIVE SESSION'S USER only"): one `pathauth_core::session_only(principal, session)`,
   which both call; whichever lands first adds it.
4. **The store volume is not foreign.** The FAT volume holding the users store (found by `store_mount`'s volume
   fingerprint, by content, never by slot or name — LAWS §3) is mounted with the boot posture (`boot_volume()`), so
   its homes follow `boot_fat_read` (own home by name + the hold), not `foreign_fat_read` (which would let the
   session's user read every other live home on it).

### What breaks

A deleted user's FAT files leave `/HOME` and are reachable only by the kernel (no tool restores them; stated, as the
native held homes). A FAT root whose store volume is write-vetoed cannot delete a user that has a home. A fixture that
deletes and recreates a name expecting the old home gets a fresh one (`tests users`' HOMEPRIV legs on a FAT root:
judged at implementation, adjusted to assert the fresh home). A program running as the session's user can read the
homes on any other UnaOS card inserted; a background program of no session, or `anon`, cannot. The first boot after
this change pays one walk of `HOME` (at most `MAX_USERS` live names) and writes one record per live home.

### Host tests, mutations

`fat_home_verdict` (six rows; mutation: Adopt a mismatched record → red); `foreign_fat_read` (session user served,
another user refused, `anon` and no-session refused, kernel-only refused; mutation: compare names instead of the
principal → red); `session_only`.

### Witness probes (x86, FAT-root lane with `UNAOS_LOGIN=1`)

`fat-home-recreated` (create `pawitu`, write `HOME/PAWITU/F.TXT` as it, `delete_user`, recreate `pawitu`, read as the
new principal → refused; the line names `held=HCRON/HOMES/<uid>`); `foreign-home` (a second FAT image carrying
`HOME/OTHER/F.TXT` at `/volumes/<label>`: `anon` → refused, the session's user → served); `store-home-other` (on the
store volume, `user:pawitx#…` reads `HOME/PAWITU/…` → refused).

Not covered: a foreign card's NON-home files keep the mount posture until the removable job lands; the boot FAT's own
row-less root files and public trees are unchanged; a FAT root with no `HCRON` directory creates it on the first hold.

## THE DOOR TABLE — every ring-3 door that names a file (rebuilt from the dispatch at 549030772)

"Covered" = the door authorizes AS THE CALLER before any answer (bytes, size, existence, a listing line).

| arch | door | entry (file:line) | covered | fix if not |
|---|---|---|---|---|
| x86 | SYS_OPEN staged + created names | syscall.rs:13335 → `sys_open_staged` / `sys_open_dynamic` :12995 (`owned_access_ok` :13010-13026) | yes | (irqstorage arm: round 3, item 8) |
| x86 | SYS_READ / SEEK / CLOSE | :13519 (handle) | yes (rights at open) | — |
| x86 | SYS_UNLINK | :10086 (handle, owner-only) | yes | — |
| x86 | SYS_RENAME | :26989 → `rename_created` (`owned_unlink_permitted`) | yes | — |
| x86 | SYS_FGRANT | :10215 (handle; created names only) | yes | — |
| x86 | SYS_PATH_READ / WRITE | :30049 → `fs::pathauth::fulfil` | yes | round 3: native reads are one object (`MountTable::read_as`); FAT residual (path compose) → `open_obj` / `read_obj` (§1+2 decision 7) |
| x86 | SYS_ATTR_SET..SYS_STAT, BUS_VERB_ATTR_* | :29878 → `attrsys::syscall_fulfil` / `bus_fulfil` | yes (`hide_absent`) | query hits: inheritance (§6) |
| x86 | SYS_SPAWN_PATH | :30702 → `spawn_path_checked` :30761 | yes after round 3 (items 10, 11a: one `read_as`, `hide_absent`) | FAT residual as the path door |
| x86 | SYS_SPAWN | :15164 (pre-staged HELLO.BIN, no caller name) | yes (no name) | — |
| x86 | bus CAT / CP / WRITE / RM / MV | `busx_cat` :24791, `busx_cp` :24862, `busx_write` :27825, `busx_rm` :27878, `busx_mv` :27902 | yes (the syscalls' own functions) | — |
| x86 | bus LS | `busx_ls` :24744 | **no**: lists every live created name with its size, another program's private file included | skip an entry whose row refuses the caller: `pathauth_core::list_entry_visible(row)` with `owned_access_ok(id, row, gen, CAP_READ)` as the `Row` |
| x86 | Linux `read(fd)` / fstat / `fsize` | linuxabi sys.rs:187, :192, :288; sys3.rs:159 | **no**: by path, no ACL | `read_obj` / `stat_obj` on the bound object (§1+2 decision 2) |
| x86 | Linux page-in, MAP_SHARED writeback | vm.rs:423-430, :520-540 | **no** | VMA bound to `ObjRef` + captured principal (§1+2 decision 2) |
| x86 | Linux exec image | exec.rs:57, :62, :73, :175 | **no** (check-use, live principal) | `open_obj` as the captured principal, reads by object (§1+2 decisions 1, 2) |
| x86 | Linux loader, SYS_DLOPEN | ldso.rs:87, :98, :174, :237 | **no**: no principal | `KSpace` opens as `p.principal` (§1+2 decision 4) |
| x86 | Linux open/stat/access/mkdir/unlink/rename/readdir | sys.rs:148, :159, :201, :690-760; sys3.rs:216 | yes, but as the LIVE session | captured principal (§1+2 decision 1) |
| aarch64 | SYS_OPEN | syscall.rs:9012 → `open_locate` + `desc_core` | yes | round 3: item 4 |
| aarch64 | SYS_READ / SYS_UNLINK / SYS_FGRANT | :9176, :9278, :9430 (handle) | yes | — |
| aarch64 | SYS_RENAME | :25272 → `bus_mv` :22995 | yes (`desc_core`) | — |
| aarch64 | SYS_PATH_READ / WRITE | :26116 → `fs::pathauth::fulfil` | yes | same FAT residual as x86 |
| aarch64 | SYS_ATTR_SET..SYS_STAT, BUS_VERB_ATTR_* | :25822 → `attrsys` | yes | — |
| aarch64 | SYS_SPAWN_PATH | :26499 → `spawn_path_checked` :26560 | yes after round 3 (one `read_as`; `hide_absent`, 11a) — was **no**: `open_read` then `mt.read` by path (:26563-26575) | FAT residual → `open_obj` / `read_obj` (§1+2 decision 7) |
| aarch64 | SYS_SPAWN | :8746 (`HELLO.BIN`, no caller name) | yes (no name) | — |
| aarch64 | bus CAT / CP / WRITE / RM / MV | `bus_cat` :22647, `bus_cp` :22694, `bus_write` :22792, `bus_rm` :22924, `bus_mv` :22995 | yes (`desc_core`) | — |
| aarch64 | bus LS | `bus_ls` :22601 | **no**: lists every FAT root entry with its size — `USERS.DAT`, `USERS.NEW`, `UNAFS.ATR`, `HCRON/` and a program's private `K2PRIV.BIN` | skip an entry for which `pathauth_core::boot_fat_list_entry(name, is_dir, row)` is false (`kernel_only("/"+name)`, or the `desc_row` refuses / is unknown) |

Counts at the round-3 code: x86 11 rows covered (two with the FAT path-compose residual), 5 not (bus LS, and the four
Linux-ABI families); aarch64 8 covered, 1 not (bus LS). The reviewer's table (x86 about 8 / 4, aarch64 about 5 / 3)
counted families differently; every uncovered door it named is a row here with its fix. Doors that pass a path STRING to a program and perform no file
operation (`BUS_VERB_OPEN_ARG`, `BUS_VERB_DROP_GET`, `SYS_CLIP_GET`'s file ref) are not doors in this sense: the
receiving program opens the path through one of the rows above as itself.

## Host tests and mutations

All in `cargo test -p pathauth_core` (CARGO_TARGET_DIR outside the shared tree's target), each with one mutation that
must go red, logged beside round 2's (`core-mutations3.log`):
- `bind_kind` — mutation: `Frozen` for a writable id-less volume.
- `fat_obj_live` — mutation: drop the first-cluster compare.
- `logout_ends` — mutation: end an `anon` process on a user's logout.
- `nearest_row` — mutation: overflow answers `None` instead of `Doubt`.
- `owner_write` (scratch, machine, owner, grants) — mutations: Leave by a grantee admitted; Modify of scratch admitted.
- `create_row` (scratch arm) — mutation: a kernel file under scratch takes `scratch`.
- `restore_attr_ok` — mutation: `owner` admitted.
- `fat_home_verdict` — mutation: a mismatched record adopted.
- `foreign_fat_read` / `session_only` — mutation: name compare in place of the principal.
- `list_entry_visible` / `boot_fat_list_entry` — mutation: `kernel_only` dropped (USERS.DAT listed).
- The round-2 extractor test (`FIXTURE_LEAVES` over the EL0 sources) is rerun unchanged.

## Witness probes

`tests pathauth`, each one line `[pathauth] probe=<name> arch= principal= path= rc= -> refused|served`; a probe that
cannot run on the lane prints `-> skip reason=`. Native lane (x86) unless named.
- `[pathauth] probe=lnx-fd-swap principal=anon path=/var/tmp/pawit-x … -> refused`
- `[pathauth] probe=lnx-map-swap principal=anon path=/var/tmp/pawit-x … -> refused`
- `[pathauth] probe=lnx-rename-keep principal=anon … -> served`
- `[pathauth] probe=lnx-dlopen-home principal=anon path=/home/pawitu/… -> refused`
- `[pathauth] probe=lnx-ldso-store principal=anon path=/system/USERS.DAT -> refused`
- `[pathauth] probe=lnx-captured principal=anon path=/home/pawitu/… -> refused`
- `[pathauth] probe=lnx-logout principal=user:pawitu#<uid> … -> refused` (the process is ended; `ended=1`)
- `[pathauth] probe=spawn-read-obj arch=aarch64 … -> refused` (compiled; the pi lane's line)
- `[pathauth] probe=rowless-home-read principal=<stranger> path=/home/pawitu/.deep/a/b/c/d/f -> refused`
- `[pathauth] probe=rowless-home-write principal=anon … -> refused`
- `[pathauth] probe=rowless-query principal=<stranger> … -> refused`
- `[pathauth] probe=rowless-list principal=<stranger> path=/home/pawitu/.deep -> refused`
- `[pathauth] probe=scratch-create principal=anon path=/var/tmp/pawit-s -> served`
- `[pathauth] probe=scratch-rm-other principal=<stranger> path=/var/tmp/pawit-s -> refused`
- `[pathauth] probe=scratch-rm-own principal=anon path=/var/tmp/pawit-s -> served`
- `[pathauth] probe=scratch-rename-linux principal=anon path=/var/tmp/linux -> refused`
- `[pathauth] probe=scratch-squat path=/var/tmp/linux row=<stranger> -> refused` (held)
- `[pathauth] probe=geode-rows principal=anon … -> refused`
- `[pathauth] probe=unafsgrow-squat path=/var/tmp/unafsgrow.img row=anon -> refused` (not unlinked)
- `[pathauth] probe=fat-home-recreated principal=user:pawitu#<new> path=/HOME/PAWITU/F.TXT -> refused` (FAT lane)
- `[pathauth] probe=foreign-home principal=anon path=/volumes/<label>/HOME/OTHER/F.TXT -> refused` (FAT lane)
- `[pathauth] probe=foreign-home-session principal=<session> … -> served` (FAT lane)
- `[pathauth] probe=store-home-other principal=user:pawitx#… path=…/HOME/PAWITU/… -> refused` (FAT lane)
- `[pathauth] probe=busls-private principal=anon … -> refused` (x86: the created name is absent from the listing)
- `[pathauth] probe=busls-store arch=aarch64 path=/USERS.DAT -> refused` (compiled; the pi lane's line)

Each probe runs BEFORE (549030772 + the witness commit only) and AFTER, to the lane's completion marker; a "before"
that already says `refused` marks the probe as not measuring its door and is said so in the evidence, not counted.

## Not decided here

- Whether a Linux program should be allowed to keep an UNLINKED file alive (an open count in UnaFS): a crate change
  outside R142's enforcement scope; the design refuses (`-EIO`) and states it.
- The removable job's whole-volume rule for non-home files on foreign FAT: this design only supplies
  `session_only` and applies it to `/HOME`.
- Recovery of a held FAT home (`HCRON/HOMES/<uid>`) by the administrator: no tool exists, none is designed here.
