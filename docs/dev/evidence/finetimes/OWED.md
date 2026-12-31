# Three things for others

## For the self-hosting builder: `linuxabi/meta.rs:106` (SR10915)
1. In `set_times`: `let now = fs.stamp_of(id).map_err(|_| VfsError::Backend("io"))?;` in place of `let now = fs.stamp();`. `UnaFS::stamp_of` is on exec-finetimes since 6efe1fb62.
2. Today, on a disk an older system wrote last, with no clock set (or its lock held at that moment), `touch notes.c` can date the file 2026-01-01, months before the date it had.
3. `make` then takes the file just touched for older than what was built from it, and does not build it again. `stamp()` does not know which file is meant; `stamp_of` starts from that file's own time.

## For the install builder: `install/unafsmirror.rs`, `clone_span`
1. Read on exec-join-stage 062b7437e: the copied UnaFS volume is judged by `fsck(false)` alone (`selfinstall.rs:1157`). `fsck` reads the records, never what is in the files. The `verified=` count is of the start partition's files.
2. Run on the host (`install_probe.out.txt`): a copy in which one block of a file's contents is all zeros is called clean. So a program that arrived damaged is found only when someone starts it.
3. Need: keep a checksum of each 64-sector chunk as it is written (a chunk copied again replaces its own). After the last round flush the disk, read the target's chunks back and compare. A chunk that differs fails the install and says its sector. It costs one more read of the used part.
4. Why the copy is not clean stands in the log as `UNAFS: [UNAFS] :: fsck: not clean: ...` once the join patch is in. The road of `selfinstall.rs:1232` says nothing of its own when the answer is no.

## For the owner: how far a time server is believed
Read in the code and on paper, not run. A server's answer is not signed: a wrong or a forged one looks like a right one.
**Today** it is believed at once, whatever it says. A file saved under a wrong date keeps it. If that date was ahead, the file afterwards looks newer than every later edit; if it was behind, it looks older than what was built from it. Either way a build can leave out an edit, and correcting the clock does not mend it.

**Proposed** (the rule is the cold reader's, REPORT-3 section 4):
1. An answer less than a day from the running clock is taken, and nobody is asked. So is the first answer on a machine whose clock is not running (no battery), unless it lies before the newest date on its disks.
2. Any other answer changes the clock on the screen only. The dates of files go on in order from the last one, and no disk is set back for it.
3. A person who sets or confirms the time makes it count for files too.

**What a person sees**, only in case 2, once: "The time server says 3 March 2031. This computer said 30 December 2026. Is 3 March 2031 right?" with *Yes* and *Set the time myself*. Until the answer files keep their order, but can have the old date.
**What it costs:** a computer that was off for days with a clock that ran wrong asks once. One that nobody looks at goes on with old dates.
**What it does not catch:** a first answer too far ahead on a machine without a battery. There is nothing to compare it with; the first correct answer afterwards is then case 2, and asks.
**Recommended:** the proposal. The question to decide is whether a person may be asked at all, or whether case 2 should only be logged.
