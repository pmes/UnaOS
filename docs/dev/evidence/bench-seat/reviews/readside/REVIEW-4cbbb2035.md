REVIEW: PASS WITH CONDITIONS

Tip 4cbbb2035 (last code f24c666e8), against 92dd07eea. Read by sha. Nothing built, nothing run. Run facts below are the
builder's (docs/dev/evidence/wave36-local/readside/readside12-runs.txt). Paths are under unaos/crates/kernel/src.

## Conditions

### N1 (bee0d3e29, new): a program killed during a name lookup can break DNS until reboot
- `SYS_RESOLVE` also goes through `smolnet::pump_until` (syscall.rs:29937 -> netring3.rs:44 -> smolnet.rs:1971 ->
  `stack_recvfrom`), so it now sleeps too. The commit message names only RECVFROM, CONNECT and SOCK_RECV.
- `resolve` opens a KERNEL-owned socket (`stack_open(usize::MAX)`), binds the fixed port 49260, and closes it after the wait.
- A task that is asked to die and goes to sleep is reaped where it sleeps (`park_blocked`, PARK_SLEEP arm -> `reap_killed`).
  Its stack is dropped without unwinding, so `stack_close` never runs. `free_row_sockets(row)` frees only sockets owned by the
  program's row, never `usize::MAX`. Before this commit the wait was a masked spin, so a kill waited for the syscall's end.
- Result: one of 4 socket slots (`NSOCK`) is lost, and it stays bound to 49260. smoltcp 0.14 gives a UDP datagram to the FIRST
  socket that accepts the port and stops, even when that socket's buffer is full (iface/interface/udp.rs:28-36,
  socket/udp.rs:477-529). When the leaked socket sits before the new one in the set, which is the usual case because slots are
  reused lowest first, it takes every later reply. Every later lookup then answers ENOENT until reboot.
- Trigger: close or kill a program within the up to 2 s of a lookup that is not answered at once. The Zenbook image line
  carries `netring3`.
- The `net_tick::scope` slot (1 of 8) is leaked the same way; that costs attribution only.
- Fix, either one: open the resolver's socket as the calling program's row, so its teardown frees it; or record the task id
  beside a kernel-owned socket and close it in `reap_killed`, next to `park_release_dead`. The second also covers a `shell-job`
  (killable) that is stopped inside a lookup, which could leak before this branch.

### N2 (aa6165a98): on the Pi the own pass is the NORMAL pass, it is masked, and it has no total bound (question b)
- On the Pi nothing else runs the pass regularly. `quarry::service` is reached there only from a strip press
  (arch/aarch64/syscall.rs:14350); main.rs:8898 is the Orin's and main.rs:9735 is x86. So `prefs::tick` does the login load,
  the delete watch, the damage watch, the re-read and the owed saves there, about every 3 s, in ONE masked stretch.
- "About 2 s" is not the bound. One claim refused under a mask on the microSD costs `MASKED_CLAIM_BUDGET_MS` = 2,600 ms
  (drivers/emmc2.rs:120). That is per read, and two loops do not stop at the first refusal:
  - `load_for`: every listed domain is read even after one was refused.
  - `watch_deleted`: one `stat` per domain; a refused `stat` moves on to the next. `damage_watch` also continues.
  With N settings files and a card that stays claimed, the core is masked about N x 2.6 s (10 files: about 26 s).
- The bad case needs no broken card. If the tick preempts a task on its own core that holds the card's loan, that task cannot
  run while the tick spins masked, so every read in the pass is refused after its full wait.
- On a healthy but slow card the cost is the sum of all the pass's reads, masked, instead of one read at a time.
- `reread` does stop at its first refusal, so it costs one wait.
- Fix: stop `load_for`, `watch_deleted` and `damage_watch` at the first refused read (the load then holds the rest as unread and
  the paced re-read asks again), and on aarch64 open the mask between steps, one domain per masked stretch.
- This does not touch x86. It is needed before a Pi image is flown.

## Earlier conditions
- **C1: met as built.** `admit` (prefs.rs:2853) reads the owner, the open session, the holds and the values together under KEPT,
  and is asked again after the SAVE_LOCK wait. The path comes from the same `Owner`. A save already past `admit` when the
  session ends still writes its own person's values to their own file. The delete watch, `revoke`, `unset`, `set` and its
  rollback, queued decisions, the migration and clamp saves, and the machine mirror all follow the owner.
- **C2: met as built.** `damage_watch` wants the same new bytes, or the same absence, on two passes; the re-read lifts the hold; kept
  changes for that file are dropped, and said. A damaged orphan `.new` reads as absent, so it does not loop.
- Card wording: "Changes are lost if you restart before that." Good.

## (c) A save neither admitted nor kept
I found no silent one.
- Not admitted because the session moved: `KernelPersist::save` asks `keep` again; `keep` answers Away and the change waits for
  its person's next load. `load_for` lays kept changes over the tree under the same lock, so a change made during the load is
  either in it or kept.
- Session moved twice between the two tries, 512 kept keys, or a user with no home: the save fails, the tree is rolled back, and
  the caller and the person are told.
- Kept changes are RAM and a restart loses them, as the card says.

## (a) Preemptible ring 3
The road is not new. Programs started by `run` and `bg`, Linux programs and ring-3 threads already ran with interrupts on. The
commit moves the fixtures, `SYS_SPAWN` children and u2-hello onto it. Read:
- Entry and exit: syscall entry masks (SFMASK); the user rsp is on the task's own kernel stack; first entry runs masked to
  `iretq`. The timer and IPI handlers swap GS on entry from ring 3. The xHCI, NIC and EHCI handlers show no per-CPU access in
  their own bodies (their driver halves were not read again).
- Per task: CR3, RSP0, the syscall stack and the FXSAVE image are all installed at the one dispatch site.
- Syscall bodies still run masked, so per-CPU state, window and bus syscalls and user copies see no new preemption, except in
  calls that sleep.
- Calls that now sleep: everything through `pump_until` (RECVFROM, CONNECT, SOCK_RECV, RESOLVE; SEND and ACCEPT have a 0 ms
  budget or a short one). STACK is released before the sleep, and I found no other lock held on these roads. User buffers are
  written after the wait through `copy_to_user`, which checks again.
- u2-hello (shared window, now preemptible): the U1 fixtures that share its stack are queued before it, so they do not
  interleave with it.
- WINX-7's gates wait for an observed park, so they do not depend on the old masking. Its comments, and those at syscall.rs:830,
  10392, 16382 and 20521, still say ring 3 is cooperative.
- Weaker witness: U3.5 counts ring-3 timer interrupts on the whole machine, so another preemptible fixture can now supply them.
  Its co-task and resume checks still carry the verdict.

## Follow-ups (not blocking)
- F1, there before, easier to hit now: the pump checks after each wait only that the socket slot is in use, not its generation. If one
  thread closes the socket while another waits in a receive, and another program opens one in that slot, the waiter can read
  the other program's data. Carry the generation into the pump.
- F2, there before, easier to hit now: two lookups at once share port 49260 and one fixed transaction id, and `net_dns::parse_a` does not
  check the name in the answer. One program can get the other's address, or none. Use a port and id per lookup, or one lookup at a time.
- F3: `ONE_OP` (fs/trash.rs:539) is a bare flag. A killable `shell-job` reaped inside a Trash operation leaves it set, and every
  Trash operation is refused until reboot. Today only the Trash tests take that road. Store the task id and release it in
  `reap_killed`.
- F4: the commit's list of calls that sleep should name RESOLVE.

## Runs
- PREFSLATE PASS in LATE12 and HOG12. BLKBUSY-FX PASS in LATE12; in HOG12 leg W failed on a boot-wide counter, fixed in f24c666e8
  and not run since.
- Owed: U9x and the later storage fixtures have not run since the spawn change. By reading I expect no change there. The own
  pass (`service from=own-pass`) has never run on any image, which matters for N2.

## Fit to land?
Yes for x86 once N1 is in. N2 before a Pi image is flown.
