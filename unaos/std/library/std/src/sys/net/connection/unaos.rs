//! UnaOS: a socket is one more kind of kernel handle. Its options, its timeouts among them, and its error are the
//! kernel's, so that duplicates of the handle and other code in the program see the same. Only not waiting belongs to
//! one handle.
use unaos_abi::{self as abi, *};

use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::net::{
    Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs,
};
use crate::os::unaos::io::{AsHandle, BorrowedHandle, HandleExt, OwnedHandle, RawHandle};
use crate::sys::net::connection::each_addr;
use crate::sys::pal::cvt;
use crate::sys::pal::handle::Handle;
use crate::sys::{FromInner, IntoInner};
use crate::time::{Duration, Instant};
use crate::{fmt, vec};

/// How many connections may wait for `accept`: what std asks for on the other platforms.
const BACKLOG: u64 = 128;

fn to_kernel(addr: &SocketAddr) -> NetAddr {
    match addr {
        SocketAddr::V4(a) => NetAddr { port: a.port(), ..v4(a.ip()) },
        SocketAddr::V6(a) => {
            NetAddr { port: a.port(), flow: a.flowinfo(), ..v6(a.ip(), a.scope_id()) }
        }
    }
}

fn v4(ip: &Ipv4Addr) -> NetAddr {
    let mut a = NetAddr { family: NET_V4, ..NetAddr::default() };
    a.addr[..4].copy_from_slice(&ip.octets());
    a
}

fn v6(ip: &Ipv6Addr, scope: u32) -> NetAddr {
    NetAddr { family: NET_V6, addr: ip.octets(), scope, ..NetAddr::default() }
}

fn from_kernel(a: &NetAddr) -> io::Result<SocketAddr> {
    match a.family {
        NET_V4 => {
            let [a0, a1, a2, a3, ..] = a.addr;
            Ok(SocketAddrV4::new(Ipv4Addr::new(a0, a1, a2, a3), a.port).into())
        }
        NET_V6 => Ok(SocketAddrV6::new(a.addr.into(), a.port, a.flow, a.scope).into()),
        _ => Err(io::const_error!(io::ErrorKind::InvalidData, "the kernel gave no address")),
    }
}

#[derive(Debug)]
pub struct Socket(Handle);

impl Socket {
    fn new(addr: &SocketAddr, kind: u64) -> io::Result<Socket> {
        Handle::from_answer(abi::net_socket(to_kernel(addr).family, kind)).map(Socket)
    }

    pub fn as_raw(&self) -> RawHandle {
        self.0.raw()
    }

    fn bind(&self, addr: &SocketAddr) -> io::Result<()> {
        cvt(abi::net_bind(self.as_raw(), &to_kernel(addr))).map(drop)
    }

    fn connect(&self, addr: &SocketAddr) -> i64 {
        abi::net_connect(self.as_raw(), &to_kernel(addr))
    }

    fn addr(&self, which: u64) -> io::Result<SocketAddr> {
        let mut a = NetAddr::default();
        cvt(abi::net_addr(self.as_raw(), which, &mut a))?;
        from_kernel(&a)
    }

    fn option(&self, option: u64) -> io::Result<u64> {
        cvt(abi::net_option(self.as_raw(), option))
    }

    fn set_option(&self, option: u64, value: u64) -> io::Result<()> {
        cvt(abi::net_set_option(self.as_raw(), option, value)).map(drop)
    }

    fn set_timeout(&self, option: u64, timeout: Option<Duration>) -> io::Result<()> {
        let ns = match timeout {
            Some(Duration::ZERO) => return Err(io::Error::ZERO_TIMEOUT),
            // An answer of the kernel cannot be more than this.
            Some(t) => t.as_nanos().min(i64::MAX as u128) as u64,
            None => 0,
        };
        self.set_option(option, ns)
    }

    fn timeout(&self, option: u64) -> io::Result<Option<Duration>> {
        let ns = self.option(option)?;
        Ok((ns != 0).then(|| Duration::from_nanos(ns)))
    }

    fn take_error(&self) -> io::Result<Option<io::Error>> {
        let errno = self.option(NET_OPT_ERROR)?;
        Ok((errno != 0).then(|| io::Error::from_raw_os_error(errno as i32)))
    }

    /// `addr` of family 0 is the peer the socket is connected to.
    fn send(&self, buf: &[u8], addr: NetAddr) -> io::Result<usize> {
        let msg =
            NetMsg { buf: buf.as_ptr() as u64, len: buf.len() as u64, addr, ..NetMsg::default() };
        // SAFETY: `buf` is readable for its length.
        cvt(unsafe { abi::net_send(self.as_raw(), &msg) }).map(|n| n as usize)
    }

    fn recv(&self, buf: &mut [u8], flags: u32) -> io::Result<(usize, NetAddr)> {
        let mut msg = NetMsg {
            buf: buf.as_mut_ptr() as u64,
            len: buf.len() as u64,
            flags,
            ..NetMsg::default()
        };
        // SAFETY: `buf` is writable for its length.
        let n = cvt(unsafe { abi::net_recv(self.as_raw(), &mut msg) })?;
        Ok((n as usize, msg.addr))
    }

    fn recv_from(&self, buf: &mut [u8], flags: u32) -> io::Result<(usize, SocketAddr)> {
        let (n, addr) = self.recv(buf, flags)?;
        Ok((n, from_kernel(&addr)?))
    }

    /// Waits until it is known how a connect that has begun went.
    fn wait_connected(&self, start: Instant, timeout: Duration) -> io::Result<()> {
        let mut item = [PollItem { handle: self.as_raw(), want: POLL_WRITE, ready: 0 }];
        loop {
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(io::const_error!(io::ErrorKind::TimedOut, "connection timed out"));
            }
            // A time too long for the kernel's number is as good as none.
            let ns = u64::try_from(left.as_nanos()).unwrap_or(FUTEX_FOREVER);
            if cvt(abi::poll(&mut item, ns))? != 0 {
                return self.take_error()?.map_or(Ok(()), Err);
            }
        }
    }

    fn debug(&self, name: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct(name);
        if let Ok(addr) = self.addr(NET_ADDR_OWN) {
            s.field("addr", &addr);
        }
        if name == "TcpStream"
            && let Ok(peer) = self.addr(NET_ADDR_PEER)
        {
            s.field("peer", &peer);
        }
        s.field("handle", &self.as_raw()).finish()
    }
}

pub struct TcpStream(Socket);

impl TcpStream {
    pub fn connect<A: ToSocketAddrs>(addr: A) -> io::Result<TcpStream> {
        each_addr(addr, |addr| {
            let s = Socket::new(addr, NET_STREAM)?;
            cvt(s.connect(addr))?;
            Ok(TcpStream(s))
        })
    }

    pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        if timeout.is_zero() {
            return Err(io::Error::ZERO_TIMEOUT);
        }
        let start = Instant::now();
        let s = Socket::new(addr, NET_STREAM)?;
        s.0.set_nonblocking(true)?;
        let begun = s.connect(addr);
        s.0.set_nonblocking(false)?;
        if begun == EINPROGRESS {
            s.wait_connected(start, timeout)?;
        } else {
            cvt(begun)?;
        }
        Ok(TcpStream(s))
    }

    pub fn socket(&self) -> &Socket {
        &self.0
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.0.addr(NET_ADDR_OWN)
    }

    pub fn duplicate(&self) -> io::Result<TcpStream> {
        self.0.0.try_clone().map(|h| TcpStream(Socket(h)))
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.0.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.0.set_nonblocking(nonblocking)
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_timeout(NET_OPT_READ_TIMEOUT, timeout)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        self.0.timeout(NET_OPT_READ_TIMEOUT)
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_timeout(NET_OPT_WRITE_TIMEOUT, timeout)
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        self.0.timeout(NET_OPT_WRITE_TIMEOUT)
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.recv(buf, NET_PEEK).map(|(n, _)| n)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.0.read(buf)
    }

    pub fn read_buf(&self, buf: BorrowedCursor<'_, u8>) -> io::Result<()> {
        self.0.0.read_buf(buf)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        self.0.0.read_vectored(bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        self.0.0.is_read_vectored()
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        self.0.0.write(buf)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        self.0.0.write_vectored(bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        self.0.0.is_write_vectored()
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.0.addr(NET_ADDR_PEER)
    }

    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        let how = match how {
            Shutdown::Read => NET_SHUT_READ,
            Shutdown::Write => NET_SHUT_WRITE,
            Shutdown::Both => NET_SHUT_READ | NET_SHUT_WRITE,
        };
        cvt(abi::net_shutdown(self.0.as_raw(), how)).map(drop)
    }

    pub fn set_linger(&self, linger: Option<Duration>) -> io::Result<()> {
        let ms = match linger {
            // Rounded up: 0 is another thing than a short time.
            Some(t) => t.as_nanos().div_ceil(1_000_000).min(NET_LINGER_OFF as u128 - 1) as u64,
            None => NET_LINGER_OFF,
        };
        self.0.set_option(NET_OPT_LINGER, ms)
    }

    pub fn linger(&self) -> io::Result<Option<Duration>> {
        let ms = self.0.option(NET_OPT_LINGER)?;
        Ok((ms != NET_LINGER_OFF).then(|| Duration::from_millis(ms)))
    }

    pub fn set_keepalive(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_KEEPALIVE, on.into())
    }

    pub fn keepalive(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_KEEPALIVE)? != 0)
    }

    pub fn set_nodelay(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_NODELAY, on.into())
    }

    pub fn nodelay(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_NODELAY)? != 0)
    }

    pub fn set_ttl(&self, value: u32) -> io::Result<()> {
        self.0.set_option(NET_OPT_TTL_V4, value.into())
    }

    pub fn ttl(&self) -> io::Result<u32> {
        Ok(self.0.option(NET_OPT_TTL_V4)? as u32)
    }

    pub fn set_hop_limit_v6(&self, value: u8) -> io::Result<()> {
        self.0.set_option(NET_OPT_HOPS_V6, value.into())
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        Ok(self.0.option(NET_OPT_HOPS_V6)? as u8)
    }
}

pub struct TcpListener(Socket);

impl TcpListener {
    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<TcpListener> {
        // An old connection on the port does not hinder this, and another listener always does: there is no option to
        // set for it.
        each_addr(addr, |addr| {
            let s = Socket::new(addr, NET_STREAM)?;
            s.bind(addr)?;
            cvt(abi::net_listen(s.as_raw(), BACKLOG))?;
            Ok(TcpListener(s))
        })
    }

    pub fn socket(&self) -> &Socket {
        &self.0
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.0.addr(NET_ADDR_OWN)
    }

    pub fn duplicate(&self) -> io::Result<TcpListener> {
        self.0.0.try_clone().map(|h| TcpListener(Socket(h)))
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.0.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.0.set_nonblocking(nonblocking)
    }

    pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let mut peer = NetAddr::default();
        let h = Handle::from_answer(abi::net_accept(self.0.as_raw(), &mut peer))?;
        Ok((TcpStream(Socket(h)), from_kernel(&peer)?))
    }

    pub fn set_ttl(&self, value: u32) -> io::Result<()> {
        self.0.set_option(NET_OPT_TTL_V4, value.into())
    }

    pub fn ttl(&self) -> io::Result<u32> {
        Ok(self.0.option(NET_OPT_TTL_V4)? as u32)
    }

    pub fn set_hop_limit_v6(&self, value: u8) -> io::Result<()> {
        self.0.set_option(NET_OPT_HOPS_V6, value.into())
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        Ok(self.0.option(NET_OPT_HOPS_V6)? as u8)
    }

    pub fn set_only_v6(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_ONLY_V6, on.into())
    }

    pub fn only_v6(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_ONLY_V6)? != 0)
    }
}

pub struct UdpSocket(Socket);

impl UdpSocket {
    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<UdpSocket> {
        each_addr(addr, |addr| {
            let s = Socket::new(addr, NET_DATAGRAM)?;
            s.bind(addr)?;
            Ok(UdpSocket(s))
        })
    }

    pub fn connect<A: ToSocketAddrs>(&self, addr: A) -> io::Result<()> {
        each_addr(addr, |addr| cvt(self.0.connect(addr)).map(drop))
    }

    pub fn socket(&self) -> &Socket {
        &self.0
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        self.0.addr(NET_ADDR_OWN)
    }

    pub fn duplicate(&self) -> io::Result<UdpSocket> {
        self.0.0.try_clone().map(|h| UdpSocket(Socket(h)))
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        self.0.take_error()
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.0.set_nonblocking(nonblocking)
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_timeout(NET_OPT_READ_TIMEOUT, timeout)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        self.0.timeout(NET_OPT_READ_TIMEOUT)
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_timeout(NET_OPT_WRITE_TIMEOUT, timeout)
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        self.0.timeout(NET_OPT_WRITE_TIMEOUT)
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.0.addr(NET_ADDR_PEER)
    }

    pub fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.0.recv_from(buf, 0)
    }

    pub fn peek_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.0.recv_from(buf, NET_PEEK)
    }

    pub fn send_to(&self, buf: &[u8], addr: &SocketAddr) -> io::Result<usize> {
        self.0.send(buf, to_kernel(addr))
    }

    // Not the calls of files: an empty datagram is one too.
    pub fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.recv(buf, 0).map(|(n, _)| n)
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.recv(buf, NET_PEEK).map(|(n, _)| n)
    }

    pub fn send(&self, buf: &[u8]) -> io::Result<usize> {
        self.0.send(buf, NetAddr::default())
    }

    fn group(&self, op: u64, group: NetAddr, iface: NetAddr) -> io::Result<()> {
        cvt(abi::net_group(self.0.as_raw(), op, &NetGroup { group, iface })).map(drop)
    }

    pub fn join_multicast_v4(&self, group: &Ipv4Addr, iface: &Ipv4Addr) -> io::Result<()> {
        self.group(NET_GROUP_JOIN, v4(group), v4(iface))
    }

    pub fn leave_multicast_v4(&self, group: &Ipv4Addr, iface: &Ipv4Addr) -> io::Result<()> {
        self.group(NET_GROUP_LEAVE, v4(group), v4(iface))
    }

    pub fn join_multicast_v6(&self, group: &Ipv6Addr, iface: u32) -> io::Result<()> {
        self.group(NET_GROUP_JOIN, v6(group, 0), v6(&Ipv6Addr::UNSPECIFIED, iface))
    }

    pub fn leave_multicast_v6(&self, group: &Ipv6Addr, iface: u32) -> io::Result<()> {
        self.group(NET_GROUP_LEAVE, v6(group, 0), v6(&Ipv6Addr::UNSPECIFIED, iface))
    }

    pub fn set_broadcast(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_BROADCAST, on.into())
    }

    pub fn broadcast(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_BROADCAST)? != 0)
    }

    pub fn set_multicast_loop_v4(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_GROUP_LOOP_V4, on.into())
    }

    pub fn multicast_loop_v4(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_GROUP_LOOP_V4)? != 0)
    }

    pub fn set_multicast_ttl_v4(&self, value: u32) -> io::Result<()> {
        self.0.set_option(NET_OPT_GROUP_TTL_V4, value.into())
    }

    pub fn multicast_ttl_v4(&self) -> io::Result<u32> {
        Ok(self.0.option(NET_OPT_GROUP_TTL_V4)? as u32)
    }

    pub fn set_multicast_loop_v6(&self, on: bool) -> io::Result<()> {
        self.0.set_option(NET_OPT_GROUP_LOOP_V6, on.into())
    }

    pub fn multicast_loop_v6(&self) -> io::Result<bool> {
        Ok(self.0.option(NET_OPT_GROUP_LOOP_V6)? != 0)
    }

    pub fn set_multicast_hop_limit_v6(&self, value: u8) -> io::Result<()> {
        self.0.set_option(NET_OPT_GROUP_HOPS_V6, value.into())
    }

    pub fn multicast_hop_limit_v6(&self) -> io::Result<u8> {
        Ok(self.0.option(NET_OPT_GROUP_HOPS_V6)? as u8)
    }

    pub fn set_ttl(&self, value: u32) -> io::Result<()> {
        self.0.set_option(NET_OPT_TTL_V4, value.into())
    }

    pub fn ttl(&self) -> io::Result<u32> {
        Ok(self.0.option(NET_OPT_TTL_V4)? as u32)
    }

    pub fn set_hop_limit_v6(&self, value: u8) -> io::Result<()> {
        self.0.set_option(NET_OPT_HOPS_V6, value.into())
    }

    pub fn hop_limit_v6(&self) -> io::Result<u8> {
        Ok(self.0.option(NET_OPT_HOPS_V6)? as u8)
    }
}

macro_rules! impl_socket {
    ($($t:ident)*) => {$(
        impl fmt::Debug for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.debug(stringify!($t), f)
            }
        }

        impl AsHandle for $t {
            fn as_handle(&self) -> BorrowedHandle<'_> {
                self.0.0.as_handle()
            }
        }

        impl IntoInner<OwnedHandle> for $t {
            fn into_inner(self) -> OwnedHandle {
                self.0.0.into_inner()
            }
        }

        impl FromInner<OwnedHandle> for $t {
            fn from_inner(handle: OwnedHandle) -> $t {
                $t(Socket(Handle::from_inner(handle)))
            }
        }
    )*};
}

impl_socket!(TcpStream TcpListener UdpSocket);

pub type LookupHost = vec::IntoIter<SocketAddr>;

/// The kernel resolves names: it knows the name server, and `localhost`.
pub fn lookup_host(host: &str, port: u16) -> io::Result<LookupHost> {
    let mut found = vec![NetAddr::default(); 8];
    loop {
        let n = match abi::net_resolve(host, &mut found) {
            ENOENT => {
                return Err(io::const_error!(io::ErrorKind::NotFound, "no machine has that name"));
            }
            ENODATA => {
                return Err(io::const_error!(io::ErrorKind::NotFound, "the name has no address"));
            }
            r => cvt(r)? as usize,
        };
        let fits = n <= found.len();
        found.resize(n, NetAddr::default());
        if fits {
            let with_port = |a: &NetAddr| from_kernel(&NetAddr { port, ..*a });
            return Ok(found.iter().map(with_port).collect::<io::Result<Vec<_>>>()?.into_iter());
        }
    }
}
