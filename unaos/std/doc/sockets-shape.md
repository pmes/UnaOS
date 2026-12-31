# Sockets for UnaOS programs: the shape std asks for

A proposal to the kernel seat, for calls 121 to 139. No std code is written against it yet. Read for it: std's `net`
in the pinned source, socket2 0.6.5, curl 8.21, libgit2 1.9.6, and the kernel's network code at `bed1bc5395`.

A socket is one more kind of handle, `FILE_KIND_SOCKET` = 5. It belongs to the open object, so duplicates and a child's
handles are the same socket. Options, errors and connection are the object's; only no-wait (120) is the handle's.

## Structs (`repr(C)`, little endian)

`NetAddr`, 32 bytes. Port and numbers are plain numbers; the address is in the order it is written.

| at | field | |
| --- | --- | --- |
| 0 | `family: u16` | 0 none, `NET_V4` 4, `NET_V6` 6 |
| 2 | `port: u16` | |
| 4 | `flow: u32` | v6 flow label, else 0 |
| 8 | `addr: [u8; 16]` | v4 in the first four, the rest 0 |
| 24 | `scope: u32` | v6 scope: an interface's number, else 0 |
| 28 | `reserved: u32` | 0 |

`NetMsg`, 56 bytes: `buf: u64` at 0, `len: u64` at 8, `flags: u32` at 16, `got: u32` at 20 (written by the kernel), `addr: NetAddr` at 24.
`NetGroup`, 64 bytes: `group: NetAddr` at 0, `iface: NetAddr` at 32 (v4: by `addr`, 0.0.0.0 = the kernel chooses; v6: by `scope`).
A `len` argument is always the struct's size; another one is EINVAL.

## Calls (0 or the answer named, else a negative errno; EBADF and EFAULT as always; ENOTSOCK for another kind of handle)

| | call | does |
| --- | --- | --- |
| 121 | `SYS_NET_SOCKET(family, kind) -> handle` | kind: `NET_STREAM` 1 (TCP), `NET_DATAGRAM` 2 (UDP). Works without any network. EAFNOSUPPORT, EINVAL, EMFILE (the program's share), ENFILE (the machine's), ENOMEM |
| 122 | `SYS_NET_BIND(handle, addr, len)` | port 0 = a free one. EADDRINUSE, EADDRNOTAVAIL (not this machine's), EACCES, EINVAL (bound already, wrong family) |
| 123 | `SYS_NET_CONNECT(handle, addr, len)` | below |
| 124 | `SYS_NET_LISTEN(handle, backlog)` | not bound = on a free port. The kernel may lower the backlog; std asks for 128. EINVAL if connected or a datagram socket |
| 125 | `SYS_NET_ACCEPT(handle, addr, len) -> new handle` | writes who it is (`addr` 0 = not wanted). Waits; EAGAIN with no-wait. A connection that died in the queue is skipped. EMFILE and ENFILE leave it in the queue. EINVAL if not listening |
| 126 | `SYS_NET_SEND(handle, msg, len) -> bytes` | `addr.family` 0 = to the connected peer. ENOTCONN, EDESTADDRREQ, EMSGSIZE (nothing sent), EISCONN (a stream with an address) |
| 127 | `SYS_NET_RECV(handle, msg, len) -> bytes` | writes `addr` (who sent it) and `got`. Works on streams too |
| 128 | `SYS_NET_SHUTDOWN(handle, how)` | 1 read, 2 write, 3 both. A second time answers 0. ENOTCONN |
| 129 | `SYS_NET_ADDR(handle, which, out, len)` | 0 = its own address, 1 = the peer's (ENOTCONN). Not bound = the family, all else 0 |
| 130 | `SYS_NET_OPTION(handle, option, set, value) -> value` | set 0 = ask, 1 = set (answers 0). Unknown, or not for this kind of socket: EINVAL. Known but not built: ENOTSUP, never a silent 0 |
| 131 | `SYS_NET_GROUP(handle, op, group, len)` | multicast: 1 join, 2 leave. EADDRINUSE (joined), EADDRNOTAVAIL (not joined, no such interface) |
| 132 | `SYS_NET_RESOLVE(name, name_len, out, count) -> how many` | names, below |

`flags`: `NET_PEEK` 1 (leave it there), `NET_NOWAIT` 2 (this once, as if 120 were on). `got`: `NET_CUT` 1 (a datagram was longer than `len`; the rest is gone).
No call for several buffers: std sends the first that is not empty. For datagrams the C library joins them first.

## Options (130). All values fit one number

| | option | value |
| --- | --- | --- |
| 1 | `ERROR`, ask only | the waiting error as a positive errno, 0 = none; asking clears it |
| 2, 3, 4 | `FAMILY`, `KIND`, `LISTENING`, ask only | |
| 5 | `READABLE`, ask only | bytes that can be read now |
| 6, 7 | `READ_TIMEOUT`, `WRITE_TIMEOUT` | nanoseconds, 0 = none |
| 8 | `NODELAY` | 0, 1 |
| 9 | `LINGER` | milliseconds; `NET_LINGER_OFF` = 0xFFFF_FFFF (the default); 0 = close resets |
| 10, 11, 12, 13 | `KEEPALIVE`, `KEEP_IDLE`, `KEEP_EVERY`, `KEEP_COUNT` | 0/1, seconds, seconds, probes |
| 14, 15 | `TTL_V4`, `HOPS_V6` | 1 to 255 |
| 16 | `ONLY_V6` | 0 (default) = also takes v4, as `::ffff:a.b.c.d`. Before bind only |
| 17 | `BROADCAST` | 0 (default): sending to a broadcast address is EACCES |
| 18, 19, 20 | `GROUP_LOOP_V4`, `GROUP_TTL_V4`, `GROUP_IFACE_V4` | 0/1, 0 to 255, the address as a number |
| 21, 22, 23 | `GROUP_LOOP_V6`, `GROUP_HOPS_V6`, `GROUP_IFACE_V6` | 0/1, 0 to 255, the interface's number |
| 24 | `SHARE_PORT` | 0/1. Datagrams: sockets that all have it may bind one port (mDNS). Streams: kept, changes nothing |
| 25, 26 | `RECV_SIZE`, `SEND_SIZE` | buffer bytes; the kernel may choose another, asking tells which |
| 27 | `TOS_V4` | 0 to 255 |

std needs 1, 6 to 10, 14 to 19, 21 and 22. The rest is for the C library: socket2, curl and libgit2.

## Rules

1. READ and WRITE (101, 102) work on a connected socket, at `FILE_AT_POS` only (else ESPIPE). SEEK is ESPIPE; SET_LEN, SYNC and
   FILE_LOCK are EINVAL; STAT gives the kind.
2. Stream, reading: waits for one byte or more; 0 = the peer has finished, or reading was shut down. Writing: waits for some room,
   may take less than all; EPIPE once writing was shut down or the connection is gone. There are no signals.
3. An error of the connection (ECONNRESET, ETIMEDOUT) is told once, by the next call that meets it or by `ERROR`. After it
   reading gives 0 and writing EPIPE.
4. Datagrams are whole: one call, one datagram. **An empty one is a datagram**: SEND with `len` 0 sends it, RECV gives 0 for it, so
   the rule "length 0 answers 0" holds for 101 and 102 only. A connected datagram socket hears its peer alone; CONNECT with
   family 0 undoes that. 1,472 bytes must fit, 65,507 should.
5. CONNECT, stream, waiting: 0, or ECONNREFUSED, ECONNRESET, ENETUNREACH (also: no network), EHOSTUNREACH, EADDRNOTAVAIL, ETIMEDOUT
   (the kernel gives up after 1 to 3 minutes). With no-wait: EINPROGRESS. Again while it runs: EALREADY; when connected: EISCONN.
   The mode counts when the call starts: std turns waiting back on while it still connects.
6. **The person's permission.** A waiting CONNECT waits for the answer; with no-wait it is EINPROGRESS until then. "Never" is EPERM,
   which std tells as PermissionDenied. A datagram: SEND waits, or is EAGAIN, and POLL_WRITE is not ready while the question is
   open. The machine's own addresses are never asked about.
7. SHUTDOWN and the peer's end wake all who wait in READ, WRITE, SEND and RECV. Another thread's CLOSE wakes nobody, as with 118.
8. The timeouts bound the wait of READ, RECV, ACCEPT (6) and WRITE, SEND, CONNECT (7); then EAGAIN (CONNECT: EINPROGRESS). They are the
   kernel's: std's own POLL and then READ can wait for ever if another thread took the bytes, and a timeout kept in std would be
   lost to a duplicate and to C code.
9. Close of the last handle, and the program's end however it ends: what was written is still sent, then the end; the kernel
   finishes that without the program. `LINGER` n: close waits up to n ms for it. `LINGER` 0: reset.
10. BIND of a stream never fails because of an old, closed connection on that port. Two live listeners never share one. So std sets
    no reuse option, as on Windows; on Unix it sets SO_REUSEADDR for the first half.
11. 127.0.0.0/8 and ::1 always work, with no network card and no name server.
12. An accepted socket starts with the listener's options, and waits.

## POLL (89)

| | `POLL_READ` | `POLL_WRITE` | `POLL_END` |
| --- | --- | --- | --- |
| stream | bytes, the peer's end, or an error | room, or writing would fail at once | both directions are over, or an error waits |
| connecting | only if it failed | connected **or** failed | failed |
| listener | a connection to accept | never | never |
| datagram | a datagram or an error | room | never |

A waiting CONNECT can so be built from no-wait: CONNECT, POLL for writing, then option `ERROR`. std's `connect_timeout`, socket2
and curl do exactly that. The peer's end alone is not `POLL_END`.

## Errors

In una-abi already: EPERM 1, EBADF 9, EAGAIN 11, ENOMEM 12, EACCES 13, EFAULT 14, EINVAL 22, EMFILE 24, ESPIPE 29, EPIPE 32, ENOTSUP 95,
ECONNRESET 104, ENOTCONN 107, ETIMEDOUT 110, ECONNREFUSED 111, EINPROGRESS 115.
To be added, Linux's numbers: ENFILE 23 (used today as a bare number), ENOTSOCK 88, EDESTADDRREQ 89, EMSGSIZE 90, EAFNOSUPPORT 97,
EADDRINUSE 98, EADDRNOTAVAIL 99, ENETDOWN 100, ENETUNREACH 101, ECONNABORTED 103, EISCONN 106, EHOSTUNREACH 113, EALREADY 114.
std's kinds have the same names: AddrInUse, AddrNotAvailable, NetworkDown, NetworkUnreachable, ConnectionAborted, HostUnreachable. EAGAIN is
WouldBlock, a full kernel is not: that is EMFILE or ENFILE.

## Names

**What is there**: `SYS_RESOLVE` (57). The kernel asks the name server from DHCP, over its own UDP socket, on both processors. It gives one
IPv4 address, the first; no IPv6, no list; `localhost` is not known; a silent server and an unknown name are both ENOENT.

**A, the kernel resolves (recommended)**: 132. `out` takes `count` `NetAddr`s with port 0, the best first; the answer is how many there are, also when
more than fit. ENOENT: no such name. ENODATA: the name has no address. ETIMEDOUT: no server answered (within 30 s). ENETUNREACH: no
network. EINVAL: not a name. `localhost` is 127.0.0.1 and ::1 without asking anyone. It waits; who must not wait uses a thread, as curl does.
Needs: AAAA beside A, all answers instead of the first, longer replies over TCP, the errors told apart.

**B, a resolver in the program**: over 121 to 127, plus a call that lists the name servers. Every language's library would carry one: std (which
takes no DNS client of its own: Hermit, Motor and Xous all ask their system) and the C library again.

Why A: one resolver is there and works; one place for a cache and for private names. And the kernel asks the person "may this program
reach `name` (address)": it can say the name only because it looked it up itself. Under B a program could show any name.
A program that wants other records (MX, SRV) can do B by itself; it lacks only the list of servers. 133 is kept for that.

## The C library's layer, and what uses it: nothing hidden is needed

| BSD | here |
| --- | --- |
| `socket`, `bind`, `listen`, `accept`, `connect`, `shutdown`, `getsockname`, `getpeername` | 121 to 125, 128, 129; `sockaddr` is rewritten to and from `NetAddr` |
| `send`, `recv`, `sendto`, `recvfrom`, `sendmsg`, `recvmsg` | 126, 127; `MSG_PEEK`, `MSG_DONTWAIT`, `MSG_TRUNC` have flags; `MSG_NOSIGNAL` is always so; `MSG_WAITALL` is a loop; control data: none |
| `getsockopt`, `setsockopt` | 130; `SO_REUSEADDR` is `SHARE_PORT`; memberships are 131 |
| `fcntl(O_NONBLOCK)`, `ioctl(FIONBIO)`, `FIONREAD` | 120, 120, option 5. Here a duplicate does not share the mode |
| `poll`, `select` | 89; `POLL_END` is `POLLHUP`. 1024 handles are just one `fd_set` |
| `getaddrinfo` | 132; ENOENT, ENODATA are `EAI_NONAME`; ETIMEDOUT, ENETUNREACH `EAI_AGAIN`; service names from a small table |

- **socket2** wants a `sys/unaos.rs`: about 45 functions and the C constants. All but these map to a call: Unix sockets, raw sockets, urgent data
  (`MSG_OOB`), socket pairs, control data. Those answer Unsupported.
- **curl** wants besides: a pair of handles to wake its loop. Its pipe form fits (84 and 120); its build must then define `HAVE_PIPE`,
  not `HAVE_SOCKETPAIR` and `USE_UNIX_SOCKETS`, which curl-sys sets for all that is not Windows. It looks names up in a thread.
- **libgit2** wants nothing more: `getaddrinfo`, keep-alive, no-wait connect, `poll` and `SO_ERROR`.
- **cargo** itself listens on 127.0.0.1 for `cargo fix`: rule 11.

## What the kernel lacks for it today, as far as I read

- Waiting: 40 to 48 never sleep, they answer EAGAIN after a short pump. POLL knows no sockets.
- IPv6: smoltcp is built with `proto-ipv4` only. Until then: family 6 is EAFNOSUPPORT, and 132 gives v4 alone.
- No loopback interface. The backlog is one connection.
- 6 sockets a program and 24 for all (x86_64); std's tests and a parallel download want hundreds.
- **2 KiB of buffer for each direction** of a stream: at 20 ms to the server that is 100 KB a second at most. 64 KiB gives 3 MB.
- Datagrams of 1,024 bytes at most.
- Old names: `SYS_SOCKET`, `SYS_CONNECT` and so on are 40 to 48 in una-abi, hence `SYS_NET_` here. Both families can live on one stack.
