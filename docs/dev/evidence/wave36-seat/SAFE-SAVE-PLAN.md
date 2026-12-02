# Safe save for UnaOS: study and plan (read-only study, 2026-12-02)

Nothing was built or run for this study. File and line references are from branch `exec-busyreplace`
(25597d860) and its base `a2042ab18`. The two failed reviews it answers are in the bench scratch:
`exec/scratch/busyreview.md` and `exec/scratch/busyreview2.md`.

## Rulings needed from Peter

Each has the study's recommendation and its one-line reason. Nothing that depends on a ruling is being built.

| # | Question | Recommended | Why |
|---|---|---|---|
| 1 | Retire the FAT copy of the accounts and Bluetooth pairing stores wherever a native root exists? (Never read it there; delete it after the first good save to `/system`.) | Yes | It is the older copy by R99, it is the only stale copy that can win, and on ARM an ordinary program can reach it. |
| 2 | Put the kernel's stores in `/system` on ARM native roots (Pi, Orin) too? | Yes | R99 already says no stores on the boot FAT. Only x86 implemented it. |
| 3 | Is a UnaFS on-disk format change needed? | No | Safe replace is two existing operations inside one transaction. Old volumes and old kernels read the result. |
| 4 | A new system call "replace this whole file", and a new answer code meaning "unsure", on both arches? | Yes | The existing write call moves 32 KB at a time, so a whole file cannot be atomic through it. "Unsure" must be its own answer. |
| 5 | Keep one old version on every replace of a user's file, and none for `/system` stores? | Yes | Undo for people. No old password hashes left on disk. |
| 6 | What may the "Accounts cannot be read" screen offer? | A message, Retry, Shut Down. Nothing else. | Any "start fresh" or "create first user" is a path to overwriting or bypassing real accounts. |
| 7 | ARM file permissions: today "on doubt, the file is public". Change to "on doubt, no access"? | Yes | Public on doubt fails open for privacy. |
| 8 | Allow rename-over-existing on UnaFS for Linux programs only? | Yes | Linux tools save as temp file plus rename and today cannot save atomically at all. |
| 9 | Remove the write half of the `irqstorage` feature? | Yes | It is on no shipped image and is a whole second way to write files. |
| 10 | May this storage work be checked in the emulator on the rMBP track (R78 says no emulator there)? | Yes, for this arc | Storage faults cannot be enumerated one by one on real hardware. |

## What the study found

1. **Safe replace belongs under the file names, not beside them.** Neither filesystem needs a second visible file.
2. **UnaFS already does the hard part.** It is copy-on-write. Every operation is one transaction, committed by
   one checksummed write of a root record into one of two slots, and the root carries a generation number
   (`unaos/libs/fs/unafs/src/root.rs:20-35`, `fs.rs:1132-1436`). After power loss it is the old tree or the new
   tree, never a mix.
3. **What UnaFS lacks is one verb.** Today "write a whole file" is delete, create, write: three transactions.
   That loses the file's owner record and its versions, and leaves the file gone if a step fails. Rename onto an
   existing name is refused (`fs.rs:3041-3071`).
4. **The fix on UnaFS:** one new verb that truncates and writes in ONE transaction. Same file, same owner, one
   commit. No format change.
5. **The fix on FAT ("chain swap"), also no format change:** write the new contents to free space, read them
   back, then rewrite the file's one directory entry to point at them. That single sector write is the commit.
   The old space is freed after. An interrupted swap leaves at most lost clusters, which the standard FAT
   checker frees.
6. **No reserved names**, so nothing to plant, no upper and lower case trap. **Only one copy**, so no stale copy
   can win. Delete, rename and listing stay exactly as they are.
7. **Where the accounts hole is live on real hardware:** Pi and Orin, and any boot whose root is FAT. On those
   the accounts table lives on the boot FAT, because moving the stores to `/system` was only switched on for x86
   (`sysleaf.rs:26-28`, `rootdisk.rs:225-227`).
8. **One honest limit of FAT.** Its commit is one 512-byte sector write. If the storage tears a sector, that
   directory entry can be damaged, as with every FAT create or rename today. The stores have their own
   checksums, so a damaged entry leads to "cannot be read", never to adopting bad data. UnaFS has no such limit.
   That is one more reason to move machine files off FAT.

## What apps would call

One new call: replace this file with these bytes. Three answers:
- **Replaced.** The new file is on disk.
- **Kept.** The old file is untouched. Trying again is safe.
- **Unsure.** One of the two, each complete. Its own answer code.

No staging, no side files, no commit step in the app.

## What is safe to keep from the work so far

The reading side held up in both reviews and can land first:
- a read error is never "absent" or "end of file";
- one whole-file read rule in one library, and the busy retry in the kernel's file layer;
- the app-side shared reader;
- the accounts "cannot be read" stage, and the trust checks that refuse again.

It is spread over five commits that also carry the failed save code, so it has to be re-cut piece by piece.
All save-side code from both attempts is dropped.

**Until the real replace lands**, a save behaves as it did before any of this work, with honest errors added.
That leaves the original delete-then-create window open. The difference is that callers no longer treat an
unreadable file as missing and then write over it, which was what turned a hiccup into lost data.

## Order of work

| Step | What | Needs a ruling |
|---|---|---|
| S1 | Re-cut the reading side onto the united branch | no |
| S2 | UnaFS library: the one-transaction replace verbs, tested by cutting power after every single block write on the real library code | no |
| S3 | Kernel: one replace through the mount table; every kernel writer moves onto it | no |
| S4 | FAT chain swap, tested on a real FAT image cut at every sector write | no |
| S5 | The new system call and its "unsure" answer; apps' shared save | 4 |
| S6 | Kernel stores to `/system` on every native root; FAT accounts copy retired | 1, 2, 6 |
| S7 | Every app onto the shared save; each app's own save code deleted | 4 |
| S8 | Close the bypass paths | 7, 8, 9 |

## Not determined by reading

- Which file interface ARM apps use on Pi and Orin today (it is decided at run time).
- Whether ARM defers a delete while a file is open, as x86 does.
- Whether the SD cards in use tear 512-byte sector writes.
