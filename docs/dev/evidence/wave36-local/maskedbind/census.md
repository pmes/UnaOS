# MASKEDBIND (SR10299): every caller of the UnaFS mount and what it does with a refusal

A refusal is `Err(MountError::Busy)`. Line numbers are those of the commit that adds this file. Pattern: `with_unafs`,
`with_unafs_read`, `with_unafs_write`, `native_acl_*`, `native_persist_*`, `mount_bound_handle`, `bind_now`, `unafs_state`,
`keyheld_unafs`, over `unaos/crates/kernel/src`, comment lines left out.

Sites: 257. CHANGED 12, COMMIT3 30, OK 41, FIXTURE 123, SEAM 51.

- CHANGED: read an error as success, or threw it away. Fixed in this commit.
- COMMIT3: right today, wrong once a masked caller is refused. Fixed with the refusal.
- OK: the error is returned or said, or the fallback is honest.
- FIXTURE: test, bench or boot witness code; a refusal turns its line red or is a cleanup.
- SEAM: the mount, the bind and the row helpers themselves.

| Class | File | Lines | With a refusal |
|---|---|---|---|
| CHANGED | `arch/aarch64/syscall.rs` | 7388 | write past the end: result was dropped; now a line names the slot (the bytes are written, the row keeps its old first cluster) |
| CHANGED | `arch/aarch64/syscall.rs` | 9132 | open with create: result was dropped after the handle was given out; now before the handle, a failure undoes the create and returns -EAGAIN or -EIO |
| CHANGED | `arch/aarch64/syscall.rs` | 9526 | grant: result was dropped; now returned (the grant is in force, not recorded) |
| CHANGED | `arch/aarch64/syscall.rs` | 9574 | revoke, durable first: every error was -EIO; Busy is now -EAGAIN, nothing changed |
| CHANGED | `arch/aarch64/syscall.rs` | 17815, 17821 | boot rebuild of owners: an unread list read as an empty one; now asked again 4 times and a line says it |
| CHANGED | `arch/aarch64/syscall.rs` | 17921 | unlink, bus rm, bus write over a file (one helper): Busy was -EIO; now -EAGAIN, nothing changed |
| CHANGED | `arch/aarch64/syscall.rs` | 22835 | bus copy: result was dropped; now undone and returned |
| CHANGED | `arch/aarch64/syscall.rs` | 22981 | bus write: result was dropped; now undone and returned |
| CHANGED | `arch/aarch64/syscall.rs` | 22991 | bus write, grants: result was dropped; now a line (missing grants only take access away) |
| CHANGED | `arch/aarch64/syscall.rs` | 23113, 23120 | bus rename: an error read as success; now the rename is taken back and the error returned |
| COMMIT3 | `fs/vfs.rs` | 1760, 1789, 1800, 1815, 1832, 1845, 1853, 1897, 1913, 1945, 1969, 2016, 2038, 2053, 2073, 2110, 2135, 2149, 2171 | the native backend: every error is returned; Busy becomes -EAGAIN in commit 3 |
| COMMIT3 | `fs/bootdisk.rs` | 1040, 1289, 1298, 1299, 1434, 3126, 3129, 3137 | conditions 2 and 3: a refused bind must be `busy`, never the FAT volume, and never held |
| COMMIT3 | `fs/unafs.rs` | 5119, 5122, 5123 | condition 5: a masked caller must not unbind |
| OK | `prefs.rs` | 1322 | the table without `/` no longer decides the store for the boot (the caller at :1300, CHANGED below the table) |
| OK | `prefs.rs` | 2036 | not bound: the lay waits for a later pass |
| OK | `fs/rootdisk.rs` | 343 | a size for display |
| OK | `shell.rs` | 7697, 7729, 7743, 7762 | the verb prints the error |
| OK | `drivers/block.rs` | 2598 | nothing bound: no veto word; the write itself then meets the refusal |
| OK | `fs/search.rs` | 138, 157 | falls back to the walk |
| OK | `install/unafsmirror.rs` | 60, 63, 64 | no source: the mirror is refused |
| OK | `fs/jobs.rs` | 206 | the pager falls back to the path read |
| OK | `fs/unafsgrow.rs` | 79 | the refusal is said |
| OK | `video/filesearch.rs` | 507 | falls back to the walk |
| OK | `arch/aarch64/syscall.rs` | 17772, 17783 | sidecar migration: a refusal keeps the sidecar row, migrated at the next boot |
| OK | `video/quarry/ops.rs` | 1243 | only greys an item |
| OK | `drivers/nvme.rs` | 747 | not the root: the step is skipped and said |
| OK | `fs/assoc.rs` | 1035 | a word for display |
| OK | `fs/geodew.rs` | 88 | the error is returned as "busy" |
| OK | `fs/nameindex.rs` | 53, 77 | busy: asked again next pass |
| OK | `fs/bootdisk.rs` | 3033, 3035 | a printed line |
| OK | `fs/unafs.rs` | 1476 | snapshot read: the error is returned |
| OK | `fs/unafs.rs` | 2884 | a size for display |
| OK | `fs/unafs.rs` | 3912, 3917 | versions: a refusal reads as none; the shell says "no versions" |
| OK | `fs/unafs.rs` | 3925 | restore: the error is returned |
| OK | `fs/users.rs` | 3935, 3938, 3951, 3998, 4009 | the key is not set or not changed, and it is said |
| OK | `fs/unafstime.rs` | 82 | no time shown |
| OK | `wifi/firmware.rs` | 584, 926 | refused or skipped, and said |
| OK | `fs/sysleaf.rs` | 33, 43 | false: the leaf is not adopted |
| FIXTURE | `hidstall.rs` | 1077 | test code |
| FIXTURE | `shell.rs` | 3566, 3573, 3594, 3603 | test code |
| FIXTURE | `arch/aarch64/genet.rs` | 1840, 1869 | test code |
| FIXTURE | `arch/aarch64/syscall.rs` | 18314, 18374, 18376, 18513, 18586, 18680, 18724, 18727, 18847, 18880, 18894, 18903, 18922, 18936, 18943, 18946, 19002, 19055, 19058, 19087, 19103, 19441, 19457, 19469, 19471, 19488, 19497, 19508, 19512, 19524, 20013, 20040, 23506, 23635 | test code |
| FIXTURE | `fs/bootstep.rs` | 172, 193 | test code |
| FIXTURE | `fs/nameindex.rs` | 113, 119, 121, 126, 231, 286 | test code |
| FIXTURE | `fs/unafs.rs` | 1573, 1725, 1742, 1761, 1771, 1778, 1786, 1862, 1875, 1885, 1894, 1900, 1906, 1914, 1927, 1935, 1942, 2036, 2050, 2073, 2085, 2116, 2123, 2147, 2167, 2180, 2191, 2196, 2277, 2292, 2337, 2369, 2382, 2390, 2403, 2420, 2422, 2492, 2528, 2534, 2552, 2569, 2579, 2598, 2604, 2623, 2639, 2784, 2791, 3283, 3310, 3332, 4375, 4390, 4418, 4423, 4432, 4434, 4440, 4446, 4447, 4450, 4455, 4635, 5337, 5400, 5424, 5576, 5646, 5748, 5754, 5757, 6317, 6350 | test code |
| SEAM | `arch/aarch64/syscall.rs` | 17894, 17901, 17948, 17965, 17989, 17997, 18013, 18014, 18018, 18022, 18034, 18035, 18039, 18043, 18050, 18058, 18080, 18081, 18082, 18087 | the persist helpers: each now has a form that keeps the mount error |
| SEAM | `fs/unafs.rs` | 638 | definition |
| SEAM | `fs/unafs.rs` | 1079, 1087, 1091, 1099, 1135, 1145, 1164, 1243, 1244, 1249, 1252, 1257, 1283, 1284, 1294, 1295, 1309, 1310, 1321 | the ACL rows: each writer, clear and list now has a form that keeps the mount error |
| SEAM | `fs/unafs.rs` | 3121, 3139 | the split read: a refusal is an error to its caller |
| SEAM | `fs/unafs.rs` | 4188, 4191, 4210, 4260 | the split write: a refusal is returned, nothing landed |
| SEAM | `fs/unafs.rs` | 4552, 4561, 4582, 5682, 5686 | the bind itself |

Two more places keep a decision for the whole boot and took it from a path table with no `/`; both CHANGED:

- `prefs.rs` `store_mt`: no longer settles which volume holds the settings from such a table.
- `fs/nameindex.rs` `service`: no longer gives up the name index for the boot; it asks again next pass.

Left as they are, by name:

- A file created through a path with a `/` has no durable owner row on any path (LEDGER SO35).
- On a machine with no UnaFS volume a create succeeds and its owner lasts for this boot, as before.

## One layer up: callers that read "busy" as "absent" (after the review of c4739fd61)

The census above stops at the mount. These go through the path table or a syscall and took a refusal for "no such file",
"end of file" or "empty". All CHANGED:

| place | what a refusal did | now |
|---|---|---|
| `prefs.rs` domain load, session load, mirror, delete watch | no settings; the next save wrote over the person's file | the domain is held until a real read; no save |
| `arch/aarch64/syscall.rs` `bus_write` over a file | the old file went first; the new one could then be refused | laid beside, then swapped |
| `arch/aarch64/syscall.rs` `undo_create` failing | a file with no owner row, public after the next boot | tried 4 times, then the row is owed; the marked file is closed |
| `linuxabi/sys.rs`, `sys2.rs`, `sys3.rs`, `exec.rs`, `ldso.rs` | ENOENT, size 0, end of file, append at 0, a truncate from an empty prefix | 5 s wait, then EAGAIN |
| `linuxabi/vm.rs` page read | zeros installed | tried again, then SIGBUS |
| `linuxabi/vm.rs` write-back | dropped, the dirty bit cleared | tried again; kept dirty and said; msync, munmap, madvise, mremap answer it |
| `fs/trash.rs` index read | a part taken for the whole and written back | refused |
| `user-lumen` conversation list, first save, long-file load | numbering from 1 over saved conversations | a number only when the volume says it is free |
| `user-aether` bookmarks, visits, download names | started empty, then saved over the file | held until read, then merged; a name is free only on ENOENT |
| `user-una` trash index append, New File, New Folder | rewritten from nothing; truncated an existing file | ENOENT only |
| `vein_ring3` files `read`, `size`; `user-aether` `read_file` | a refusal part way was a shorter file | the refusal |

Read and right as they are: `user-midden` history, `user-holocron` store, `user-una` editor and git, `user-prefs` (no file of
its own), `user-diag` (its patch keeps the new text in a temp file when the copy back stops), `user-stria`, `user-vug`,
`user-net`, `user-pulse` (write no files).

Left: `bootwit.rs` starts its boot number again at 1 when its counter cannot be read; it runs on an unmasked kernel task.
