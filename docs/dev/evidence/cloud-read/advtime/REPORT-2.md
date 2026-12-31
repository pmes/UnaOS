# File times finer than a second: the seven cures, read against

Read: `exec-finetimes` at 654f6ff8f, merged into this branch for reading. Nothing of theirs was changed. Nothing was booted.
`docs/dev/evidence/finetimes/` was not opened; one file name in it was seen in a commit's list of files.

**RUN** = a host test: the 12 probes of `adv2_probe.rs.txt` and the one of `hook_probe.rs.txt`; what they printed is in
`adv2_probe_run.txt`. The new probes were also run against the OLD crate (e565e58a3), so that "new" below means "right before the
cures, wrong after them". **READ** = by reading only. T is the probe's zero second. "The mark" is the volume's highest given time, "no
room" an inode that cannot take the 24-byte times trailer, "missed" an edit a build tool does not see.

For the kernel's clock hook this round goes further than reading. `lift_sh.txt` cuts the kernel's own text of `kernel_now`,
`install_clock_hook`, `unix_fine_within` and `set_anchor` out of its files, unchanged, and puts a lock and a counter under it.

## The seven cures in one table

| cure | closes what I showed | in every state I could reach |
| --- | --- | --- |
| 1, truncate to the same size | yes | on UnaFS yes; a FAT volume still has the fault (F6) |
| 2, "now" without room | yes | no: past the cap, also right after a restart (F4) |
| 3, an attribute raises mtime | yes: never raised, 60 random cases | the price is wider than named: a save by rename pays it too (F5) |
| 7, the wrong date comes back | yes, on the kernel's own text | yes; it opens F1 |
| 8, no clock, no order | yes | yes, for files with room |
| 10, cap and day | yes for few changes | no: a million changes hide the round-ups (F3) |
| 11, the text on room | yes | yes, a text now right to the byte |

## Findings, worst first

### F1. NEW. On a volume without a mark, a held clock lock or a missing clock dates a changed file 2026-01-01 (RUN)
With no reading, `stamp_at` gives the system's day when the volume has no mark (`fs.rs`, `stamp_at`, "no clock is set, or its lock was
held"). The stand-in in `stamp_after`, which takes the file's own time when the mark is missing, is still there, but it asks that the clock be
less than 2 s behind that time. "No reading" is second 0, so it never is.
* Probe e08: a file dated T+100 is edited while the lock is held. Its new time is 2026-01-01 and 1 ms, about nine months BEFORE its old one.
* With the old hook the same edit got T+100 and 9 ns: right.
* The file keeps that date until it is written again. The mark is as low until the next good reading.
* No line is logged for the held lock, by design.

State needed: no mark (one commit by an older build, or a mark whose checksum failed), and then, for the lock, one unlucky moment at the FIRST
change after it. For a machine with no clock the unlucky moment is not needed: the first change is always so dated.
Missing check: with no mark and no reading, start from the file's own time when that is later than the system's day.

### F2. NEW. A change that is given up while the clock is wrong can take the mark down for good (RUN)
Cure 10 also made a reloaded tree's mark "no news" when it is the one the mount had (`take_last`). That stops the repeated warning (b07). It
also stops the reload from restoring the right mark.
* Probe e12: outputs at T+100. A time server answers two days wrong. One change is begun and given up (the kernel does this for a busy disk or a
  failed write: the mount is marked stale and reloaded). Nothing lands; the disk still says T+100. The clock is put right, 1 s behind the volume.
  The next edit is dated T+99: missed.
* The old code took the higher mark back at the reload, and the edit got T+100 and 1 ns.

Needs a clock somebody set to be a day wrong and right again within one mount, so it is rare. Without the reload (a stamp taken and not
used) the old code had the same fault.
Missing check: when a change is given up, the mark goes back to what it was at its start.

### F3. The guess "less than a million nanoseconds past a second" fails after a million changes; both holes of finding 10 open again (RUN)
After a mount the round-ups are read off the mark: under 1,000,000 ns past a whole second means two, else none (`lead_of`). Each change
adds 1 ns while the clock is behind, so a million changes hide them.
* Probe e11: clock an hour behind, five mounts, a million stamps in each: the volume moves 10 s by its own round-ups; the text allows 2.
* Then a set-back of 86,395 s, less than a day, takes the volume back a day. R7a now says that this exception "can be late, never early" (the
  commit's words). It can be early.

One file made is several stamps, so a million is some hundred thousand files in one mount while the clock is behind or not set. On a machine that
never has a clock the count goes on over all mounts, but there no clock can set off the day.
Missing check: the count itself has to be stored; the guess cannot be made safe.

### F4. The remainder they name in 10 is a returned miss, and without a clock it is the ordinary state (RUN)
They say: after a restart with the clock behind, a file without room may get no round-up.
* Probe e02, one edit after the restart: the output, with room, T+11 and 1 ns; the edited source T+11 and 0 ns: missed. The old code gave T+12: seen. So for
  a WRITE this is new. For a `touch` it was wrong before, and cure 2 does not reach it here: the time is past the cap and keeps its second.
* It is logged ("changing faster than one a second"). That line is not true in this state: there was one change.
* Probe e10, a machine that never has a clock: two round-ups are used up once, and from then on, over every restart, 19 of 20 edits
  of a source without room are missed. The old code missed all 20 (every time was 0), so this is better than before, but not "the order holds",
  as R7a now says for a volume with no clock.

How likely: see "The two remainders".
Missing check: none within the present format; it follows from capping.

### F5. The remainder they name in 3 also happens with no tag at all: a save by rename (RUN)
Any write of the record that did not give the contents time cuts it when the room goes. `rename_over`, the way an editor saves, writes the record
once more to carry the old file's kept versions (`versions.rs`, `versions_carry`). These take up to 56 bytes.
* Probe e03b: output at T+10.5; the new source written at T+10.9 with room for its times; moved over the old one: T+10.0. Missed. The old code
  raised it to T+11, so for the source this is new. It is the trade they chose, but R7a names only the attribute, the longer name and the pieces.

The record must be between 4,017 and 4,040 bytes, the case that needs luck.
The trade itself is right, in my reading: the old way harmed outputs at any later time, this one harms a source only inside one second.
Missing: the text should name the kept versions.

### F6. The same fault stands on FAT, on both roads (READ)
`: > stamp` on a FAT volume still does nothing: `kernel/fs/vfs.rs:1744` (by path) and `kernel/fs/openobj.rs:511` (an open file) return when the
size is the same. FAT keeps times to two seconds, but it keeps them. The new sentence in R7a, "A truncate is a change", is about UnaFS;
nothing says that FAT differs.
Missing check: the same as in the cure, for the FAT roads.

### F7. The kernel's own watchers look at whole seconds, and with the clock behind the second stands still (READ)
Not caused by the cures, but the state they make good is where it shows. `kernel/fs/apptrust.rs:151-155` and `kernel/fs/appres.rs:356` know a program by
"mtime in seconds : size", and `kernel/fs/attrfacts.rs:206-209` knows a file's facts by the same seconds. With no clock, or one that is behind, all changes
fall in one second, up to a thousand million of them. A program replaced by another of the same size then has the same stamp: the kernel goes on
with what it noted of the old one, in `apptrust` the person's answer to "may this open". Before cure 8 every such time was 0, so it is no worse.
I did not follow what a wrong match allows in the end.

### F8. Small
* **More commits** (READ): an equal-size truncate now writes. `kernel/fs/bootlog.rs:173-175` writes the log and then truncates it to the length it wrote, so
  a log that did not shrink costs two commits for each flush instead of one, on an SD card too.
* **An equal-size truncate can now fail** (READ): on a volume mounted read-only or closed after a disk error it answered "done", now an error. That is right, but a new answer.
* **ctime can still rise with no change that gave it** (READ): `write_inode` always rounds ctime up when the room goes, also from writes that stamp nothing (kept
  versions removed, `fsck` restoring a parent link). Under one second.
* **The system's day has a lower bound and no upper one** (READ): a commit dated years ahead dates every volume that starts without a clock years ahead. Only a clock
  somebody sets takes it back.

## My two changed probes

**a08: the change is honest and says what it does, but the test no longer tests the thing that was wrong.** The fault was in the kernel's hook,
and my probe held a copy of that hook. Theirs holds a hand-written copy of the new one. It shows that the crate does right with "no reading". It would
stay green if the kernel's hook went back to the old text.
* My ORIGINAL a08 on the new crate still shows the wrong date coming back (output three years ahead). It must: it carries the old hook, and
  the crate believes any reading it is given. So that run says nothing against the cure.
* What decides it is `hook_probe`, on the kernel's own lines. Old text: the output is dated three years ahead. New text: right, 1 ns after the last
  time. The same probe shows cure 8 through the real hook, `UNAOS_GIT_DATE` included.
* Two host threads doing nothing but read the clock made 41 of 200,000 readings miss with the 200 looks. Only a feeling for the size, not a figure for the kernel.

**b06: the change is honest, and the test got stricter, not easier.** My original still passes on the new crate, that is, still shows what it
showed: a record of 3,119 bytes loses its room after 38 pieces. The code was not changed; the text was, and the text was what was wrong.
Theirs holds the limit one byte on each side, for two cases. One weakness: its ring of versions is put into a copy in memory and never written.

The other probes: only the assertions are turned round, each to the opposite of mine. I compared the two files line by line and found no softened
one. In b02 a refused create now counts as a right answer, which is fair.

## The two remainders, made to happen

| | made in | ordinary use |
| --- | --- | --- |
| 3: edit in the output's own second, then the last attribute | e03a, e03b | **Build tool**: no, it sets no attributes. **Editor**: needs a build and a save in one second and a record that fills up right then; a person does not do it, a script may. **Copy**: with `cp -p` the time is cut by under a second, and that matters only against a file of the same second. The system's own facts are about ten short rows, well under 1 KB, so they do not fill a record alone. |
| 10: no round-up after a restart | e02, e10 | Needs a file without room, which their count puts at 0 of 68 in a build folder. **With a battery clock**: a restart takes longer than the 2 s the volume can be ahead, so only a clock set back brings it. **With no clock** (the aarch64 boards before the network answers): always, once two round-ups were used. |

Both rest on files with about 3 KB of attributes, and on those only.

## Held

* **Cure 1** (h01, RUN): an empty file, one with data, one without room, after a mount, and on a volume with no block left for data. Each is stamped in one
  commit, no version is kept, the contents stay, `fsck` is clean. By reading, `ftruncate`, `truncate` and `O_TRUNC` all reach it.
* **Cure 2** (h02, RUN): `touch -r out src` is not taken for "now": the kernel asks for a stamp first, so the other file's time is no longer the last. The kernel
  takes the stamp and stores it in one hold (READ, `meta.rs:102-113`).
* **Cure 3** (h03, RUN): 60 outputs that lost their room by an attribute or a longer name, at random moments, some after a mount: none became newer.
* **Cure 10** (h10, RUN): 3,000 random steps with a clock that goes on, held locks and mounts between: never 2 s ahead. The old code fails this.
* **All together** (h20, RUN): 12,000 random steps with a jumping clock (under a day), no clock, held locks, mounts, abandoned changes, equal-size truncates and a file
  without room beside. Every time given to a file with room was above all before it.
* **The first round's held checks**, unchanged, on the new code: 2,000,000 damaged trailers, no panic (the same 1,160,898 read and 839,982 refused); 6,000 steps with the jumping clock;
  80,000 folder lookups, none different. a07 and a12 as before.
* **Still faulty, as they say**: a03, a04, a09, a11, b01 to b04, all as before. In a04, the case with no clock now gives 2026-01-01 where it gave 1970: still below the file's own time.

## Their suite, as I count it

**466 passed, 0 failed, 17 ignored**, the same as they say. The ignored ones: the eight probes of mine that wait for the format (a03 a04 a09 a11 b01 b02 b03 b04), six heavy
enumerations meant for a release build, and three that are benches or make a volume. On the new code my originals of those eight still show the fault.
The repository's workspace does not resolve offline here (`image` is missing), so this ran in a workspace cut from the merge commit: the crate and what it links, unchanged,
its default features, the tree's lock. `unafs` was built at opt-level 2 with debug assertions and overflow checks on, since the plain debug build takes too long.

## The kernel side of 1, 7 and 8

Read: the whole of `fs/unafstime.rs`; `clock.rs` from the anchor to `clear_anchor`; `linuxabi/meta.rs` whole; the truncate roads in `linuxabi/sys.rs`, `sys3.rs`,
`fs/openobj.rs` and `fs/vfs.rs`; in `fs/vfs.rs` and `fs/unafs.rs` every place that touches a time, with the mount, hold, reload, split commit and version functions around them.
The rest of those two files I did not read: it holds no use of a time that a search for every name of one finds.

I found nothing wrong in the three changes themselves. `unix_fine_within` is bounded and gives the lock back; `try_unix_fine` means what it meant. The hook is put in at
`mount_on` and at the bind of a keyed root, the two ways a writable root is made.

What a boot has to show, since type-checked is not run:

1. **Truncate**, from a Linux program on the UnaFS root: an empty file; note mtime; wait a second; `: > file`; mtime is later. The same with `ftruncate(fd, size)`.
   With no version added to the file.
2. **Clock lock**: a test that HOLDS `UNIX_ANCHOR` (a `witness` switch like the one `linuxabi/dev.rs` has) across one file write: the time is the last one and 1 ns.
   Then a set clock three years ahead, a write, the clock put right, and the held write again: no date three years ahead. Without the switch a boot shows nothing: the moment is too rare.
3. **No clock**: an aarch64 boot without network on a FRESH volume: two files, second later than first, both on or after the day of the commit, neither 1970; one line
   "no clock is set" for each mount. Then the network: the next file has the true date. The listing shows the early date.
4. **The build's day**: the image must really carry `UNAOS_GIT_DATE`. Built by any road but `arroyo` it is silently missing, and the day is 2026-01-01.
   The date in 3 tells which it was.

## Not read, not done

* No kernel was built or booted. The FAT driver beneath the two roads in F6 was not read.
* No older build was run; e08 imitates one, as in the first report.
* Findings 4, 5, 6 and 9 of the first report were not looked at again beyond their probes; their cures are designed elsewhere.
* The heavy release stage of the suite (`review5-heavy`) was not run.
* One slip of my own: a command in this round named `/dev/null` as the target of a copy, against the rule. `cp` refused it as the same file; the device was checked straight after and is whole.
