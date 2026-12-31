// SPDX-License-Identifier: GPL-3.0-or-later
// NATIVENET: `files net`: the sockets of una-abi 121 to 132 inside the machine. `files netpeer <port>` is the other program of
// the `wake` leg: it waits a moment, connects, sends `ping` and reads until the end.
use super::*;

fn v4(a: [u8; 4], port: u16) -> NetAddr {
    let mut n = NetAddr { family: NET_V4, port, ..NetAddr::default() };
    n.addr[..4].copy_from_slice(&a);
    n
}
fn v6(last: u16, port: u16) -> NetAddr {
    let mut n = NetAddr { family: NET_V6, port, ..NetAddr::default() };
    n.addr[14..].copy_from_slice(&last.to_be_bytes());
    n
}
/// 2001:db8::1, which is far away wherever this runs.
fn far6(port: u16) -> NetAddr {
    let mut n = v6(1, port);
    n.addr[..4].copy_from_slice(&[0x20, 1, 0x0D, 0xB8]);
    n
}
const HOME4: [u8; 4] = [127, 0, 0, 1];
const L: u64 = NET_ADDR_LEN as u64;

fn at<T>(t: &T) -> u64 {
    t as *const T as u64
}
fn socket(family: u16, kind: u64) -> i64 {
    sys(SYS_NET_SOCKET, u64::from(family), kind, 0, 0)
}
fn bind(h: i64, a: NetAddr) -> i64 {
    sys(SYS_NET_BIND, h as u64, at(&a), L, 0)
}
fn connect(h: i64, a: NetAddr) -> i64 {
    sys(SYS_NET_CONNECT, h as u64, at(&a), L, 0)
}
fn listen(h: i64, n: u64) -> i64 {
    sys(SYS_NET_LISTEN, h as u64, n, 0, 0)
}
fn accept(h: i64) -> (i64, NetAddr) {
    let mut a = NetAddr::default();
    let r = sys(SYS_NET_ACCEPT, h as u64, &raw mut a as u64, L, 0);
    // SAFETY: a live local; read as the kernel left it.
    (r, unsafe { core::ptr::read_volatile(&a) })
}
fn send(h: i64, b: &[u8], to: NetAddr, flags: u32) -> i64 {
    let m = NetMsg { buf: b.as_ptr() as u64, len: b.len() as u64, flags, got: 0, addr: to };
    sys(SYS_NET_SEND, h as u64, at(&m), NET_MSG_LEN as u64, 0)
}
fn recv(h: i64, b: &mut [u8], flags: u32) -> (i64, NetMsg) {
    let mut m = NetMsg { buf: b.as_mut_ptr() as u64, len: b.len() as u64, flags, ..NetMsg::default() };
    let r = sys(SYS_NET_RECV, h as u64, &raw mut m as u64, NET_MSG_LEN as u64, 0);
    // SAFETY: as `accept`.
    (r, unsafe { core::ptr::read_volatile(&m) })
}
fn shutdown(h: i64, how: u64) -> i64 {
    sys(SYS_NET_SHUTDOWN, h as u64, how, 0, 0)
}
fn addr(h: i64, which: u64) -> (i64, NetAddr) {
    let mut a = NetAddr::default();
    let r = sys(SYS_NET_ADDR, h as u64, which, &raw mut a as u64, L);
    // SAFETY: as `accept`.
    (r, unsafe { core::ptr::read_volatile(&a) })
}
fn port(h: i64) -> u16 {
    addr(h, NET_ADDR_OWN).1.port
}
fn set(h: i64, option: u64, v: u64) -> i64 {
    sys(SYS_NET_OPTION, h as u64, option, 1, v)
}
fn ask(h: i64, option: u64) -> i64 {
    sys(SYS_NET_OPTION, h as u64, option, 0, 0)
}
fn nowait(h: i64, on: bool) {
    sys(SYS_FILE_FLAGS, h as u64, FILE_FLAG_NOWAIT, if on { FILE_FLAG_NOWAIT } else { 0 }, 0);
}
const S: u64 = 1_000_000_000;
/// What `h` is ready for, of `want`, within `ns`.
fn poll(h: i64, want: u32, ns: u64) -> i64 {
    let mut p = PollItem { handle: h as u64, want, ready: 0 };
    let r = sys(SYS_POLL, &raw mut p as u64, 1, ns, 0);
    // SAFETY: as `accept`.
    if r < 0 { r } else { i64::from(unsafe { core::ptr::read_volatile(&p) }.ready) }
}
/// A listener on `a` with a free port, and where it is.
fn server(a: NetAddr, backlog: u64) -> (i64, NetAddr) {
    let h = socket(a.family, NET_STREAM);
    let ok = bind(h, a) == 0 && listen(h, backlog) == 0;
    (if ok { h } else { EIO }, NetAddr { port: port(h), ..a })
}
/// Two ends of a connection.
fn pair(a: NetAddr) -> (i64, i64) {
    let (s, to) = server(a, 8);
    let c = socket(a.family, NET_STREAM);
    if connect(c, to) != 0 {
        return (EIO, EIO);
    }
    let (p, _) = accept(s);
    close(s);
    (c, p)
}

fn stream(l: &mut Leg, a: NetAddr) {
    let (s, to) = server(a, 8);
    l.yes(b"listen", s >= 0 && to.port != 0).is(b"listening", ask(s, NET_OPT_LISTENING), 1);
    let c = socket(a.family, NET_STREAM);
    l.is(b"own-none", addr(c, NET_ADDR_OWN).1.port as i64, 0).is(b"no-peer", addr(c, NET_ADDR_PEER).0, ENOTCONN);
    l.is(b"connect", connect(c, to), 0).is(b"again", connect(c, to), EISCONN).yes(b"peer", addr(c, NET_ADDR_PEER).1 == to);
    let (p, from) = accept(s);
    l.yes(b"accept", p >= 0).yes(b"from", from == addr(c, NET_ADDR_OWN).1).yes(b"at", addr(p, NET_ADDR_OWN).1 == to);
    l.is(b"kind", stat(p).1.kind as i64, FILE_KIND_SOCKET as i64);
    let mut b = [0u8; 16];
    l.is(b"write", write(c, b"hello", FILE_AT_POS), 5).is(b"peek", recv(p, &mut b, NET_PEEK).0, 5).is(b"readable", ask(p, NET_OPT_READABLE), 5);
    l.is(b"read", read(p, &mut b, FILE_AT_POS), 5).yes(b"bytes", b[..5] == *b"hello").is(b"place", read(p, &mut b, 0), ESPIPE);
    l.is(b"answer", send(p, b"yes", NetAddr::default(), 0), 3).is(b"heard", recv(c, &mut b, 0).0, 3);
    l.is(b"with-address", send(p, b"x", to, 0), EISCONN);
    // Half closed: the end is read, the other way goes on.
    l.is(b"shut", shutdown(c, NET_SHUT_WRITE), 0).is(b"shut-again", shutdown(c, NET_SHUT_WRITE), 0);
    l.is(b"end", read(p, &mut b, FILE_AT_POS), 0).is(b"late", write(p, b"late", FILE_AT_POS), 4).is(b"late-read", read(c, &mut b, FILE_AT_POS), 4);
    l.is(b"no-more", write(c, b"x", FILE_AT_POS), EPIPE);
    close(p);
    l.is(b"end-2", read(c, &mut b, FILE_AT_POS), 0);
    close(c);
    close(s);
}
fn leg_tcp4(l: &mut Leg) {
    stream(l, v4(HOME4, 0));
    stream(l, v4([127, 0, 0, 2], 0));
}
fn leg_tcp6(l: &mut Leg) {
    stream(l, v6(1, 0));
}

/// 1 MiB through 128 KiB of buffer: both sides without waiting, the poll says when.
fn leg_much(l: &mut Leg) {
    const ALL: usize = 1 << 20;
    let (c, p) = pair(v4(HOME4, 0));
    l.yes(b"pair", c >= 0 && p >= 0);
    nowait(c, true);
    nowait(p, true);
    let (mut out, mut inn, mut bad, mut full) = (0usize, 0usize, 0, 0);
    let mut b = [0u8; 4096];
    while inn < ALL && l.ok {
        while out < ALL {
            for (i, x) in b.iter_mut().enumerate() {
                *x = ((out + i) % 251) as u8;
            }
            let n = write(c, &b[..(ALL - out).min(4096)], FILE_AT_POS);
            if n == EAGAIN {
                full += 1;
                break;
            }
            l.yes(b"write", n > 0);
            out += n.max(1) as usize;
        }
        l.yes(b"poll", poll(p, POLL_READ, 5 * S) & POLL_READ as i64 != 0);
        loop {
            let n = read(p, &mut b, FILE_AT_POS);
            if n <= 0 {
                l.is(b"read", n, EAGAIN);
                break;
            }
            bad += b[..n as usize].iter().enumerate().filter(|(i, x)| **x != ((inn + i) % 251) as u8).count();
            inn += n as usize;
        }
    }
    l.is(b"bytes", inn as i64, ALL as i64).is(b"wrong", bad as i64, 0).yes(b"was-full", full > 0);
    close(c);
    close(p);
}

/// Another program connects while this one sleeps in ACCEPT, and sends while it sleeps in READ.
fn leg_wake(l: &mut Leg) {
    const ME: &[u8] = b"/apps/FILES.ELF";
    let (s, to) = server(v4(HOME4, 0), 8);
    let (mut d, mut i, mut n) = ([0u8; 5], 5, to.port);
    while n > 0 {
        i -= 1;
        d[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    let w = |s: &[u8]| SpawnArg { ptr: s.as_ptr() as u64, len: s.len() as u64 };
    let v = [w(ME), w(b"netpeer"), w(&d[i..])];
    l.yes(b"child", sys(SYS_SPAWN_PATH, ME.as_ptr() as u64, ME.len() as u64, v.as_ptr() as u64, 3) > 0);
    set(s, NET_OPT_READ_TIMEOUT, 20 * S);
    let (p, _) = accept(s);
    let mut b = [0u8; 8];
    l.yes(b"accept", p >= 0).is(b"inherited", ask(p, NET_OPT_READ_TIMEOUT), (20 * S) as i64);
    l.is(b"read", read(p, &mut b, FILE_AT_POS), 4).yes(b"ping", b[..4] == *b"ping").is(b"end", read(p, &mut b, FILE_AT_POS), 0);
    close(p);
    close(s);
}
pub fn peer(p: &[u8]) -> u64 {
    let port = p.iter().fold(0u16, |n, d| n.wrapping_mul(10).wrapping_add(u16::from(d - b'0')));
    sys(SYS_SLEEP_MS, 300, 0, 0, 0);
    let h = socket(NET_V4, NET_STREAM);
    let ok = connect(h, v4(HOME4, port)) == 0;
    sys(SYS_SLEEP_MS, 300, 0, 0, 0);
    // The program ends right after: what it wrote arrives all the same.
    (ok && write(h, b"ping", FILE_AT_POS) == 4) as u64
}

/// Wait for a datagram that never comes: by the old call 43, which has its own time, and by the new one with a timeout. 1: both
/// waited, 2: the new one did, and the old calls have no card here.
pub fn hush() -> u64 {
    let (old, mut b) = (sys(SYS_SOCKET, 2, 2, 0, 0), [0u8; 64]);
    let bound = sys(SYS_BIND, old as u64, 5_353, 0, 0);
    let r = sys(SYS_RECVFROM, old as u64, b.as_mut_ptr() as u64, b.len() as u64, 0);
    let h = socket(NET_V4, NET_DATAGRAM);
    let (c, t) = (bind(h, v4(HOME4, 0)), set(h, NET_OPT_READ_TIMEOUT, S / 2));
    let (n, _) = recv(h, &mut b, 0);
    let waited = old >= 0 && bound == 0 && r == EAGAIN;
    let ok = (waited || old == ENODEV) && h >= 0 && c == 0 && t == 0 && n == EAGAIN;
    if !ok || !waited {
        Line::new().put(b"[files] hush old=").dec(old).put(b" bind=").dec(bound).put(b" recvfrom=").dec(r).put(b" new=").dec(h).put(b" bind=").dec(c).put(b" timeout=").dec(t).put(b" recv=").dec(n).say();
    }
    if ok && !waited { 2 } else { ok as u64 }
}

/// Every address of a name, then the page on its first one: over the network, so the person is asked.
pub fn get(name: &[u8], port: &[u8]) -> u64 {
    let mut a = [NetAddr::default(); 8];
    let n = sys(SYS_NET_RESOLVE, name.as_ptr() as u64, name.len() as u64, a.as_mut_ptr() as u64, a.len() as u64);
    // SAFETY: a live local; read as the kernel left it.
    let got = unsafe { core::ptr::read_volatile(&a) };
    let v4s = got.iter().filter(|a| a.family == NET_V4).count() as i64;
    let v6s = got.iter().filter(|a| a.family == NET_V6).count() as i64;
    Line::new().put(b"[files] name=").put(name).put(b" answer=").dec(n).put(b" v4=").dec(v4s).put(b" v6=").dec(v6s).put(b" first=").dec(i64::from(got[0].addr[0])).put(b"..").dec(i64::from(got[0].addr[3])).say();
    if n <= 0 || port.is_empty() {
        return 0;
    }
    let port = port.iter().fold(0u16, |n, d| n.wrapping_mul(10).wrapping_add(u16::from(d.wrapping_sub(b'0'))));
    let h = socket(NET_V4, NET_STREAM);
    let c = connect(h, NetAddr { port, ..got[0] });
    let w = if c == 0 { write(h, b"GET / HTTP/1.0\r\n\r\n", FILE_AT_POS) } else { 0 };
    let (mut b, mut all, mut end) = ([0u8; 4096], 0, 0);
    while w > 0 {
        end = read(h, &mut b, FILE_AT_POS);
        if end <= 0 {
            break;
        }
        all += end;
    }
    Line::new().put(b"[files] page connect=").dec(c).put(b" sent=").dec(w).put(b" bytes=").dec(all).put(b" end=").dec(end).say();
    close(h);
    (c == 0 && all > 0 && end == 0) as u64
}

/// More than one connection waits, more than the backlog do not; none is lost.
fn leg_backlog(l: &mut Leg) {
    const N: usize = 40;
    let (s, to) = server(v4(HOME4, 0), 128);
    let mut c = [0i64; N];
    for h in c.iter_mut() {
        *h = socket(NET_V4, NET_STREAM);
        l.is(b"socket", (*h).min(0), 0).is(b"connect", connect(*h, to), 0);
    }
    for _ in 0..N {
        let (p, _) = accept(s);
        l.yes(b"accept", p >= 0);
        close(p);
    }
    nowait(s, true);
    l.is(b"empty", accept(s).0, EAGAIN).is(b"not-ready", poll(s, POLL_READ, 0), 0);
    for h in c {
        close(h);
    }
    close(s);
}

fn leg_errors(l: &mut Leg) {
    let c = socket(NET_V4, NET_STREAM);
    l.is(b"refused", connect(c, v4(HOME4, 1)), ECONNREFUSED);
    close(c);
    let c = socket(NET_V4, NET_STREAM);
    l.is(b"refused-any", connect(c, v4([0; 4], 1)), ECONNREFUSED);
    close(c);
    let c = socket(NET_V4, NET_STREAM);
    nowait(c, true);
    let unconnected = poll(c, POLL_READ | POLL_WRITE, 0);
    // Nobody ever listened there, and the kernel knows it: the answer comes at once, and only once.
    let r = connect(c, v4(HOME4, 1));
    Line::new().put(b"[files] nowait refused answer=").dec(r).say();
    l.is(b"at-once", r, ECONNREFUSED).is(b"as-before", poll(c, POLL_READ | POLL_WRITE, 0), unconnected);
    sys(SYS_SLEEP_MS, 50, 0, 0, 0);
    l.is(b"nor-later", poll(c, POLL_READ | POLL_WRITE, 0), unconnected).is(b"no-error", ask(c, NET_OPT_ERROR), 0);
    // The same socket connects after it.
    let (s, to) = server(v4(HOME4, 0), 1);
    let r = connect(c, to);
    l.yes(b"second", r == EINPROGRESS || r == 0).is(b"second-poll", poll(c, POLL_WRITE, 5 * S), POLL_WRITE as i64);
    l.is(b"second-error", ask(c, NET_OPT_ERROR), 0).yes(b"second-peer", addr(c, NET_ADDR_PEER).1 == to);
    close(c);
    close(s);
    l.is(b"family", socket(5, NET_STREAM), EAFNOSUPPORT).is(b"kind", socket(NET_V4, 3), EINVAL).is(b"no-socket", listen(1, 1), ENOTSOCK);
    let (s, to) = server(v4(HOME4, 0), 1);
    let t = socket(NET_V4, NET_STREAM);
    l.is(b"in-use", bind(t, to), EADDRINUSE).is(b"in-use-any", bind(t, v4([0; 4], to.port)), EADDRINUSE);
    l.is(b"not-ours", bind(t, v4([203, 0, 113, 9], 0)), EADDRNOTAVAIL).is(b"bad-length", sys(SYS_NET_BIND, t as u64, at(&to), 16, 0), EINVAL);
    l.is(b"read-unconnected", read(t, &mut [0; 4], FILE_AT_POS), ENOTCONN).is(b"seek", seek(t, 0, FILE_SEEK_START), ESPIPE);
    close(t);
    // Reset: the peer closes with LINGER 0. Told once, then the end.
    let c = socket(NET_V4, NET_STREAM);
    connect(c, to);
    let (p, _) = accept(s);
    set(p, NET_OPT_LINGER, 0);
    close(p);
    l.is(b"reset", read(c, &mut [0; 4], FILE_AT_POS), ECONNRESET).is(b"then-end", read(c, &mut [0; 4], FILE_AT_POS), 0);
    l.is(b"then-broken", write(c, b"x", FILE_AT_POS), EPIPE);
    close(c);
    close(s);
    // An old connection does not keep its port, on whichever side it was closed first.
    let (s, to) = server(v4(HOME4, 0), 8);
    let c = socket(NET_V4, NET_STREAM);
    connect(c, to);
    let (p, _) = accept(s);
    close(p);
    close(s);
    let s = socket(NET_V4, NET_STREAM);
    l.is(b"rebind", bind(s, to), 0).is(b"relisten", listen(s, 1), 0);
    close(c);
    close(s);
}

/// CONNECT with no waiting, POLL, ERROR; the mode is each handle's own.
fn leg_nowait(l: &mut Leg) {
    let (s, to) = server(v4(HOME4, 0), 8);
    let c = socket(NET_V4, NET_STREAM);
    nowait(c, true);
    let r = connect(c, to);
    l.yes(b"begins", r == EINPROGRESS || r == 0).is(b"poll", poll(c, POLL_WRITE, 5 * S), POLL_WRITE as i64);
    l.is(b"error", ask(c, NET_OPT_ERROR), 0).is(b"connected", connect(c, to), EISCONN);
    l.is(b"nothing", read(c, &mut [0; 4], FILE_AT_POS), EAGAIN);
    let d = dup(c, FILE_DUP_ANY);
    set(d, NET_OPT_READ_TIMEOUT, S / 10);
    l.is(b"dup-waits", read(d, &mut [0; 4], FILE_AT_POS), EAGAIN);
    l.is(b"this-once", recv(d, &mut [0; 4], NET_NOWAIT).0, EAGAIN);
    close(c);
    let (p, _) = accept(s);
    l.is(b"dup-lives", write(d, b"d", FILE_AT_POS), 1).is(b"dup-heard", read(p, &mut [0; 4], FILE_AT_POS), 1);
    close(d);
    l.is(b"dup-end", read(p, &mut [0; 4], FILE_AT_POS), 0);
    close(p);
    close(s);
}

fn datagrams(l: &mut Leg, a: NetAddr) {
    let (x, y) = (socket(a.family, NET_DATAGRAM), socket(a.family, NET_DATAGRAM));
    l.is(b"bind", bind(x, a), 0).is(b"bind-y", bind(y, a), 0);
    let (ax, ay) = (addr(x, NET_ADDR_OWN).1, addr(y, NET_ADDR_OWN).1);
    let mut b = [0u8; 64];
    l.is(b"send", send(x, b"one", ay, 0), 3).is(b"empty", send(x, b"", ay, 0), 0).is(b"long", send(x, b"0123456789", ay, 0), 10);
    let (n, m) = recv(y, &mut b, NET_PEEK);
    l.is(b"peek", n, 3).yes(b"from", m.addr == ax);
    l.is(b"recv", recv(y, &mut b, 0).0, 3).is(b"recv-empty", recv(y, &mut b, 0).0, 0);
    let (n, m) = recv(y, &mut b[..4], 0);
    l.is(b"cut", n, 4).is(b"cut-said", i64::from(m.got), i64::from(NET_CUT));
    l.is(b"no-peer", send(x, b"x", NetAddr::default(), 0), EDESTADDRREQ);
    // Connected: it hears its peer alone.
    let z = socket(a.family, NET_DATAGRAM);
    bind(z, a);
    l.is(b"connect", connect(y, ax), 0).is(b"stranger", send(z, b"zz", ay, 0), 2).is(b"friend", send(x, b"xx", ay, 0), 2);
    l.is(b"heard", read(y, &mut b, FILE_AT_POS), 2).yes(b"friend's", b[..2] == *b"xx").is(b"alone", poll(y, POLL_READ, 0), 0);
    l.is(b"undo", connect(y, NetAddr::default()), 0).is(b"heard-again", send(z, b"z", ay, 0), 1).is(b"from-z", recv(y, &mut b, 0).0, 1);
    set(y, NET_OPT_READ_TIMEOUT, S / 20);
    l.is(b"timeout", recv(y, &mut b, 0).0, EAGAIN);
    for h in [x, y, z] {
        close(h);
    }
}
fn leg_udp4(l: &mut Leg) {
    datagrams(l, v4(HOME4, 0));
    let h = socket(NET_V4, NET_DATAGRAM);
    l.is(b"broadcast", send(h, b"x", v4([255; 4], 9), 0), EACCES);
    close(h);
}
fn leg_udp6(l: &mut Leg) {
    datagrams(l, v6(1, 0));
}

/// 65,507 bytes in one piece, and not one more.
fn leg_longest(l: &mut Leg) {
    static mut BIG: [u8; 65_508] = [0; 65_508];
    static mut GOT: [u8; 65_508] = [0; 65_508];
    // SAFETY: one thread, and nothing else names them.
    let (big, got) = unsafe { (&mut *(&raw mut BIG), &mut *(&raw mut GOT)) };
    for (i, b) in big.iter_mut().enumerate() {
        *b = (i % 253) as u8;
    }
    let (x, y) = (socket(NET_V4, NET_DATAGRAM), socket(NET_V4, NET_DATAGRAM));
    bind(y, v4(HOME4, 0));
    let to = addr(y, NET_ADDR_OWN).1;
    l.is(b"send", send(x, &big[..65_507], to, 0), 65_507).is(b"recv", recv(y, got, 0).0, 65_507).yes(b"bytes", got[..65_507] == big[..65_507]);
    l.is(b"too-long", send(x, big, to, 0), EMSGSIZE);
    close(x);
    close(y);
}

/// An IPv6 socket on `::` takes IPv4 too, unless it was told not to.
fn leg_both(l: &mut Leg) {
    let (s, at6) = server(v6(0, 0), 8);
    let c = socket(NET_V4, NET_STREAM);
    l.is(b"v4-to-v6", connect(c, v4(HOME4, at6.port)), 0);
    let (p, from) = accept(s);
    l.yes(b"mapped", from.family == NET_V6 && from.addr[10..] == [0xFF, 0xFF, 127, 0, 0, 1]);
    close(p);
    close(c);
    close(s);
    let s = socket(NET_V6, NET_STREAM);
    l.is(b"default", ask(s, NET_OPT_ONLY_V6), 0).is(b"only", set(s, NET_OPT_ONLY_V6, 1), 0).is(b"bind", bind(s, v6(0, 0)), 0);
    l.is(b"after-bind", set(s, NET_OPT_ONLY_V6, 0), EINVAL).is(b"listen", listen(s, 1), 0);
    let c = socket(NET_V4, NET_STREAM);
    l.is(b"v4-refused", connect(c, v4(HOME4, port(s))), ECONNREFUSED);
    close(c);
    close(s);
}

/// A far IPv6 address with no IPv6 network: told at once, never silence. The line says how long it took.
fn leg_far6(l: &mut Leg) {
    let ns = || sys(SYS_QUERY_NUM, QUERY_BOOT_NS, 0, 0, 0);
    let t = ns();
    let c = socket(NET_V6, NET_STREAM);
    let r = connect(c, far6(443));
    let us = (ns() - t) / 1000;
    Line::new().put(b"[files] far6 answer=").dec(r).put(b" us=").dec(us).say();
    l.is(b"unreachable", r, ENETUNREACH).yes(b"at-once", us < 50_000);
    let d = socket(NET_V6, NET_DATAGRAM);
    l.is(b"datagram", send(d, b"x", far6(53), 0), ENETUNREACH).is(b"connect-datagram", connect(d, far6(53)), ENETUNREACH);
    close(c);
    close(d);
}

fn leg_options(l: &mut Leg) {
    let h = socket(NET_V6, NET_STREAM);
    for (o, was, v) in [
        (NET_OPT_NODELAY, 0, 1),
        (NET_OPT_LINGER, NET_LINGER_OFF, 5_000),
        (NET_OPT_KEEPALIVE, 0, 1),
        (NET_OPT_KEEP_IDLE, 7_200, 60),
        (NET_OPT_TTL_V4, 64, 100),
        (NET_OPT_HOPS_V6, 64, 101),
        (NET_OPT_READ_TIMEOUT, 0, 7),
        (NET_OPT_WRITE_TIMEOUT, 0, 8),
    ] {
        l.is(b"default", ask(h, o), was as i64).is(b"set", set(h, o, v), 0).is(b"kept", ask(h, o), v as i64);
    }
    l.is(b"kind", ask(h, NET_OPT_KIND), NET_STREAM as i64).is(b"family", ask(h, NET_OPT_FAMILY), i64::from(NET_V6));
    l.is(b"not-built", ask(h, NET_OPT_KEEP_COUNT), ENOTSUP).is(b"unknown", ask(h, 99), EINVAL).is(b"not-its", ask(h, NET_OPT_BROADCAST), EINVAL);
    close(h);
    let d = socket(NET_V4, NET_DATAGRAM);
    l.is(b"loop", ask(d, NET_OPT_GROUP_LOOP_V4), 1).is(b"group-ttl", ask(d, NET_OPT_GROUP_TTL_V4), 1).is(b"broadcast", ask(d, NET_OPT_BROADCAST), 0);
    close(d);
}

/// `localhost` without asking anybody.
fn leg_names(l: &mut Leg) {
    let mut a = [NetAddr::default(); 4];
    let name = |n: &[u8], a: &mut [NetAddr]| sys(SYS_NET_RESOLVE, n.as_ptr() as u64, n.len() as u64, a.as_mut_ptr() as u64, a.len() as u64);
    l.is(b"localhost", name(b"localhost", &mut a), 2);
    // SAFETY: a live local; read as the kernel left it.
    let got = unsafe { core::ptr::read_volatile(&a) };
    l.yes(b"v4", got[0] == v4(HOME4, 0)).yes(b"v6", got[1] == v6(1, 0));
    l.is(b"below", name(b"x.LocalHost", &mut a[..1]), 2).is(b"number", name(b"1.2.3.4", &mut a), EINVAL).is(b"empty", name(b"", &mut a), EINVAL);
}

/// As many sockets as handles, and all of them given back.
fn leg_many(l: &mut Leg) {
    // Nothing of the legs before is left open.
    for h in 3..FILE_HANDLES_MAX as i64 {
        let (r, s) = stat(h);
        l.yes(b"left-open", r < 0);
        if r >= 0 {
            Line::new().put(b"[files] left open: handle=").dec(h).put(b" kind=").dec(s.kind as i64).say();
        }
    }
    for _ in 0..2 {
        let mut n = 3;
        let last = loop {
            let h = socket(NET_V4, NET_DATAGRAM);
            if h < 0 {
                break h;
            }
            n += 1;
        };
        l.is(b"errno", last, EMFILE).is(b"count", n, FILE_HANDLES_MAX as i64);
        for h in 3..n {
            close(h);
        }
    }
}

pub const LEGS: [(&[u8], fn(&mut Leg)); 15] = [
    (b"tcp4", leg_tcp4),
    (b"tcp6", leg_tcp6),
    (b"much", leg_much),
    (b"wake", leg_wake),
    (b"backlog", leg_backlog),
    (b"errors", leg_errors),
    (b"nowait", leg_nowait),
    (b"udp4", leg_udp4),
    (b"udp6", leg_udp6),
    (b"longest", leg_longest),
    (b"both", leg_both),
    (b"far6", leg_far6),
    (b"options", leg_options),
    (b"names", leg_names),
    (b"many", leg_many),
];
