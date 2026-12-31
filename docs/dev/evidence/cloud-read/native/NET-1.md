# NET-1: std::net for UnaOS

Rust's `std::net` for UnaOS is written, on the calls 121 to 132 of `unaos/std/doc/sockets-shape.md`. **Nothing of it has run on UnaOS**: the
kernel's side is being built. On my test kernel, a Linux program that answers UnaOS's calls, std's own net tests pass: 75 of 76, and the
last one Rust itself ignores. That shows that std agrees with the file, and nothing about the kernel.

## What is there

| Part | Where |
| --- | --- |
| The calls, structs, options, 13 more errors | `unaos/std/library/unaos-abi` |
| `TcpStream`, `TcpListener`, `UdpSocket`, `lookup_host`, all methods | `unaos/std/library/std/src/sys/net/connection/unaos.rs`, 590 lines |
| A socket as a handle: `AsHandle`, `AsRawHandle`, `From` and back, for the three | `std::os::unaos::io`, three lines |
| Errors as std's kinds. Beside net: too many files and a device's error, which had no kind | `sys/io/error/unaos.rs` |
| Nine checks in `std-check` in place of `net: listen` | counts for every stage in `BUILD-2.md` |
| std's net tests as one program for `/apps/` | `unaos/std/net-tests.sh <out-dir of lay.sh> <work folder> [aarch64]` |

`net::hostname` is call 99.

A CONNECT that does not wait may answer its final result at once. std had not assumed otherwise: `connect_timeout` waits only after
EINPROGRESS. My test kernel had, it never answered anything else; now it does both. The net tests pass either way: 75 of 76, and
Rust itself ignores the last one.

## std's own tests

`net-tests.sh` takes the files of the library as they are, `net/{tcp,udp,socket_addr,ip_addr}/tests.rs`, `net/tests.rs` and
`sys/net/connection/socket/tests.rs`, and builds them outside std: what they call `crate::` is std. x86_64, test kernel:

| File | Tests | passed | failed | ignored |
| --- | --- | --- | --- | --- |
| `tcp` | 39 | 39 | 0 | 0 |
| `udp` | 18 | 17 | 0 | 1 |
| `socket_addr` | 16 | 16 | 0 | 0 |
| `ip_addr` | 1 | 1 | 0 | 0 |
| `net/tests.rs` | 1 | 1 | 0 | 0 |
| `sys/net` | 1 | 1 | 0 | 0 |

Each alone in a program of its own, and all together in parallel, five times: the same.

- Ignored: `send_datagram_larger_than_c_int_max`, by Rust, on every 64-bit system but Unix: it wants 2 GiB.
- Changed, in std.patch: the two `debug` tests know the field as `handle`. Changed by the script: one line that reads a private field.
- Not in the program: `write_buffer_larger_than_c_int_max` (Unix only); `max_send_len_within_platform_limit` (a constant that UnaOS's file has not).
- **One failed at first**: `read_buf`. std must not fill the buffer before it reads, and ours did. Cured in the handle, so files, pipes and
  the console gain it too.

## The kernel's differences, and what std does

| The kernel says | In std |
| --- | --- |
| `KEEP_EVERY`, `KEEP_COUNT`, `TOS_V4`: ENOTSUP | std has no method for them. Who asks through the call gets the error |
| flow is not sent, and is 0 when it comes back | `flowinfo()` is 0. No test looks at it |
| a connected datagram socket is not told ECONNREFUSED | **no std test expects it.** Rust programs that wait for it wait until their timeout |
| `LINGER` n waits in the close of the last handle | a drop of the last `TcpStream` may wait. std keeps milliseconds and rounds up, since 0 is a reset |
| a v6 group on interface 2: EADDRNOTAVAIL | `AddrNotAvailable` |

## What I chose

- `connect_timeout` is no-wait on, connect, no-wait off, poll for writing, then the option `ERROR`. Timeouts of reads and writes are the kernel's options.
- `UdpSocket::recv` and `send` go through 126 and 127, not 101 and 102: an empty datagram is one too.
- An unknown name is `NotFound`, "no machine has that name".

## The test kernel

Its sockets are the host's, inside the machine only. **The host has no IPv6**: there `::1` is a second IPv4 loopback address, translated both ways.
So the IPv6 runs show std's and the call's side, not IPv6 itself. Timeouts, not waiting, options, poll and states are checked against the
file by the test kernel; ENOTSUP rows as above. The question to the person is not in it: `PermissionDenied` for EPERM is only compiled.

Besides std's tests, five of mine passed there once: a name with 20 addresses and one with none; a peer that does not read, a write timeout, then
a reset; IPv4 on an IPv6 listener; groups, and a datagram received through one; a linger of a microsecond.

## Not shown

- UnaOS itself. aarch64: std-check, its child and the net tests build for it; none was run.
- socket2, curl, libgit2, cargo on it.
