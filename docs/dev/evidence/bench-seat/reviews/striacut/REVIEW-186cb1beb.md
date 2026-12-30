REVIEW: PASS WITH CONDITIONS

exec-striacut, 818bde503..186cb1beb (7 commits). A reading by sha. Nothing was built or run by me.
K = unaos/crates/kernel/src. S = unaos/crates/user-stria/src.
Fit to land. The one condition is a decision about who writes, not a fault in memory or in bounds.

## The condition

C1. The facts are written as the KERNEL, not as the person.
- K/fs/attrfacts.rs:276, in `store`: `mt.set_attrs(path, &kv, KERNEL_PRINCIPAL)`. `keep` ends there.
- `native_write_authz` (K/fs/vfs.rs:1735) answers Ok to the kernel before it looks at the owner row.
- So a film the person may read and not write gets facts written on it, because that person listed its folder.
- The brief said "the person, never the kernel". The code does not do that.
- It is not new. 818bde503 wrote with the same principal (its attrfacts.rs:278), and pictures and documents still do.
- What is new: the values now come from a ring-3 program that parsed an untrusted file.
- What it can do at worst: wrong values under five display keys, on the file that was asked for. No owner row, no grant, no
  `una:type` from the helper.
- It also removes: `store` deletes any of the 12 fact keys the answer does not name (:261). A `doc:title` typed by hand on an MP4
  goes when the file's mtime moves, because the container answer never has a title. This too is older than this round.
- Choose one: (a) keep the kernel as the writer, as the index's own bookkeeping, and say so at `keep` and in the ledger row;
  or (b) `keep` writes as the session's person. With (b) a file that person cannot write is read again on every visit to its
  folder, unless the refusal is remembered.
- I would take (a). The reach is small and pictures work the same way.

## The hardest question: what the helper's answer can do

1. Who can answer. Only the program the kernel started: slot owner and slot generation are both compared (poster.rs `take_write`).
   Another program gets -EACCES. The bytes come in order and the room is reserved whole.
2. Size. A text over 1024 bytes makes no record. At most 6 lines are kept. `facts` and five keys fit in that.
3. Names. `keep` (attrfacts.rs, "the media program's answer") compares each key with a fixed list and stores the constant, not the
   helper's text. Three numbers: width, height, duration. Two texts: codec, title. Any other name is dropped. No arbitrary attribute.
4. Numbers. Parsed as i64, negative ones dropped. There is no upper limit, so a duration of i64::MAX is stored. `fmt_duration`
   only divides it.
5. Text. Control characters removed; an empty one, or one over 256 bytes, dropped. Unicode direction marks pass. Those are shown,
   not obeyed.
6. Type. `una:type` comes from the kernel's own sniff, not from the answer.
7. The write is one transaction.

## A different file than the one asked

- The key is the path, not the inode. Before the write `keep` stats the path again; size and mtime must be as they were.
  A rename away, or a changed file, gives "changed" and no write.
- What is left: another file of the same size and the same mtime put at the same path within the run. Also a swap between that
  stat and the write, as each call resolves the path again. Both need write rights in that folder. The result is wrong display
  facts on a file there. An inode number in the key would close it. Not a reason to wait.
- The session: the key holds the login generation, and Log Out drops the answer (`forget`). At the login screen the queue is
  cleared and no program runs.
- A file the person may not read answers `unread`. Nothing is written and its mtime is not marked.

## The remaining sniff, K/fs/filetype.rs `iso_walk`

- Not changed in this round. At most 64 headers of 16 bytes, an `ftyp` of at most 1024 bytes, a `moov` of at most 4 MiB read once.
  No count stated in the file sizes an allocation.
- `iso_moov_kind` makes a list of box headers. A `moov` of 4 MiB made of 8-byte boxes gives about 524,000 entries of 32 bytes:
  about 16 MiB, about 24 MiB while the list grows, and the 4 MiB beside it. My arithmetic, not a measurement.
- So it is bounded by the file's bytes. On x86 (heap 256 MiB) it is small. On aarch64 (heap 48 MiB) a crafted file takes more than
  half the heap for a moment, through a Vec that cannot refuse. Queue it: skip in place over boxes, no list, or a smaller cap.
- I found no unbounded ask left for films and sounds. I did not read `pixel_core::facts_of`, which still reads pictures here.

## The seven items

1. The 1 GiB table: met. The kernel opens no media container for facts. `demux_core` is used in K/fs only for the type and `probe`.
2. The KFACTSCAP row: met. It now says that a listed folder queues every file.
3. The kill on the desktop's pass: met. It has its own task, and no program starts while one is being killed.
4. The last picture at Log Out: met. Dropped on the next pass, and the key names the login.
5. A bare Ogg's length: met, in Quick Look and in the player. The stored length is used when its mtime matches, else the last page.
6. A wrong name after `play`: met. The file is checked before the running one is ended.
7. The media keys: met. They go back to the run before.
The small gap, a writer known by slot alone: met, the generation is compared.

## Notes, none of them blocking

N1. One refused start clears the whole queue. `Facts::NoProgram` covers `spawn-refused` and `no-memory` (poster.rs `service`), and
    `media_step` then clears every waiting film. A single brief refusal costs the folder its facts until it is opened again.
N2. A film the program cannot open (not parsed, or over its 64 MiB window) answers `facts` with no line. That is written with the
    mtime, so it is not asked again until the file changes. Its earlier facts are removed. The 818bde503 kernel gave no container
    facts over 4 MiB either.
N3. A film that runs out its 10 s is not marked. It costs up to 10 s at each visit. A folder of 256 such files is about 43 minutes
    of background runs. Opening another folder clears the queue, and Quick Look ends the run in hand.
N4. While one film waits, `attrcols::service` builds the mount table on every pass. It is needed only for `keep`. Cost not measured.
N5. The branch's own run (docs/dev/evidence/wave36-local/striacut/x86-native7.txt) shows 11 test files with `by=stria` facts, and
    Quick Look opened between two of them. The queue row STRIACUT-RUN says what was not run: Log Out, a stuck helper, a second
    Stria, `tests attrcolumns` with the program's facts, a folder of a thousand films, and any Pi 4 or Orin image.
