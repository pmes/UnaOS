# Installing again over a finished beside install — a proposal, nothing built

The words and the behaviour are the owner's to decide. Review finding M5.

## Today

A beside install that did not finish is taken up again by the same command. One that did finish is refused:
`beside-present (a UnaFS partition is already on this disk)`. The only way to a fresh UnaOS there is to delete its two
partitions with another system's tool.

A person who wants a fresh install beside today deletes the two partitions UNAOS-ESP and UNAOS-UNAFS from the other system (their
UnaOS files go with them), then installs from the stick again. The refusal does not say this; it offers no command.

## What is ours, and what is never touched

The two partitions are taken for ours only when all of this holds: type, name and attributes as the installer writes them; the
start partition in front of the system one; the start partition holds our loader and kernel; and there is exactly one such
pair. Anything else is refused, as now. The table is not written: the entries, their places and their GUIDs stay. macOS and
its partitions are outside every write, as in the first install.

## Two verbs

1. `install ssd --write --renew <token>`: the system is renewed and the person's files stay.
   Kept: `/home`, and what a person added to `/apps`. Replaced: the start partition, `/system`, `/lib`, the apps we ship.
   Recommended as the one the window offers. It needs a file-by-file copy into a mounted volume, which the installer does not
   have: it copies the volume whole. The larger piece of work.
2. `install ssd --write --again <token>`: everything of UnaOS on that disk is replaced, the person's files there included.
   Small: it is the rerun road with a finished install allowed in.

Each has its own token, shown only by the dry run, so neither can be typed for the other by habit.

## A stop on the way

`--again`: the "unfinished" mark goes into the start partition first, as in a first install; a stop leaves the disk as an
unfinished install that the plain beside command takes up. The old UnaOS no longer starts from that moment.
`--renew`: the new system goes beside the old one in free blocks and one commit changes over; the start partition is written
last. A stop before the commit leaves the old system. Between the commit and the start partition an old kernel meets a new
`/system`: that pair has to be allowed, or both kernels kept. Open.

## Sentences to choose

Found: "UnaOS is already on this disk."
Renew: "Renew UnaOS. Your files stay."
Again: "Erase UnaOS on this disk and install it again. Everything saved in it is deleted. macOS stays."
Refused, two pairs: "There are two UnaOS systems on this disk. Nothing was changed."
Refused, running from it: "This computer is running from that UnaOS. Start from the stick to install it again."

## Asked of the owner

Both verbs, or `--again` alone first? The sentences? Should the window offer `--again` at all, or only the shell?
