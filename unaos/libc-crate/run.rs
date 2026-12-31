// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// A program for UnaOS that calls the C library through the libc crate: select, sockets, names, readv and writev.
// check.py compares every declaration with the headers; this sees that some of them can be called. run.sh builds it.
use std::ffi::{CStr, CString};
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

unsafe extern "C" {
    fn c_clr(fd: i32, set: *mut libc::fd_set);
    fn c_isset(fd: i32, set: *const libc::fd_set) -> i32;
    fn c_set(fd: i32, set: *mut libc::fd_set);
    fn c_zero(set: *mut libc::fd_set);
}

type Outcome = Result<(), String>;

macro_rules! same {
    ($a:expr, $b:expr) => {
        match ($a, $b) {
            (a, b) if a == b => {}
            (a, b) => return Err(format!("line {}: {a:?}, not {b:?}", line!())),
        }
    };
}

/// What the C library gave, or the error it left behind.
fn ok<T: Default + PartialOrd>(what: &str, r: T) -> Result<T, String> {
    if r < T::default() { Err(format!("{what}: {}", io::Error::last_os_error())) } else { Ok(r) }
}

fn bytes(set: &libc::fd_set) -> [u8; size_of::<libc::fd_set>()] {
    // SAFETY: numbers, without a gap.
    unsafe { std::mem::transmute(*set) }
}

fn fd_set_macros() -> Outcome {
    // SAFETY: two sets of our own, and numbers below FD_SETSIZE.
    unsafe {
        let (mut c, mut r): (libc::fd_set, libc::fd_set) = (zeroed(), zeroed());
        let some = [0, 1, 31, 32, 63, 64, 65, 127, 128, 500, 1022, libc::FD_SETSIZE - 1];
        for fd in some {
            c_set(fd, &mut c);
            libc::FD_SET(fd, &mut r);
            same!(bytes(&c), bytes(&r));
        }
        for fd in 0..libc::FD_SETSIZE {
            same!(libc::FD_ISSET(fd, &c), some.contains(&fd));
            same!(c_isset(fd, &r) != 0, some.contains(&fd));
        }
        for fd in [1, 64, 1023] {
            libc::FD_CLR(fd, &mut r);
            same!(libc::FD_ISSET(fd, &r), false);
        }
        same!((0..libc::FD_SETSIZE).filter(|&fd| libc::FD_ISSET(fd, &r)).count(), some.len() - 3);
        // Last, since it is LLVM's own macro that is in question.
        for fd in [1, 64, 1023] {
            c_clr(fd, &mut c);
        }
        same!(bytes(&c) == bytes(&r), true);
        c_zero(&mut c);
        libc::FD_ZERO(&mut r);
        same!((bytes(&c), bytes(&r)), ([0; 128], [0; 128]));
    }
    Ok(())
}

/// One byte of a pipe wakes select; an empty pipe lets it time out.
fn select_on_a_pipe() -> Outcome {
    // SAFETY: every pointer is to something of our own.
    unsafe {
        let mut fds = [0; 2];
        ok("pipe", libc::pipe(fds.as_mut_ptr()))?;
        let look = || {
            let mut set: libc::fd_set = zeroed();
            libc::FD_SET(fds[0], &mut set);
            let mut time = libc::timeval { tv_sec: 0, tv_usec: 20_000 };
            let n = ok("select", libc::select(fds[0] + 1, &mut set, null_mut(), null_mut(), &mut time))?;
            Ok::<_, String>((n, libc::FD_ISSET(fds[0], &set)))
        };
        same!(look()?, (0, false));
        same!(ok("write", libc::write(fds[1], b"x".as_ptr().cast(), 1))?, 1);
        same!(look()?, (1, true));
        libc::close(fds[0]);
        libc::close(fds[1]);
    }
    Ok(())
}

/// Two parts out in one call, and in again cut elsewhere.
fn readv_and_writev() -> Outcome {
    // SAFETY: as above.
    unsafe {
        let mut fds = [0; 2];
        ok("pipe", libc::pipe(fds.as_mut_ptr()))?;
        let part = |b: &[u8]| libc::iovec { iov_base: b.as_ptr() as *mut _, iov_len: b.len() };
        let out = [part(b"abc"), part(b"defgh")];
        same!(ok("writev", libc::writev(fds[1], out.as_ptr(), 2))?, 8);
        let (mut a, mut b) = ([0_u8; 5], [0_u8; 3]);
        let into = [
            libc::iovec { iov_base: a.as_mut_ptr().cast(), iov_len: 5 },
            libc::iovec { iov_base: b.as_mut_ptr().cast(), iov_len: 3 },
        ];
        same!(ok("readv", libc::readv(fds[0], into.as_ptr(), 2))?, 8);
        same!((&a, &b), (b"abcde", b"fgh"));
        libc::close(fds[0]);
        libc::close(fds[1]);
    }
    Ok(())
}

/// getaddrinfo's address is bound and connected to; both ends say who they are.
fn tcp_on_this_machine() -> Outcome {
    // SAFETY: as above, and the list is given back after its last use.
    unsafe {
        let mut hints: libc::addrinfo = zeroed();
        hints.ai_family = libc::AF_INET;
        hints.ai_socktype = libc::SOCK_STREAM;
        hints.ai_flags = libc::AI_NUMERICHOST;
        let mut list = null_mut();
        let host = CString::new("127.0.0.1").unwrap();
        let e = libc::getaddrinfo(host.as_ptr(), null(), &hints, &mut list);
        if e != 0 {
            return Err(format!("getaddrinfo: {}", CStr::from_ptr(libc::gai_strerror(e)).to_string_lossy()));
        }
        let to = &*list;
        same!((to.ai_family, to.ai_socktype), (libc::AF_INET, libc::SOCK_STREAM));
        let server = ok("socket", libc::socket(to.ai_family, to.ai_socktype, to.ai_protocol))?;
        ok("bind", libc::bind(server, to.ai_addr, to.ai_addrlen))?;
        ok("listen", libc::listen(server, 1))?;
        libc::freeaddrinfo(list);

        let mut at: libc::sockaddr_in = zeroed();
        let mut len = size_of::<libc::sockaddr_in>() as libc::socklen_t;
        ok("getsockname", libc::getsockname(server, (&raw mut at).cast(), &mut len))?;
        same!((at.sin_addr.s_addr, at.sin_port != 0), (libc::htonl(libc::INADDR_LOOPBACK), true));
        let client = ok("socket", libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0))?;
        ok("connect", libc::connect(client, (&raw const at).cast(), len))?;
        let mut peer: libc::sockaddr_in = zeroed();
        let peer_of = ok("accept", libc::accept(server, (&raw mut peer).cast(), &mut len))?;
        same!(ok("send", libc::send(client, b"hello".as_ptr().cast(), 5, libc::MSG_NOSIGNAL))?, 5);
        let mut got = [0_u8; 5];
        same!(ok("recv", libc::recv(peer_of, got.as_mut_ptr().cast(), 5, libc::MSG_WAITALL))?, 5);
        same!(&got, b"hello");

        let on: i32 = 1;
        let size = size_of::<i32>() as libc::socklen_t;
        ok("setsockopt", libc::setsockopt(client, libc::IPPROTO_TCP, libc::TCP_NODELAY, (&raw const on).cast(), size))?;
        let (mut is, mut size) = (0_i32, size);
        ok("getsockopt", libc::getsockopt(client, libc::IPPROTO_TCP, libc::TCP_NODELAY, (&raw mut is).cast(), &mut size))?;
        same!(is != 0, true);

        let (mut name, mut port) = ([0; libc::NI_MAXHOST], [0; libc::NI_MAXSERV]);
        let numbers = libc::NI_NUMERICHOST | libc::NI_NUMERICSERV;
        let (n, p) = (name.len() as libc::socklen_t, port.len() as libc::socklen_t);
        same!(libc::getnameinfo((&raw const peer).cast(), len, name.as_mut_ptr(), n, port.as_mut_ptr(), p, numbers), 0);
        same!(CStr::from_ptr(name.as_ptr()).to_bytes(), b"127.0.0.1");
        same!(CStr::from_ptr(port.as_ptr()).to_str().unwrap(), u16::from_be(peer.sin_port).to_string());
        for fd in [client, peer_of, server] {
            ok("close", libc::close(fd))?;
        }
    }
    Ok(())
}

fn addresses_as_text() -> Outcome {
    // SAFETY: as above.
    unsafe {
        let mut a: libc::in6_addr = zeroed();
        let text = CString::new("::1").unwrap();
        same!(libc::inet_pton(libc::AF_INET6, text.as_ptr(), (&raw mut a).cast()), 1);
        same!(a.s6_addr, libc::in6addr_loopback.s6_addr);
        let mut back = [0; libc::INET6_ADDRSTRLEN as usize];
        let n = back.len() as libc::socklen_t;
        same!(libc::inet_ntop(libc::AF_INET6, (&raw const a).cast(), back.as_mut_ptr(), n).is_null(), false);
        same!(CStr::from_ptr(back.as_ptr()), &*text);
    }
    Ok(())
}

fn main() {
    let checks: [(&str, fn() -> Outcome); 5] = [
        ("FD_SET, FD_CLR, FD_ISSET, FD_ZERO are as the header's macros", fd_set_macros),
        ("select on a pipe", select_on_a_pipe),
        ("readv and writev", readv_and_writev),
        ("a TCP connection to this machine, from getaddrinfo to getnameinfo", tcp_on_this_machine),
        ("inet_pton and inet_ntop", addresses_as_text),
    ];
    let mut failed = 0;
    for (what, check) in checks {
        match check() {
            Ok(()) => println!("PASS  {what}"),
            Err(e) => {
                failed += 1;
                println!("FAIL  {what}: {e}");
            }
        }
    }
    println!("libc-run: {}", if failed == 0 { "ALL PASS".into() } else { format!("{failed} FAILED") });
    std::process::exit((failed != 0) as i32);
}
