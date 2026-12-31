// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What socket2 does on UnaOS, inside one machine. Any difference ends the program; the last line is ALL PASS. check.sh
//! builds it.
#![feature(tcp_linger)]
use std::io::{ErrorKind, IoSlice, IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::net::*;
use std::time::{Duration, Instant};

use socket2::*;

type R = std::io::Result<()>;
type Test = (&'static str, fn() -> R);
fn addr(v6: bool) -> SockAddr {
    let ip: IpAddr = if v6 { Ipv6Addr::LOCALHOST.into() } else { Ipv4Addr::LOCALHOST.into() };
    SocketAddr::from((ip, 0)).into()
}
fn domain(v6: bool) -> Domain {
    if v6 { Domain::IPV6 } else { Domain::IPV4 }
}
fn uninit(b: &mut [u8]) -> &mut [MaybeUninit<u8>] {
    unsafe { &mut *(b as *mut [u8] as *mut [MaybeUninit<u8>]) }
}
fn listener(v6: bool) -> std::io::Result<Socket> {
    let l = Socket::new(domain(v6), Type::STREAM, Some(Protocol::TCP))?;
    l.set_reuse_address(true)?;
    assert!(l.reuse_address()?);
    l.bind(&addr(v6))?;
    l.listen(8)?;
    Ok(l)
}
fn pair(v6: bool) -> std::io::Result<(Socket, Socket)> {
    let l = listener(v6)?;
    let c = Socket::new(domain(v6), Type::STREAM, None)?;
    c.connect(&l.local_addr()?)?;
    let (s, peer) = l.accept()?;
    assert_eq!(peer.as_socket(), c.local_addr()?.as_socket());
    assert_eq!(c.peer_addr()?.as_socket(), l.local_addr()?.as_socket());
    Ok((c, s))
}
fn stream(v6: bool) -> R {
    let (mut c, mut s) = pair(v6)?;
    assert_eq!(c.r#type()?, Type::STREAM);
    c.write_all(b"hello")?;
    let mut b = [0; 8];
    assert_eq!(s.peek(uninit(&mut b))?, 5);
    assert_eq!(s.read(&mut b)?, 5);
    assert_eq!(&b[..5], b"hello");
    assert_eq!(
        s.write_vectored(&[IoSlice::new(b"ab"), IoSlice::new(b""), IoSlice::new(b"cde")])?,
        5
    );
    let (mut x, mut y) = ([0; 3], [0; 8]);
    assert_eq!(c.read_vectored(&mut [IoSliceMut::new(&mut x), IoSliceMut::new(&mut y)])?, 5);
    assert_eq!((&x, &y[..2]), (b"abc", &b"de"[..]));
    // More than one message holds: what is sent is what was said to be sent.
    let big = vec![7u8; 100_000];
    let n = s.send_vectored(&[IoSlice::new(&big), IoSlice::new(&big)])?;
    assert!(n > 0 && n <= 1 << 16, "{n}");
    let mut got = 0;
    while got < n {
        let mut b = [0; 4096];
        let m = c.recv(uninit(&mut b))?;
        assert!(b[..m].iter().all(|&x| x == 7));
        got += m;
    }
    assert_eq!(got, n);
    let c2 = c.try_clone()?;
    c.shutdown(Shutdown::Write)?;
    assert_eq!(s.read(&mut b)?, 0);
    drop(c);
    assert!(c2.peer_addr()?.as_socket().is_some());
    Ok(())
}
fn datagram(v6: bool) -> R {
    let new = || -> std::io::Result<Socket> {
        let s = Socket::new(domain(v6), Type::DGRAM, Some(Protocol::UDP))?;
        s.bind(&addr(v6))?;
        Ok(s)
    };
    let (a, b) = (new()?, new()?);
    let (to, me) = (b.local_addr()?, a.local_addr()?);
    assert_eq!(a.r#type()?, Type::DGRAM);
    let mut buf = [0; 16];
    a.send_to(b"one", &to)?;
    assert_eq!(b.peek_sender()?.as_socket(), me.as_socket());
    let (n, from) = b.recv_from(uninit(&mut buf))?;
    assert_eq!((&buf[..n], from.as_socket()), (&b"one"[..], me.as_socket()));
    // Whole through several buffers, also an empty one.
    assert_eq!(a.send_to_vectored(&[IoSlice::new(b"tw"), IoSlice::new(b"o!")], &to)?, 4);
    let (mut x, mut y) = ([0; 1], [0; 9]);
    let mut v = [MaybeUninitSlice::new(uninit(&mut x)), MaybeUninitSlice::new(uninit(&mut y))];
    let (n, f, from) = b.recv_from_vectored(&mut v)?;
    assert_eq!((n, f.is_truncated(), from.as_socket()), (4, false, me.as_socket()));
    assert_eq!((&x, &y[..3]), (b"t", &b"wo!"[..]));
    a.send_to(b"", &to)?;
    assert_eq!(b.recv_from(uninit(&mut buf))?.0, 0);
    // Cut short, in one buffer and in two.
    for two in [false, true] {
        a.send_to(b"longer", &to)?;
        let (mut x, mut y) = ([0; 2], [0; 2]);
        let mut v = vec![MaybeUninitSlice::new(uninit(&mut x))];
        if two {
            v.push(MaybeUninitSlice::new(uninit(&mut y)));
        }
        let want = v.len() * 2;
        let (n, f) = b.recv_vectored(&mut v)?;
        assert_eq!((n, f.is_truncated()), (want, true));
    }
    let long = [0; 40_000];
    let e = a.send_to_vectored(&[IoSlice::new(&long), IoSlice::new(&long)], &to).unwrap_err();
    assert_eq!(e.raw_os_error(), Some(90), "{e}");
    let bufs = [IoSlice::new(b"ms"), IoSlice::new(b"g")];
    a.sendmsg(&MsgHdr::new().with_addr(&to).with_buffers(&bufs), 0)?;
    assert_eq!(b.recv(uninit(&mut buf))?, 3);
    let e = a.sendmsg(&MsgHdr::new().with_addr(&to).with_buffers(&bufs).with_control(b"x"), 0);
    assert_eq!(e.unwrap_err().kind(), ErrorKind::Unsupported);
    a.connect(&to)?;
    a.sendmsg(&MsgHdr::new().with_buffers(&bufs), 0)?;
    assert_eq!(b.recv(uninit(&mut buf))?, 3);
    Ok(())
}
/// An option that the kernel knows and says it has not built is said here, and nothing else is forgiven.
fn built(what: &str, r: R) -> bool {
    match r {
        Err(e) if e.raw_os_error() == Some(95) => {
            println!("      NOT IN THIS KERNEL: {what}");
            false
        }
        r => r.map(|()| true).unwrap(),
    }
}
fn options() -> R {
    let (c, _s) = pair(false)?;
    for on in [true, false] {
        c.set_tcp_nodelay(on)?;
        c.set_keepalive(on)?;
        assert_eq!((c.tcp_nodelay()?, c.keepalive()?), (on, on));
    }
    assert_eq!(c.linger()?, None);
    for l in [Some(Duration::from_secs(3)), Some(Duration::ZERO), None] {
        c.set_linger(l)?;
        assert_eq!(c.linger()?, l);
    }
    // std can set less than a second; it is not to look like 0.
    c.set_linger(Some(Duration::MAX))?;
    assert!(c.linger()?.unwrap() > Duration::from_secs(1_000_000));
    c.set_linger(None)?;
    c.set_tcp_keepalive(&TcpKeepalive::new().with_time(Duration::from_secs(70)))?;
    let every = c.set_tcp_keepalive(&TcpKeepalive::new().with_interval(Duration::from_secs(9)));
    let _every = built("time between keepalives", every);
    assert!(c.keepalive()?);
    #[cfg(feature = "all")]
    {
        if built("number of keepalives", c.set_tcp_keepalive(&TcpKeepalive::new().with_retries(4)))
        {
            assert_eq!(c.tcp_keepalive_retries()?, 4);
        }
        assert_eq!(c.tcp_keepalive_time()?, Duration::from_secs(70));
        if _every {
            assert_eq!(c.tcp_keepalive_interval()?, Duration::from_secs(9));
        }
        assert!(!c.nonblocking()?);
        c.set_nonblocking(true)?;
        assert!(c.nonblocking()?);
        assert!(!c.try_clone()?.nonblocking()?);
        c.set_nonblocking(false)?;
    }
    c.set_ttl_v4(9)?;
    assert_eq!(c.ttl_v4()?, 9);
    assert_eq!(c.set_ttl_v4(0).unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(c.set_ttl_v4(u32::MAX).unwrap_err().kind(), ErrorKind::InvalidInput);
    if built("type of service", c.set_tos_v4(16)) {
        assert_eq!(c.tos_v4()?, 16);
    }
    assert!(c.recv_buffer_size()? > 0 && c.send_buffer_size()? > 0);
    c.set_recv_buffer_size(65536)?;
    c.set_send_buffer_size(65536)?;
    assert!(c.take_error()?.is_none());
    let u = Socket::new(Domain::IPV6, Type::DGRAM, None)?;
    u.set_only_v6(true)?;
    assert!(u.only_v6()?);
    u.set_unicast_hops_v6(5)?;
    u.set_multicast_hops_v6(6)?;
    u.set_multicast_loop_v6(false)?;
    u.set_multicast_if_v6(1)?;
    assert_eq!((u.unicast_hops_v6()?, u.multicast_hops_v6()?), (5, 6));
    assert_eq!((u.multicast_loop_v6()?, u.multicast_if_v6()?), (false, 1));
    u.bind(&addr(true))?;
    let group = "ff02::fb".parse().unwrap();
    u.join_multicast_v6(&group, 1)?;
    u.leave_multicast_v6(&group, 1)?;
    let u = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    u.set_broadcast(true)?;
    u.set_multicast_ttl_v4(3)?;
    u.set_multicast_loop_v4(false)?;
    u.set_multicast_if_v4(&Ipv4Addr::LOCALHOST)?;
    assert_eq!((u.broadcast()?, u.multicast_ttl_v4()?, u.multicast_loop_v4()?), (true, 3, false));
    assert_eq!(u.multicast_if_v4()?, Ipv4Addr::LOCALHOST);
    u.bind(&addr(false))?;
    let group = Ipv4Addr::new(224, 0, 0, 251);
    u.join_multicast_v4(&group, &Ipv4Addr::LOCALHOST)?;
    u.leave_multicast_v4(&group, &Ipv4Addr::LOCALHOST)?;
    assert!(u.leave_multicast_v4(&group, &Ipv4Addr::LOCALHOST).is_err());
    Ok(())
}
fn waits() -> R {
    let (c, _s) = pair(false)?;
    let mut b = [0; 4];
    assert_eq!(c.read_timeout()?, None);
    let t = Duration::from_millis(150);
    c.set_read_timeout(Some(t))?;
    c.set_write_timeout(Some(t))?;
    assert_eq!((c.read_timeout()?, c.write_timeout()?), (Some(t), Some(t)));
    let start = Instant::now();
    assert_eq!(c.recv(uninit(&mut b)).unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(start.elapsed() >= t);
    c.set_read_timeout(None)?;
    c.set_nonblocking(true)?;
    assert_eq!(c.recv(uninit(&mut b)).unwrap_err().kind(), ErrorKind::WouldBlock);
    let l = listener(false)?;
    let to = l.local_addr()?;
    let c = Socket::new(Domain::IPV4, Type::STREAM, None)?;
    c.connect_timeout(&to, Duration::from_secs(5))?;
    assert_eq!(c.peer_addr()?.as_socket(), to.as_socket());
    drop(l);
    let c = Socket::new(Domain::IPV4, Type::STREAM, None)?;
    let e = c.connect_timeout(&to, Duration::from_secs(5)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::ConnectionRefused);
    Ok(())
}
fn std_types() -> R {
    let l: TcpListener = listener(false)?.into();
    let c = TcpStream::connect(l.local_addr()?)?;
    let (mut s, _) = l.accept()?;
    c.set_linger(Some(Duration::from_millis(1)))?;
    let r = SockRef::from(&c);
    assert_eq!(r.linger()?, Some(Duration::from_secs(1)));
    r.set_linger(None)?;
    r.send(b"ref")?;
    let mut b = [0; 3];
    s.read_exact(&mut b)?;
    assert_eq!(&b, b"ref");
    let c: Socket = c.into();
    assert_eq!(c.r#type()?, Type::STREAM);
    let _: Socket = UdpSocket::bind("127.0.0.1:0")?.into();
    Ok(())
}
fn refused() -> R {
    let kind = |r: std::io::Result<Socket>| r.unwrap_err().raw_os_error();
    assert_eq!(kind(Socket::new(Domain::UNIX, Type::STREAM, None)), Some(97));
    assert_eq!(kind(Socket::new(Domain::IPV4, Type::from(3), None)), Some(22));
    assert_eq!(kind(Socket::new(Domain::IPV4, Type::from(3), Some(Protocol::ICMPV4))), Some(95));
    assert_eq!(kind(Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::UDP))), Some(95));
    assert_eq!(SockAddr::unix("/x").unwrap_err().raw_os_error(), Some(97));
    let v6 = SocketAddrV6::new(Ipv6Addr::LOCALHOST, 5, 6, 7);
    assert_eq!(SockAddr::from(v6).as_socket_ipv6(), Some(v6));
    assert_eq!(
        format!("{:?} {:?} {:?}", Domain::IPV6, Type::DGRAM, Protocol::TCP),
        "AF_INET6 SOCK_DGRAM IPPROTO_TCP"
    );
    assert_eq!((i32::from(Domain::IPV4), i32::from(Domain::IPV6)), (2, 10));
    Ok(())
}
fn main() {
    let all: [Test; 8] = [
        ("stream v4", || stream(false)),
        ("stream v6", || stream(true)),
        ("datagram v4", || datagram(false)),
        ("datagram v6", || datagram(true)),
        ("options", options),
        ("waits", waits),
        ("std's types", std_types),
        ("refused", refused),
    ];
    for (name, f) in &all {
        println!("start {name}");
        f().unwrap();
        println!("PASS {name}");
    }
    println!("ALL PASS");
}
