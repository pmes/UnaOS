# REVIEW — exec-netlock a7b30dceb (base 0c22c655d)

Verdict: PASS WITH CONDITIONS (1 to 4 below).

Method: reading by sha only. Nothing was built, run or booted, so every behaviour statement here is an inference from
source. K = `unaos/crates/kernel/src`, lines are the tip's.

The design answers the reported hang. On x86 I found no path left that spins masked for `NET_DEVICE` or `STACK` behind a
switched-out holder on the same core. The deferred teardown does not hand a dead program's socket to a new one. The
conditions are one new leak, two evidence gaps and one audio latency.

## Conditions, worst first

### 1. A program killed while receiving a socket capability loses an inbox slot for good (NEW with this change, x86)

- Path: `sys_recv` claims the inbox slot (`XFER_SLOT_TX = HANDLE_RESERVING`, K/arch/x86_64/syscall.rs:14098), then calls
  `xfer_socket_migrate` (:14148) -> `smolnet::reassign_owner` -> `STACK.lock()` (K/smolnet.rs:1115). The slot is
  released only after that (:14155).
- Before: that lock was a masked spin, so the section could not be left half way. Now a busy lock SLEEPS
  (K/smolnet.rs:587). A sleep is a kill boundary: `park_blocked` reaps an armed task where it parks
  (K/arch/x86_64/sched.rs:6819-6821) and no frame of it runs again.
- Result: teardown's `clear_xfer_inbox_row` skips a slot in `HANDLE_RESERVING` (syscall.rs:13900), on the ground that a
  live sender will retract it. Here the claimant was the dead receiver, so nobody does. The slot stays reserved for every
  later program in that row. There are 4 per row (`NXFER`, :13798); four such kills end capability transfer to that row
  until reboot.
- The record and the derivation node are not lost: the handle already carries both (:14136-14137) and the row wipe frees them.
- Needs: a kill while `STACK` is contended inside this one call. Rare, permanent, silent.
- Smallest fix: read the sender out of the record, call `xfer_slot_release(row, k)`, and only then `xfer_socket_migrate`
  and `handle_set`. From there on everything is owned by the handle row, which teardown clears.
- `StackLock::lock` has the same property for every caller. Its comment (K/smolnet.rs:573-578) should also say: hold no
  half-made state across it that only the caller can undo. I read the other system-call callers in smolnet.rs and found
  this one only.

### 2. The final code has no full lane, and its last change is not local to the fixture

- README "Clean lane": the whole `./arroyo test 900` gave NETLOCK FAIL (`gone_ms=2000`). README "Not run" says that lane
  ran before the last change to `pump_until`. The PASS (`gone_ms=22`) is from a hand-driven `test-zenbook` lane whose own
  rc was 1.
- The last change (`slept`, K/smolnet.rs:739-743) alters every x86 pump on a task: UDP and TCP receive, connect, accept,
  the send kick, and the DHCP wait. Each now takes `STACK` and runs its check every tick instead of only when a poll is due.
- By reading, the checks tolerate that (`dhcp_event`, `peel_and_rearm` and the receive closures are safe to repeat), and it
  gets a reply that another task's poll brought in sooner. The cost is 1 kHz of short holds per waiter, so
  `service_poll`'s single try (:775) misses more often and goes on its next pass.
- Condition: one unattended `./arroyo test 900` on a7b30dceb or its successor, with SOCK-2, SOCK-3, SOCK-4 and NETLOCK
  green, before this is called closed.

### 3. The retry rule has no test that can run to a verdict

- `retry_kat()` is the last term of `n == 2 && mixed && mute_ok && under == 0 && retry_kat()` (K/audio/mixer.rs:930).
  `mixed` is false on every run by the builder's own account (AUDIOMIXZC), so the `&&` stops there and `retry_kat` is
  never CALLED. The README says only that it "has no green line of its own"; in fact it has not been executed.
- Smallest fix: `let retry = retry_kat();` before the verdict, and print `retry=ok|fail` on the AUDIOMIX line.
- LEDGER SR10450 names `tests audiomix` "(the steps)" as the gate. It is not one until this is done.

### 4. Sound can stay silent up to 30 s after the HDA output recovers

- The wait clears on a played frame (mixer.rs:562) or when another output KIND is wanted (:593). Headphones on the HDA
  codec do not change the kind (`audio::current`, K/audio/mod.rs:81-88), nor does the person choosing the same output
  again. After eight failures an output that has come back is tried only when the 30 s expire.
- A change of kind that starts and ends while nothing plays is not seen either: the quiet return (:573-587) comes before :593.
- What was asked for meanwhile: an alert's source stays open with no time limit (`alert_poll`, K/drivers/hda_play.rs:1393),
  so `alert_sounding()` stays true and every later alert is refused "busy" (:1337-1340). On recovery the ONE old chime
  plays, up to 30 s late. So: the first alert late, the rest dropped. The staleness existed before; the added delay is new.
- Smallest fix: when a new source is opened (`open_fmt`, `r3_open`) or a sink is chosen, set `at_ms` to now and keep
  `fails`. That is one try per sound asked for, which cannot bring the storm back. Better also: close an alert source that
  has not started within a second or two.
- Not a defect: the wait cannot stick at 30 s on a slow-starting output. A pending HDA stream answers `EAGAIN`
  (hda_play.rs:1695), which is not counted as a failure (mixer.rs:510). After a quiet spell longer than the wait, the
  first try is immediate, because `at_ms` is an absolute time.
- A dead output with one alert pending retries every 30 s for the whole boot. Each round prints more than the one line the
  text promises: `-> ok` (:452), `lost` (:512) and `did not start` (:308 onward), plus the HDA side's own.

## Lesser findings (to queue; not conditions)

5. **"One masked wait left" is not the whole list.** With a USB network dongle on x86, a receive calls
   `usbnet::rx_ready(true)` / `raw_rx` -> `drive()` (K/drivers/xhci/usbnet.rs:738, :1368, :762), and `drive_span` holds
   `IrqMask` on x86 (:2821-2823). A stalled receive endpoint then runs `usbnet_rx_reset` (K/drivers/xhci/mod.rs:17287,
   :17601), up to two recovery commands, each a synchronous wait of up to `hw_wait_budget`
   (`pump_until_cmd_done`, :14025-14049). smolnet's comments put that budget at 2 s. The shorter `sync_budget` applies
   only inside the main service pass (usbnet.rs:534-538). It predates this branch and is not a lock wait, but the README
   does not name it, and the xHCI claim is missing from the lock table (it is a try-claim). Fix: add both to the README
   and queue it beside RTLTXWAIT.

6. **Dropped frames are not counted.**
   - e1000: smoltcp's `receive` mints a transmit token without asking `tx_ready` (K/net_phy.rs, `Device::receive`). An ACK
     or ARP reply that meets a full ring is discarded: `raw_tx` ignores `tx_post`'s `false` (K/drivers/e1000.rs, the
     `let here =` line). The old code waited for each frame.
   - MT7925: `link_tx_try` (K/drivers/mt7925.rs:2717) drops on a busy lock without touching `full`; its trait comment still
     says "dropped and counted".
   - Station: `station_tx` returns false (K/wifi/bringup/join.rs:338), uncounted.
   - RTL8168: `raw_tx` (rtl8168_tegra.rs:5569) drops, uncounted. `Rtl8168Nic` (:5584) has no `tx_ready`, so there is no
     back-pressure in front of it as there is for Wi-Fi.
   - Effect: TCP, ARP and DHCP retransmit. A DNS query is sent ONCE (K/smolnet.rs:2073), so one drop is a 2 s failed lookup.
   - Fix: one counter per link, and a `tx_ready` for the RTL8168 that tries the lock.

7. **`NETLOCK` measures less than its text says.**
   - Device leg: with the mask on, the receiver on that core cannot run during a hold, so `switched_out=0`, `if_in_hold=0`
     and `stuck=0` all follow from the mask. It is a good guard against the mask being removed, and the red run shows it
     can fail. It is not the original `usb-pump` case.
   - Stack leg: this is the real shape (a preemptible holder, a masked waiter on the same core) and is worth having.
   - `row_left` is read through `STACK.lock()` (K/smolnet.rs:2815), which itself frees every marked row first (:595). It
     shows that the sweep works, not that anyone swept earlier.
   - Not covered: a real program dying with sockets open while `STACK` is held, its row reused by a new program, and a kill
     inside a receive (the README admits the last).

8. **`StackLock::lock` has no bound, and off a task it still spins.** Fairness is by chance: one try per tick. Off a task
   (K/smolnet.rs:587-588), and on aarch64 also with preemption held off or no live tick (`rest`, K/net_phy.rs:1065), it is
   an endless spin. If the holder were a switched-out task of that same core it would be the old hang. The callers I read
   run on tasks or at bring-up. An assertion or a one-time line would keep it so.

9. **aarch64 has no idle service to do a deferred teardown.** `net6::service_poll`'s only caller is its own fixture
   (K/net_phy.rs:2377; the comment above :1273 says the main-loop call is owed), so `kick()` in `free_owner` wakes nobody.
   Marked sockets wait for the next network call. Not a leak of slots: `open` goes through the same lock and sweeps first.

10. **Two lookups at once can swap answers** (one source port and one transaction id, K/smolnet.rs:2055, :2058). A program
    can get the address another asked for. This predates the branch and the builder queued it (DNSPORTPAIR). It is the one
    cross-program data path I found, so it deserves priority.

11. `engine_busy()` (K/drivers/e1000.rs) takes the engine's lock to ask about it, so a concurrent `service_net` can skip a
    pass for nothing. `is_locked()` is enough. If a `usb-pump` instance is ever lost while holding `ENGINE`, the socket
    side receives nothing and says nothing; formerly it hung loudly. One line after a long busy spell would help.

## The questions asked, answered

**(a) Deferred teardown.** x86: the row is marked inside `clear_handle_row` (memory.rs:1114), before the slot is offered
again (`SLOT_USED` false, memory.rs:1141); aarch64 has the same order (boot.rs:998, then its own `SLOT_USED`). Every way into `STACK` sweeps marked rows before returning the guard
(K/smolnet.rs:593-607). So a new tenant, whoever started it, cannot see, own or inherit the old sockets, and the freed
slot's generation is bumped (:1040). A holder already inside when the mark lands touches only its own socket. If nobody
takes the lock again the sockets stay, at most 4 (`NSOCK`), and the next opener frees them; on x86 `service_poll` also does.
No permanent leak found.

**(b) Lock split.** Order read: `STACK` -> `ENGINE` (try only) -> `NET_DEVICE` (masked), and `ENGINE` -> `NET_DEVICE`.
`service_net` drops `ENGINE` before anything that takes `STACK`. I found no reverse order. The interrupt handler takes no
lock (`interrupt_ack`, e1000.rs:1098). Both ring indices move only under `NET_DEVICE`. `tx_post` writes a buffer only when
that descriptor and the next are done; descriptors start done (:359). Receive copies out before giving the descriptor back.
No double hand-out or early reuse found.

**(c) Callers that cannot sleep.** Teardown and reap: mark and try once. `service_poll`, `service_net`: try, and the next
pass repeats, so a DHCP renewal is delayed and not lost. Panic path: I saw no use of these locks. Holding half-made state:
finding 1. Off a task: finding 8. Lost transmits: finding 6.

**(d) After the sleep.** Bind, sendto, recvfrom, connect, send, recv, listen and accept take a `Sock` and ask slot, owner
and generation under the lock, on both arches. The kernel's own lookups pass a bare slot and re-read the generation at
each call; that is sound because their slot is freed only by themselves or by the teardown of the row they run in.
`stack_close` / `net6::close` take a bare slot, but I found no system-call caller that closes a slot another task can
name. No path found where a woken waiter reads or writes another task's socket.

**(e) Is the wait open and killable.** x86: the system call is masked, but `sleep_ticks` switches to the scheduler, so the
core runs others; the kill is asked for before each sleep (:761) and at the park. aarch64: `rest` sleeps and gives the
mask back. Its `pump_until` has no kill check; the scheduler retires the task when it is next dispatched
(sched.rs:5435-5442) and `free_owner` frees the socket. The outcome is right, but the README's "or when the program is
killed" is x86's mechanism. Masked waits left: RTL8168 5 ms (:2389, `TX_WAIT_MS` :5550), and finding 5.

**(f) Wi-Fi.** On a failed try: receive = no frame now (it stays in the ring), room = none (back-pressure), MAC and link =
last known, transmit = the frame is lost (finding 6).

**(g) Fixture.** Findings 2 and 7.

**Guarded files.** `git diff --name-only` over the range lists none of them: no edit to video/player.rs, keymap.rs,
una-abi, drivers/xhci/mod.rs, quartzite, bandy, video/text.rs or audio_core.

## Not read, or read only in part

- smoltcp's own source; the `net` crate; the e1000 datasheet.
- Lane logs: only the lines quoted in the README. I did not open the serial files.
- K/arch/aarch64/genet.rs, beyond a search for its lock's uses; the Pi's network task.
- The Wi-Fi station task and the MT7925 join, watch and EAPOL code outside the changed functions.
- The xHCI command path beyond the functions named in finding 5 and `recover_cmd`.
- `free_user_space_by_cr3` and the aarch64 slot release, beyond the span where the handle row is cleared.
- Every caller of the e1000 shell verbs, and whether any holds another lock.
- The sound service beyond `r3_*`, `start` and the alert functions; the USB and Bluetooth sinks beyond `begin`, `write`, `finish`.
- The kernelwall figures, and the docs outside the README, the four ledger rows and the queue lines.
