THE LOST PAGES: CLOSED
(B) see below
(C) see below
(D) see below

# REPORT-13: `exec-linuxmem` at 4483fda51 against REPORT-11 and REPORT-12

READ or PAPER throughout; nothing built or run. The other seat's second look was not seen. RAN means theirs. Files without a folder:
`unaos/crates/kernel/src/arch/x86_64/linuxabi/`.

## A. The lost pages

**CLOSED: no way is left by which changed pages of a mapped file go without being written, or without a word.** The cure is the one I named, `gc`'s: write, stay while busy up to 30 s, tell
(`table.rs:646-663`). The leak their reviewer found is closed with it: an entry leaves the list only when `freed` (`:665`).

| how a program comes there | its pages now |
|---|---|
| run's end, `alone` answers None (`:954`) | written by `left_settle`; READ |
| Ctrl-C or the time limit, or a first program that ends well with a task still in a call (`:957`) | the same; READ, and s06, s07, s11 are theirs |
| settled between the last sweep and the table's end | stays listed (`:643`, `:665`) |
| left from an earlier run, then Log Out | the Log Out finds it (`:973`) |
| last task dies of a fault in ring 3 | the ordinary sweep; it never needed the list |
| last task dies in the kernel **with the program's lock** | **dropped, with a word:** nobody can reach the pages; memory stays; told once, after 30 s, and only if it had a file to change (`:632-639`). No plainer way to save them |
| kernel heap empty while writing home | fewer pages at a time, then counted as busy: kept and tried again (`vm.rs:711-730`). The list of changed pages itself (`vm.rs:661`, up to 64 KiB) still cannot be refused: as before |
| disk busy, volume paused | kept and asked again at each pass, up to 30 s, then dropped and told |
| disk error, no room | dropped at once and told, as in `gc`. The text calls this "another try may land" (`filewait.rs:34`), but nobody tries. Not new |
| volume refuses writes until it is checked | dropped at once and told: no try can land |
| the call ends after the Log Out | a UnaFS file is written, as the person it was opened for; a file in a FAT home is refused (`fs/pathauth.rs:723`) and told at the next sign-in |

**What it holds while it writes.** The sweep's mark, the dead program's own lock, and its caller's slot: nobody alive waits for the first two. Not the list's lock. Not masked by itself; the core is let go
after each write of at most 256 pages. Underneath it takes the volume's lock like any writer.

**It has built one small wait of its own: its caller's.** The write has no bound in time when the disk is slow but not busy, and whoever settles stands there until all is home. Four places settle:

| who | matters? |
|---|---|
| the next `linux` command (`mod.rs:383`) | no: it should wait |
| the log's worker (`fs/removable.rs:196`) | little: the log on disk and the arrival of a stick wait meanwhile |
| **a sign-in** (`fs/users.rs:906` → `hung`, `mod.rs:964`), whose own comment says "never waited for" | yes, though rare: the worker is mostly there first |
| **Restart** (`power.rs:338`, `hung` again) | yes: `hung` is there to find out that a program may hold a disk's lock and to write nothing then. It now writes before it asks, and can wait for that very lock |

**FAULT, low. Cure: delete one line, `settle_left();` in `hung` (`mod.rs:964`).** The answer does not need it: `left_in_call` counts only those whose tasks are still there, and the worker settles anyway.
