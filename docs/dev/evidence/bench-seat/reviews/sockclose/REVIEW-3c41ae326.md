# Review: exec-sockclose, 48f9cd707..3c41ae326

By reading only. Nothing built, run or pushed. Paths are under `unaos/crates/kernel/src/` at 3c41ae326 unless said.
The gate's own pure functions (`lex2`, `size_of`, `mixed_items`) were run on `git show` text to count sizes and item names;
the gate itself was not run.

## Verdict
1. May 3c41ae326 be pushed: YES, as a branch. Its LEDGER row SR10740 and FOUND.md say something about aarch64 that is not so (K1).
2. Into the tree that boots on a real MacBook Pro: YES, WITH CONDITIONS: resolve docs/dev/LEDGER.md, add the wall rows (K8).
   Cure K2 before a program with worker threads opens and closes sockets.
3. Real Pi 4: YES. The `arm-pi-image` feature list has no `net6`, so the changed socket code is not in that image. No gain there either.
   Real Orin: NO, until K1 is cured and the socket programs have run once on QEMU `virt`.

## Findings

### K1 HIGH (Orin, any `net6` image): the aarch64 5 s poll does not exist
main.rs:7080 adds `#[cfg(all(feature = "net6", target_arch = "aarch64"))] net6::service_poll()`. That line is inside
`fn x86_render_service` (main.rs:6400-7094), which is `#[cfg(target_arch = "x86_64")]` (main.rs:6399). The two conditions exclude each
other, so no kernel holds the call. The only other caller of `net6::service_poll` is the `tests netclock` fixture (net_phy.rs:2589).
net_tick.rs's header agrees: that clock is x86's.
Cases:
- A program on Orin exits or is killed with open connections. `free_owner` -> `free_slot` -> `hang_up` queues the FIN and polls nothing.
  No FIN leaves until some later program makes a socket call. If that is more than 10 s later, `closing_due` runs BEFORE the poll and turns
  the FIN into a reset.
- `SYS_CLOSE` polls once. If that FIN, or data still in the send ring, is lost on the wire, nothing sends it again. The next socket call
  after 10 s aborts the connection, and the unsent bytes are dropped.
- The peer's own FIN is not answered until the next call.
SR10740, FOUND.md, QUEUE SOCKCLOSE-ARM and the comment at net_phy.rs:1322 all state the 5 s poll as fact.
Cure: call it from a loop that aarch64 really runs, and show the symbol is reached.

### K2 MEDIUM: close can wipe a sibling thread's new handle (both arches)
`socket_close` (arch/x86_64/syscall.rs:10101) and `net6_sys_close` (arch/aarch64/syscall.rs:24625) end in `handle_clear`
(x86:15236, arm:4682). That stores value 0 FIRST and clears rights and kind after. `handle_install` claims an entry when its value is 0.
Case: thread A closes handle 3; value becomes 0. On another core thread B's `SYS_SOCKET` claims 3 and writes kind and rights. A then
stores rights 0 and kind EMPTY. B holds a handle that resolves to nothing: every use is refused, close is -EBADF, and the socket stays
counted against the program's 6 until it exits.
`handle_clear` is old and files have the same hole, but this branch makes open/close from worker threads the normal use.
Cure: clear rights, kind and the two sidecars while the value is still RESERVING, and store 0 last.

### K3 MEDIUM: "each connection gets a FIN" fails when more than 8 close together
`closing` has 8 places; `closing_evict` (smolnet.rs, net_phy.rs) removes the oldest entry with no FIN and no reset if none is in TIME-WAIT.
Teardown does not poll between sockets. Case: two programs with 6 connections each die before the next poll: 12 hang-ups, 4 connections
removed before their FIN was ever sent, with any unsent data. Log Out with several network programs is this case. On a slow link it also
happens with ordinary closes: the 9th close within one round trip drops the oldest one, data included. The witness kills one program with 6
and never passes 8. The slots are freed correctly; it is the peer that is not told.

### K4 LOW: what a caller is told
- `SYS_SOCKET` answers -EMFILE for the program's own limit, for the 28 machine limit, and for no NIC (x86 syscall.rs:9249, arm:24608).
  A program cannot tell "too many" from "no network". `ENFILE` exists and is unused here. The no-NIC part is old.
- A receive blocked on a socket that a sibling closes returns 0, a clean end of stream (`tcp_pump_chunked`, on_gone = Eof). A reader takes a
  cut body for a complete one. A blocked connect returns refused. A later call on the dead handle is -EACCES. No use-after-free seen.
- `SYS_ACCEPT` at the limit answers -EAGAIN at once, with the connection parked on the listener. A server at 6 spins and cannot tell why.

### K5 LOW: the limits can be walked round
- `reassign_owner` (smolnet.rs, `SYS_XFER`) does not ask `ROW_MAX`. A program that receives sockets can hold more than 6; with the named
  SOCKREVOKE hole (handle dropped, socket kept) it can gather up to the 28.
- The 4 kept places are not only the kernel's. `SYS_RESOLVE` opens a kernel-owned socket for the program (`lookup_open`, owner `usize::MAX`).
  With 28 held, four lookups to a silent DNS server take all 4. The next lookup fails at once as -ENOENT and SNTP finds no slot.
- Counts are recomputed from the table each time, so they cannot leak or underflow.

### K6 LOW: a closing connection deafens the old e1000 engine
`waiting()` now includes `CLOSING_UNTIL_MS`. A peer that never answers a FIN keeps the old engine off the ring for 10 s; a program that
opens and closes in a loop keeps it off for good. The old engine's DHCP, echo and self-test then see no frames. smoltcp still answers ARP.
Only machines with an Intel wired NIC. The remainder the builder names (E1000RING) is real: a frame between two calls is still eaten.

### K7 LOW: what the witness does not cover
Not covered: threads closing at once (K2), more than 8 closing (K3), the 28 limit, reset on unread data, UDP close, accept, data sent just
before close, and all of aarch64. `in_use` compares the whole table, so an SNTP or DNS socket at that moment can fail the test falsely.
The test is real: the old kernel answers -EINVAL to the first close (step 5 fails) and holds 4, not 6.

### K8 OWED: the kernel wall, 34 to 40
Four files past their ceilings (all APP-DEBT rows, so `raise` rows, each with a fresh ledger id whose row names the file):
| file | ceiling now | size at 3c41ae326 | size after the merge trial |
|---|---|---|---|
| smolnet.rs | 54527 | 63307 (+8780) | 63307 |
| arch/x86_64/syscall.rs | 612367 | 612936 (+569) | 613060 (281b69eda has ceiling 612324) |
| arch/aarch64/syscall.rs | 558805 | 559304 (+499) | 559238 (281b69eda has ceiling 558739) |
| tests.rs | 315346 | 315406 (+60) | 317436 (281b69eda has ceiling 316917) |
Two items with no row:
- `mitem smolnet.rs::close_own kernel -- ...` (named by arch/x86_64/syscall.rs)
- `mitem smolnet.rs::sockclose kernel -- ...` (named by tests.rs)
net_phy.rs (48019), main.rs and drivers/e1000.rs (25829) grew inside their silent headroom, by my count. By the same count, tests.rs
and x86 syscall.rs are already past their ceilings at 281b69eda, before this branch.
Most of smolnet.rs's growth is the witness (two assembly programs and `mod sockclose`); moving it to its own WITNESS file would shrink the raise.

## Asked and found in order
- Ownership: every read, write, bind, connect, listen, accept path decodes the handle, then asks slot, owner row and generation, and asks
  again under the lock after each sleep (`live` / `row`). Same on both arches. Handles carry a 32-bit generation, moved on at each free, so a
  stale handle cannot reach a reused slot. Double close and foreign close are -EBADF. Console and child handles are still -EINVAL.
- A handle INDEX reused inside one program (thread B uses 3 after A closed and reopened 3) reaches the new socket, as on any POSIX system.
- Locks: `STACK` is tried, never spun for; device lock is taken inside it, one descriptor at a time. The new claim check under the device
  lock reads only atomics and the clock. No new lock order.
- The slot is handed back at once, but the smoltcp socket and its buffers move to `closing`, so the handshake is finished by smoltcp there.
  A late segment is matched by 4-tuple to the old socket, not the new one. Buffers are not shared.
- Local ports count up from 49152 (16384 on x86, 16000 on aarch64). A clash needs a full lap within 10 s. They are predictable; that is old.
- Data written before close is flushed before the FIN (smoltcp). It is lost if received data was unread (reset, as Linux does), after 10 s
  without completion, or by K3; on aarch64 also by K1.
- Exit, fault, kill, reap all reach `clear_handle_row` -> `free_row_sockets` / `free_owner`: no sleep, no poll, at most the row's sockets.
  If the lock is busy the row is marked and freed by the next taker. After the first desktop, Log Out does not stop the x86 idle poll.
- Static memory: `static mut` arrays, zeroed, in bss, not the 48 MiB heap. No heap allocation on connect. The array sizes and the socket
  set agree (32 + 8, + 1 for DHCP on x86), so `SocketSet::add` has room whenever a slot is free.
- e1000: only WHEN the engine drains changed. No change to ring arithmetic, tail writes, volatile order or `unsafe`. The driver starts for any
  Intel (0x8086) Ethernet device; the 2012 MacBook Pro's Broadcom part is skipped (arch/x86_64/pci.rs:770). So: QEMU and Intel-NIC PCs.
- net_sntp_client.rs: one comment. net_phy.rs: the aarch64 half of the cure. Neither is scope creep. GENET code is untouched.
- aarch64 against x86: the close path is equivalent. Differences: K1; aarch64 has no recovery when a holder of the stack lock is killed (old).
- Lane: `restrict=on`, one `guestfwd`, checked on the live QEMU before `cont`, refuses otherwise. `UNAOS_TESTF=0` is set. The builder's
  new branch acts only for `UNAOS_NET=isolated`. `cargo run` is not `--offline`, as in other verbs. It deletes target/sdcard.img.
- Guarded files: unchanged. New `unsafe`: the buffer set taken by `alloc_buf`, and the witness's image slice; both sound by reading. No new
  unwrap or expect. Ring-3 values index only after the bounds check in `handle_resolve`.

## Merge trial
`git merge-tree` 281b69eda + 3c41ae326 -> tree b30dab1a3. One conflict:
- docs/dev/LEDGER.md: both sides append rows at the end; keep both.
QUEUE.md, arroyo, builder main.rs, both syscall.rs, main.rs, smolnet.rs and tests.rs merge by themselves. The merged tree was not built.

## Not read
The rest of smoltcp beyond close, abort, accept matching and dispatch's reset path; the USB, Wi-Fi, virtio and RTL8168 drivers; una-abi;
the wall gate's full run and its 34 older findings; qmp_type.py; the scheduler's kill path inside `sleep_ticks`; the branch that adds
AETHER.ELF's threads; the serial logs and capture (RUNS.txt was read, it says the guest's serial is not kept).
