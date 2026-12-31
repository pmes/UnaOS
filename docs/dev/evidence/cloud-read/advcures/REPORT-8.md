# Eighth cold read: the code at 0e28f524b

**CAN write through, but only to the file that is found: write, append, truncate, replace, old version back, times, owner, rows. CANNOT change the folder's list where the listing refuses: every create, mkdir, unlink, rmdir and rename in, out or within is refused (one gap: a folder whose size reads 0, for there the listing does not refuse). While the entry's number is right, none leaves the volume worse. When the number is damaged, the write lands on ANOTHER file or folder.**

RUN = the crate at 0e28f524b (`probe8.rs.txt`, `probe8-output.txt`); READ = code only. Nothing booted. "v6:n" = `CURES.md` version 6, line n.

## 1. (4): 32 acts through a folder of 92 names, damaged in 19 ways (RUN A)

Check before, act, remount, check after, repair with `--accept` of the folder, every name's contents compared.

| damage to the folder | the listing | the name is found | acts done / refused | after |
| :--- | :--- | :--- | :--- | :--- |
| list zero from its middle; second block zero; count too low (2); size too big (2) | refused | yes | 14 / 18: the 8 on the file, one after a snapshot, times and owner of the folder, 2 inside a sound subfolder, the folder itself renamed | check the same; all names back |
| begins with zeros (2); a sector zero or 0xFF inside; count one more; size too small (2) | refused | no: an error, never "absent" | 3 / 29: only times, owner and name of the folder itself | same |
| **size 0, its pieces still there** (or gone too) | **"empty", no error** | "absent" | **13 / 19: create, save, mkdir, rename in, and `rmdir` of the folder with its 92 names** | all contents back, some as `found-<n>` or in the top folder |
| a child names another parent | whole | yes | as on a sound volume | same or better |
| **an entry's number is another file's** | **whole**, or refused if the count is too low as well | yes, the WRONG one | done; the 18 refused only if the listing is refused | **the other file is changed.** With the listing whole, deleting or saving over the name destroys that other file |

Refused = `a damaged list: it ends before its contents do`, or the decoder's error. No refused act changed the volume. There is no hard link and no mode in this crate.
A snapshot of a folder damaged in its second half: after `--accept` its 92 names stay away until the snapshot is forgotten; then all are back (RUN A2).

**My answer to the builder: keep the lookup.** It adds no way to change the list. The harm is the number, and there the old lookup, which agreed with the listing, was as blind.

## 2. The finding: nobody checks the number of an entry before acting on it

* RUN F, each of 44,376 bits of that list flipped once: in 838 the listing is taken as good and a name leads to another inode. In 5 more the listing is refused and the lookup still does so.
* RUN G: 21 of those flips point at inode 1 to 4, at the folder itself or at another folder. The crate's `unlink`, `replace_fresh` and `rename_over` go by the ENTRY's kind ("file"), and answer done:

| the name's number becomes | `unlink` of that name |
| :--- | :--- |
| 1, the top folder | done; 0 of 97 names left, and the check itself fails |
| 4, the version ledger | done; **the volume mounts no more** |
| 2 or 3 | done; the check fails with "Entry not found" |
| a folder | done; its names are gone until a repair, which finds all contents |

* The kernel refuses this for a folder (READ: `vfs.rs` `unlink` asks the inode's own kind). Inodes 2 to 4 pass there as files (`native_kind`), and have no owner row, so the path's owner decides (`unsealed_row`). READ, not run.
* **The repair tool does it too.** RUN K, number 17 -> 1: the check names inode 1 as damaged; `--forget` of the name answers "Entry not found" **and has emptied the volume** (0 of 97 names, also after a new mount). No command makes a volume with an entry to 1, 2, 3 or 4 clean.

**The cure, one rule for the crate:** before an act through an entry, the inode's kind must be the entry's, its number at least the first user inode's, and (version 6 on) its `parent` the folder and its name, where the record has one, the entry's; else refused as damage. The record is read anyway. `--forget` of an entry that fails this takes the NAME away, not the inode. And: a folder of size 0 that has pieces is damaged for `ls` and lookup, as it is for the check.

## 3. The probe `d01_lookup`

* **The new one can fail** (RUN): red on the source before the cure, and with each of three one-line changes to the lookup (4,928, 6,773 and 3,665 of 80,000 differ).
* It holds a wrong number to be right, since both sides read the same entry, and it tries no act. Table 1 is what is missing. Its `assert!(fs.ls(d).is_err())` holds for this one list shape only.
* **Correction to REPORT-7: my line "it does so at c888533f2 too" is WRONG.** The scratch copy held c888533f2's own source and own `time_faults.rs` (blob 40b9d480c5), my branch's HEAD playing no part. But it shared a cargo target folder with the copy of 7d46954dc; cargo rebuilt the test and linked the later library.
* Run again, each commit's own file on its own source, a new target folder each: **c888533f2 green; 5077b834c (the parent of 50e406bff) green; 50e406bff red, first, at `time_faults.rs:661`, `assert_eq!(diff, 0)`, 6,773.** The builder is right. (5077b834c has one other red, `e13`, line 820; at 50e406bff it is green.) By the times of my runs no other result was built this way.

## 4. (1), (2), (3)

* **(1) holds.** 25 sound inodes with fine times: 0 torn. 340 sound volumes and 2,143 power cuts: none unclean. Their two test files: green.
* **(2) holds for the magic, 128 of 128, in each of three inodes** (plain; rows, versions and 150 pieces; a folder): torn, not clean, 0 blocks held, block whole after the repair. The 24 bytes of times are the old ones byte for byte; for two inodes the whole block is, the third moves its index.
* **My 38 flips are as they were; "holds nothing" is false for most.** I also had them split wrongly in REPORT-7. By v6:51 all 38 are *torn*:

| flips of the times trailer | plain file | file with 150 pieces | today |
| :--- | :--- | :--- | :--- |
| length word | 22 | 26 | **damaged**: blocks held, repair writes nothing |
| length word | 10 | 6 | clean, times right (a longer length over zeros) |
| a value past 999,999,999 | 6 | 6 | **damaged**, the same |

  **And the file is lost** (RUN H): it cannot be read, and `--accept` answers "it can only be forgotten". One bit in a time costs the contents. Cure: in `apply_ns` a trailer with the right magic and a wrong length or value sets `torn`, reads as whole seconds, and returns `Ok(24)`.
* **(3) holds.** Name, `found-<n>` and up to `-2000` taken: `found-7-2001`, 0.8 s, clean. 1,000 lost files all named alike, by 2, 255 or 300 letters: 1,000 names, all contents right, 0.7 s. The length limit cannot be met: the suffix goes on `found-<n>`, never on the old name.

## 5. In the changed lines

1. **The other place that gives `found-<n>` was left as it was** (`old_form_children`, `fs.rs`). RUN O, version 5: `--accept` leaves TWO entries `found-7` in one folder, and the check says clean. Same loop there.
2. A torn inode shared with a snapshot: after the repair the volume stays not clean until the snapshot is deleted; `--forget-snapshot` answers "nothing is wrong with one of these" (RUN Q). For a time's bit I would name it and call the volume clean, as for stray bytes.
3. The rest I would have written the same way.
