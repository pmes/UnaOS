// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! UnaOS: a socket is a handle, as a file is. This calls the kernel, through the same crate as std.

use std::cmp::min;
use std::ffi::{c_char, c_int as c_int_, c_uint, c_ulong, c_ushort, c_void};
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::{align_of, size_of, MaybeUninit};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown};
use std::os::unaos::io::{
    AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, IntoRawHandle, OwnedHandle, RawHandle,
};
use std::path::Path;
use std::slice;
use std::time::{Duration, Instant};

use unaos_abi::{self as abi, NetAddr, NetGroup, NetMsg, PollItem};

use crate::{MsgHdr, RecvFlags, SockAddr, SockAddrStorage, TcpKeepalive};

#[allow(non_camel_case_types)]
pub(crate) type c_int = c_int_;

// The kernel's own numbers for the families are others. These are the ones most C libraries have,
// because crates that call C pass them on as they are.
pub(crate) const AF_UNSPEC: c_int = 0;
pub(crate) const AF_UNIX: c_int = 1;
pub(crate) const AF_INET: c_int = 2;
pub(crate) const AF_INET6: c_int = 10;
pub(crate) const SOCK_STREAM: c_int = abi::NET_STREAM as c_int;
pub(crate) const SOCK_DGRAM: c_int = abi::NET_DATAGRAM as c_int;
pub(crate) const IPPROTO_ICMP: c_int = 1;
pub(crate) const IPPROTO_TCP: c_int = 6;
pub(crate) const IPPROTO_UDP: c_int = 17;
pub(crate) const IPPROTO_ICMPV6: c_int = 58;

// The flags of a call are the kernel's.
pub(crate) const MSG_PEEK: c_int = abi::NET_PEEK as c_int;
/// In [`RecvFlags`].
pub(crate) const MSG_TRUNC: c_int = abi::NET_CUT as c_int;

pub(crate) const EINPROGRESS: c_int = -abi::EINPROGRESS as c_int;

// The kernel has one list of options and no levels, so these say nothing.
pub(crate) const SOL_SOCKET: c_int = 0;
pub(crate) const IPPROTO_IP: c_int = 0;
pub(crate) const IPPROTO_IPV6: c_int = 0;

pub(crate) const SO_ERROR: c_int = abi::NET_OPT_ERROR as c_int;
pub(crate) const SO_TYPE: c_int = abi::NET_OPT_KIND as c_int;
pub(crate) const SO_RCVTIMEO: c_int = abi::NET_OPT_READ_TIMEOUT as c_int;
pub(crate) const SO_SNDTIMEO: c_int = abi::NET_OPT_WRITE_TIMEOUT as c_int;
pub(crate) const SO_LINGER: c_int = abi::NET_OPT_LINGER as c_int;
pub(crate) const SO_KEEPALIVE: c_int = abi::NET_OPT_KEEPALIVE as c_int;
pub(crate) const SO_BROADCAST: c_int = abi::NET_OPT_BROADCAST as c_int;
/// Old connections never hinder a bind, so for a stream this changes nothing.
pub(crate) const SO_REUSEADDR: c_int = abi::NET_OPT_SHARE_PORT as c_int;
pub(crate) const SO_RCVBUF: c_int = abi::NET_OPT_RECV_SIZE as c_int;
pub(crate) const SO_SNDBUF: c_int = abi::NET_OPT_SEND_SIZE as c_int;
pub(crate) const TCP_NODELAY: c_int = abi::NET_OPT_NODELAY as c_int;
const TCP_KEEPIDLE: c_int = abi::NET_OPT_KEEP_IDLE as c_int;
pub(crate) const TCP_KEEPINTVL: c_int = abi::NET_OPT_KEEP_EVERY as c_int;
pub(crate) const TCP_KEEPCNT: c_int = abi::NET_OPT_KEEP_COUNT as c_int;
pub(crate) const IP_TTL: c_int = abi::NET_OPT_TTL_V4 as c_int;
pub(crate) const IP_TOS: c_int = abi::NET_OPT_TOS_V4 as c_int;
pub(crate) const IP_MULTICAST_IF: c_int = abi::NET_OPT_GROUP_IFACE_V4 as c_int;
pub(crate) const IP_MULTICAST_TTL: c_int = abi::NET_OPT_GROUP_TTL_V4 as c_int;
pub(crate) const IP_MULTICAST_LOOP: c_int = abi::NET_OPT_GROUP_LOOP_V4 as c_int;
pub(crate) const IPV6_V6ONLY: c_int = abi::NET_OPT_ONLY_V6 as c_int;
pub(crate) const IPV6_UNICAST_HOPS: c_int = abi::NET_OPT_HOPS_V6 as c_int;
pub(crate) const IPV6_MULTICAST_IF: c_int = abi::NET_OPT_GROUP_IFACE_V6 as c_int;
pub(crate) const IPV6_MULTICAST_HOPS: c_int = abi::NET_OPT_GROUP_HOPS_V6 as c_int;
pub(crate) const IPV6_MULTICAST_LOOP: c_int = abi::NET_OPT_GROUP_LOOP_V6 as c_int;
// Not options for the kernel, but what `net_group` does with an `IpMreq` or an `Ipv6Mreq`.
pub(crate) const IP_ADD_MEMBERSHIP: c_int = abi::NET_GROUP_JOIN as c_int;
pub(crate) const IP_DROP_MEMBERSHIP: c_int = abi::NET_GROUP_LEAVE as c_int;
pub(crate) const IPV6_ADD_MEMBERSHIP: c_int = IP_ADD_MEMBERSHIP;
pub(crate) const IPV6_DROP_MEMBERSHIP: c_int = IP_DROP_MEMBERSHIP;

// The layouts of the C library, for who takes a `SockAddr` to C.

#[allow(non_camel_case_types)]
pub(crate) type sa_family_t = c_ushort;
#[allow(non_camel_case_types)]
pub(crate) type socklen_t = c_ulong;

#[allow(non_camel_case_types)]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct in_addr {
    s_addr: u32,
}

#[allow(non_camel_case_types)]
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub(crate) struct in6_addr {
    s6_addr: [u8; 16],
}

#[allow(non_camel_case_types)]
#[repr(C)]
pub(crate) struct sockaddr_in {
    pub(crate) sin_family: sa_family_t,
    pub(crate) sin_port: u16,
    pub(crate) sin_addr: in_addr,
    pub(crate) sin_zero: [c_char; 8],
}

#[allow(non_camel_case_types)]
#[repr(C)]
pub(crate) struct sockaddr_in6 {
    pub(crate) sin6_family: sa_family_t,
    pub(crate) sin6_port: u16,
    pub(crate) sin6_flowinfo: u32,
    pub(crate) sin6_addr: in6_addr,
    pub(crate) sin6_scope_id: u32,
}

#[allow(non_camel_case_types)]
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub(crate) struct sockaddr_storage {
    pub(crate) ss_family: sa_family_t,
    // Not padding, which a copy may leave out.
    rest: [u8; 126],
}

#[allow(non_camel_case_types)]
pub(crate) struct linger {
    pub(crate) l_onoff: c_int,
    pub(crate) l_linger: c_int,
}

pub(crate) struct IpMreq {
    pub(crate) imr_multiaddr: in_addr,
    pub(crate) imr_interface: in_addr,
}

pub(crate) struct Ipv6Mreq {
    pub(crate) ipv6mr_multiaddr: in6_addr,
    pub(crate) ipv6mr_interface: c_uint,
}

pub(crate) type Bool = c_int;

impl_debug!(
    crate::Domain,
    self::AF_INET,
    self::AF_INET6,
    self::AF_UNIX,
    self::AF_UNSPEC,
);

impl_debug!(crate::Type, self::SOCK_STREAM, self::SOCK_DGRAM);

impl_debug!(
    crate::Protocol,
    self::IPPROTO_ICMP,
    self::IPPROTO_ICMPV6,
    self::IPPROTO_TCP,
    self::IPPROTO_UDP,
);

impl std::fmt::Debug for RecvFlags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecvFlags")
            .field("is_truncated", &self.is_truncated())
            .finish()
    }
}

#[repr(transparent)]
pub struct MaybeUninitSlice<'a>(&'a mut [MaybeUninit<u8>]);

// `Socket::read_vectored` takes the one for the other.
const _: () = assert!(
    size_of::<IoSliceMut<'_>>() == size_of::<MaybeUninitSlice<'_>>()
        && align_of::<IoSliceMut<'_>>() == align_of::<MaybeUninitSlice<'_>>()
);

impl<'a> MaybeUninitSlice<'a> {
    pub(crate) fn new(buf: &'a mut [MaybeUninit<u8>]) -> MaybeUninitSlice<'a> {
        MaybeUninitSlice(buf)
    }

    pub(crate) fn as_slice(&self) -> &[MaybeUninit<u8>] {
        self.0
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [MaybeUninit<u8>] {
        self.0
    }
}

/// What a [`MsgHdr`] holds. All zeros is an empty one.
#[allow(non_camel_case_types)]
pub(crate) struct msghdr {
    name: *const SockAddr,
    /// To [`IoSlice`]s in a [`MsgHdr`].
    iov: *mut c_void,
    iovlen: usize,
    controllen: usize,
    flags: c_int,
}

pub(crate) fn set_msghdr_name(msg: &mut msghdr, name: &SockAddr) {
    msg.name = name;
}

pub(crate) fn set_msghdr_iov(msg: &mut msghdr, ptr: *mut c_void, len: usize) {
    msg.iov = ptr;
    msg.iovlen = len;
}

pub(crate) fn set_msghdr_control(msg: &mut msghdr, _ptr: *mut u8, len: usize) {
    msg.controllen = len;
}

pub(crate) fn set_msghdr_flags(msg: &mut msghdr, flags: c_int) {
    msg.flags = flags;
}

pub(crate) fn msghdr_flags(msg: &msghdr) -> RecvFlags {
    RecvFlags(msg.flags)
}

pub(crate) fn msghdr_control_len(msg: &msghdr) -> usize {
    msg.controllen
}

fn errno(errno: i64) -> io::Error {
    io::Error::from_raw_os_error(-errno as i32)
}

/// What a call answers: below zero is an error.
fn cvt(answer: i64) -> io::Result<u64> {
    u64::try_from(answer).map_err(|_| errno(answer))
}

/// A number of the caller's for the kernel, which has none below zero.
fn unsigned(value: c_int) -> io::Result<u64> {
    u64::try_from(value).map_err(|_| errno(abi::EINVAL))
}

fn to_kernel(addr: &SockAddr) -> io::Result<NetAddr> {
    if let Some(a) = addr.as_socket_ipv4() {
        let port = a.port();
        Ok(NetAddr {
            port,
            ..v4(&to_in_addr(a.ip()))
        })
    } else if let Some(a) = addr.as_socket_ipv6() {
        let (port, flow) = (a.port(), a.flowinfo());
        Ok(NetAddr {
            port,
            flow,
            ..v6(&to_in6_addr(a.ip()), a.scope_id())
        })
    } else if c_int::from(addr.family()) == AF_UNSPEC {
        // For a datagram socket that shall forget its peer.
        Ok(NetAddr::default())
    } else {
        Err(errno(abi::EAFNOSUPPORT))
    }
}

fn v4(ip: &in_addr) -> NetAddr {
    let mut a = NetAddr {
        family: abi::NET_V4,
        ..NetAddr::default()
    };
    a.addr[..4].copy_from_slice(&ip.s_addr.to_ne_bytes());
    a
}

fn v6(ip: &in6_addr, scope: u32) -> NetAddr {
    NetAddr {
        family: abi::NET_V6,
        addr: ip.s6_addr,
        scope,
        ..NetAddr::default()
    }
}

fn from_kernel(a: &NetAddr) -> SockAddr {
    match a.family {
        abi::NET_V4 => {
            let [a0, a1, a2, a3, ..] = a.addr;
            std::net::SocketAddrV4::new(Ipv4Addr::new(a0, a1, a2, a3), a.port).into()
        }
        abi::NET_V6 => std::net::SocketAddrV6::new(a.addr.into(), a.port, a.flow, a.scope).into(),
        // None, as from a stream that tells no sender.
        // SAFETY: nothing of the storage is said to be an address.
        _ => unsafe { SockAddr::new(SockAddrStorage::zeroed(), 0) },
    }
}

pub(crate) type Socket = OwnedHandle;
pub(crate) type RawSocket = RawHandle;

pub(crate) unsafe fn socket_from_raw(socket: RawSocket) -> Socket {
    Socket::from_raw_handle(socket)
}

pub(crate) fn socket_as_raw(socket: &Socket) -> RawSocket {
    socket.as_raw_handle()
}

pub(crate) fn socket_into_raw(socket: Socket) -> RawSocket {
    socket.into_raw_handle()
}

pub(crate) fn socket(family: c_int, ty: c_int, protocol: c_int) -> io::Result<RawSocket> {
    let family = match family {
        AF_INET => abi::NET_V4,
        AF_INET6 => abi::NET_V6,
        _ => return Err(errno(abi::EAFNOSUPPORT)),
    };
    // Each kind of socket has the one protocol.
    match (ty, protocol) {
        (_, 0) | (SOCK_STREAM, IPPROTO_TCP) | (SOCK_DGRAM, IPPROTO_UDP) => {}
        _ => return Err(errno(abi::ENOTSUP)),
    }
    cvt(abi::net_socket(family, unsigned(ty)?))
}

pub(crate) fn bind(socket: RawSocket, addr: &SockAddr) -> io::Result<()> {
    cvt(abi::net_bind(socket, &to_kernel(addr)?)).map(drop)
}

pub(crate) fn connect(socket: RawSocket, addr: &SockAddr) -> io::Result<()> {
    cvt(abi::net_connect(socket, &to_kernel(addr)?)).map(drop)
}

pub(crate) fn poll_connect(socket: &crate::Socket, timeout: Duration) -> io::Result<()> {
    let start = Instant::now();
    let mut item = [PollItem {
        handle: socket.as_raw(),
        want: abi::POLL_WRITE,
        ready: 0,
    }];
    loop {
        let left = timeout.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // A time too long for the kernel's number is as good as none.
        let ns = u64::try_from(left.as_nanos()).unwrap_or(abi::FUTEX_FOREVER);
        if cvt(abi::poll(&mut item, ns))? != 0 {
            return socket.take_error()?.map_or(Ok(()), Err);
        }
    }
}

pub(crate) fn listen(socket: RawSocket, backlog: c_int) -> io::Result<()> {
    cvt(abi::net_listen(socket, backlog.max(0) as u64)).map(drop)
}

pub(crate) fn accept(socket: RawSocket) -> io::Result<(RawSocket, SockAddr)> {
    let mut peer = NetAddr::default();
    let accepted = cvt(abi::net_accept(socket, &mut peer))?;
    Ok((accepted, from_kernel(&peer)))
}

fn addr(socket: RawSocket, which: u64) -> io::Result<SockAddr> {
    let mut addr = NetAddr::default();
    cvt(abi::net_addr(socket, which, &mut addr))?;
    Ok(from_kernel(&addr))
}

pub(crate) fn getsockname(socket: RawSocket) -> io::Result<SockAddr> {
    addr(socket, abi::NET_ADDR_OWN)
}

pub(crate) fn getpeername(socket: RawSocket) -> io::Result<SockAddr> {
    addr(socket, abi::NET_ADDR_PEER)
}

pub(crate) fn try_clone(socket: RawSocket) -> io::Result<RawSocket> {
    cvt(abi::dup(socket))
}

#[cfg(feature = "all")]
pub(crate) fn nonblocking(socket: RawSocket) -> io::Result<bool> {
    cvt(abi::flags(socket, 0, 0)).map(|flags| flags & abi::FILE_FLAG_NOWAIT != 0)
}

pub(crate) fn set_nonblocking(socket: RawSocket, nonblocking: bool) -> io::Result<()> {
    let value = if nonblocking {
        abi::FILE_FLAG_NOWAIT
    } else {
        0
    };
    cvt(abi::flags(socket, abi::FILE_FLAG_NOWAIT, value)).map(drop)
}

pub(crate) fn shutdown(socket: RawSocket, how: Shutdown) -> io::Result<()> {
    let how = match how {
        Shutdown::Read => abi::NET_SHUT_READ,
        Shutdown::Write => abi::NET_SHUT_WRITE,
        Shutdown::Both => abi::NET_SHUT_READ | abi::NET_SHUT_WRITE,
    };
    cvt(abi::net_shutdown(socket, how)).map(drop)
}

/// The kernel takes one buffer for a message. No datagram is longer than this, so it is enough for
/// one that is received whole, and a longer one is refused as too long. A stream may always read
/// or write less than was asked.
const ONE_MESSAGE: usize = 1 << 16;

fn recv_msg(
    socket: RawSocket,
    buf: &mut [MaybeUninit<u8>],
    flags: c_int,
) -> io::Result<(usize, RecvFlags, SockAddr)> {
    let mut msg = NetMsg {
        buf: buf.as_mut_ptr() as u64,
        len: buf.len() as u64,
        flags: flags as u32,
        ..NetMsg::default()
    };
    // SAFETY: `buf` is writable for its length.
    let n = cvt(unsafe { abi::net_recv(socket, &mut msg) })?;
    let flags = RecvFlags((msg.got & abi::NET_CUT) as c_int);
    Ok((n as usize, flags, from_kernel(&msg.addr)))
}

fn send_msg(socket: RawSocket, buf: &[u8], addr: NetAddr, flags: c_int) -> io::Result<usize> {
    let msg = NetMsg {
        buf: buf.as_ptr() as u64,
        len: buf.len() as u64,
        flags: flags as u32,
        addr,
        ..NetMsg::default()
    };
    // SAFETY: `buf` is readable for its length.
    cvt(unsafe { abi::net_send(socket, &msg) }).map(|n| n as usize)
}

fn send_msg_vectored(
    socket: RawSocket,
    bufs: &[IoSlice<'_>],
    addr: NetAddr,
    flags: c_int,
) -> io::Result<usize> {
    if let [buf] = bufs {
        return send_msg(socket, buf, addr, flags);
    }
    let mut all = Vec::new();
    for buf in bufs {
        let room = ONE_MESSAGE - all.len();
        all.extend_from_slice(&buf[..min(buf.len(), room)]);
    }
    send_msg(socket, &all, addr, flags)
}

pub(crate) fn recv(
    socket: RawSocket,
    buf: &mut [MaybeUninit<u8>],
    flags: c_int,
) -> io::Result<usize> {
    recv_msg(socket, buf, flags).map(|(n, _, _)| n)
}

pub(crate) fn recv_vectored(
    socket: RawSocket,
    bufs: &mut [crate::MaybeUninitSlice<'_>],
    flags: c_int,
) -> io::Result<(usize, RecvFlags)> {
    recv_from_vectored(socket, bufs, flags).map(|(n, flags, _)| (n, flags))
}

pub(crate) fn recv_from(
    socket: RawSocket,
    buf: &mut [MaybeUninit<u8>],
    flags: c_int,
) -> io::Result<(usize, SockAddr)> {
    recv_msg(socket, buf, flags).map(|(n, _, addr)| (n, addr))
}

pub(crate) fn recv_from_vectored(
    socket: RawSocket,
    bufs: &mut [crate::MaybeUninitSlice<'_>],
    flags: c_int,
) -> io::Result<(usize, RecvFlags, SockAddr)> {
    if let [buf] = bufs {
        return recv_msg(socket, buf, flags);
    }
    let room = bufs
        .iter()
        .fold(0, |sum: usize, buf| sum.saturating_add(buf.len()));
    let mut all = Vec::<u8>::with_capacity(min(room, ONE_MESSAGE));
    let (n, flags, addr) = recv_msg(socket, all.spare_capacity_mut(), flags)?;
    let mut rest = &all.spare_capacity_mut()[..n];
    for buf in bufs {
        let (now, later) = rest.split_at(min(rest.len(), buf.len()));
        buf[..now.len()].copy_from_slice(now);
        rest = later;
    }
    Ok((n, flags, addr))
}

pub(crate) fn peek_sender(socket: RawSocket) -> io::Result<SockAddr> {
    // One byte, for a stream does not wait to read none.
    recv_from(socket, &mut [MaybeUninit::uninit()], MSG_PEEK).map(|(_, addr)| addr)
}

pub(crate) fn send(socket: RawSocket, buf: &[u8], flags: c_int) -> io::Result<usize> {
    send_msg(socket, buf, NetAddr::default(), flags)
}

pub(crate) fn send_vectored(
    socket: RawSocket,
    bufs: &[IoSlice<'_>],
    flags: c_int,
) -> io::Result<usize> {
    send_msg_vectored(socket, bufs, NetAddr::default(), flags)
}

pub(crate) fn send_to(
    socket: RawSocket,
    buf: &[u8],
    addr: &SockAddr,
    flags: c_int,
) -> io::Result<usize> {
    send_msg(socket, buf, to_kernel(addr)?, flags)
}

pub(crate) fn send_to_vectored(
    socket: RawSocket,
    bufs: &[IoSlice<'_>],
    addr: &SockAddr,
    flags: c_int,
) -> io::Result<usize> {
    send_msg_vectored(socket, bufs, to_kernel(addr)?, flags)
}

pub(crate) fn sendmsg(
    socket: RawSocket,
    msg: &MsgHdr<'_, '_, '_>,
    flags: c_int,
) -> io::Result<usize> {
    let msg = &msg.inner;
    if msg.controllen != 0 {
        return Err(errno(abi::ENOTSUP));
    }
    // SAFETY: null, or from a reference that lives as long as the `MsgHdr`.
    let addr = match unsafe { msg.name.as_ref() } {
        Some(name) => to_kernel(name)?,
        None => NetAddr::default(),
    };
    let bufs = if msg.iov.is_null() {
        &[]
    } else {
        // SAFETY: `MsgHdr::with_buffers` had both from a slice that lives as long as the `MsgHdr`.
        unsafe { slice::from_raw_parts(msg.iov.cast::<IoSlice<'_>>(), msg.iovlen) }
    };
    send_msg_vectored(socket, bufs, addr, flags)
}

/// What the options are asked for as.
pub(crate) trait FromOption {
    fn from_option(value: u64) -> Self;
}

impl FromOption for c_int {
    fn from_option(value: u64) -> c_int {
        c_int::try_from(value).unwrap_or(c_int::MAX)
    }
}

impl FromOption for in_addr {
    fn from_option(value: u64) -> in_addr {
        to_in_addr(&Ipv4Addr::from(value as u32))
    }
}

impl FromOption for linger {
    fn from_option(ms: u64) -> linger {
        if ms == abi::NET_LINGER_OFF {
            linger {
                l_onoff: 0,
                l_linger: 0,
            }
        } else {
            // Up: 0 is another thing than a short time, which std can set.
            linger {
                l_onoff: 1,
                l_linger: ms.div_ceil(1000) as c_int,
            }
        }
    }
}

/// What they are set to.
pub(crate) trait SetOption {
    fn set(self, socket: RawSocket, option: u64) -> i64;
}

impl SetOption for u64 {
    fn set(self, socket: RawSocket, option: u64) -> i64 {
        abi::net_set_option(socket, option, self)
    }
}

impl SetOption for c_int {
    fn set(self, socket: RawSocket, option: u64) -> i64 {
        u64::try_from(self).map_or(abi::EINVAL, |value| value.set(socket, option))
    }
}

impl SetOption for in_addr {
    fn set(self, socket: RawSocket, option: u64) -> i64 {
        u64::from(u32::from(from_in_addr(self))).set(socket, option)
    }
}

impl SetOption for linger {
    fn set(self, socket: RawSocket, option: u64) -> i64 {
        let ms = match u64::try_from(self.l_linger) {
            _ if self.l_onoff == 0 => abi::NET_LINGER_OFF,
            Ok(secs) => min(secs * 1000, abi::NET_LINGER_OFF - 1),
            // More seconds than the C type has.
            Err(_) => abi::NET_LINGER_OFF - 1,
        };
        ms.set(socket, option)
    }
}

impl SetOption for IpMreq {
    fn set(self, socket: RawSocket, op: u64) -> i64 {
        let group = v4(&self.imr_multiaddr);
        let iface = v4(&self.imr_interface);
        abi::net_group(socket, op, &NetGroup { group, iface })
    }
}

impl SetOption for Ipv6Mreq {
    fn set(self, socket: RawSocket, op: u64) -> i64 {
        let group = v6(&self.ipv6mr_multiaddr, 0);
        let iface = v6(&in6_addr { s6_addr: [0; 16] }, self.ipv6mr_interface);
        abi::net_group(socket, op, &NetGroup { group, iface })
    }
}

/// Safe here; the callers are the same for every system.
pub(crate) unsafe fn getsockopt<T: FromOption>(
    socket: RawSocket,
    _level: c_int,
    option: c_int,
) -> io::Result<T> {
    cvt(abi::net_option(socket, option as u64)).map(T::from_option)
}

/// Safe here; the callers are the same for every system.
pub(crate) unsafe fn setsockopt<T: SetOption>(
    socket: RawSocket,
    _level: c_int,
    option: c_int,
    value: T,
) -> io::Result<()> {
    cvt(value.set(socket, option as u64)).map(drop)
}

pub(crate) fn timeout_opt(
    socket: RawSocket,
    _level: c_int,
    option: c_int,
) -> io::Result<Option<Duration>> {
    let ns = cvt(abi::net_option(socket, option as u64))?;
    Ok((ns != 0).then(|| Duration::from_nanos(ns)))
}

pub(crate) fn set_timeout_opt(
    socket: RawSocket,
    _level: c_int,
    option: c_int,
    duration: Option<Duration>,
) -> io::Result<()> {
    // An answer of the kernel cannot be more than this.
    let ns = duration.map_or(0, |d| min(d.as_nanos(), i64::MAX as u128) as u64);
    cvt(ns.set(socket, option as u64)).map(drop)
}

#[cfg(feature = "all")]
pub(crate) fn tcp_keepalive_time(socket: RawSocket) -> io::Result<Duration> {
    cvt(abi::net_option(socket, TCP_KEEPIDLE as u64)).map(Duration::from_secs)
}

pub(crate) fn set_tcp_keepalive(socket: RawSocket, keepalive: &TcpKeepalive) -> io::Result<()> {
    if let Some(time) = keepalive.time {
        cvt(into_secs(time).set(socket, TCP_KEEPIDLE as u64))?;
    }
    if let Some(interval) = keepalive.interval {
        cvt(into_secs(interval).set(socket, TCP_KEEPINTVL as u64))?;
    }
    if let Some(retries) = keepalive.retries {
        cvt(u64::from(retries).set(socket, TCP_KEEPCNT as u64))?;
    }
    Ok(())
}

fn into_secs(duration: Duration) -> u64 {
    min(duration.as_secs(), c_int::MAX as u64)
}

pub(crate) fn to_in_addr(addr: &Ipv4Addr) -> in_addr {
    // `s_addr` is stored as BE on all machines, and the array is in BE order.
    in_addr {
        s_addr: u32::from_ne_bytes(addr.octets()),
    }
}

pub(crate) fn from_in_addr(in_addr: in_addr) -> Ipv4Addr {
    Ipv4Addr::from(in_addr.s_addr.to_ne_bytes())
}

pub(crate) fn to_in6_addr(addr: &Ipv6Addr) -> in6_addr {
    in6_addr {
        s6_addr: addr.octets(),
    }
}

pub(crate) fn from_in6_addr(addr: in6_addr) -> Ipv6Addr {
    Ipv6Addr::from(addr.s6_addr)
}

/// There are no sockets that are paths.
pub(crate) fn unix_sockaddr(_path: &Path) -> io::Result<SockAddr> {
    Err(errno(abi::EAFNOSUPPORT))
}

impl AsHandle for crate::Socket {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        // SAFETY: lifetime is bound by self.
        unsafe { BorrowedHandle::borrow_raw(self.as_raw()) }
    }
}

impl AsRawHandle for crate::Socket {
    fn as_raw_handle(&self) -> RawHandle {
        self.as_raw()
    }
}

impl From<crate::Socket> for OwnedHandle {
    fn from(sock: crate::Socket) -> OwnedHandle {
        // SAFETY: sock.into_raw() always returns a valid handle.
        unsafe { OwnedHandle::from_raw_handle(sock.into_raw()) }
    }
}

impl IntoRawHandle for crate::Socket {
    fn into_raw_handle(self) -> RawHandle {
        self.into_raw()
    }
}

impl From<OwnedHandle> for crate::Socket {
    fn from(handle: OwnedHandle) -> crate::Socket {
        crate::Socket::from_raw(handle.into_raw_handle())
    }
}

impl FromRawHandle for crate::Socket {
    unsafe fn from_raw_handle(handle: RawHandle) -> crate::Socket {
        crate::Socket::from_raw(handle)
    }
}

#[test]
fn in_addr_convertion() {
    let ip = Ipv4Addr::new(127, 0, 0, 1);
    let raw = to_in_addr(&ip);
    assert_eq!(raw.s_addr, 127 << 0 | 1 << 24);
    assert_eq!(from_in_addr(raw), ip);
}

#[test]
fn in6_addr_convertion() {
    let ip = Ipv6Addr::new(0x2000, 1, 2, 3, 4, 5, 6, 7);
    assert_eq!(from_in6_addr(to_in6_addr(&ip)), ip);
}
