# Independent review of exec-busyreplace 25597d860: REVIEW: FAIL

Read-only, nothing run. Against a58def87b. Line numbers on 25597d860; re-measure each.
The rule in wholefile_core does what it says for the save itself: D1, D2, D3, D7 and put_fresh are fixed.
It fails as deployed. Defects ranked by harm to a person.

## 1. CRITICAL (security): a planted `USERS.DAT~UNASAVE` becomes the accounts table
- wholefile_core `is_side` / `target_of` (lib.rs:357-364) compare the suffix byte-exact; used by vfs.rs
  `el0_locate_leaf` (:3358) and `el0_owned_entry` (:4886). FAT matches long names case-insensitively
  (fat.rs:193-200). `kernel_owned_leaf(target_of("USERS.DAT~UNASAVE"))` gets the name unchanged and does not
  refuse it; aarch64 `open_locate`'s up-front check also misses it.
- x86 uppercases every dynamic-path name before `open_dynamic_ondisk` (arch/x86_64/syscall.rs:13069), so even the
  lowercase spelling reaches el0_locate as `~UNASAVE` and passes.
- `fat::read_root_viewed` / `replace_root` (`RootReplace`) look up `USERS.DAT~unasave`, find the planted entry by
  case-insensitive match, and trust every FAT journal. `tag_of` lowercases the leaf so the attacker computes the
  tag. `parse_image` has a CRC only, no MAC.
- aarch64: an EL0 process opens `/USERS.DAT~UNASAVE` with O_CREAT, writes a 32-byte header plus a crafted users
  image; next boot `try_load` reads it as the accounts; the next `flush` completes it over USERS.DAT.
  Attacker-chosen admin password.
- x86: O_CREAT makes an empty entry, which on FAT is Empty and trusted, so the kernel's next flush writes its
  credential journal into the attacker's entry; while it stands the attacker can read the password-hash table and
  overwrite it in place at the same length.
- Two junk files `~UNASAVE` and `~UNASAVE2` make every accounts save Blocked.
- Derived from code, not run. Not confirmed that the EL0 FAT volume is the users store volume on every board.

## 2. HIGH (data loss): a leftover whole journal is always taken as newer than the target
- Unlink errors ignored: `finish` (lib.rs:820), `commit_found` (lib.rs:953), `settle_for_write` (vfs.rs tail).
- No generation: `complete_here` only compares bytes; a journal that differs from the target is written over it.
- Scenario A: a save is Journaled or its journal unlink fails; a later `MountTable::write` (an append: a Lumen
  conversation, linuxabi, trash) settles, the settle unlink fails again and is ignored, the write lands in the
  target; readers keep serving the journal (write invisible); the next write or save rewrites the target from the
  old journal: the earlier write is lost though the caller was told Ok.
- Scenario B: bypass writers (x86 irqstorage `service_write_file` / `service_grow_file`, aarch64 EL0 FAT
  descriptors) write the target directly; mount-table readers return the old journal; the next mount-table
  mutation reverts the target.
- Neither is in the host tests (the model has no writer outside the rule).

## 3. HIGH: a deleted file comes back; a renamed file shows under both names
- `unlink_viewed` removes the target first, then drops journals with `let _ =` and returns Ok: a failed journal
  unlink leaves a whole journal for an absent target, so stat, read and listing show the file again.
- `rename` settles `from` (unlink ignored): the old name is resurrected from the leftover journal.
- Rename onto a `to` with a leftover whole journal: the settle creates `to`, the backend rename fails "exists".
- irqstorage `service_delete_file` and aarch64 SYS_UNLINK never drop journals.

## 4. MEDIUM: readers that bypass the mount table see a cut or empty file
- x86 SYS_OPEN dynamic through irqstorage; aarch64 `el0_locate` descriptors. In the Journaled state the caller was
  told saved; a descriptor reader gets an empty or truncated file until a later save or write; if it saves through
  the descriptor, defect 2 reverts it.

## 5. MEDIUM: `sysleaf::publish` no longer evicts a foreign-owned live leaf
- `MtReplace::write(Target, create)` truncates the existing node in place as the kernel; the `on_create` stamp
  runs only on new nodes. A planted or pre-wall `/system/USERS.DAT` or BTBOND keeps its foreign owner row after
  every publish: that owner keeps write access to the credential store; `sysleaf::read` keeps answering Foreign.

## 6. MEDIUM-LOW: callers told something false
- Kernel maps `Backend("replace-unsure")` to -EIO (attrsys.rs:31); ring 3 `save_cut` treats only -EBUSY as Unsure,
  so -EIO becomes `Kept::Old`: "not saved, old file kept" while readers may get the new bytes.
- `fat::replace_root` maps Unsure and Blocked to `FatError::Io`: "changes were not saved" while the new table may
  be live at next boot (a password change reported failed that takes effect after reboot).
- `finish` refused branch ignores the unlink error (lib.rs:824).

## 7. LOW-MEDIUM: the verdict cache can serve a file the rule would refuse
- In `viewed` a cached `Some` verdict is used at any generation, re-checked only by size and header length, not
  CRC, not trust. A side-name unlink drops nothing from the target's cache entry. A reader can push a `Some` after
  the writer's `cache_drop`. A same-size planted file with a matching header can be served as the target on UnaFS.

## 8. LOW: torn reads under a concurrent save
- No lock spans the rule's steps; every `read()` is viewed separately; a multi-call reader can return old prefix
  plus new suffix. The comment "safe against a READER at any time" is false.

## 9. LOW: two whole journals of ours: Primary always wins
- A planted Primary that later becomes trusted is served and completed over the target; the person's newer save in
  Alternate is dropped.

## 10. LOW: prefs no longer adopts `<d>.new` (main's VFSPUTREST behaviour): a card interrupted between main's
unlink and rename loses that settings domain on upgrade. Accounts kept USERS.NEW; prefs did not.

## 11. LOW: RootReplace answers a non-empty side at create with `Unsupported` (class Other, not Refused), so
`cleanup` can unlink a file this call did not write (race). Ring 3 `trusted()` is always true, so it drops another
principal's file carrying our header as "Partial". `view_stat` returns the journal's id, owner and mtime as the
target's.

## 12. PROCESS
- Blueprint sheets stale: BP-storage-11 and BP-storage-13 in docs/dev/blueprint/storage.md describe the old swap;
  LAWS: an invariant changes only by an arc that edits the sheet in the same commit.
- "ONE replace rule for the whole OS" is not true: holocron's FAT `publish_store_file`, `sysleaf::write`,
  install/abimage `put`, linuxabi O_TRUNC (sys.rs:243) are outside it.
- Overclaims in docs: "every reader", "safe against a READER at any time", "never deletes a file it did not
  write", the LEDGER / QUEUE "DONE" line.

## What held
- Core state machine PASSES within its own model (UnaFS and FAT walks). Host tests enumerate every op index x 6
  fault kinds x 15 start states on two models plus double faults; sampled mutations M1, M9, M12 go red as named.
- Not enumerated: two faults in one save; every vfs.rs piece (settle_for_write, unlink_viewed, the cache, trusted,
  RootReplace); stale journal plus a bypass writer; a concurrent reader; case-variant names.
- UnaFS trust holds (owner row must be allowed to write the target; /system guarded by ROOTACL). Evidence lines
  recounted and complete. Guarded files untouched.
