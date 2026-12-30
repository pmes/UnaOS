REVIEW: PASS WITH CONDITIONS

exec-maskedbind, round 2: c4739fd61..de2a95b2d (last code d83a33d16). Read by sha. No build, no run, nothing under /tmp.
Paths are under unaos/crates/kernel/src unless said. "aa/sys" = arch/aarch64/syscall.rs.

All seven items are built as asked, by reading. The conditions are about what the new mark does to a person's own file,
and about the merge with exec-readside (6a6bfefe1).

## Conditions, worst first

C1. A person can be locked out of their own file, with no way back from their account (aa/sys:28255-28280).
  - Table full. OWNED_FILES holds 16 rows (NOWNED, aa/sys:5373). With 16 in RAM, `install_native_row` returns false though
    the row IS on the volume and names the caller. Answer: EACCES, and the wire says "no owner row on the volume", which is
    false. At c4739fd61 such a file read as public. Judge from the row just read, or answer ENOSPC with true words.
  - Volume away. Every error but Busy falls to EACCES: NoVolume, NoStorage, a volume still locked (KeyRequired), a read
    error. A UnaFS part that is formatted again or lost while the FAT part stays closes every marked file for ever.
    `persist_owner` (:28227) already decided that a machine with no volume should not close files; `rowless` does not follow.
    A locked volume should say "not now" (EAGAIN) and an I/O error EIO.
  - Row lost, mark kept (power cut between the two, long rename in C2): closed for ever.
  - Who still opens it: asid 0 (kernel shell, file browser), or another OS. Copying it there makes a new, unmarked file.
    No verb clears the mark or gives the file an owner. Add one for the administrator (clear the mark, or own it again).
    Closing is the right default; closing with no way back is not.

C2. The mark and the row do not travel together.
  - Rename to a long name (fs/fat.rs:6528, template write ~:5812): byte 12 is carried, but the entry usually takes new slots.
    The row is keyed by the old slot. Result: owner locked out. Before this round the file became public instead.
  - Move to another directory (fs/fat.rs:3795): new zeroed entry, mark gone. Truncate to 0 or whole-file replace through the
    path table: delete then create, mark gone. Result: public. This is the old hole, still open.
  - 8.3 rename in place (fs/fat.rs:3711): keeps slot and mark. Good.
  - FAT writes through the path table are kernel-side, so these are shell and file browser roads, not program roads.
  - FATREPLACE (in exec-readside, fs/fat/replace.rs:85-91): its swap over an existing file rewrites cluster, size and time
    in the same slot, so byte 12 is kept, and it re-keys the row's cluster (:2467). Good. Its create of a new entry zeroes
    all 32 bytes (:1092). Its truncate to 0 clears the row, then creates: mark and owner both gone.
  Rule to write down: whoever moves a slot moves the row with it, or refuses.

C3. The merge with exec-readside has one trap that compiles. This branch's busy word is `BUSY = "unafs-busy"`
  (fs/vfs.rs:4121). Readside's is `Backend("busy")` (its fs/vfs.rs:4208). If readside's error mapping wins and this branch's
  tests on BUSY stay, they never match: linuxabi/sys.rs:134 and :154, linuxabi/vm.rs:431, prefs.rs:352, the locate at
  fs/vfs.rs:3952. A busy volume is then EIO or SIGBUS at once, with no wait, and the locate no longer answers Busy.
  Keep ONE constant, value "busy". Readside also has a one-wait rule (its fs/vfs.rs:4193 on): the 5 s wait in linuxabi must
  not sit on top of its wait. `git merge-tree` reports content conflicts in 21 code files and 2 docs, prefs.rs among them.

C4. prefs.rs in the merge: take readside's file whole; drop this branch's UNREAD / UNREAD_OLD / `load_unread`. Two hold
  mechanisms must not both stay. Readside is the better one: it holds per domain, keeps a change made while unread and
  saves it later (`keep` 2755, `kept_flush` 2805). Here such a change is refused on save and lost when the load succeeds.
  The merge must still have: absent = NoSuchPath only (readside treats NoSuchVolume as a refusal, stricter, keep that);
  the no-`/` rule in `store_mt` (already there); `machine_mirror` stopping on a refused read; the change notices after a late
  load (`reload_post`, seen there); and the re-ask of decisions while unread (here prefs.rs:1629; readside has the flag but not this line; its kept changes may cover it: check).

C5. None of the busy roads changed after the first review has been run (runs.txt says so): rowless, owed rows, the bind give-up,
  login-submit on a real login. Owed before metal: one run of rowless with the row present, absent, and with the table full.

## (4) The mark: the questions
- Is 0x40 of byte 12 free? In the tree, yes: only fs/fat.rs:7104-7131 reads or sets it. Outside the tree the following is
  from my own knowledge, not looked up. The FAT spec says "reserved, set to 0". Windows and Linux vfat use 0x08 and 0x10;
  Windows' encryption on FAT uses 0x01 and 0x02. DR-DOS family systems used high bits of this byte. I know of no fsck
  that resets it, but I tried none.
- Another OS: editing in place keeps the byte; a copy, or a rename that makes a new entry, normally drops it. The file is
  then unmarked, and with no row at its slot it is public here.
- Recycled slots: every create zeroes the entry (fs/fat.rs:3381), so a new file never inherits a mark.
- Planted mark: no program can set byte 12 through a file call. Someone who edits the card elsewhere can close a root file to
  accounts. The kernel's own loads are asid 0 and unaffected. A stick is reached by path, where the mark is not read: no
  effect. I found no crash road.
- "Closed to every account" is not whole. SYS_PATH_READ on aarch64 (aa/sys ~:26296, selfdiag path_fulfil) reads /boot/NAME
  from a backend set world-readable (fs/bootdisk.rs:1550, fs/vfs.rs:1414); neither row nor mark is asked. OLD hole, not this
  branch's, but any program can read an owned root file that way. Queue it.
- Gates seen: sys_open :9104, cat :22770, cp :22817, write :22923, rm :23112, mv :23182. sys_unlink works from an open handle.

## (2) bus write (aa/sys:22905-23100)
- As asked: the new file is laid beside; the old one stands until one namespace hold swaps them.
- Name `~BWxxxx.TMP`, counter from 0 at each boot, 16 tries, a taken name is skipped. No collision harm. With 16 or more
  leftovers in a row a call says EEXIST; the next call moves on.
- Leftovers after a crash are never swept. Each keeps its bytes and its row. A boot sweep is owed.
- The 8.3 refusal comes before anything is touched. Good; the old code could lose the file here.
- New limit: the laid file needs its own row. With 16 owned files every rewrite now answers ENOSPC; it worked before.
  It also needs room for both copies. The old file stands in both cases.
- Power cut after the old row is cleared and before the swap: old file marked with no row, closed to its owner; the new
  content is there under the `~BW` name. Cut between delete and rename: the content is only under the `~BW` name.

## (3) Linux ABI
- O_TRUNC "in place" is true on UnaFS only: same inode, same owner rows, one transaction, an error leaves the old file.
- On FAT, `truncate(0)` is still delete then create (fs/vfs.rs FatBackend::truncate): a failure half-way loses the name,
  as before. The commit's words should say so.
- Inode identity: `st_ino` is a hash of the path, so no program sees a change.
- A reader holding the old file: a descriptor holds a path, not an inode, so it sees the emptied file, before and now.
  Linux does the same for O_TRUNC.
- SIGBUS on an unreadable page: right, and better than zeros. Busy is waited for up to 5 s first.
- msync errors: normal on Linux. munmap and mmap answering EIO or EAGAIN: not usual. Many programs ignore it and leak the range;
  on a disk that keeps failing the range cannot be unmapped until exit. Accept, but say it in the ABI notes.
- The 5 s wait can hold the program's descriptor lock; its other threads wait by yielding. No deadlock seen.

## (1) prefs, on this branch alone
Met. Absent, unread and refused text are three answers; a save is refused while unread. Small: an over-size legacy file
counts as absent and is not held.

## (5) Ring 3
Met as read. Lumen, Aether and Una make a new file or list only on ENOENT.

## (6) Bind latch (fs/unafs.rs:6828, :6842)
Met as read: the first to claim decides; a late task ends without publishing. Not seen to fire.

## (7) Stacks and PRINTSTACK
- login-submit 46,096 B + 5,776 for an interrupt = 51,872 of 65,536. Fine.
- status_tick 23,728 + 5,776 = 29,504 of 32,768: 3,264 B left on paper with an interrupt on top. Without one, 9,040 B: over the 6,144 floor (stacks.rs:43). Accept for
  now, name it in the queue. It is not a measured overrun.
- PRINTSTACK: the static reading is right. emit_src -> fbcon::_print (video/fbcon.rs:673) -> route_present -> composite is
  one call chain on the printer's stack. 21,280 B does not fit a 16 KiB stack.
- At run time it is mostly shut, and the finding should say so:
  * aarch64 desktop image WITHOUT `bootlog`: once the console is a window, `conquiet_held` (fbcon.rs:3011) returns before
    any drawing. Before the window exists there is nothing to composite.
  * with `livecon`: `present_deferred` (:2480) records the rows and returns; the render task draws.
  * it is OPEN on desktop + `bootlog` without `livecon`, and with both between the console window opening and the arm at
    video/desktop_firmware.rs:519. One more opening: the conquiet notice lifts the gate for one line, for every core
    (:3027-3033), normally on the boot core.
- Tasks over on paper there: every default 16 KiB aarch64 task that prints: rx-backstop, unafs-rebind, jobs-read, jobs-scan,
  jd2-*, veil-rebuild, close-owed, capstone and the fixtures. The 32 KiB ones (render, input, usb-pump, status-tick) fit the
  21,280 alone, but not on top of a deep frame.
- Has it been overrunning silently? I found no sign of it. Captures with [redzone] lines name u7-launch, m6g-loader and
  bg-user. The bg-user ones (orin28 render14-boot5) are on a boot where conquiet was dropping prints, so not this road.
  The absorber is 1 KiB and there is no guard page, so a single 5 KiB jump could miss it: absence of a line is weak evidence.
  I found no capture of a bootlog desktop without livecon with a stack census. That is the run to make, or refuse that build.

## Not read
The full conflict bodies; other OS sources; the feature list of each past metal image; ring 3 merges line by line.
