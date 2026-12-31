// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: una-abi's SYS_NET_*, one body for both processors; no policy, no store)
//! una-abi's calls 121 to 132, and a socket as an object of the handle table (`handle.rs`).
//!
//! A call may be ended at any sleep and its stack is never dropped: what it works on is the row's ([`Using`]), and nothing
//! here keeps a lock or memory across [`wait`]'s sleep.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

use una_abi::*;

use super::sock::{Id, Look};
use super::{now_ms, with, Stack};
use crate::childio;
use crate::handle::{self, Caller, Object, ObjectRef, Using};
use crate::usermem;

/// A socket. All handles of it, in whatever program, are this one object; it goes with the last.
pub struct NetSocket(Id);

impl Drop for NetSocket {
    fn drop(&mut self) {
        with(|s| s.close(self.0));
    }
}

/// `f` on the stack, and whoever waits for this socket is told what changed.
fn on<T>(id: Id, f: impl FnOnce(&mut Stack) -> T) -> T {
    with(|s| {
        let r = f(s);
        s.publish(id.0);
        r
    })
}

/// Ask `f` until it has an answer: at most `ns` nanoseconds (0 = for ever), then `late`.
fn wait<T>(c: &Caller, id: Id, ns: u64, late: i64, mut f: impl FnMut(&mut Stack) -> Look<T>) -> Result<T, i64> {
    let until = if ns == 0 { crate::futex::NEVER } else { crate::futex::deadline(now_ms(), ns) };
    loop {
        let seen = childio::seen(c);
        let got = on(id, |s| {
            let r = f(s);
            if let (Ok(None), Ok(s)) = (&r, s.sock(id)) {
                s.watch.add(c.row);
            }
            r
        })?;
        match got {
            Some(v) => return Ok(v),
            None if c.nowait => return Err(EAGAIN),
            None if now_ms() >= until => return Err(late),
            None => childio::sleep(c, seen, until)?,
        }
    }
}

impl NetSocket {
    fn new(slot: usize, family: u16, kind: u64) -> Result<ObjectRef, i64> {
        super::begin();
        with(|s| s.open(slot, family, kind)).map(|id| Arc::new(NetSocket(id)) as ObjectRef)
    }

    fn is_stream(&self) -> Result<bool, i64> {
        with(|s| s.sock(self.0).map(|s| s.is_stream()))
    }

    fn timeout(&self, option: u64) -> Result<u64, i64> {
        with(|s| s.sock(self.0).map(|s| s.timeout(option)))
    }

    /// Up to `len` bytes, or one datagram: how many, who sent it, and whether some of it was cut off.
    fn recv(&self, c: &Caller, len: usize, peek: bool, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<(usize, Option<SocketAddr>, bool), i64> {
        let (id, ns) = (self.0, self.timeout(NET_OPT_READ_TIMEOUT)?);
        if !self.is_stream()? {
            let Some(l) = wait(c, id, ns, EAGAIN, |s| s.letter(id))? else { return Ok((0, None, false)) };
            let (n, from, cut) = (l.data.len().min(len), l.from, l.data.len() > len);
            let r = out(&l.data[..n]);
            if peek || r.is_err() {
                on(id, |s| s.unletter(id, l));
            }
            return r.map(|()| (n, Some(from), cut));
        }
        if len == 0 {
            return Ok((0, None, false));
        }
        /// Copied in one go: the most a buffer has by default.
        const PIECE: usize = 128 * 1024;
        loop {
            // First whether there is anything, then a buffer for it: none is kept while this sleeps.
            wait(c, id, ns, EAGAIN, |s| s.look(id, &mut [0]))?;
            let mut b = usermem::try_zeroed(len.min(PIECE)).ok_or(ENOMEM)?;
            let Some((at, n)) = on(id, |s| s.look(id, &mut b))? else { continue };
            if n > 0 {
                out(&b[..n])?;
            }
            // Taken once the program has them: a bad buffer loses none. False: another reader was first.
            if n == 0 || peek || on(id, |s| s.take(id, at, n)) {
                return Ok((n, with(|s| s.peer(id)), false));
            }
        }
    }

    fn send(&self, c: &Caller, to: Option<SocketAddr>, data: &[u8]) -> Result<usize, i64> {
        let (id, ns) = (self.0, self.timeout(NET_OPT_WRITE_TIMEOUT)?);
        if self.is_stream()? {
            if to.is_some() {
                return Err(EISCONN);
            }
            return wait(c, id, ns, EAGAIN, |s| s.write(id, data));
        }
        let to = match to {
            Some(to) => to,
            None => with(|s| s.peer(id)).ok_or(EDESTADDRREQ)?,
        };
        wait(c, id, ns, EAGAIN, |s| s.send(id, to, data))
    }

    fn connect(&self, c: &Caller, to: Option<SocketAddr>) -> Result<(), i64> {
        let id = self.0;
        if !self.is_stream()? {
            return on(id, |s| s.connect_datagram(id, to));
        }
        let to = to.ok_or(EINVAL)?;
        on(id, |s| s.connect(id, to))?;
        let ns = self.timeout(NET_OPT_WRITE_TIMEOUT)?;
        match wait(c, id, ns, EINPROGRESS, |s| s.connected(id)) {
            Err(EAGAIN) if c.nowait => Err(EINPROGRESS),
            r => r,
        }
    }

    fn accept(&self, c: &Caller) -> Result<(u64, SocketAddr), i64> {
        let id = self.0;
        let ns = self.timeout(NET_OPT_READ_TIMEOUT)?;
        let (new, from) = wait(c, id, ns, EAGAIN, |s| s.accept(id))?;
        let o = Arc::new(NetSocket(new));
        match handle::install(c.row, o.clone()) {
            Ok(h) => Ok((h, from)),
            Err(e) => {
                on(id, |s| s.unaccept(id, new)); // the object's drop finds nothing any more
                Err(e)
            }
        }
    }
}

impl Object for NetSocket {
    fn kind(&self) -> u32 {
        FILE_KIND_SOCKET
    }

    fn read(&self, c: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        if len == 0 {
            return Ok(0);
        }
        self.recv(c, len, false, out).map(|(n, ..)| n)
    }

    fn write(&self, c: &Caller, data: &[u8]) -> Result<usize, i64> {
        if data.is_empty() {
            return Ok(0);
        }
        self.send(c, None, data)
    }

    fn ready(&self, _: &Caller, want: u32) -> u32 {
        with(|s| s.ready(self.0)) & (want | POLL_END)
    }

    fn watch(&self, c: &Caller) {
        with(|s| {
            s.publish(self.0.0); // from here on a change is one
            if let Ok(s) = s.sock(self.0) {
                s.watch.add(c.row);
            }
        });
    }

    fn as_socket(&self) -> Option<&NetSocket> {
        Some(self)
    }
}

/// Close handle `h` when it is the last of a stream that is to wait for its goodbye (LINGER). `None`: it is not.
pub fn close(c: &Caller, h: u64) -> Option<i64> {
    let (ends, ms) = {
        let o = handle::get(c.row, h).ok()?;
        let id = o.as_socket()?.0;
        let ms = with(|s| s.sock(id).map_or(NET_LINGER_OFF, |s| s.linger()));
        if ms == 0 || ms == NET_LINGER_OFF || Arc::strong_count(&o) != 2 {
            return None;
        }
        (with(|s| s.ends(id))?, ms)
    };
    if let Err(e) = handle::close(c.row, h) {
        return Some(e);
    }
    let until = now_ms() + ms;
    while !c.nowait && now_ms() < until && !with(|s| s.said(ends.0, ends.1)) {
        // Nobody can wait for a socket that is gone, so this looks again.
        if childio::sleep(c, childio::seen(c), until.min(now_ms() + 10)).is_err() {
            break;
        }
    }
    Some(0)
}

// ---- the program's memory ----

fn plain<T: Copy + Default>(c: &Caller, va: u64, len: u64) -> Result<T, i64> {
    let n = core::mem::size_of::<T>();
    if len != n as u64 {
        return Err(EINVAL);
    }
    let mut t = T::default();
    // SAFETY: the structs of una-abi that come here are plain numbers without padding: any bytes are one.
    let b = unsafe { core::slice::from_raw_parts_mut((&raw mut t).cast::<u8>(), n) };
    (c.copy_in)(b, va)?;
    Ok(t)
}

fn put<T: Copy>(c: &Caller, va: u64, t: &T) -> Result<(), i64> {
    // SAFETY: as `plain`.
    let b = unsafe { core::slice::from_raw_parts((t as *const T).cast::<u8>(), core::mem::size_of::<T>()) };
    (c.copy_out)(va, b)
}

/// `None`: family 0.
fn address(a: &NetAddr) -> Result<Option<SocketAddr>, i64> {
    let ip = match a.family {
        0 => return Ok(None),
        NET_V4 => IpAddr::V4(Ipv4Addr::new(a.addr[0], a.addr[1], a.addr[2], a.addr[3])),
        NET_V6 => IpAddr::V6(Ipv6Addr::from(a.addr)),
        _ => return Err(EAFNOSUPPORT),
    };
    Ok(Some(SocketAddr::new(ip, a.port)))
}

fn net_addr(a: SocketAddr) -> NetAddr {
    let mut n = NetAddr { port: a.port(), ..NetAddr::default() };
    match a {
        SocketAddr::V4(a) => {
            n.family = NET_V4;
            n.addr[..4].copy_from_slice(&a.ip().octets());
        }
        SocketAddr::V6(a) => {
            n.family = NET_V6;
            n.addr = a.ip().octets();
            n.scope = SocketAddrV6::scope_id(&a);
        }
    }
    n
}

/// The addresses of a name, as many as there is room for; the answer counts all.
pub(super) fn put_addresses(c: &Caller, out: u64, count: u64, all: &[IpAddr]) -> Result<i64, i64> {
    for (i, ip) in all.iter().enumerate().take(usize::try_from(count).unwrap_or(usize::MAX)) {
        put(c, out.checked_add((i * NET_ADDR_LEN) as u64).ok_or(EFAULT)?, &net_addr(SocketAddr::new(*ip, 0)))?;
    }
    Ok(all.len() as i64)
}

// ---- the dispatch ----

/// The calls of una-abi's NATIVENET block.
pub fn syscall(nr: u64, a: [u64; 4], c: &Caller) -> i64 {
    if c.row == crate::procslot::SHARED_ROW {
        return EACCES; // the shared window has no handles of one program
    }
    fulfil(nr, a, c).unwrap_or_else(|e| e)
}

fn fulfil(nr: u64, [a0, a1, a2, a3]: [u64; 4], c: &Caller) -> Result<i64, i64> {
    match nr {
        SYS_NET_SOCKET => {
            let o = NetSocket::new(usermem::caller_slot(), u16::try_from(a0).map_err(|_| EAFNOSUPPORT)?, a1)?;
            return handle::install(c.row, o).map(|h| h as i64);
        }
        SYS_NET_RESOLVE => return super::names::sys_resolve(c, a0, a1, a2, a3),
        _ => {}
    }
    let using = |b: Vec<u8>| Using::handle(c.row, a0, b);
    let patient = |now: bool| handle::nowait(c.row, a0).map(|n| Caller { nowait: n || now, ..*c });
    if nr == SYS_NET_SEND {
        let m: NetMsg = plain(c, a1, a2)?;
        if m.flags & !NET_NOWAIT != 0 {
            return Err(EINVAL);
        }
        let to = address(&m.addr)?;
        let stream = using(Vec::new())?.object().as_socket().ok_or(ENOTSOCK)?.is_stream()?;
        let len = usize::try_from(m.len).unwrap_or(usize::MAX);
        if !stream && len > usize::from(u16::MAX) {
            return Err(EMSGSIZE);
        }
        let mut b = usermem::try_zeroed(len.min(FILE_IO_MAX)).ok_or(ENOMEM)?;
        if !b.is_empty() {
            (c.copy_in)(&mut b, m.buf)?;
        }
        let u = using(b)?;
        let s = u.object().as_socket().ok_or(ENOTSOCK)?;
        return s.send(&patient(m.flags & NET_NOWAIT != 0)?, to, u.bytes()).map(|n| n as i64);
    }
    let u = using(Vec::new())?;
    let s = u.object().as_socket().ok_or(ENOTSOCK)?;
    let id = s.0;
    match nr {
        SYS_NET_BIND => {
            let at = address(&plain(c, a1, a2)?)?.ok_or(EINVAL)?;
            on(id, |s| s.bind(id, at)).map(|()| 0)
        }
        SYS_NET_CONNECT => s.connect(&patient(false)?, address(&plain(c, a1, a2)?)?).map(|()| 0),
        SYS_NET_LISTEN => on(id, |s| s.listen(id, a1)).map(|()| 0),
        SYS_NET_ACCEPT => {
            if a1 != 0 && a2 != NET_ADDR_LEN as u64 {
                return Err(EINVAL);
            }
            let (h, from) = s.accept(&patient(false)?)?;
            if a1 != 0 {
                put(c, a1, &net_addr(from)).inspect_err(|_| { let _ = handle::close(c.row, h); })?;
            }
            Ok(h as i64)
        }
        SYS_NET_RECV => {
            let mut m: NetMsg = plain(c, a1, a2)?;
            if m.flags & !(NET_PEEK | NET_NOWAIT) != 0 {
                return Err(EINVAL);
            }
            let len = usize::try_from(m.len).unwrap_or(usize::MAX).min(FILE_IO_MAX);
            let mut out = |b: &[u8]| if b.is_empty() { Ok(()) } else { (c.copy_out)(m.buf, b) };
            let (n, from, cut) = s.recv(&patient(m.flags & NET_NOWAIT != 0)?, len, m.flags & NET_PEEK != 0, &mut out)?;
            m.addr = from.map_or(NetAddr::default(), net_addr);
            m.got = if cut { NET_CUT } else { 0 };
            put(c, a1, &m)?;
            Ok(n as i64)
        }
        SYS_NET_SHUTDOWN => on(id, |s| s.shutdown(id, a1)).map(|()| 0),
        SYS_NET_ADDR => {
            if a3 != NET_ADDR_LEN as u64 {
                return Err(EINVAL);
            }
            let a = match with(|s| s.address(id, a1))? {
                Ok(a) => net_addr(a),
                Err(family) => NetAddr { family, ..NetAddr::default() },
            };
            put(c, a2, &a).map(|()| 0)
        }
        SYS_NET_OPTION => {
            let set = match a2 {
                0 => None,
                1 => Some(a3),
                _ => return Err(EINVAL),
            };
            on(id, |s| s.option(id, a1, set)).map(|v| v as i64)
        }
        SYS_NET_GROUP => {
            let g: NetGroup = plain(c, a2, a3)?;
            let (group, at) = (address(&g.group)?.ok_or(EINVAL)?.ip(), address(&g.iface)?);
            on(id, |s| {
                let iface = match (group, at.map(|a| a.ip())) {
                    (IpAddr::V6(_), _) => if g.iface.scope == 0 { s.first_iface() } else { g.iface.scope },
                    (_, Some(IpAddr::V4(ip))) if !ip.is_unspecified() => s.iface_of(ip.into()).ok_or(EADDRNOTAVAIL)?,
                    _ => s.first_iface(),
                };
                s.group(id, a1, group, iface)
            })
            .map(|()| 0)
        }
        _ => Err(ENOSYS),
    }
}

