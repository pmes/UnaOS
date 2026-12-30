# Re-review of exec-kernelhangs, 66d278c8a (code f5bff98af; previous review d6d5d0868)

**Verdict: PASS WITH CONDITIONS.** The two regressions and the lost-data finding of the last review are cured in the code I read. This round adds new problems. N1 to N3 should be fixed before landing; N4 to N8 can be fixed now or filed by name.

Reading by sha only: nothing built, run or booted. K = `unaos/crates/kernel/src`, L = `K/arch/x86_64/linuxabi`, U = `unaos/libs/fs/unafs/src/fs.rs`.

## New findings, worst first

### N1. After a refused flush the next save can overwrite the only tree a power cut would leave (F1's remainder)
- `U:1431-1455`: the root write is counted, `refmap.freeze()` makes the old tree's blocks free, and only then does `flush_landed` run. If it fails, nothing remembers that a flush is still owed.
- `decref` rewinds the allocation cursor to freed blocks (`refmap.rs:542`), so the next save is likely to reuse them soon. Its fresh blocks are written before its own barrier flush (`U:1297`, or the split write phase).
- The disk may still hold the new root only in its cache, and may write its cache out in any order. A power cut then leaves the old root on the medium, pointing at blocks that were overwritten.
- At base the same hole existed for a real flush error. It is now also reachable from a port that is only busy for more than 1.5 s (`K/drivers/block.rs:6020`), where base waited.
- `write_slot` failing on its read-back (`K/drivers/block.rs:3751`, `:4080`) leads to the same state: the unwind may read the new root back from the cache with no flush at all.
- **Smallest fix:** a `flush_owed` flag, set before `write_slot` and cleared by a flush that succeeds. While it is set, the next commit or stage flushes first and refuses if that fails. One host test: refuse the post-root flush, then assert that a flush comes before the next block write.

### N2. The write-back loop asks for every page again after its wait has run out, and no kill ends it
- `L/vm.rs:595-650`: when a page answers busy and `Wait::again` says stop, the loop goes on to the next page. Each remaining page is asked once more.
- One ask can spin up to the driver's bound (1.5 s on SATA and NVMe). A process may have tens of thousands of dirty pages, so the 30 s bound of F6 does not hold here.
- A kill does not cut it short: `again` answers false at once, the loop still visits every page, and `park_keeps` (`K/arch/x86_64/sched.rs:6530`, `:6819`) keeps the task from being reaped while its `Wait` lives. It ends, but logout's 2 s bound (`L/mod.rs:1288`) passes long before.
- `gc` has the same shape with `None` (`L/proc.rs:152`), and runs inside another program's blocked syscall (`L/mod.rs:634`). That program pays for the zombie's pages on every pass, and the 30 s bound is tested only between passes.
- **Smallest fix:** on the first busy answer that is not waited for, stop, put DIRTY back on this and all later pages, and return `Busy`.

### N3. A mapping whose file can never be written again can never be unmapped, and blocks execve
- `unmap_range` (`L/vm.rs:878`) and `execve` (`L/proc.rs:345`) refuse on any `Home::Lost`. That includes permanent answers: the stick was pulled (`K/fs/openobj.rs:408-410`), another medium is in the slot (`:416-418`), the object is gone (`:421`), or the right to write was withdrawn (`K/fs/vfs.rs:4739`).
- Effect: munmap, MAP_FIXED, mremap and execve answer EIO for the rest of the program's life. On Linux, munmap succeeds.
- **Smallest fix:** keep the pages only for `Busy`, a disk error or a full disk. For gone, other medium or denied, let the pages go and tell the person.

### N4. `snap drop` opens a volume that was latched read-only
- `snapshot_drop_enqueue` (`U:3630`) and `reclaim_drain` (`U:3696`) have no gate, and call `txn_unwind` on any error. If reads work, the reload replaces the poisoned map, so the volume takes writes again.
- `K/shell.rs:7792` reaches it, even with a generation that does not exist. `head` then says "Saving works again" on a disk that refused six writes.
- **Smallest fix:** `open_gate()?` first in both, and in `reclaim_enqueue` and `grow`.

### N5. One non-busy read error latches the system disk read-only until restart
- `K/fs/unafs.rs`, `writeheal::after` and `head`: any reload error that is not Busy goes straight to READ_ONLY. That includes `NotReady` from a USB disk being enumerated again, and one failed USB command. The crate still says a disk that "failed once, takes writes again" (`U:3480-3482`).
- **Smallest fix:** ask a few times with the existing backoff before latching, and treat `NotReady` as a pause.

### N6. Busyness can be counted as a refused write
- After a landed sector, `started_step` turns Busy into `Io` after 1.5 s, and `wrote` counts it (`K/fs/unafs.rs:308`, `:359`).
- `:359` also reads the global `TXN_BUSY`. The split write phase runs outside MOUNT, so a reader on another core can clear the flag (`:818`) between the latch and that read.
- `WRITE_ERR` is one flag for every `SdSectorDevice`, so an installer writing to another disk (`K/install/ahciroot.rs:123`) can also add to the system disk's count.
- Six in a row with no save between them makes this unlikely, not impossible.
- **Smallest fix:** classify from the error itself, keep a separate word for "busy after the sector landed", and count only the bound disk.

### N7. "File not saved" can show one person's file path to the next person
- `Home::tell` (`L/vm.rs:669`) posts the path with no check of whose session is on the glass. `run_inner` and `gc` can reach it up to 30 s after exit, so after logout.
- I did not trace whether the login screen holds such a dialog back.
- **Smallest fix:** show the path only if the process's `owner` is the live session; otherwise only the serial line.

### N8. Smaller
- `Home` keeps one path, so with several files lost the dialog names one and is silent about the rest.
- With the 64-slot scope table full, `park_plain` sleeps without `park_keep` (`K/drivers/block.rs:6085`), so F7's window stays open there.
- After exit the zombie keeps its frames and slots for up to 30 s. A program that forks in a loop on a busy disk can hold several times one process's share.

## The earlier findings
| | State | Where, and what is left |
|---|---|---|
| F1 | fixed | `U:1431-1455`, `U:1271-1276`, `U:1515-1521`; kernel `flush_landed` at `K/fs/unafs.rs:381`. No re-run. Left: N1 |
| F2 | fixed | `K/fs/unafs.rs:3431`: `clone()` in its own statement; the guard drops there |
| F3 | fixed | `L/vm.rs:878`, `:937`, `:853`; `L/remap.rs:95`, `:125`, `:129`; `L/proc.rs:152`, `:345`; `L/mod.rs:961`. Left: N2, N3 |
| F4 | fixed | `L/mod.rs:1267` reads `ProcInfo.owner`, outside `lp` |
| F5 | fixed | `K/drivers/nvme.rs:275-300`, `K/drivers/block.rs:6052`; the flush latches busy only before the root write |
| F6 | partly | `L/mod.rs:557`, `:602`: one clock per syscall; a faulting sibling sleeps (`L/vm.rs`, `Ask::Held`). Write-back escapes it: N2 |
| F7 | fixed | `K/arch/x86_64/sched.rs:6530`, `:6819`, except with a full table (N8) |
| F8 | fixed | `U:3497-3507` |
| F9 | fixed | `K/fs/unafs.rs:842`: `head` no longer restarts a read |
| F10 | fixed | 1 s to 60 s, then a latch; the crate's own retry is off in the kernel. Left: N4, N5 |
| F11 | mostly | cause-specific sentences at `L/vm.rs:371`; notices withdrawn at `K/video/dialog.rs:317`. See the sentences below |
| F12 | fixed | `L/vm.rs:620-627`: DIRTY cleared, flushed, then the bytes read. It relies on all threads sharing one core, as `L/thread.rs:7` states |
| F13 | mostly | see below |
| F14 | open | queued, as told |

F13 in detail:
- Fixed: `K/fs/openobj.rs:379`, `:416`, `:573`; `native_ino_err` and `native_ls_err` across `K/fs/vfs.rs`; `ldso.rs` `wants`, `load` and `note`; `L/sys.rs:189`, `:257`.
- Left: an unreadable inode lists as size 0 (now said on serial). Bytes taken from a pipe are still lost if the copy to the program then fails (`L/sys.rs:391`, `:400`); only the errno is better. `dlopen` returns failure and names the disk only on serial.

## The questions
- **(a) What is reported after the root write:** an error, never Busy. The commit is counted, RAM goes on from the new root, and nothing is run again. The caller is told the save failed, although it is probably there: a repeated create says "exists", and a program that appends again writes twice. No caller is told "durable" when the disk did not say so. The danger is to the volume, not the answer: N1.
- **(b) Rolled back or shadowed:** rolled back. The inode table is cut to the saved length and each changed entry is put back from `imap_undo` (`U:1128`, `U:1804`, cleared at `U:1438` and on reload); held blocks are dropped and the map is poisoned. I found no write to `imap` that skips the undo; the two `push` sites are covered by the cut. Open handles carry the inode id, so they read the last saved bytes and size. Their writes answer busy while paused, or an error when latched.
- **(c) Can ordinary busyness latch it:** a long USB loan, no. A refused claim is `Busy`, is not counted, and a busy reload only pauses. On SATA and NVMe there is the narrow road in N6. The likelier wrong latch is N5.
- **(d) What the exit wait holds, and memory:** the final wait (`L/mod.rs:961`) holds the dead process's own `lp`, no volume lock between asks, and blocks the `linux` verb's task for up to 30 s per process. `gc` waits for nothing but has N2's cost. Kept pages are not unbounded: a failed munmap adds none, and the per-process resident limit still applies (`L/vm.rs:335`, `:417`). That limit includes the whole shared pool, as before.
- **(e) Can a task now never be reaped:** I found no such case. The keep lasts only as long as the `Wait`; the kill probe stops the next sleep and the task ends at its next kill boundary. It can be long: N2.
- **(f) The allocator:** every take I found is inside `without_interrupts`: `alloc` and `dealloc` (`K/allocator.rs:63`, `:74`) and the census, tag and fixture sites (`:128`, `:187`, `:193`, `:478`, `:544`, `:561`, `:808`, `:982`, `:1155`). The exception is `init` at boot (`:104`). So a heap holder is not switched out, and the original defect's shape is absent there.
- **(g) New regressions:** N2, N3, N4, N5 and N7 come from this round. N1 is older but wider now.

## The four sentences
1. **"… reported an error. Nothing more can be saved to it until this computer is restarted …"** Untrue when N4 reopens the volume, when any remount does (for example after a task dies holding the commit ticket, `K/fs/unafs.rs:4135`), or when the six "errors" were busyness (N6).
2. **"… is busy and takes no changes right now. Files on it can still be opened …"** True for the state. While the disk stays busy an open may also be refused as busy, so "can still be opened" promises a little too much. The message leaves only when something next uses the volume after the pause step, up to 60 s after the disk is free.
3. **"Saving works again on UnaOS."** It is said after a good read of the saved state, not after a write, so it can be untrue on a disk that reads and refuses writes. Saying it after the first landed save would make it true.
4. **"A program ended, but its last changes to this file could not be written to the disk"** Literally true wherever I saw it reached, but it names one file when several were lost, and it can reach the wrong person (N7).

## Evidence
- The fixture lines in `rework.txt` match the account. Base and tip FAIL lists are now there; all lanes are still rc=1.
- MASKLOCK now builds the two-lock wait and goes red without the mask (stuck=8), with a stand-in for the volume lock.
- NLEPLAN and ZOOM fail at the tip and in neither base lane, and by the builder's own words neither was traced. NLEPLAN is red in all five lanes of this branch. They need a cause or an owner before this is called clean.
- F4, F5, F6, F7, F12 and F13 were type-checked only, as stated. The key-slot gate has no test.

## Not read
- The locks taken by the dialog code when `tell` posts from inside another caller's volume call.
- The heap fixtures beyond the takes listed, and aarch64 beyond the shared files.
- `grow`'s own unwind paths, and the FAT write path's mapping of a full disk.
