# SOCKCLOSE: what the socket table is, read at 48f9cd707

Read from the source, not run. Paths are under `unaos/crates/kernel/src/`. The cure's design is at the end.

## The table
- x86_64: `smolnet.rs`, `STACK` (one smoltcp `Interface` and one `SocketSet`), `reg: [Option<(handle, owner row, kind)>; NSOCK]`.
  `NSOCK = 4`. aarch64: `net_phy.rs` `net6`, the same shape, the owner an address-space id, `NSOCK = 4`.
- What bounds 4 is that constant alone. Every socket has its buffers in static arrays sized by it: 2 x 2048 bytes of TCP ring,
  2 x 1024 bytes of UDP data, UDP packet metadata, one `SocketStorage`. `SocketSet::add` panics when the set is full, so the set is
  sized from the same constant (x86: + 1 for the DHCP client).
- One slot holds UDP or TCP. The table is one for the whole machine; no per-program count existed.

## How ring 3 names a socket
- One handle table per program (`HANDLES[row][8]`), the one files use: kind `KIND_SOCKET`, value `(generation << 32) | (slot + 1)`,
  rights read, write, grant. Index 1 is the console, so a program has room for 7 sockets at most.
- Each use asks: handle live, kind, rights, slot's owner, slot's generation. A stale or foreign one is `-EACCES`.

## The syscalls (both arches, `arch/*/syscall.rs`)
- Make: `SYS_SOCKET` 40, `SYS_ACCEPT` 48. Use: `SYS_BIND` 41, `SYS_SENDTO` 42, `SYS_RECVFROM` 43, `SYS_CONNECT` 44, `SYS_SEND` 45,
  `SYS_SOCK_RECV` 46, `SYS_LISTEN` 47. Move: `SYS_XFER` / `SYS_RECV` (x86 moves the owner).
- End: none. `SYS_CLOSE` 17 answered `-EINVAL` for a socket and touched nothing. That is the fault, the same line on both arches.
- x86 only: `SYS_ACCEPT` with no free handle left the accepted connection open with no name until the program ended. aarch64 closed it.

## When the program ends
- Its slots were freed on every road (exit, fault, kill, reap): each ends in `clear_handle_row`, which calls
  `smolnet::free_row_sockets` / `net6::free_owner`. If the stack is busy the row is marked and the next taker of the lock frees it.
- The second fault: the connection was forgotten, not shut. The smoltcp socket was removed from the set in place, so no FIN and no
  reset left. The peer kept a connection to nobody until its own timeout or its next segment.

## Who else in the kernel holds sockets
- x86: DNS (`resolve`), SNTP, the SOCK self-tests: slots of the same table, owner `usize::MAX`. The DHCP client has its own place.
  A reaped kernel task's socket is freed (`KERNEL_TID`). aarch64: DNS lookup and SNTP, owner `u64::MAX`; DHCP runs before, elsewhere.
- `ping` and `arp` use throwaway interfaces. The hand-rolled stack (`nc`, `curl`) has no part in this table.
- So a program that held four sockets also stopped DNS and the clock for the machine.

## TCP state on close
- Before: none. The socket vanished from ESTABLISHED.
- smoltcp 0.14: `close()` sends FIN (FIN-WAIT-1, or LAST-ACK if the peer closed first); TIME-WAIT is 10 s; `abort()` sends one reset at
  the next poll. The buffers stay borrowed until the socket is removed, so a slot that waits for the goodbye would be held for 10 s.
- x86 polls when idle (`service_poll`). aarch64 had no idle poll at all: only a socket call drove its stack.

## The cure's design
- Closing frees the slot at once (generation moves on). A connected TCP socket goes to a second table, `closing`, of 8 places with
  buffer sets of their own, until the peer has answered: FIN if everything received was read, reset if not (the peer must not think it
  was taken), reset after 10 s without an answer. Round 2: closing connections share 40 places with the live
  sockets, and one is reset, never dropped, when a new socket needs the place (SR10745).
  So the socket set can never be full when a slot is free.
- `SYS_CLOSE` takes the handle by compare-and-swap, closes only if slot, owner and generation are the caller's, and answers 0 or
  `-EBADF`. The number and the argument are as they were; una-abi is not touched.
- The end of a program uses the same road, without waiting. x86's idle service sends its FINs; on aarch64 the `net-tick` task polls the
  stack while a program has a socket or one is closing, and for 10 s after (round 2; round 1 said the main loop did, but that call was compiled in no kernel).

## The limit (SR10741)
- 32 slots for the machine, 6 for one program, 24 for all programs together (28 in round 1), 2 lookups for one program beside them, 28 in all, 4 always the kernel's (DNS, SNTP).
  32 because aarch64 keeps one bit per slot in a `u32` (`LOOKUPS`); 6 because the handle table has room for 7.
- Cost on x86, from `nm -S` of a kernel built with `netring3,smolnet,witness`: TCP rings 163840, UDP data 65536, UDP metadata
  12288, socket storage 17056, the stack itself 4984 bytes: 263704 in all (257.5 KiB), always there. One slot is 6944 bytes in the
  arrays (2 x 2048, 2 x 1024, 2 x 192, 416); one of the 8 closing places is 4512. At 4 slots and no closing places the same arrays
  were 28192 bytes (4 x 6944, and 416 for DHCP). aarch64 has the same arrays without the DHCP place; not measured there.
