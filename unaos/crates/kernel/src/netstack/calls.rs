// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: una-abi's SYS_NET_*, one body for both processors; no policy, no store)
//! una-abi's calls 121 to 132, and a socket as an object of the handle table (`handle.rs`).
//!
//! A call may be ended at any sleep and its stack is never dropped. To ask for the stack is such a sleep (`with`): what a call
//! works on is the row's ([`Using`]), and memory is made and given away inside, or gone before the next question.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::*;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

use una_abi::*;

use super::sock::{Id, Look, Mark, PIECE};
use super::{leave, now_ms, with, Stack};
use crate::childio;
use crate::handle::{self, Caller, Object, ObjectRef, Using};
use crate::usermem;

/// A socket. All handles of it, in whatever program, are this one object; it goes with the last.
pub struct NetSocket(pub(super) Id, pub(super) Arc<Mark>);

impl NetSocket {
    pub(super) fn new(id: Id, mark: Arc<Mark>) -> NetSocket {
        NetSocket(id, mark)
    }
}

impl Drop for NetSocket {
    /// Interrupts may be masked and nothing may wait: the stack closes the socket at the next chance it has.
    fn drop(&mut self) {
        self.1.gone.store(true, Release);
        super::GONE.store(true, Release);
        super::ring();
    }
}

/// `f` on the stack, and whoever waits for this socket is told what changed.
#[track_caller]
fn on<T>(id: Id, f: impl FnOnce(&mut Stack) -> T) -> T {
    with(|s| {
        let r = f(s);
        s.publish(id.0);
        r
    })
}

/// Ask `f` until it has an answer: at most as long as the option `limit` says, then `late`.
#[track_caller]
fn wait<T>(c: &Caller, id: Id, limit: u64, late: i64, mut f: impl FnMut(&mut Stack) -> Look<T>) -> Result<T, i64> {
    let mut until = None;
    loop {
        super::kernel::LOOKS.fetch_add(1, Relaxed);
        let seen = childio::seen(c);
        let (got, end) = on(id, |s| {
            let r = f(s);
            let mut end = crate::futex::NEVER;
            if let (Ok(None), Ok(s)) = (&r, s.sock(id)) {
                s.mark.watch.lock().add(c.row);
                let ns = s.timeout(limit);
                if ns != 0 {
                    end = crate::futex::deadline(now_ms(), ns);
                }
            }
            (r, end)
        });
        let end = *until.get_or_insert(end);
        match got? {
            Some(v) => return Ok(v),
            None if c.nowait => return Err(EAGAIN),
            None if now_ms() >= end => return Err(late),
            None => childio::sleep(c, seen, end)?,
        }
    }
}

/// A socket that is on the stack gets a handle, in the hold that made it.
fn name(s: &mut Stack, row: usize, id: Id) -> Result<u64, i64> {
    s.publish(id.0);
    let mark = s.sock(id)?.mark.clone();
    handle::install(row, Arc::new(NetSocket(id, mark)) as ObjectRef)
}

impl NetSocket {
    /// Up to `len` bytes, or one datagram: how many, who sent it, and whether some of it was cut off.
    fn recv(&self, c: &Caller, len: usize, peek: bool, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<(usize, Option<SocketAddr>, bool), i64> {
        let id = self.0;
        if !self.1.stream {
            let Some(l) = wait(c, id, NET_OPT_READ_TIMEOUT, EAGAIN, |s| s.letter(id, peek))? else { return Ok((0, None, false)) };
            let n = l.data.len().min(len);
            out(&l.data[..n])?; // a bad buffer loses the datagram
            return Ok((n, Some(l.from), l.data.len() > len));
        }
        if len == 0 {
            return Ok((0, None, false));
        }
        loop {
            let (at, b, from) = wait(c, id, NET_OPT_READ_TIMEOUT, EAGAIN, |s| Ok(s.look(id, len.min(PIECE))?.map(|(at, b)| (at, b, s.peer(id)))))?;
            let n = b.len();
            if n > 0 {
                out(&b)?;
            }
            drop(b); // the next question may be the last
            // Taken once the program has them: a bad buffer loses none. False: another reader was first.
            if n == 0 || peek || on(id, |s| s.take(id, at, n)) {
                return Ok((n, from, false));
            }
        }
    }

    fn send(&self, c: &Caller, to: Option<SocketAddr>, data: &[u8]) -> Result<usize, i64> {
        let id = self.0;
        if self.1.stream {
            if to.is_some() {
                return Err(EISCONN);
            }
            return wait(c, id, NET_OPT_WRITE_TIMEOUT, EAGAIN, |s| s.write(id, data));
        }
        let to = match to {
            Some(to) => to,
            None => with(|s| s.peer(id)).ok_or(EDESTADDRREQ)?,
        };
        while let Some(at) = with(|s| s.leaves(id, to))? {
            let Some(ask) = leave::may(c, at, false)? else { break };
            on(id, |s| s.sock(id).map(|s| s.asking = Some(ask)))?;
            // The answer, then the question again: it may be another.
            wait(c, id, NET_OPT_WRITE_TIMEOUT, EAGAIN, |s| Ok(s.sock(id)?.asking.is_none().then_some(())))?;
        }
        wait(c, id, NET_OPT_WRITE_TIMEOUT, EAGAIN, |s| s.send(id, to, data))
    }

    fn connect(&self, c: &Caller, to: Option<SocketAddr>) -> Result<(), i64> {
        let id = self.0;
        if !self.1.stream {
            return on(id, |s| s.connect_datagram(id, to));
        }
        let to = to.ok_or(EINVAL)?;
        let asking = match with(|s| s.leaves(id, to))? {
            Some(at) => leave::may(c, at, true)?,
            None => None,
        };
        on(id, |s| s.connect(id, to, asking))?;
        match wait(c, id, NET_OPT_WRITE_TIMEOUT, EINPROGRESS, |s| s.connected(id)) {
            Err(EAGAIN) if c.nowait => Err(EINPROGRESS), // else it is known by now how it went
            r => r,
        }
    }

    fn accept(&self, c: &Caller) -> Result<(u64, SocketAddr), i64> {
        let id = self.0;
        wait(c, id, NET_OPT_READ_TIMEOUT, EAGAIN, |s| {
            let Some((new, from)) = s.accept(id)? else { return Ok(None) };
            // No handle for it: the connection is the listener's next again.
            let h = name(s, c.row, new).inspect_err(|_| s.unaccept(id, new))?;
            Ok(Some((h, from)))
        })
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
        self.1.bits.load(SeqCst) & (want | POLL_END)
    }

    fn watch(&self, c: &Caller) {
        self.1.watch.lock().add(c.row);
    }

    fn as_socket(&self) -> Option<&NetSocket> {
        Some(self)
    }
}

/// Close handle `h` when it is the last of a stream that is to wait for its goodbye (LINGER). `None`: it is not.
pub fn close(c: &Caller, h: u64) -> Option<i64> {
    let id = {
        let o = handle::get(c.row, h).ok()?;
        let s = o.as_socket()?;
        let ms = s.1.linger.load(Relaxed);
        if c.nowait || ms == 0 || ms == NET_LINGER_OFF || Arc::strong_count(&o) != 2 {
            return None;
        }
        (s.0, ms)
    };
    let (ends, until) = (with(|s| s.ends(id.0))?, now_ms() + id.1);
    if let Err(e) = handle::close(c.row, h) {
        return Some(e);
    }
    while now_ms() < until && !with(|s| s.said(ends.0, ends.1)) {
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
            let family = u16::try_from(a0).map_err(|_| EAFNOSUPPORT)?;
            super::begin();
            return with(|s| {
                let id = s.open(usermem::caller_slot(), family, a1)?;
                name(s, c.row, id) // without a handle it is gone again
            })
            .map(|h| h as i64);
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
        let stream = using(Vec::new())?.object().as_socket().ok_or(ENOTSOCK)?.1.stream;
        let len = usize::try_from(m.len).unwrap_or(usize::MAX);
        if !stream && len > usize::from(u16::MAX) {
            return Err(EMSGSIZE);
        }
        let mut b = usermem::try_zeroed(if stream { len.min(PIECE) } else { len }).ok_or(ENOMEM)?;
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
                    (IpAddr::V6(_), _) => if g.iface.scope == 0 { s.first_iface(true) } else { g.iface.scope },
                    (_, Some(IpAddr::V4(ip))) if !ip.is_unspecified() => s.iface_of(ip.into()).ok_or(EADDRNOTAVAIL)?,
                    _ => s.first_iface(false),
                };
                s.group(id, a1, group, iface)
            })
            .map(|()| 0)
        }
        _ => Err(ENOSYS),
    }
}

