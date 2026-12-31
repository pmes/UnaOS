# `install`: a list, a number, one question

The owner's order of 2026-12-31: the person chooses the place, the installer never does. Not built yet; the piece after
exec-storage-boot1's eighth round.

    1  <model>, <size>: free space, <n> GB
    2  <model>, <size>: the whole disk, empty
    3  <model>, <size>: UnaOS, replace it
    4  <model>, <size>: UnaOS (damaged), replace it
    Number:

Then one or two lines (what is written; for 3 and 4 "Everything saved in that UnaOS is deleted: all accounts and all
files."), then `Install? Type yes:`. Any other answer writes nothing. One place is listed and picked like several.

What is in the list
- free space: each free stretch that is large enough, in a table that is sound and the same in both copies, whose sector 0
  lists no partition that the table does not have, with two empty entries;
- the whole disk: no table, and nothing found on it (`install::nothing_on`);
- UnaOS: our two partitions by type and name, in order. Damaged: the loader and kernel, or the volume's checks, are not
  sound. The mark of an unfinished install is looked for before a table is called unreadable. No key is needed for this, so a
  forgotten password does not matter.
A disk that cannot be read cleanly is not in the list. The disk the system runs from is not in the list. In the installed
system: "Start from the stick to install."

What stays underneath
- the write grant: only the picked place, and the two tables where entries are added; two grants for the two partitions of an
  existing UnaOS, none for what lies between; the grant's constructor private to the installer;
- after `yes` the disk is read again: model, size and table must be the ones the list was made from;
- first write the mark, last write the sector that makes it start; read back; the other partitions compared.
A stop after the first write says "The install stopped. Type install again."

The flags and tokens of today stay as the lane's inner road, not in help. Left out, as they only chose or guessed: an order
between kinds of places, an order between disks, account names in the plan, sampling inside other systems' partitions.
