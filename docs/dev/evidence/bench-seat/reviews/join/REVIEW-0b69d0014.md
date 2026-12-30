# REVIEW 0b69d0014 (exec-join)

Delta: `9a55caa4b..0b69d0014`, read by sha. Nothing was built, booted or run. Boot results are the ledger's, not mine.
Paths are under `unaos/crates/kernel/src` unless they say otherwise. `linuxabi/` is `arch/x86_64/linuxabi/`.

## Verdict

**This tip may go to the remote.** I found nothing that exposes a file or makes the tip worse than the last one. One
medium finding stays: F70, two calls that F66's fix did not reach. It has F66's effect and the same way out, Restart.

The last boot (abc5ee907) had PATHAUTH, LOGINCLOSING, LOGIN-CONTROL and LOGIN-SCREEN red. The ledger puts this down to
the legs themselves; the corrected legs are type-checked and **have not been run** (LONGCALLLEG).

| item | state |
|---|---|
| F66 long call with no kill check | partly: the read, write, resize and mapping roads are closed by reading; `getdents` and freeing a big FAT file are not (F70) |
| F67 exited leader, live thread | closed by reading: `still_there` asks every task, in `end_for` and in `wait_left`. No leg |
| F68 `login` over an open session | closed by reading: right password first, then Log Out by the menu's road, then the sign-in. Not run |
| F69 words for the refused person | closed by reading, with F71. The sentences have not been seen on a screen |

## (1) Calls still without a kill check

| call | state |
|---|---|
| `readv`, `writev`, `write`, `pwrite64`, `sendfile`, console | stop between pieces |
| `read`, `pread64` | at most 1 MiB, one piece |
| `ftruncate`, `truncate`, `fallocate` growing | stop every 1 MiB |
| MAP_POPULATE, `fork`, `msync`, `munmap`, `fsync` | stop between pages |
| `poll`, `epoll_wait`, `getrandom`, local sockets | capped at 256, 1,024, 4 KiB and 64 KiB |
| `copy_file_range`, `preadv`, `pwritev`, `select` | I saw no arm for them |
| **`getdents64`** | **no check: F70 a** |
| **`unlink`, open with O_TRUNC, a rename over a file, on a FAT** | **no check: F70 b** |

### F70 (medium): two calls still run long with no look at the kill

**a. `getdents64`** (`linuxabi/sys.rs:588`). One call fills up to 64 KiB, about 2,700 short names. For **each** name it calls
`ino_of`, which builds a mount table and looks the path up on the disk (`fs/openobj.rs:648`). On a FAT each lookup scans
the folder. At 10 ms a lookup one call is 27 s; in a very large folder each lookup costs more. A person can make such a
folder. **Fix:** in the loop, stop when the kill is armed; `pause()` every few names.

**b. Freeing a FAT chain** (`fs/fat.rs:4076`). `free_chain` changes one cluster at a time, and each change reads and
writes a sector in every FAT copy (`:2376`). For a 1 GiB file with 4 KiB clusters and two copies that is 262,144 steps
of four transfers: about 17 minutes at 1 ms a transfer, about 2 minutes with 32 KiB clusters. This needs no bad intent:
deleting a film on one's own stick from a Linux program and then logging out is enough.
**Fix:** collect the chain's entries per FAT sector and write each sector once, 128 entries at a time on FAT32. That cuts
the work by up to 128. A kill check between sectors is possible too: the comment at `:4087` calls clusters left over
after the name is gone harmless.

The times are sums, not measurements. SR10523 says "every Linux call whose loop is bounded only by a size the caller
gives"; these two are bounded by what is on the disk. The row should name them.

### Is a stopped write told as saved?

**No, by reading.** The program is killed before it sees the short count, so nothing acts on it. The file keeps the part
that was written, as after any kill. A stopped `fsync` or `msync` answers an error, and its pages stay changed for the
Log Out to write, or to tell as "File not saved". The Log Out notice says unsaved work is lost.

### F72 (low): a stopped shrink can lose the whole file

`rewrite` (`linuxabi/sys3.rs:271`) reads the kept part, empties the file and writes the part back. Its comment and SR10523
say the writing goes to its end. It does not when the disk answers busy: with the kill armed `Wait::again` stops at once,
`put` returns, and the file stays empty or cut. The bytes were only in memory. It is reached only on a volume that refuses
to shrink a file in place; an open FAT file refuses the shrink instead (`openobj.rs:512`). The older code had the same gap.
**Fix:** in the write-back after the emptying, wait for a busy disk without regard to the kill, within a bound.

## (2) Deliberate lockout

**Still possible, through F70**, by an ordinary person and until the calls end or someone restarts. Up to 16 processes can
each have one under way. Many processes or threads alone are not a road: each stops at its next piece, and a waiting one
is woken or retired. A task that sleeps for the disk with its process lock held is kept until it gives the lock back, and
its next probe ends the wait. A slow disk holds one request per task.

## (4) The login screen

- **Password:** dropped in every refused case I read (`apply_user`, `apply_create`, `apply_setpw`).
- **Restart:** reachable by Tab and by a press; the form does not block it. While a call hangs, the settings, the owed
  directory entry and the boot witness are not written first, so they cannot hold it up.
- **Fit:** two lines of 33 characters at most in a 392-point width. The leg that measures it has not passed yet.
- **A person who never tried:** the sentence is chosen only by a sign-in with the right password. It then stays on the
  form until the next try, or until a name is picked. So the next person at the screen can see it, and it may be out of
  date by then. It names nobody.

### F71 (low): "cannot close. Restart" can be said while the session is closing

`HUNG_MS` is 30 s, counted from the Log Out. A first try 30 s after it gets the final sentence at once. The USB driver gives
a dead disk up only after 45 s of waits (`drivers/xhci/mod.rs:1253`), and F70 b can run for minutes. Someone is then told to
restart in the middle of a write that would have ended.
**Fix:** a bound above 45 s, and clear the sentence when `hung()` turns false.

### F73 (low): Restart still writes one file while a call hangs

`prelude` says nothing more is written, then calls `note_user_shutdown` outside the `hung()` guard (`power.rs:338`). With an
update staged it writes `SHUTDOWN.REC` (`install/abimage.rs:346`); otherwise it only reads. Only in `installdemo` builds.
`hung()` also covers only closed sessions: Restart from an open session with a hanging program still does every write.
**Fix:** put the call behind the same guard.

## (5) APPOWNEARLY

**The cure is right for the fault it names.** A choice is made only when the settings in memory are the present person's,
and a press in the list is kept until then. It is dropped if the session changes.

### F74 (low): the File Types list does heavy work while it waits

`view_service` (`fs/assoc.rs:727`) builds a mount table before it asks `loaded_now()`, and then owes itself again. So it
builds one on every pass until the settings are read. If they cannot be read (`load_missed`) this does not end, and the
list is never filled; before, it showed the machine's apps.
**Fix:** ask `loaded_now()` first, and after a bound fill the list without the person's choices.

## Not read

The UnaFS truncate and unlink inside the library; the `execve` and loader roads beyond the diff; whether a real disk
reaches the times in F70.
