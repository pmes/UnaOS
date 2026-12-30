REVIEW: PASS WITH CONDITIONS

Branch exec-heldhome, tip 2b9e9d6f6, base 25f18ff1c. By reading only, by sha. Nothing was built or run by the reviewer;
the lane results in SECURITY.md are the builder's. K = unaos/crates/kernel/src, C = unaos/libs/sys/pathauth_core/src/lib.rs.

## Conditions (worst first)

1. docs/SECURITY.md says a set-aside home "is closed to every ordinary account, whatever owner rows it has or lacks".
   That is true for doors that ask as the person. It is not true for the kernel's own readers: the shell's cat/head/tail,
   listings, Quarry and Quick Look read as `kernel`, which passes the seal. So a standard account can still list and read
   `/home/.held-*` and `HOME/<uid>.<NNN>` there. Known and older than this branch (QUEUE:77 QUARRYPRINCIPAL), but the ticked
   line must name the exception and the row.
2. QUARRYPRINCIPAL says "search is filtered". Only the native name index is (K/fs/search.rs:143-144). On a FAT root the
   launcher takes `snapshot()` (search.rs:45-86, K/video/launcher.rs:996-999) and Quarry walks with `collect`
   (K/video/quarry/toolbar.rs:274-299); neither asks who is looking, so names inside parked homes are shown to anyone.
   Older than this branch. Cure: add to that row, or filter hits with `open_read` as the index road does.
3. New Account can make the account and then fail the last write (K/fs/heldhome.rs:591 then :594/:606; FAT :824 then
   :825-827). The person sees "The disk is full. Nothing was moved." or "The disk is busy. Try again."; the account exists,
   and trying again says "That name is taken." Cure: one sentence for this case, e.g. "The account <name> was created, but
   the files were not moved. Use Give Files."
4. QUEUE:85 HELDTREES does not say who can read those folders. "/" is `machine`, so a file with no row in
   `/.held-<tree>-<k>` is readable by every account. Say so in the row. Sealing them as homes are sealed is the cure.

## Smaller, may be queued

5. `foreign_fat_read` (C:623-641) does not refuse `.`/`..` as `boot_fat_read` does (C:183). `/APPS/../HOME/<parked>/x` or
   `/HOME/./<parked>/x` would miss `set_aside_fat` (C:1019). No ring-3 road to it was found: SYS_PATH_* (`parse_request`
   C:92-95), attributes (K/fs/attrsys.rs:115), spawn (x86 syscall.rs:30706, aarch64 :26493) and rename (vfs.rs:3877)
   refuse dots, and the Linux ABI normalises (linuxabi/sys.rs:150). One line in the core would close it for later doors.
6. A deleted account's native home stays at `/home/<name>` until an administrator acts (heldhome.rs:386-398; `seal_older` :59
   takes `.held-*` only). With its own row it is the old uid's, which is not reissued. A home with no row is readable by all.
7. FAT New Account renames SETTINGS to SETTINGS.OLD (:823) before the account is made (:824). If that fails, a later Put
   Back returns the home without its settings in place.
8. `session_principal` answers None for a moment in login and logout while SESSION_UID is 0 (K/fs/users.rs:873-875, :1009);
   `trash::acting` (K/fs/trash.rs:91-95) then acts as the kernel.

## The 18 conditions of the design measure

1 top grants removed: met (`relabel_move`, K/fs/unafs.rs:6673; a sealed holder has no rights, :6381).
2 administrator required: met (`restore_authority`, K/fs/users.rs:4846), asked by the body itself (heldhome.rs:319).
3 asked again at the last write, rows looked at again: met (:575, :579, :594; FAT :813, :825, :836).
4 seal and rename in one commit: met (:37-48).
5 FAT leaf name: met (`EARLIER.NNN`, :832). 6 settings aside: met on both roots. 7 name and uid kept: met.
8 no native Put Back: met (:550). 9 unchecked Put Back says so: met (C:1302).
10 journal: met. A torn one is dropped, the folder's own name is read before `..`, the receiver's home stays closed
   meanwhile (:868-931).
11 long names, 12 Cancel is the default, 13 Trash loop, 14 last button, 15 `homes` verb row, 16 wording, 17 deluser by seat,
18 name free before the account is made and only the /home volume listed: met.

## The finds

- Hang (fc9ed8f29): cause and cure read right. `session_principal` no longer takes TABLE. No other second take of TABLE was
  found under a store save: `is_store_volume` (users.rs:4450) uses an atomic and STORE_SRC; `role_of` is reached only for a
  principal that is not the kernel. This was a search of call sites, not a full lock graph.
- /volumes hole (de54ec6ec): cure reads right (vfs.rs:4270). The store volume goes to `boot_read`, others to
  `foreign_fat_read`; both know "set-aside". Linux ABI, path, attribute, spawn, bus and x86 descriptor doors reach the same
  verdicts. The roads that do not are the kernel-principal ones in conditions 1 and 2.

## Sealed row

`sealed` reads right in every evaluator looked at. An unknown owner value is not public: `owner_reads_public` (C:277) names
only no row, system, machine and scratch.

## Give to yourself

Said plainly ("Give these files to yourself?", "you can read them", C:1314). Logged on serial with folder, giver and
receiver (heldhome.rs:310). Serial only; no lasting record was seen.

## Not looked at

heldwit.rs leg by leg; the FAT journal on real hardware; a second UnaFS volume holding its own `.held-*` homes; a thumbnail
store (no file of that name in the kernel tree).

## Fit to land

Yes, once 1-4 are done. 1, 2 and 4 are text; 3 is one sentence and its two call sites.
