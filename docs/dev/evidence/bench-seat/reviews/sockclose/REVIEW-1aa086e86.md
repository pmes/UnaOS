# Review: exec-sockclose round 3, 78fdd7c90..1aa086e86 (branch 48f9cd707..1aa086e86)

By reading only, by sha. Nothing built, run or pushed. Paths are under `unaos/crates/kernel/src/` at 1aa086e86 unless said.
The wall gate was not run; its own `lex2` and `size_of` were applied to `git show` text to get sizes. Run results are the builder's (RUNS.txt).

## Verdict
1. Push as the final tip: YES. No finding here needs another round.
2. Tree that boots on a real MacBook Pro: YES, WITH CONDITIONS: resolve the merge conflicts below, and write two larger wall rows after exec-join.
   The x86 change is small: lookups counted per program, and the socket hand-over. `net6`, `ping` and the new masking are not in an x86 image.
3. Real Pi 4: YES. `net6` is not in the Pi image (feature lists not re-read in full), so `pump_until` and `net-tick` are not there.
4. Real Orin: YES, WITH CONDITIONS: an attended boot, and the bench told of K17 (a false TIMEOUT line from `ping`) and of STACKSPIN, which is still open.

K9: cured but for K17. K11, K12, K13, K14, K15: answered. K10, K16: queued; the K10 row points at the wrong line (K18).

## Findings

### K17 LOW (Orin): `pump_until` can overlook a reply that another task's poll has already brought in
net_phy.rs:1303-1328. The check runs on the first pass, when a poll is due, or after `rest()` SLEPT (`first |= rest()`).
Where no tick is live `rest()` never sleeps and returns false. If `net-tick` polls first, the reply is in the probe's socket, the ring is empty,
and the next poll is up to `IDLE_POLL_MS` (1 s) away. The waiter does not look until then, and it does not look once more at its deadline.
Case: a program on the Orin has a socket open. The person types `ping 8.8.8.8` (4 echoes, 500 ms each). Core 0 preempts the shell's task
(`QUANTUM_TICKS` = 3, about 12 ms), the echo reply arrives, `net-tick` polls it in. `ping` prints `seq=1 ... TIMEOUT` after 500 ms, then finds the
same reply at once and prints it with `rtt_ms=500`. The final count is normally still 4/4. `arp`, and the kernel's `dns` and SNTP waits, answer up to 1 s late.
The reply is not lost and not delivered twice; the TIMEOUT line and the time are wrong.
The rule is older than the branch; what is new is that `net-tick` polls beside `ping`. Programs are not hit on the Orin by what I read: only
core 0 is marked for them (main.rs:2770), and their calls run masked there, so `net-tick` cannot run inside the wait.
The lane counts replies, not TIMEOUT lines, so `ping=20/20` does not show this.
Cure: remember `POLLS` and check again when it has moved, and check once at the deadline.

### K18 LOW: the STACKSPIN row names the Pi's switch, not the Orin's
docs/dev/QUEUE.md:659 says the switch is `arch/aarch64/gic.rs:939`. That line is in the GICv2 handler under `feature = "baremetal"`, which is the Pi.
The Orin's is gic.rs:981, in `handle_irq_v3`, under `tegra` + `bsprun`. A seat that starts from 939 will read code the Orin does not run.
The list of holds left also misses `lookup_bind` (1961), `close_own` (2112), `recv` (2386), `listen` (2771), `listen_port_of` (2802),
`sock_use` (1394), `sock_valid` (2094) and the unmasked `service_poll` in `tests netclock` (2689). The cure named (inside `StackLock`) covers the locks,
if it covers `try_lock` too.

### K19 LOW (Orin): `arp` on an unknown address makes the whole stack forget its neighbours
net_phy.rs:1764 calls `update_ip_addrs`, and smoltcp then flushes its entire neighbour cache, the gateway included. smoltcp sends one ARP request per second for
all addresses together. Case: a page is loading; the person types `arp 10.42.0.77`, a host that is off. The request for .77 may use the one
allowed slot, and the page's connection waits about a second or two before the gateway is asked for again. TCP recovers. Nothing is lost for good.

### K20 NOTE (Orin): how long one masked hold can be
One hold is one `iface.poll` and one check. smoltcp drains the receive ring until it is empty, with no count, and then sends. Each frame sent on the
RTL8168 waits up to 5 ms for the card (rtl8168_tegra.rs, `TX_WAIT_MS`), so a dead link with many busy sockets can hold interrupts off on
that core for tens of milliseconds or more; some driver lines print there too. It is bounded for sending, not strictly for receiving under a flood.
System calls and `net-tick` already polled this way; new are the kernel tasks' waits. No reason to hold the branch.

### K21 NOTE (aarch64): `net-tick` is now allocated each time it restarts
Before, once a boot; now at a program's first socket after 10 quiet seconds, inside the masked SYS_SOCKET, with the ordinary infallible spawn.
A machine with no memory left has more chances to stop there. The stack is freed when the task ends (sched.rs:5607).

## Asked, in order

1. `pump_until`.
   - Both arches: the change is in `net_phy.rs` `net6`, which is aarch64 only. x86 has its own `pump_until` in smolnet.rs; it is unchanged.
   - Masked: interrupts on this core, therefore also preemption. From before `STACK.try_lock` to after its release: one gated poll and one check.
     `rest()` and the deadline test are outside. The guard goes before the mask in every exit, `return` and `?` included. An inner mask restores the outer state.
   - Inside: it polls the device (K20). It does not wait for `STACK`, and the RTL8168's lock is only tried. I found no heap allocation: all storage is static.
   - "No tick is live" is `timer::is_live()`, one flag for the machine, read at each hold. False on a real Orin after main.rs:2744, on QEMU `virt` without
     `virt_tick`, and on QEMU raspi4b. True on a real Pi 4 (no `net6` there). A MacBook Pro does not compile the code. So the Orin is the only real machine.
   - Deadlock: none found. No NIC interrupt handler takes `STACK` in what I read. Against `net-tick` on another core both sides only try, and release between tries.
   - Callers:

     | caller | runs as | change |
     |---|---|---|
     | `ping` (two waits), `arp` | shell task | new callers, masked on the Orin |
     | `dns_lookup`, for the `dns` verb and SNTP | kernel task | holds now masked on the Orin |
     | `sendto`, `recvfrom`, for SNTP | kernel task or bring-up | the same; at bring-up the flag is still live, so no mask |
     | `connect`, from tests.rs | kernel task | the same |
     | SYS_RESOLVE, SENDTO, RECVFROM, CONNECT, SEND, RECV, ACCEPT | system call | none, already masked |
     | the `virt` NET6 fixture | bring-up | none on metal |

     DHCP at boot does not use it (`dhcp_or_static` has its own interface). No other kernel fetcher on aarch64 was found.
   - K10: LESS likely. The longest and most frequent kernel holds can no longer be switched out. It is not gone: K18's list. `ping` and `arp` hold `STACK` where they
     did not before, always masked, so they add no new case.
2. K9's cure. The persistent stack is now the only reader of the ring after bring-up. The two verbs share one ICMP socket, one verb at a time, with an id and an end time.
   A verb that is killed leaves the socket, and the next one removes it after at most 2.5 s; a verb that lost it gets nothing and touches nothing.
   Queue: 8 packets and 256 bytes each way, static; more is dropped. Budget 2 s for each verb after it has the probe. The set has one place more for it, so `add` always fits.
   Old and unchanged: a reply is matched by identifier only, not by sender, so a late answer to the last `ping` can count for this one.
3. K12: counted from the table each time, so nothing can drift. x86: the owner is `LOOKUP_OWNER + row`; closed on every path of `lookup`, and by the reaper through
   `KERNEL_TID` if the task is killed. aarch64: the owner is the program, so its end frees them. All programs together stop at 28, sockets and lookups.
   K13: the limit and the move are in one hold of x86's `STACK`, before the deposit is consumed. A refusal clears the empty entry and puts the deposit back. The claimed
   time has no sleep in it. The loop in `sys_recv_for` cannot spin: `room` sleeps when the lock is busy and answers -EMFILE when the program is full.
   K14: the opener puts the socket in the table under `STACK`, releases it, then swaps `TICKING` to true. The task stores `TICKING` false, then asks the table under `STACK`.
   If the opener's swap saw true, it came before the store, so the task sees the socket and goes on. If it saw false, it starts a new task. If both, the task sees
   true at its own swap and returns. By reading no start is lost, and two tasks do not stay. A closing connection counts as in use.
   K11: the new handle test runs two cores on one entry; RUNS.txt shows it failing with the old order planted. K15: the ledger lines now say what ran where.
4. Wall. Three rows change and nothing else; all three are this branch's own socket rows; the deltas from the row above are right.
   The unit is bytes without comments and whitespace, so `git cat-file -s` is not equal and cannot be.

   | file | `cat-file -s` | in the gate's unit | ceiling |
   |---|---|---|---|
   | smolnet.rs | 186733 | 69189 | 69189 |
   | arch/x86_64/syscall.rs | 2012575 | 613431 | 613431 |
   | arch/aarch64/syscall.rs | 1788327 | 568581 | 568581 |

   net_phy.rs and net_tick.rs became smaller. `red=34` is the builder's number.
5. Queue rows. ARMLEASE: enough to act on. STACKSPIN: the case and the cure are there; the switch line is wrong (K18). HANDLECLOSE2 now names REVOKE.
6. Whole branch. No change across 48f9cd707..1aa086e86 in keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs; no file named exactly player.rs was found at the
   tip, and none that ends so changed. e1000.rs: unchanged since the first review. New `unsafe` in this round: one, the probe's buffers (net_phy.rs:1617); sound by
   reading, because the last probe socket is removed under `STACK` before the buffers are borrowed again. No new unwrap, expect or panic.

## Merge trials (`git merge-tree`)
exec-join 5cd39ea6f, base 48f9cd707, tree 79d2d2706:
- docs/dev/LEDGER.md: both sides add rows; keep both.
- unaos/scripts/kernelwall.registry: neighbouring `raise` rows; keep join's rows and this branch's own.
  Then two ceilings are too small for the merged files: arch/x86_64/syscall.rs is 613555 (+124), tests.rs is 317436. smolnet.rs 69189 and arch/aarch64/syscall.rs 568515 fit.

exec-aetherload 7088ddadc, base 78fdd7c90, tree 3e592537e:
- docs/dev/LEDGER.md: SR10740 to SR10744 stand on both sides; take this branch's text for them and keep aetherload's other rows. "Keep both" would give each of the five twice.
  No other conflict; the registry merges by itself.

The merged trees were not built.

## Not read
The full USB network and xHCI paths under a poll, and the virtio driver (entry points and locks only); most of smoltcp (read: poll, egress, neighbour rate limit, ICMP send);
the x86 scheduler's kill path; which core the Orin's shell task gets on a given boot; the Pi's and the Orin's full feature lists; the wall gate's judge and its 34 findings;
the serial logs and captures (only RUNS.txt); the other branches' own changes; arroyo and the lane script (unchanged in this round).
