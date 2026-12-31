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
