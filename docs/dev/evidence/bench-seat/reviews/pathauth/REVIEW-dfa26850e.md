REVIEW: PASS WITH CONDITIONS

Confirm review of exec-pathauth, c10cdcc19..dfa26850e (code tip 23533599f). Read-only by sha; nothing built or run. "By reading" means no lane showed it.

No blocker stands: B1 and B2 are closed. Conditions 1 to 4 are to be fixed BEFORE the merge; each is small. Conditions 5 to 8 may be queued as rows.
Condition 1 is a defect I missed in the last review. It is not a regression: before this branch nothing ended Linux programs at logout. But the new box in SECURITY.md is ticked and is false for a whole class of programs.

BLOCKERS: none.

CONDITIONS BEFORE THE MERGE

1. A Linux program with threads outlives logout, and logout says it ended (point 4). By reading.
   Where: linuxabi/mod.rs end_for (1220-1251); proc.rs gc (131-137); thread.rs proc_reaped (406-412).
   Sequence:
   a. A person runs a threaded Linux program directly, then logs out. end_for calls only `i.kill.request()`, which is the leader's switch. Each other thread has its own switch (thread.rs 285-293).
   b. The leader is reaped. The scheduler's address-space "doom" does not reach the siblings: it finds the space through cr3_slot, and a Linux process's page root is its own frame (mod.rs 115), not a slot.
   c. gc keeps the process live, because proc_reaped needs every thread gone. run_inner loops while the root is live, up to its deadline: 600,000 ms for the typed command (mod.rs 979), unless Ctrl-C.
   d. end_for's walk filters on `!i.kill.is_reaped()`, so once the leader is reaped the process is no longer counted. left becomes 0, no "left=" line is printed, and the notice says the program was closed.
   Effect: the threads go on reading and writing as the OLD person, for up to ten minutes, while the next person is logged in. A threaded CHILD of a shell ends when the shell's run is torn down (thread::wait_all), so the case is a threaded root.
   The kill syscall already does it right: proc.rs 495-497 calls thread::kill_group beside kill.request().
   Smallest fix: call `thread::kill_group(i.pid)` beside `i.kill.request()` on every pass, and count a process as left while `i.is_live()` and it is not `thread::proc_reaped(&i)`. Drop the is_reaped filter.
   In the same function:
   - `i.lp.lock()` is a blocking spin, so the 2 s bound is not a bound if a syscall holds that lock. fd.rs 136 states the rule (never spin against a preempted holder). Use try_lock and count a miss as left.
   - The notice says "were closed" even when some were left. Return asked and left, and word it from left.
   Until a threaded program has been run through logout, SECURITY.md 1138 should read [ ], or name threaded programs as not run.

2. A leftover program of the closed session gets its unverified home back (B2's remaining gap). By reading.
   Where: users.rs logout, last lines: `home_unverified_set(None)`. The mark is also one slot, which the next login overwrites.
   Sequence: the judge could not decide A's home; A logs out; a program of A is still running (condition 1, or the 2 s bound); the mark is cleared; home_gate answers false; that program opens HOME/A by name.
   Smallest fix: in home_gate, turn own-home into the refusal when `linuxabi::principal_ended(principal)` too (x86 with linuxabi). The ended mark already lasts until that person's next login. session_begin must then run after the new login's mark is set.

3. The three sentences never reach the person: the glass cuts them (point 2, "is the person told"). By reading.
   Where: dialog.rs SORTED (660-668) has none of the new titles, so kind_of returns Info and notice() posts a TOAST. toast.rs keeps 24 characters of the title and 52 of the first line, and shows it for a few seconds (22-23, 44-56). No lane had a glass, so nothing showed this.
   What the person sees:
   - "Home folder not opened" / "Your home folder could not be checked, so it is not "
   - "Permissions could not be" / "UnaOS could not work out who this file belongs to, s"
   - "Home folder set aside" / "Deleting the account NAME did not finish, and its ho"
   - "Linux programs ended" / "2 Linux program(s) were closed when you logged out. "
   The loss warning and every "what to do" are gone.
   Smallest fix: add the first three titles to SORTED as Error, so they are dialogs. A dialog holds three lines of at most 64 characters, split by \n, and a 24-character title. Shorten "Linux programs ended" to fit 52 characters in one line. Add a pure check that each text fits its surface.

4. The sentences are not true on every road (point 3), and one road silently gives a fresh empty home.
   a. "Home folder not opened" is false on a native root. ensure_home_native's errors also set the mark and post it, but there the home is governed by owner rows and is still served. Post it on the FAT road only, or use another sentence there.
   b. Its advice is wrong when the cause is a parked home or a store that cannot be written: logging in again cannot help.
   c. "Permissions could not be checked" says "not opened or changed", but a stat or access probe can raise it too. It can also appear while someone types in search: video/filesearch.rs 516 calls open_read for each hit and does not hold QuietDoubts, though 23533599f says the name search is covered. Hold it there.
   d. "Home folder set aside" is false when the rename back worked and only the record write failed (delete_unpark_home, `!(back && rec)`): the home is then at HOME/<name>, not HOME/<parked>. Worse, the next login finds a home with no record, holds it as 00000000.NNN and makes a fresh empty home. That is the old condition 8 failure on this one road. Fix: write the record first, then rename; print the sentence only when the rename failed.
   e. "until it is put back" cannot be acted on: UnaOS has no tool that puts a parked home back. Say so, and queue the tool.
   f. "Ask the person who looks after this computer" sends the owner of a one-person machine to themselves. Say what to do instead.
   Suggested texts (dialog, three lines, each 64 characters or fewer):
     Home folder not opened
       Your home folder could not be checked, so it stays closed.
       Nothing in it was changed. Log out and log in to try again.
       If this comes back, the disk may need checking.
     File not opened
       UnaOS could not tell who this file belongs to.
       It was left as it is.
       An administrator of this computer can check it.
     Home folder set aside
       An account was not fully deleted. Its files are safe.
       They are in HOME/<parked> on the system disk.
       UnaOS cannot put them back by itself yet.
     Linux programs ended (toast, 52 or fewer)
       Closed at logout. Unsaved work in them is lost.

CONDITIONS THAT MAY BE QUEUED

5. One bounded retry at login (point 2). Closing the home on ANY ensure_home error is right: doubt refuses. But map_fat turns a transient Busy into the same Volume error as a bad disk, and ensure_home is not retried, so one busy moment locks the person out of their home until they log in again. A single short retry belongs here, because this branch creates the consequence: set the mark first, call ensure_home again once after a short wait, clear the mark only on Ok, and post the notice only after the second failure. If exec-blockbusy merges first, this can be dropped.

6. The instance half of B1 is exercised by nothing. No log contains "instance-gone"; the go-red broke only the fingerprint half. The instance check is what protects the SAME card pulled, changed on another computer and put back (same fingerprint, new instance), where a stale reap could free reused clusters. It is right by reading. Add a leg that detaches and attaches a pretend instance under a held pin, with its own go-red.

7. Queue rows:
   - Condition 8's over-refusal (point 3). A fresh store's first uid is random over 24 bits, so two stores agree by chance about once in 16.7 million pairs. Too rare to hold the merge. Smallest fix: put the store id in the parked name or in a small record beside it.
   - fat_begin_unlink, fat_slot_gone and fat_chain_gone match a pin by source and slot, with no fingerprint or instance. After a card swap, deleting a file on card Y can leave that file's clusters marked used on Y. Space is lost; no other file's data is touched.
   - A program started between end_for's return and the session closing is not ended: run_inner does not ask principal_ended.
   - QuietDoubts is one global counter: a real refusal on another CPU during a listing is not said.
   - SECURITY.md 1146 says "accepted by nobody yet". The coordinator's message says the seat accepted the listable-directory case: cite that decision, or keep the words if it is not recorded.

8. Still unrun, and correctly left open or said in the docs: everything on aarch64 (compile only), the lock screen with a card, a program that forks at logout, a real execve refusal, MAP_SHARED writeback at the kill, a file older than v6 in a home. Add: a threaded program at logout, and any notice on a glass.

WHAT I CHECKED

B1: closed. fat_now checks the instance, then the fingerprint, in every state, Orphan included. fat_reap checks both and drops the entry on a mismatch. The fingerprint is re-read from the medium. A byte-for-byte clone has the same fingerprint; accepted.

B2: closed for the session. home_gate wraps every kernel road that grants a boot-FAT home by name: both arches' open doors, the VFS read, and the store volume's HOME. The mark is set before ensure_home and cleared only on Ok. What remains is condition 2.

Conditions of the last review:
 1  met.
 2  met in code: the path reaches every write door, attributes and batches. No lane has a pre-v6 object, so the row rightly stays open. Search noise: 4c.
 3  met as far as the seat asked (point 1). Where the caller may not read the directory, present and absent answer alike, execve included. What remains is only in directories the caller may list: SYS_OPEN and stat answer differently for a name that the listing now hides. So "listable anyway" is true of the directory, not of that one name. I would accept it; the row should say it that way.
 4  met, with the unrun parts said.
 5  open, compile only, said.
 6  partly met: single-threaded programs end and their children are refused. Not threaded ones: condition 1.
 7  met (written).
 8  met on the main road; 4d is the road left.
 9  met (written).
 10 met (written).

Point 4 in one paragraph: with condition 1 fixed, a leftover at the 2 s bound acts as the OLD person. It cannot read the next person's private files, and volume binding refuses it on the next person's disks and cards. It can still use its own home, public files and /var/tmp until it dies. If the same person logs in again, session_begin lifts the mark and it may fork again.

New FAIL names, by reading only; no base-tree run of the two native/FAT lanes was in the logs I read:
 - PREEMPTAUDIT shed-kat: `control-late`, a helper on another CPU did not arrive within 1000 ms. The fixture uses only the xHCI loan. It also appears in the earlier log at 133ea643. Not this round.
 - DHCPRENEW no-reacquire: the emulated network gave no new lease in time. Also in the log at 133ea643; no shared code. Not this round.
 - SINKDRAIN staged=8 drained=9: one line from another CPU (`[lock] released-on-death`, the lock fixture's) landed in the count. The FAT lane's S5DRAIN failure has the same cause. The line is not from this change, but only a base run would prove the change does not shift the timing.

Lanes as logged at 23533599f: native holes=0 refused=37, FAT holes=0 refused=25, go-red holes=2 as intended.

Guarded files: none touched.
