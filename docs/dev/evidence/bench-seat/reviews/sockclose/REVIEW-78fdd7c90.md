# Review: exec-sockclose round 2, 3c41ae326..78fdd7c90 (branch 48f9cd707..78fdd7c90)

By reading only, by sha. Nothing built, run or pushed. Paths are under `unaos/crates/kernel/src/` at 78fdd7c90 unless said.
The wall gate was not run; its own `lex2` and `size_of` were applied to `git show` text to get sizes.

## Verdict
1. Push: YES.
2. Tree that boots on a real MacBook Pro: YES, WITH CONDITIONS: resolve the merge conflicts, and after exec-join write two larger wall rows (see Merge trials).
3. Real Pi 4: YES. The Pi image has no `net6` (first review; the feature lists were not re-read in full). `handle_clear` is the only changed code that image runs.
4. Real Orin: YES, WITH CONDITIONS: an attended boot; K9 cured, or written in the queue so that a failed `ping` is not misread; K10 written in the queue.
   By reading, the new task does not deadlock the Orin. The QEMU run is no evidence about preemption (K10, K11).

K1, K3, K4: answered, by reading. K2: answered for sockets; a file-handle remainder is queued (HANDLECLOSE2). K5: answered but for K12. K6: softened. K8: answered.

## Findings

### K9 MEDIUM (Orin): once a program has opened a socket, `net-tick` takes the replies that `ping` and `arp` wait for
`net6::ping` (net_phy.rs:1561) and `net6::arp` (net_phy.rs:1703) build an interface of their own and read the NIC's one receive ring directly.
They hold neither `STACK` nor any claim on the ring. Before this branch nothing else polled that ring on an idle aarch64 machine.
Now `net-tick` (net_tick.rs:75, net_phy.rs:1342) looks at the same ring on every pass, for the rest of the boot.
Case: a browser opens one page on the Orin and closes. The person types `ping 10.42.0.1`. The echo reply arrives; `net-tick` on core 0 pops it into the
persistent stack, which has no ICMP socket, and drops it. `ping` prints TIMEOUT, or loses some of its replies. `arp` on an address not yet known
prints NO REPLY the first time; the table did learn it, so the second try answers.
Cure: `ping` and `arp` hold `STACK` for each of their polls, or set a claim that `service_poll` respects (x86's `pump` makes one, smolnet.rs:198).

### K10 MEDIUM, OLD (Orin): a system call can spin for ever on `STACK`, and the QEMU lane cannot show it
`StackLock::lock` calls `rest()`. Where the timer is marked off, `rest()` is one spin (net_phy.rs:1115). A system call runs with interrupts masked.
A stock Orin image DOES preempt kernel tasks (`bsptick` + `bsprun` are on by default; gic.rs calls `timer_preempt`), while `is_live()` stays false.
Case: a kernel task in a DNS shell verb is inside `pump_until`'s poll, holding `STACK` with interrupts on. Its time slice ends. A program on the SAME
core makes a socket call: it spins, masked, for a holder that can never run again. That core is dead.
The comment at net_phy.rs:1113 ("without a tick no holder is switched out") is not so on that image.
Both functions are the same at 48f9cd707, so this branch did not make it. The builder knew the shape: `service_for` masks its own poll for this reason.
Cure: mask every kernel hold of `STACK` where `is_live()` is false, or let `rest()` yield there.

### K11 LOW: the two-thread test is weaker than its line says
- aarch64: `virt` has one program core and no preemption, and a system call runs masked. The two threads change places only at SYS_YIELD. The old
  `handle_clear` was never open to the other thread there, so `threads=1560/1560` on aarch64 would print with the old code too.
- x86: the second thread asks for a sibling core, 500 turns each. The shape is right, but the window is a few instructions wide, and RUNS.txt shows no
  failing run with the old `handle_clear`. The cure rests on reading, and by reading it is right.

### K12 LOW: programs' lookups are capped at 4 for all programs together, not per program
smolnet.rs `slot_for` / `LOOKUP_OWNER`, net_phy.rs `slot_for`. The kernel's four slots are safe now. But one program with four threads asking a silent
DNS server holds all four places; another program's lookup waits, then gets -EAGAIN. So DNS is counted to programs as a group, not to the program.
On an Orin that wait is a masked spin of up to 2 s (`rest()`, net_phy.rs `dns_lookup`).

### K13 LOW (x86): two threads receiving sockets at the limit can lose one
`sys_recv_for` asks `Sock::room` before it claims the deposit, and `reassign_owner` asks again after the deposit is consumed. The answer of the second
check is not used. Case: a program holds 5; two threads each receive a socket; both pass `room`; the second move is refused. That thread gets a handle
number that names nothing, and the socket stays with the sender. Nothing crashes. A single-threaded program is not affected.

### K14 LOW: `net-tick` on aarch64 never ends, and starts even with no network
`open_as` calls `service_tick` before it asks for a NIC (net_phy.rs:2013). With no NIC the task still starts and runs for the whole boot.
Where the timer is live it wakes every tick (4 ms), not at `NEXT_POLL_MS`. On an Orin core 0 already never sleeps (its `hlt` spins and the console pump is
always ready), so the cost there is one more task switch per round. No machine that is idle AND has had no socket call pays anything.

### K15 LOW: ledger text
SR10740 to SR10743 still end "aarch64 not run", beside SR10744 to SR10749, which say it ran in QEMU. SR10744 names the arm lane as a test of the thread cure (K11).
SR10749's "a wait that slept on it never came back" is right, but does not say the fault was there before the branch.

### K16 NOTE, OLD: two things aarch64 never does
- DHCP leases are not renewed on aarch64, with or without this branch: the persistent stack adopts the bring-up's address and has no DHCP client.
- The SNTP retry (60 s, 300 s, ...) has no caller there after bring-up: the 5 s call in main.rs:7080 is inside an x86-only function.

## Asked, in order

1. `net-tick`.
   - Once: `NET_TASK.swap` lets one racer spawn. It never ends, so there is no restart to get wrong. Priority NORMAL, stack 16 KiB (as a system call's), on core 0
     where the timer is off, else on the caller's core. The spawn allocates once, inside the first SYS_SOCKET; a failed allocation there stops the
     machine, as at any other spawn.
   - Locks: it only TRIES `STACK`, and holds it for one poll. On the Orin the poll is masked. Below it the RTL8168 path only tries its device lock, and the
     USB dongle's rings are held masked. So a preempted holder cannot trap it. No NIC interrupt handler takes `STACK` in what I read.
   - x86: nothing doubled. The round 1 call was compiled in no kernel and is removed. x86 keeps its one idle poll in `e1000::service_net`, and its
     `net-tick` task still starts from the render clock, not from a socket.
   - The kernel's own networking: on x86 DHCP renewal, SNTP and DNS do not depend on a program's socket. On aarch64 DNS polls for itself; see K16 for the rest.
2. main.rs:413, `set_not_live()` after `boot_virt::drop_to_el1`.
   - Where: inside `#[cfg(all(aarch64, not(pi), not(tegra)))]` and `gic::is_v3()`, and only without `virt_tick`. A Pi image and an Orin image do not
     contain the line. In practice: QEMU `virt` with GICv3.
   - It turns no timer off. The drop had already turned it off; the flag still said "live" from EL2. The line corrects the flag.
   - The Orin has had the same call since before this branch (main.rs:2744).
   - What hung: the older NET6 fixture, in its receive wait. `rest()` believed the flag and slept for a tick that never comes. `rest()` and that wait are the same at
     48f9cd707, so the hang is older than the branch and is not in the new task.
   - Does it hide a deadlock the Orin would meet: not one in `net-tick`. The Orin takes the same not-live branch. What `virt` lacks is preemption: K10.
3. K2: there is no table lock. The entry's own word (RESERVING) is the lock; wipe, then store 0. Every caller of `handle_clear` gets this. Row teardown still stores 0
   first, which is safe because no thread of the program is left. Remainder: two threads clearing one FILE handle, or REVOKE against a close, can still wipe a third
   thread's handle. HANDLECLOSE2 in the queue covers files; add REVOKE to it.
   K3: 40 places, shared by live and closing; a closing socket brings its own, so none is pushed out. Only a new socket makes room: a finished one goes, else one is
   reset and that reset is sent; if it cannot leave, the new socket is refused (-ENFILE). At a kill nothing polls, sleeps or allocates; work is bounded by 32 x 40
   steps. The FINs leave at the next poll. A reset that cannot leave within 1 s (no ARP answer) is dropped: the peer is not told in that one case.
   K4: -19 is `una_abi::ENODEV`. -23 and -24 are not in una-abi; the kernel already used them with these meanings on both arches (global table full, own table full).
   The crate is unchanged and UNA-ABI-ASK.md asks for the two lines. No ring-3 caller of SYS_ACCEPT was found, so its change breaks nobody I could see.
   A receive cut by a close is -EBADF on both arches. A connect cut the same way still says refused.
   K5: 24 for programs, 4 lookups, 4 kernel, 6 per program, counted from the table each time. A socket handed over counts at the receiver.
4. Wall rows: exactly four `raise` rows and two `mitem` rows are added; nothing else in the registry changed; each names sockets.
   The unit is bytes without comments and whitespace, so `git cat-file -s` cannot equal the ceilings.

   | file | `cat-file -s` | in the gate's unit | ceiling |
   |---|---|---|---|
   | smolnet.rs | 184509 | 67950 | 67950 |
   | arch/x86_64/syscall.rs | 2012281 | 613210 | 613210 |
   | arch/aarch64/syscall.rs | 1783601 | 565706 | 565706 |
   | tests.rs | 590221 | 315406 | 315406 |

   All four equal. `red=34` is the builder's number; I did not run the gate.
5. The NET6 fixture's FAIL is expected in that guest. It asks DNS at 10.0.2.3:53, which `restrict=on` does not answer, and it stops at the first verb that fails.
   So `recvfrom=false`, and the four TCP fields are false because they were never tried, not because they broke. The queue names it (NET6RECV).
   No run of it with an open network on this branch is recorded, so "still passes there" is not shown.
6. Guarded files: no change across the branch in player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs.
   e1000.rs: unchanged since the first review. What changed is the answer it is given: a closing connection now claims the ring for 750 ms of each second.
   New `unsafe` in round 2: the aarch64 witness's label block and its image slice; sound by reading. No new unwrap, expect or panic in the kernel.

## Merge trials (`git merge-tree`, base 48f9cd707 for both)
exec-join 5cd39ea6f, tree c3e0567cb:
- docs/dev/LEDGER.md: both sides add rows; keep both.
- unaos/scripts/kernelwall.registry: both sides touch neighbouring `raise` rows; keep join's rows and this branch's new ones.
  Then two of this branch's ceilings are too small for the merged files: arch/x86_64/syscall.rs is 613334 (+124), tests.rs is 317436 (+2030).
  smolnet.rs 67950 and arch/aarch64/syscall.rs 565640 fit.

exec-aetherload 62eea1e63, tree bd329e06d:
- docs/dev/LEDGER.md: both sides add rows; keep both.
- unaos/arroyo: both add a lane function and a `case` arm at the same two places; keep both, and mind the `;;` between the arms.

The merged trees were not built.

## Not read
smoltcp's source; the Wi-Fi drivers and the full RTL8168, virtio and USB network drivers (only their entry points and locks); the x86 scheduler's kill path;
the Pi's and the Orin's full feature lists; the wall gate's judge and its 34 findings; the serial logs and captures (only RUNS.txt); `tests netclock` beside the new
task; the other branches' own changes.
