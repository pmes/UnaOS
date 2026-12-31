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
Read in the code and on paper; nothing of it is built. A server's answer is not signed: a wrong or a forged one looks like a right one.
**Today** it is believed at once, whatever it says. Files saved under a wrong date keep it. After that a build can leave out an edit, and correcting the clock does not mend it.

**Proposed:** the computer keeps one trusted time: what a person has set, or its battery clock.
1. An answer less than a day from the trusted time is taken, and nobody is asked.
2. Any other answer changes nothing: not the clock, not the dates of files. It is always compared with the trusted time, so a second wrong answer is no more believed than the first.
3. A computer without a battery has no trusted time when it starts. It takes an answer that is not before the newest date on the disk it runs from. Sticks and other disks have no say.

**What a person sees**, only in case 2, once: "The time server says 3 March 2031. This computer says 30 December 2026. Which is right?" with *Keep 30 December 2026*, *Use 3 March 2031* and *Set the time myself*. If the time goes back by this, it adds: "Files made in the wrong time will look newer than new ones. Delete what was built in that time."
**With nobody there** the computer goes on with its own clock and says so at every start. If its battery clock is wrong, the dates are wrong until someone comes; the order of files stays right.
**Not caught:** a first answer too far ahead on a computer without a battery, and a person who types the wrong year.
**The question:** may a person be asked, or should case 2 only be written to the log? Logged only, a battery clock that is wrong by more than a day stays wrong until someone reads the log.
