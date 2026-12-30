REVIEW: PASS WITH CONDITIONS

exec-readside round 10, 60dc7b967..92dd07eea (code tip 6a6bfefe1). Read by sha only; nothing built or run.
Kernel paths are under unaos/crates/kernel/src. Fit to land once C1 is in. C2 is wording plus one small rule; it can follow in the same push.

## New findings

### C1 (before landing): the worker can write one person's settings over another's
- prefs.rs `kept_flush` runs on the `prefs-reread` worker core, after `reread`. The generation check (`session_gen() != gen0`) guards the
  merge only. `kept_flush` has no check, and `save_domain` takes the values from TREE (whoever was loaded) but the path from
  `domain_path(d)` (:172), which asks for the session user at that moment.
- Sequence: A has kept changes in two domains; the stick recovers; the first save takes seconds; A logs out and B logs in. Until B's load
  finishes, TREE is A's, UNREAD can be empty and the path is B's. The second save writes A's whole domain file into B's settings folder
  (or, at a logout, into the no-session `/settings`). B's load then reads it. Permanent.
- If B's load has finished instead, the worker saves B's own tree and then drops A's kept entries as "saved": A's change is lost unsaid.
- The ordinary `set` road has the same window at a login (`ensure_loaded` marks the session before `load` runs). That is older; this round
  adds a background writer that can sit in it for seconds, on the very stick where loads are slow.
- Fix, one place: record the session generation TREE was loaded for; `save_domain` refuses when `session_gen()` differs, and takes its path
  from the same user as the tree. `kept_flush` keeps the entries on that refusal.

### C2: a damaged file: the card, the hold and the kept value
- Card: "settings/<d> is damaged: fix it or delete it." True, but not enough. Neither act lifts the hold: `watch_deleted` (:510) looks only
  at ON_DISK, which a refused domain never enters, and a parse failure is not in UNREAD, so nothing asks again before the next login. A
  person who fixes the file gets the same card for the next change. Either re-read a parse-held domain when its file changes or goes, or
  end the sentence with "then log in again".
- A change kept while the file was unread stays in KEPT when the re-read finds damage. If the person then mends the file by hand, the next
  login lays the older kept value over the hand edit. Drop those entries when the word is Parse; the card already says the change is not saved.

## The five conditions of 60dc7b967, as built
1. Prefs re-read: built. prefs.rs `reread_pass` / `reread_task` / `reread` (file tail), 1 s doubling to 8 s, x86 on a worker core, called from
   `service`. Covers a build with no login (NoSuchVolume is asked again). A fresh problem: C1.
2. Masked spin: built. fs/fat/replace.rs `vol_lock` `masked_try` = hw_wait_budget / 1000. ParkScope in linuxabi/sys.rs do_open (:226),
   write_desc, do_mkdir, do_unlink, do_rename, and sys3.rs set_len. `fat_hold` authorizes before it waits (fs/vfs.rs). aarch64 waits for a
   stat under the slot again, and the arch/aarch64/syscall.rs:28303 text now agrees with the code.
3. Ring-3 savers: built. libs/sys/vein_ring3/src/files.rs `path_write1` public; Una, Aether, Holocron, diag, Lumen use it. Rename once;
   an unlink that finds nothing after a busy answer is done.
4. BLKBUSY-FX: built. All five reset arms set `fail`; skipped legs print SKIP; x86-fat.spec names each leg ok and forbids SKIP; the verb
   scores the spec on a complete red capture and the rc stays red. The recorded run shows that. Leg A still ran as prefs=novolume.
5. Trash: built. entries / count / usage carry the error; trash_core `empty` counts first and refuses; Quarry, Dock and the shell say so.

## Kept changes, read hardest
- Person to person: entries carry the user; `kept_over` filters by LOADED_FOR; A's survive B's session and are laid at A's next login. The
  merge itself does not cross people. The save after it can (C1).
- Stale over newer: only the changed keys go over the file, the rest of the file stands. A value written to the same key by an outside
  editor meanwhile loses to the kept one. Every program's write goes through this store and replaces the kept entry, so for programs the
  last change wins. The one bad case is C2's.
- 512 distinct keys (all users together): the next one is refused, rolled back, and a card says it. Fine.
- Restart: "Changes are kept until restart. UnaOS keeps trying." is true, but can be read as "restart will save them". Clearer:
  "Changes are lost if you restart before that."
- "The disk refused it. This change may not last." true and plain.

## Trash index by size only
- One piece is 128 KiB and one read crosses no swap, so an index under that is whole or re-read. Above it, a restore and a trash with rows of
  equal length inside one read give an old head with a new tail: a row missing, doubled, or joined from two.
- What a person could lose: a wrong listing; and if a restore acts on that mix, it writes the mix back and a row is gone: the item stays in
  the Trash but no longer knows where it came from. The restore road has the same loss with any append between its read and its write.
- Empty deleting an item just put back: no. Empty never uses the index to choose; it lists the folder. An item renamed out after the listing
  answers "no such path", and Empty stops part way. An item trashed while Empty runs can be deleted, or left without a row.
- The comment "old or new" is too strong over 32 KiB: `write_whole` then goes to put_file (remove, create, write), and a reader between sees
  no index: "0 items", and Empty proceeds. Older. One lock around trash / restore / empty / the read would close all of these; file it.
- "The Trash can't be read right now. Nothing was deleted.": true for every error that `is_unreadable` accepts. On lasting damage "right now"
  is hopeful, and that Trash can then only be cleared with rm -P.
- Card title "Trash not emptied" with "Some items in the Trash could not be deleted.": if only the last index write fails, every item is gone
  and the sentence is untrue. Small.

## Linux-ABI
- O_TRUNC in place: better than unlink then create (a refusal no longer loses the file). FAT and UnaFS both truncate to 0; writes are
  confined to the home, so a removable stick without the verb is not reached. Descriptors here are by path, so an open one sees the same.
- O_CREAT only on ENOENT: right; another stat error used to try a create that failed anyway.
- -EAGAIN from open, mkdir, unlink, rename or a regular-file write is not something Linux programs expect, but it replaces -EACCES / -EIO /
  -ENOTEMPTY, which were wrong and equally fatal. A partial write still answers the bytes done. I found no regression a program would see.
- A park holds the process lock up to 6 s: sibling threads yield, none spins masked.

## Not run
The re-read, kept changes and cards; the Linux-ABI parks; path_write1's retry; the Trash refusal and pieces; the new host tests; all aarch64.
The kept-change save writes people's files and has never executed: run one boot whose root binds after the desktop before relying on it.
