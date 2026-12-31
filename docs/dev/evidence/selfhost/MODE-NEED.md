# What a true chmod needs on the disk

Written for the design of the next step of the UnaFS inode record (exec-finetimes, CURES.md). No code is changed by this note.

## Today
UnaFS keeps no mode bits, the execute bit neither. `linuxabi/dev.rs:58` (`mode`) makes one up at each `stat`: 0755 for a folder; 0755 for a file
whose name has no source-like ending and whose first bytes are `\x7fELF` or `#!`; 0644 for every other. `linuxabi/sys2.rs:36` (`chmod`) stores nothing: it answers 0
to every mode with the owner's read and write in it, also when `stat` will show another (0600, 0755 on a text file), and EPERM to the rest (0444).
The mode a program gives to `open(O_CREAT)` and `mkdir` is not kept either.

## Need
One `u16` in the inode's record: bits 0 to 11 as Linux has them (rwx three times, set-uid, set-gid, sticky), bit 15 = "given"; without bit 15
the answer is today's.
- An old volume: no field, so not given, so today's answers. Nothing is converted.
- An old build on a new volume: must take the record as it takes one today, and may lose the field when it writes the inode; the file is then "not given" again. If
  an old build would refuse the inode, that is the format step's to decide.
- It should not need room that the times need: a file whose attributes fill its record loses its exact times already (SR10806), and must not lose its mode in silence. With no room, chmod answers ENOSPC.
- Written in the same commit as the change it belongs to: `chmod`, or the making of the file.

An attribute row (`linux:mode`) would need no step in the format. It is not proposed: it takes a row, an index entry and a commit per file, uses up the room of the times, and a
person would see it among the file's attributes.

## What the kernel does with it, once it is there
- `chmod`, `fchmod`, `fchmodat` store it; `stat`, `fstat`, `statx` show it; the mode of `open(O_CREAT)` and `mkdir`, less the umask, is stored when it is not what `stat` would say by itself.
- No owner's write bit: opening for writing or with O_TRUNC, and `access(W_OK)`, answer EACCES. A descriptor open before stays good. Renaming over it and unlinking it are the folder's matter and
  stay allowed, as on Linux.
- No execute bit: `execve` answers EACCES.
- FAT keeps the read-only attribute alone: 0444 sets it, 0644 clears it; a mode it cannot show is EPERM, as Linux's vfat answers without `quiet`.

## To decide
A Linux program here is told it is user 0. On Linux user 0 may write a 0444 file. The order is EACCES, which is what a program run by an ordinary person meets.
