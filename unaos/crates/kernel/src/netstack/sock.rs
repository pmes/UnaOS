// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: what a socket is and does; no policy, no store)
//! The sockets. All but a [`Mark`] is under the stack's lock, and nothing here waits: what cannot be answered yet is `Ok(None)`.
//!
//! **Listening** is done here and not in smoltcp, whose listener holds one connection and refuses the next. The first packet
//! of a connection finds its listener in [`Stack::knock`], which makes a smoltcp socket for it alone and puts it in the queue.
//!
//! **Datagrams** to this machine go from socket to socket, whole, and never through smoltcp.
//!
//! An IPv4 address in an IPv6 socket (`::ffff:a.b.c.d`) is an IPv4 address here; only [`Sock::shown`] writes it the long way.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use smoltcp::iface::SocketHandle;
use smoltcp::socket::tcp::{self, State};
use smoltcp::socket::udp;
use smoltcp::time::Duration;
use una_abi::*;

use super::leave::Ask;
use super::{meant, now_ms, random, Charge, On, Stack};
use crate::childio::Rows;
use crate::drivers::masklock::MaskedMutex;

/// Sockets of the whole machine. A program has as many as it has handles.
const SOCKS_MAX: usize = 16_384;
/// The most a backlog may be; Linux has the same.
const BACKLOG_MAX: u64 = 4_096;
/// Ports the kernel gives out. The console's own connections (`drivers/e1000.rs`) use those from 49152 on.
const PORTS: core::ops::Range<u16> = 32_768..49_152;
/// A connection's buffers each way, as Linux begins; datagrams that wait to be read, as Linux has it.
const STREAM_BUF: u64 = 128 * 1024;
const DATAGRAM_BUF: u64 = 212_992;
/// The most bytes copied in one hold of the lock.
pub const PIECE: usize = 64 * 1024;
/// What a socket's datagrams have on their way to the card.
const OUT_BUF: usize = 32 * 1024;
const OUT_DATAGRAMS: usize = 32;
/// smoltcp asks for a neighbour once a second: after this it is not there.
const SILENT_MS: u64 = 3_000;
/// What a waiting datagram costs beside its bytes.
const DATAGRAM_COST: usize = 128;
/// The longest datagram: a packet's 65,535 bytes less its headers (IPv6 does not count its own).
const LONGEST_V4: usize = 65_507;
const LONGEST_V6: usize = 65_527;
/// A connect nobody answers, and written bytes nobody confirms: Linux's times.
const CONNECT_MS: u64 = 127_000;
const UNSAID_S: u64 = 924;
/// One that began to connect to us and went silent.
const KNOCK_S: u64 = 60;

/// An answer, or not yet.
pub type Look<T> = Result<Option<T>, i64>;

/// What can be asked of a socket without the stack: masked, or where nothing may sleep.
pub struct Mark {
    pub stream: bool,
    /// The last handle is gone. The next one that has the stack closes the socket.
    pub gone: AtomicBool,
    /// `POLL_*` as they were when the socket last changed.
    pub bits: AtomicU32,
    /// `NET_OPT_LINGER`.
    pub linger: AtomicU64,
    /// The kernel's own socket: when it is over, if whoever opened it does not come back (`now_ms`). 0: it has handles.
    pub until: AtomicU64,
    /// Who waits for it. Masked for a few instructions.
    pub watch: MaskedMutex<Rows>,
}

impl Mark {
    fn new(stream: bool, linger: u64) -> Arc<Mark> {
        Arc::new(Mark { stream, gone: AtomicBool::new(false), bits: AtomicU32::new(0), linger: AtomicU64::new(linger), until: AtomicU64::new(0), watch: MaskedMutex::new(Rows::new()) })
    }
}

pub struct Sock {
    pub serial: u64,
    pub mark: Arc<Mark>,
    v6: bool,
    opt: [u64; OPTIONS],
    /// Where it is, once it is anywhere.
    pub local: Option<SocketAddr>,
    /// `local` was asked for with BIND or LISTEN.
    bound: bool,
    /// Errno (negative) that nobody was told yet.
    err: Option<i64>,
    what: What,
    /// Whose budget: this is the socket's own share.
    charge: Charge,
    /// The person is being asked whether it may send (`leave.rs`).
    pub asking: Option<Ask>,
}

enum What {
    Stream(Stream),
    Listener(Listener),
    Datagram(Datagram),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Fresh,
    Connecting { since: u64 },
    /// Connected, or it was.
    Open,
    /// The connect failed.
    Failed,
}

struct Stream {
    phase: Phase,
    at: Option<(On, SocketHandle, Charge)>,
    peer: Option<SocketAddr>,
    was: State,
    read_over: bool,
    write_over: bool,
    /// Bytes taken since the beginning: two readers do not take the same.
    taken: u64,
}

/// A connection at the door.
struct Knock {
    on: On,
    h: SocketHandle,
    from: SocketAddr,
    to: SocketAddr,
    charge: Charge,
}

struct Listener {
    backlog: usize,
    queue: VecDeque<Knock>,
}

struct Datagram {
    peer: Option<SocketAddr>,
    /// What BIND said, for the end of a connect.
    before: Option<SocketAddr>,
    queue: VecDeque<Letter>,
    bytes: usize,
    read_over: bool,
    write_over: bool,
    groups: Vec<(IpAddr, u32)>,
    out: Option<Out>,
}

/// The way of a socket's datagrams to the card.
struct Out {
    h: SocketHandle,
    charge: Charge,
    /// The bytes it holds, and since when they are as many.
    held: usize,
    since: u64,
}

pub struct Letter {
    pub from: SocketAddr,
    pub data: Vec<u8>,
    /// `None`: a copy that is on its way to the program.
    _charge: Option<Charge>,
}

impl Datagram {
    fn new() -> Datagram {
        Datagram { peer: None, before: None, queue: VecDeque::new(), bytes: 0, read_over: false, write_over: false, groups: Vec::new(), out: None }
    }
}

impl Stream {
    fn new() -> Stream {
        Stream { phase: Phase::Fresh, at: None, peer: None, was: State::Closed, read_over: false, write_over: false, taken: 0 }
    }
}

// ---- options ----

const OPTIONS: usize = NET_OPT_TOS_V4 as usize + 1;

fn defaults() -> [u64; OPTIONS] {
    let mut o = [0; OPTIONS];
    for (k, v) in [
        (NET_OPT_LINGER, NET_LINGER_OFF),
        (NET_OPT_KEEP_IDLE, 7_200),
        (NET_OPT_TTL_V4, 64),
        (NET_OPT_HOPS_V6, 64),
        (NET_OPT_GROUP_LOOP_V4, 1),
        (NET_OPT_GROUP_TTL_V4, 1),
        (NET_OPT_GROUP_LOOP_V6, 1),
        (NET_OPT_GROUP_HOPS_V6, 1),
    ] {
        o[k as usize] = v;
    }
    o
}

impl Sock {
    fn o(&self, option: u64) -> u64 {
        self.opt[option as usize]
    }

    /// Its connect did not become a connection.
    fn failed(&mut self, e: i64) {
        if let What::Stream(t) = &mut self.what {
            (t.at, t.phase, self.err) = (None, Phase::Failed, Some(e));
        }
        if !self.bound {
            self.local = None;
        }
    }

    /// Its last handle is gone and the task has not closed it yet: it is in nobody's way.
    pub fn gone(&self) -> bool {
        self.mark.gone.load(Acquire)
    }

    pub fn is_stream(&self) -> bool {
        self.mark.stream
    }

    /// Must the task look at it from time to time?
    pub fn waits(&self) -> bool {
        matches!(&self.what, What::Stream(Stream { phase: Phase::Connecting { .. }, .. }) | What::Datagram(Datagram { out: Some(Out { held: 1.., .. }), .. })) || self.mark.until.load(Relaxed) != 0
    }

    /// May the card bring something for it soon?
    pub fn on_wire(&self) -> bool {
        match &self.what {
            What::Stream(t) => matches!(t.at, Some((On::Wire, ..))) || matches!(t.phase, Phase::Connecting { .. }),
            What::Listener(_) => self.local.is_some_and(|l| !l.ip().is_loopback()),
            What::Datagram(d) => d.out.is_some() || self.local.is_some_and(|l| !l.ip().is_loopback()),
        }
    }

    pub fn timeout(&self, option: u64) -> u64 {
        self.o(option)
    }

    /// An address as this socket's program sees it.
    fn shown(&self, a: SocketAddr) -> SocketAddr {
        match a.ip() {
            IpAddr::V4(ip) if self.v6 => SocketAddr::new(ip.to_ipv6_mapped().into(), a.port()),
            _ => a,
        }
    }

    /// Does it hear what is sent to `ip`?
    fn hears(&self, ip: IpAddr) -> bool {
        match (self.local.map(|l| l.ip()), ip) {
            (Some(IpAddr::V4(me)), IpAddr::V4(ip)) => me.is_unspecified() || me == ip,
            (Some(IpAddr::V6(me)), IpAddr::V6(ip)) => me.is_unspecified() || me == ip,
            (Some(IpAddr::V6(me)), IpAddr::V4(_)) => me.is_unspecified() && self.o(NET_OPT_ONLY_V6) == 0,
            _ => false,
        }
    }

    pub(super) fn port(&self) -> u16 {
        self.local.map_or(0, |l| l.port())
    }

    /// What smoltcp's socket is to do as this one's options say.
    fn dress(&self, s: &mut tcp::Socket<'static>, v6: bool) {
        s.set_nagle_enabled(self.o(NET_OPT_NODELAY) == 0);
        s.set_hop_limit(Some(self.o(if v6 { NET_OPT_HOPS_V6 } else { NET_OPT_TTL_V4 }) as u8));
        let idle = self.o(NET_OPT_KEEP_IDLE);
        let keep = self.o(NET_OPT_KEEPALIVE) != 0;
        s.set_keep_alive(keep.then_some(Duration::from_secs(idle)));
        // smoltcp ends a connection after this much silence, idle or not: so it is told only when an answer is due.
        s.set_timeout(match keep {
            true => Some(Duration::from_secs((idle + 675).max(3 * idle + 75))),
            false => (s.send_queue() > 0).then_some(Duration::from_secs(UNSAID_S)),
        });
    }
}

// ---- the calls ----

impl Stack {
    /// The socket in place `i`, if it is still the one with this serial number.
    pub fn sock(&mut self, id: Id) -> Result<&mut Sock, i64> {
        self.socks.get_mut(id.0).and_then(Option::as_deref_mut).filter(|s| s.serial == id.1).ok_or(EBADF)
    }

    /// A new socket on the budget of program `slot`.
    pub fn open(&mut self, slot: usize, family: u16, kind: u64) -> Result<Id, i64> {
        let v6 = match family {
            NET_V4 => false,
            NET_V6 => true,
            _ => return Err(EAFNOSUPPORT),
        };
        let mut opt = defaults();
        let (what, size) = match kind {
            NET_STREAM => (What::Stream(Stream::new()), STREAM_BUF),
            NET_DATAGRAM => (What::Datagram(Datagram::new()), DATAGRAM_BUF),
            _ => return Err(EINVAL),
        };
        opt[NET_OPT_RECV_SIZE as usize] = size;
        opt[NET_OPT_SEND_SIZE as usize] = size;
        let charge = Charge::new(slot, core::mem::size_of::<Sock>())?;
        let mark = Mark::new(kind == NET_STREAM, NET_LINGER_OFF);
        self.put(Sock { serial: 0, mark, v6, opt, local: None, bound: false, err: None, what, charge, asking: None })
    }

    fn put(&mut self, mut s: Sock) -> Result<Id, i64> {
        let i = match self.socks.iter().position(Option::is_none) {
            Some(i) => i,
            None if self.socks.len() >= SOCKS_MAX => return Err(ENFILE),
            None => {
                self.socks.try_reserve(1).map_err(|_| ENOMEM)?;
                self.socks.push(None);
                self.socks.len() - 1
            }
        };
        self.serial += 1;
        s.serial = self.serial;
        let id = Id(i, s.serial);
        self.socks[i] = Some(Box::new(s));
        Ok(id)
    }

    /// The last handle is gone.
    pub fn close(&mut self, id: Id) {
        if self.sock(id).is_err() {
            return;
        }
        let Some(s) = self.socks[id.0].take() else { return };
        let reset = s.o(NET_OPT_LINGER) == 0;
        match s.what {
            What::Stream(Stream { at: Some((on, h, charge)), phase, .. }) => {
                if reset || matches!(phase, Phase::Connecting { .. }) {
                    self.link(on).tcp(h).abort();
                }
                self.orphan(on, h, charge);
            }
            What::Listener(l) => {
                for k in l.queue {
                    self.link(k.on).tcp(k.h).abort(); // nobody will take them
                    self.orphan(k.on, k.h, k.charge);
                }
            }
            What::Datagram(d) => {
                for g in d.groups {
                    self.ungroup(g);
                }
                if let Some(o) = d.out {
                    self.leaving.push(super::Leaving { h: o.h, until: now_ms() + SILENT_MS, _charge: o.charge }); // what it sent still goes
                }
            }
            _ => {}
        }
    }

    /// Is everything that was written with the peer? For LINGER, after a [`close`](Self::close).
    pub fn said(&mut self, here: SocketAddr, there: SocketAddr) -> bool {
        let mut links = self.links();
        links.all(|on| self.link(on).find(here, there).is_none_or(|(_, st)| matches!(st, State::FinWait2 | State::TimeWait | State::Closed)))
    }

    /// The two ends of a connected stream.
    pub fn ends(&mut self, id: Id) -> Option<(SocketAddr, SocketAddr)> {
        let s = self.sock(id).ok()?;
        match &s.what {
            What::Stream(Stream { peer: Some(p), at: Some(_), .. }) => Some((s.local?, *p)),
            _ => None,
        }
    }

    /// May a socket like `id` be at `at`? Only what waits for others there is in the way: never an old connection.
    fn free(&mut self, id: Id, at: SocketAddr) -> bool {
        let Ok(me) = self.sock(id) else { return false };
        let was = core::mem::replace(&mut me.local, Some(at));
        let mut free = true;
        for i in 0..self.socks.len() {
            let (Some(me), Some(s)) = (&self.socks[id.0], &self.socks[i]) else { continue };
            let there = match &s.what {
                _ if i == id.0 || s.gone() || s.port() != at.port() || s.is_stream() != me.is_stream() => false,
                What::Listener(_) => true,
                What::Stream(t) => t.phase == Phase::Fresh,
                What::Datagram(_) => s.o(NET_OPT_SHARE_PORT) == 0 || me.o(NET_OPT_SHARE_PORT) == 0,
            };
            if there && s.local.is_some_and(|l| me.hears(l.ip()) || s.hears(at.ip())) {
                free = false;
                break;
            }
        }
        if let Ok(me) = self.sock(id) {
            me.local = was;
        }
        free
    }

    /// A port nobody has, for an address.
    fn port_for(&mut self, id: Id, ip: IpAddr) -> Result<u16, i64> {
        let n = u32::from(PORTS.end - PORTS.start);
        let first = random(n);
        for i in 0..n {
            let port = PORTS.start + ((first + i) % n) as u16;
            let mut links = self.links();
            let used = self.socks.iter().flatten().any(|s| s.port() == port) || links.any(|on| self.link(on).set.iter().any(|(_, s)| match s {
                smoltcp::socket::Socket::Tcp(t) => t.local_endpoint().is_some_and(|e| e.port == port),
                _ => false,
            }));
            if !used && self.free(id, SocketAddr::new(ip, port)) {
                return Ok(port);
            }
        }
        Err(EADDRINUSE)
    }

    pub fn bind(&mut self, id: Id, at: SocketAddr) -> Result<(), i64> {
        let s = self.sock(id)?;
        let (stream, only) = (s.is_stream(), s.o(NET_OPT_ONLY_V6) != 0);
        if s.local.is_some() || !matches!(s.what, What::Datagram(_) | What::Stream(Stream { phase: Phase::Fresh, .. })) {
            return Err(EINVAL);
        }
        let ip = match (s.v6, at.ip()) {
            (false, IpAddr::V4(ip)) => IpAddr::V4(ip),
            (true, IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
                Some(_) if only => return Err(EINVAL),
                Some(ip) => IpAddr::V4(ip),
                None => IpAddr::V6(ip),
            },
            _ => return Err(EINVAL),
        };
        if !self.is_own(ip) && (stream || !ip.is_multicast()) {
            return Err(EADDRNOTAVAIL);
        }
        if stream {
            self.hold(ip)?;
        }
        let port = if at.port() == 0 { self.port_for(id, ip)? } else { at.port() };
        let at = SocketAddr::new(ip, port);
        if !self.free(id, at) {
            return Err(EADDRINUSE);
        }
        let s = self.sock(id)?;
        s.local = Some(at);
        s.bound = true;
        if let What::Datagram(d) = &mut s.what {
            d.before = Some(at);
        }
        Ok(())
    }

    /// Bound to nothing yet: to a free port, everywhere.
    fn settle_down(&mut self, id: Id) -> Result<(), i64> {
        let s = self.sock(id)?;
        if s.local.is_some() {
            return Ok(());
        }
        let any = if s.v6 { Ipv6Addr::UNSPECIFIED.into() } else { Ipv4Addr::UNSPECIFIED.into() };
        self.bind(id, SocketAddr::new(any, 0))
    }

    pub fn listen(&mut self, id: Id, backlog: u64) -> Result<(), i64> {
        let backlog = backlog.clamp(1, BACKLOG_MAX) as usize;
        match &mut self.sock(id)?.what {
            What::Listener(l) => {
                l.backlog = backlog;
                return Ok(());
            }
            What::Stream(Stream { phase: Phase::Fresh, .. }) => {}
            _ => return Err(EINVAL),
        }
        self.settle_down(id)?;
        self.sock(id)?.what = What::Listener(Listener { backlog, queue: VecDeque::new() });
        Ok(())
    }

    /// Who listens at `to`: the one that named this address, before the one that takes all.
    fn listener(&self, to: SocketAddr) -> Option<usize> {
        let hears = |s: &Sock| matches!(s.what, What::Listener(_)) && !s.gone() && s.port() == to.port() && s.hears(to.ip());
        let exact = |s: &Sock| s.local.is_some_and(|l| l.ip() == to.ip());
        self.socks.iter().enumerate().filter_map(|(i, s)| s.as_ref().filter(|s| hears(s)).map(|s| (exact(s), i))).max().map(|(_, i)| i)
    }

    /// Is there a stream that is connecting from `here` to `there`?
    fn dials(&self, here: SocketAddr, there: SocketAddr) -> bool {
        self.socks.iter().flatten().any(|s| s.local == Some(here) && matches!(&s.what, What::Stream(Stream { phase: Phase::Connecting { .. }, peer, .. }) if *peer == Some(there)))
    }

    /// The first packet of a connection came. Its smoltcp socket, and the listener it is for; `None`: smoltcp knows what to do.
    /// `Err`: nobody has room for it.
    pub(super) fn knock(&mut self, on: On, from: SocketAddr, to: SocketAddr) -> Result<Option<(usize, SocketHandle)>, ()> {
        if let Some((h, st)) = self.link(on).find(to, from) {
            if !matches!(st, State::TimeWait | State::Closed) {
                return Ok(None);
            }
            // An old connection gives way to a new one between the same ends.
            let Some(i) = self.orphans.iter().position(|o| o.on == on && o.h == h) else { return Ok(None) };
            self.orphans.remove(i);
            self.link(on).set.remove(h);
        }
        let Some(i) = self.listener(to) else { return Ok(None) };
        let Some(s) = self.socks[i].take() else { return Ok(None) }; // back below
        let made = match &s.what {
            What::Listener(l) if l.queue.len() < l.backlog => {
                self.buffers(&s.charge, s.o(NET_OPT_RECV_SIZE) as usize, s.o(NET_OPT_SEND_SIZE) as usize).map_err(|_| ())
            }
            _ => Err(()),
        };
        let made = made.and_then(|(mut t, charge)| {
            s.dress(&mut t, to.is_ipv6());
            t.set_timeout(Some(Duration::from_secs(KNOCK_S))); // until it is a connection
            t.listen(smoltcp::wire::IpEndpoint::from(to)).map_err(|_| ())?;
            Ok((self.link(on).set.add(t), charge))
        });
        self.socks[i] = Some(s);
        let (h, charge) = made?;
        if let Some(What::Listener(l)) = self.socks[i].as_mut().map(|s| &mut s.what) {
            l.queue.push_back(Knock { on, h, from, to, charge });
        }
        Ok(Some((i, h)))
    }

    /// smoltcp did not take the packet after all.
    pub(super) fn unknock(&mut self, i: usize, h: SocketHandle) {
        if let Some(What::Listener(l)) = self.socks[i].as_mut().map(|s| &mut s.what) {
            if let Some(k) = l.queue.iter().position(|k| k.h == h).and_then(|at| l.queue.remove(at)) {
                self.link(k.on).set.remove(k.h);
            }
        }
    }

    /// The next connection of a listener, as a socket.
    pub fn accept(&mut self, id: Id) -> Look<(Id, SocketAddr)> {
        let slot = self.sock(id)?.charge.slot;
        let at = match &self.sock(id)?.what {
            What::Listener(l) => {
                let done: Vec<bool> = l.queue.iter().map(|k| (k.on, k.h)).collect::<Vec<_>>().into_iter().map(|(on, h)| up(self.link(on).tcp(h).state())).collect();
                done.iter().position(|up| *up)
            }
            _ => return Err(EINVAL),
        };
        let Some(at) = at else { return Ok(None) };
        let charge = Charge::new(slot, core::mem::size_of::<Sock>())?;
        let s = self.sock(id)?;
        let (v6, opt) = (s.v6, s.opt);
        let mark = Mark::new(true, opt[NET_OPT_LINGER as usize]);
        let new = Sock { serial: 0, mark, v6, opt, local: None, bound: false, err: None, what: What::Stream(Stream::new()), charge, asking: None };
        let new = self.put(new)?;
        let k = match &mut self.sock(id)?.what {
            What::Listener(l) => l.queue.remove(at),
            _ => None,
        };
        let Some(k) = k else { return Err(EINVAL) };
        let was = self.link(k.on).tcp(k.h).state();
        let s = self.sock(new)?;
        s.local = Some(k.to);
        s.what = What::Stream(Stream { phase: Phase::Open, at: Some((k.on, k.h, k.charge)), peer: Some(k.from), was, ..Stream::new() });
        let from = s.shown(k.from);
        Ok(Some((new, from)))
    }

    /// The caller had no handle for it: the connection is the listener's next again.
    pub fn unaccept(&mut self, id: Id, new: Id) {
        if self.sock(id).is_err() || self.sock(new).is_err() {
            return;
        }
        let Some(s) = self.socks[new.0].take() else { return };
        if let (What::Stream(Stream { at: Some((on, h, charge)), peer: Some(from), .. }), Some(to), Ok(l)) = (s.what, s.local, self.sock(id)) {
            if let What::Listener(l) = &mut l.what {
                l.queue.push_front(Knock { on, h, from, to, charge });
            }
        }
    }

    /// The destination of a connect or a datagram, for this socket.
    fn goal(&mut self, id: Id, to: SocketAddr) -> Result<SocketAddr, i64> {
        let s = self.sock(id)?;
        let to = match (s.v6, to.ip()) {
            (false, IpAddr::V6(_)) | (true, IpAddr::V4(_)) => return Err(EAFNOSUPPORT),
            (true, IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
                Some(_) if s.o(NET_OPT_ONLY_V6) != 0 => return Err(ENETUNREACH),
                Some(ip) => SocketAddr::new(ip.into(), to.port()),
                None => to,
            },
            _ => to,
        };
        if to.port() == 0 {
            return Err(EADDRNOTAVAIL);
        }
        Ok(meant(to))
    }

    /// Would a packet to `to` leave the machine? Its IPv4 address, for the person's permission.
    pub fn leaves(&mut self, id: Id, to: SocketAddr) -> Result<Option<(Ipv4Addr, u16)>, i64> {
        let to = self.goal(id, to)?;
        let on = if to.ip().is_multicast() { self.group_way(id, to.ip())?.0 } else { self.way(to.ip())?.0 };
        Ok(match to.ip() {
            IpAddr::V4(ip) if on == On::Wire => Some((ip, to.port())),
            _ => None,
        })
    }

    /// The address a packet to `to` comes from, and its link.
    fn source(&mut self, id: Id, to: SocketAddr) -> Result<(On, IpAddr), i64> {
        let (on, mut from) = self.way(to.ip())?;
        if let Some(l) = self.sock(id)?.local.map(|l| l.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_multicast()) {
            if l.is_ipv4() != to.is_ipv4() {
                return Err(ENETUNREACH);
            }
            if on == On::Wire && l != from {
                return Err(ENETUNREACH); // a packet from one of this machine's other addresses has no way back
            }
            from = l;
        }
        Ok((on, from))
    }

    /// Begin to connect a stream; [`connected`](Self::connected) says how it went. With `asking`, once the person said yes.
    pub fn connect(&mut self, id: Id, to: SocketAddr, asking: Option<Ask>) -> Result<(), i64> {
        match &self.sock(id)?.what {
            What::Stream(Stream { phase: Phase::Fresh | Phase::Failed, .. }) => {}
            What::Stream(Stream { phase: Phase::Connecting { .. }, .. }) => return Err(EALREADY),
            What::Stream(_) => return Err(EISCONN),
            _ => return Err(EINVAL),
        }
        let to = self.goal(id, to)?;
        let (on, from) = self.source(id, to)?;
        if on == On::Own {
            self.hold(from)?;
            self.hold(to.ip())?;
        }
        let port = match self.sock(id)?.port() {
            0 => self.port_for(id, from)?,
            p => p,
        };
        let here = SocketAddr::new(from, port);
        if self.dials(here, to) || self.link(on).find(here, to).is_some_and(|(_, st)| st != State::TimeWait) {
            return Err(EADDRINUSE);
        }
        // On this machine it is known at once that nobody is there (two may also connect to each other, or one to itself).
        let nobody = on == On::Own && to != here && self.listener(to).is_none() && !self.dials(to, here);
        let s = self.sock(id)?;
        s.err = None;
        if nobody {
            s.what = What::Stream(Stream::new());
            return Err(ECONNREFUSED);
        }
        s.local = Some(here);
        s.asking = asking;
        s.what = What::Stream(Stream { phase: Phase::Connecting { since: now_ms() }, at: None, peer: Some(to), was: State::SynSent, ..Stream::new() });
        self.rung = true;
        Ok(())
    }

    /// What the person said to the question of socket `id`.
    pub(super) fn told(&mut self, id: Id, r: Result<(), i64>) {
        let Ok(s) = self.sock(id) else { return };
        s.asking = None;
        if let What::Stream(Stream { phase: Phase::Connecting { since }, .. }) = &mut s.what {
            *since = now_ms(); // the time it took is not the network's
            if let Err(e) = r {
                s.failed(e);
            }
        }
        self.publish(id.0);
    }

    /// The task's half of [`connect`](Self::connect): the buffers are its work, since a call has the stack masked.
    pub(super) fn dial(&mut self) {
        for i in 0..self.socks.len() {
            let Some(mut s) = self.socks[i].take() else { continue }; // back below
            if let What::Stream(Stream { phase: Phase::Connecting { .. }, at: None, peer: Some(to), .. }) = s.what && s.asking.is_none() {
                match self.dial_one(&s, to) {
                    Ok(at) => if let What::Stream(t) = &mut s.what {
                        t.at = Some(at);
                    },
                    Err(e) => s.failed(e),
                }
            }
            self.socks[i] = Some(s);
        }
    }

    fn dial_one(&mut self, s: &Sock, to: SocketAddr) -> Result<(On, SocketHandle, Charge), i64> {
        let here = s.local.ok_or(EADDRNOTAVAIL)?;
        let (on, _) = self.way(to.ip())?;
        let (mut t, charge) = self.buffers(&s.charge, s.o(NET_OPT_RECV_SIZE) as usize, s.o(NET_OPT_SEND_SIZE) as usize)?;
        let l = self.link(on);
        t.connect(l.iface.context(), smoltcp::wire::IpEndpoint::from(to), smoltcp::wire::IpEndpoint::from(here)).map_err(|_| EADDRNOTAVAIL)?;
        Ok((on, l.set.add(t), charge))
    }

    /// How the connect went. A failure is told once: the socket is then as before it, for the poll too.
    pub fn connected(&mut self, id: Id) -> Look<()> {
        let s = self.sock(id)?;
        match &mut s.what {
            What::Stream(Stream { phase: Phase::Connecting { .. }, .. }) => Ok(None),
            What::Stream(Stream { phase: Phase::Open, .. }) => Ok(Some(())),
            What::Stream(t) => {
                *t = Stream::new();
                Err(s.err.take().unwrap_or(ENOTCONN))
            }
            _ => Err(EINVAL),
        }
    }

    /// The peer of a datagram socket; `None`: nobody in particular.
    pub fn connect_datagram(&mut self, id: Id, to: Option<SocketAddr>) -> Result<(), i64> {
        let to = to.map(|to| self.goal(id, to)).transpose()?;
        let Some(to) = to else {
            let s = self.sock(id)?;
            if let What::Datagram(d) = &mut s.what {
                d.peer = None;
                s.local = d.before;
            }
            return Ok(());
        };
        if self.is_broadcast(to.ip()) && self.sock(id)?.o(NET_OPT_BROADCAST) == 0 {
            return Err(EACCES);
        }
        let was = self.sock(id)?.local;
        if let What::Datagram(d) = &self.sock(id)?.what {
            let before = d.before;
            self.sock(id)?.local = before; // another peer may be reached another way
        }
        let from = match self.source(id, to) {
            Ok((_, from)) => from,
            Err(e) => {
                self.sock(id)?.local = was;
                return Err(e);
            }
        };
        let port = match was.map_or(0, |l| l.port()) {
            0 => self.port_for(id, from)?,
            p => p,
        };
        let s = self.sock(id)?;
        s.local = Some(SocketAddr::new(from, port));
        if let What::Datagram(d) = &mut s.what {
            d.peer = Some(to);
        }
        Ok(())
    }

    fn is_broadcast(&self, ip: IpAddr) -> bool {
        matches!(ip, IpAddr::V4(ip) if ip.is_broadcast() || self.config().is_some_and(|c| c.is_broadcast(ip)))
    }

    /// Send on a stream: how many bytes there was room for.
    pub fn write(&mut self, id: Id, data: &[u8]) -> Look<usize> {
        let s = self.sock(id)?;
        let What::Stream(t) = &mut s.what else { return Err(ENOTCONN) };
        match t.phase {
            Phase::Fresh => return Err(ENOTCONN),
            Phase::Connecting { .. } => return Ok(None),
            _ => {}
        }
        if let Some(e) = s.err.take() {
            return Err(e);
        }
        let Some((on, h, _)) = t.at.as_ref().filter(|_| !t.write_over) else { return Err(EPIPE) };
        let (on, h) = (*on, *h);
        let l = self.link(on);
        let c = l.tcp(h);
        if !c.may_send() {
            return Err(EPIPE);
        }
        if data.is_empty() {
            return Ok(Some(0));
        }
        let n = c.send_slice(&data[..data.len().min(PIECE)]).map_err(|_| EPIPE)?;
        self.rung |= n > 0;
        Ok((n > 0).then_some(n))
    }

    /// A copy of what a stream has to read, up to `len` bytes, and where that began. Empty is the end.
    pub fn look(&mut self, id: Id, len: usize) -> Look<(u64, Vec<u8>)> {
        let s = self.sock(id)?;
        let What::Stream(t) = &s.what else { return Err(ENOTCONN) };
        let (taken, over) = (t.taken, t.read_over);
        match t.phase {
            Phase::Fresh => return Err(ENOTCONN),
            Phase::Connecting { .. } => return Ok(None),
            _ => {}
        }
        let at = t.at.as_ref().map(|(on, h, _)| (*on, *h));
        let (mut b, mut more) = (Vec::new(), false);
        if let Some((on, h)) = at {
            let c = self.link(on).tcp(h);
            more = c.may_recv();
            b = crate::usermem::try_zeroed(c.recv_queue().min(len)).ok_or(ENOMEM)?;
            c.peek_slice(&mut b).map_err(|_| EIO)?;
        }
        if b.is_empty() {
            if let Some(e) = self.sock(id)?.err.take() {
                return Err(e);
            }
        }
        Ok((!b.is_empty() || over || !more).then_some((taken, b)))
    }

    /// Take `n` bytes that were looked at. False: another reader was first.
    pub fn take(&mut self, id: Id, from: u64, n: usize) -> bool {
        let Ok(Sock { what: What::Stream(t), .. }) = self.sock(id) else { return false };
        if t.taken != from {
            return false;
        }
        t.taken += n as u64;
        let Some((on, h)) = t.at.as_ref().map(|(on, h, _)| (*on, *h)) else { return false };
        let c = self.link(on).tcp(h);
        let mut left = n;
        while left > 0 {
            let got = c.recv(|b| (b.len().min(left), b.len().min(left))).unwrap_or(0);
            if got == 0 {
                break;
            }
            left -= got;
        }
        self.rung = true; // the peer may send more
        true
    }

    /// The next datagram, taken off, or a copy of it; `None`: reading was shut down.
    pub fn letter(&mut self, id: Id, peek: bool) -> Look<Option<Letter>> {
        let s = self.sock(id)?;
        if let Some(e) = s.err.take() {
            return Err(e);
        }
        let What::Datagram(d) = &mut s.what else { return Err(EINVAL) };
        let Some(first) = d.queue.front() else { return Ok(d.read_over.then_some(None)) };
        let l = if peek {
            let mut data = Vec::new();
            data.try_reserve_exact(first.data.len()).map_err(|_| ENOMEM)?;
            data.extend_from_slice(&first.data);
            Some(Letter { from: first.from, data, _charge: None })
        } else {
            d.queue.pop_front().inspect(|l| d.bytes -= l.data.len() + DATAGRAM_COST)
        };
        Ok(Some(l.map(|l| Letter { from: s.shown(l.from), ..l })))
    }

    /// Where a datagram without an address goes.
    pub fn peer(&mut self, id: Id) -> Option<SocketAddr> {
        let s = self.sock(id).ok()?;
        match &s.what {
            What::Stream(t) if t.phase == Phase::Open => t.peer,
            What::Datagram(d) => d.peer,
            _ => None,
        }
        .map(|p| s.shown(p))
    }

    pub fn send(&mut self, id: Id, to: SocketAddr, data: &[u8]) -> Look<usize> {
        let to = self.goal(id, to)?;
        self.settle_down(id)?;
        if data.len() > if to.is_ipv4() { LONGEST_V4 } else { LONGEST_V6 } {
            return Err(EMSGSIZE);
        }
        let wide = self.is_broadcast(to.ip());
        let s = self.sock(id)?;
        if let Some(e) = s.err.take() {
            return Err(e);
        }
        let What::Datagram(d) = &s.what else { return Err(EINVAL) };
        if d.write_over {
            return Err(EPIPE);
        }
        if wide && s.o(NET_OPT_BROADCAST) == 0 {
            return Err(EACCES);
        }
        if to.ip().is_multicast() {
            return self.send_group(id, to, data);
        }
        let (on, from) = self.source(id, to)?;
        let hops = self.sock(id)?.o(NET_OPT_TTL_V4);
        let from = SocketAddr::new(from, self.sock(id)?.port());
        if on == On::Wire && self.send_out(id, from, to, hops, data)?.is_none() {
            return Ok(None);
        }
        if on == On::Own || wide {
            self.deliver(from, to, None, data);
        }
        Ok(Some(data.len()))
    }

    /// Into the queue to the card; `None`: it is full.
    fn send_out(&mut self, id: Id, from: SocketAddr, to: SocketAddr, hops: u64, data: &[u8]) -> Look<()> {
        if data.len() > super::wire::DATAGRAM_MAX {
            return Err(EMSGSIZE); // no fragments yet
        }
        let Some(w) = &mut self.wire else { return Err(ENETUNREACH) };
        let s = self.socks[id.0].as_deref_mut().ok_or(EBADF)?;
        let What::Datagram(d) = &mut s.what else { return Err(EINVAL) };
        if d.out.is_none() {
            let charge = s.charge.more(OUT_BUF)?;
            let none = udp::PacketBuffer::new(Vec::new(), Vec::new()); // what comes in does not come this way
            let room = crate::usermem::try_zeroed_for(OUT_BUF, "socket").ok_or(ENOMEM)?;
            let mut u = udp::Socket::new(none, udp::PacketBuffer::new(alloc::vec![udp::PacketMetadata::EMPTY; OUT_DATAGRAMS], room));
            u.bind(from.port()).map_err(|_| EADDRNOTAVAIL)?;
            d.out = Some(Out { h: w.link.set.add(u), charge, held: 0, since: now_ms() });
        }
        let Some(o) = &mut d.out else { return Err(EINVAL) };
        let u = w.link.set.get_mut::<udp::Socket>(o.h);
        u.set_hop_limit(Some(hops.clamp(1, 255) as u8));
        let mut meta = udp::UdpMetadata::from(smoltcp::wire::IpEndpoint::from(to));
        meta.local_address = Some(from.ip().into());
        match u.send_slice(data, meta) {
            Ok(()) => {}
            Err(udp::SendError::BufferFull) => return Ok(None),
            Err(udp::SendError::Unaddressable) => return Err(EINVAL),
        }
        if o.held == 0 {
            o.since = now_ms();
        }
        o.held = u.send_queue();
        self.rung = true;
        Ok(Some(()))
    }

    /// The task's look at what waits for the card. Datagrams for a host that does not answer are lost, or they would hold up
    /// those behind them.
    pub(super) fn post(&mut self) {
        let Some(w) = &mut self.wire else { return };
        for s in self.socks.iter_mut().flatten() {
            let What::Datagram(d) = &mut s.what else { continue };
            let Some(o) = &mut d.out else { continue };
            let u = w.link.set.get_mut::<udp::Socket>(o.h);
            let held = u.send_queue();
            if held != o.held || held == 0 {
                (o.held, o.since) = (held, now_ms());
            } else if now_ms() >= o.since + SILENT_MS {
                let port = u.endpoint().port;
                u.close(); // forgets them
                let _ = u.bind(port);
                o.held = 0;
                if d.peer.is_some() {
                    s.err = Some(EHOSTUNREACH);
                }
            }
        }
    }

    /// The link a group is reached on, as the socket's options say, and the address it is sent from.
    fn group_way(&mut self, id: Id, group: IpAddr) -> Result<(On, IpAddr), i64> {
        let s = self.sock(id)?;
        if group.is_ipv6() {
            let wire = s.o(NET_OPT_GROUP_IFACE_V6) == u64::from(NET_IFACE_WIRE);
            return if wire { Err(ENETUNREACH) } else { Ok((On::Own, Ipv6Addr::LOCALHOST.into())) };
        }
        let by = Ipv4Addr::from(s.o(NET_OPT_GROUP_IFACE_V4) as u32);
        match self.config() {
            _ if by.is_loopback() => Ok((On::Own, Ipv4Addr::LOCALHOST.into())),
            Some(c) if by.is_unspecified() || by == c.ip => Ok((On::Wire, c.ip.into())),
            _ => Err(ENETUNREACH),
        }
    }

    /// To a group: whoever on this machine hears it, if the sender's LOOP option says so.
    fn send_group(&mut self, id: Id, to: SocketAddr, data: &[u8]) -> Look<usize> {
        let v6 = to.is_ipv6();
        let s = self.sock(id)?;
        let (loops, port) = (s.o(if v6 { NET_OPT_GROUP_LOOP_V6 } else { NET_OPT_GROUP_LOOP_V4 }) != 0, s.port());
        let hops = s.o(NET_OPT_GROUP_TTL_V4);
        let (on, from) = self.group_way(id, to.ip())?;
        let from = SocketAddr::new(from, port);
        // With no hops it stays on this machine.
        if on == On::Wire && hops > 0 && self.send_out(id, from, to, hops, data)?.is_none() {
            return Ok(None);
        }
        if loops {
            self.deliver(from, to, Some(if on == On::Wire { NET_IFACE_WIRE } else { NET_IFACE_SELF }), data);
        }
        Ok(Some(data.len()))
    }

    /// A datagram for this machine. To one socket: the one that knows most about it. A group (`Some`: heard on this
    /// interface) and a broadcast go to all.
    pub(super) fn deliver(&mut self, from: SocketAddr, to: SocketAddr, group: Option<u32>, data: &[u8]) {
        let all = group.is_some() || self.is_broadcast(to.ip());
        let score = |s: &Sock| {
            let What::Datagram(d) = &s.what else { return None };
            if s.gone() || s.port() != to.port() || d.peer.is_some_and(|p| p != from) {
                return None;
            }
            let any = s.local.is_some_and(|l| l.ip().is_unspecified());
            match group {
                Some(iface) if !d.groups.contains(&(to.ip(), iface)) => return None,
                _ if !s.hears(to.ip()) && !(all && any) => return None,
                _ => {}
            }
            Some(u8::from(d.peer.is_some()) * 2 + u8::from(!any))
        };
        let mut best: Option<(u8, usize)> = None;
        for i in 0..self.socks.len() {
            let Some(n) = self.socks[i].as_deref().and_then(score) else { continue };
            if all {
                self.drop_in(i, from, data);
            } else if best.is_none_or(|(b, _)| n >= b) {
                best = Some((n, i));
            }
        }
        if let Some((_, i)) = best {
            self.drop_in(i, from, data);
        }
    }

    /// Into the queue of socket `i`, if there is room; else it is lost, as datagrams are.
    fn drop_in(&mut self, i: usize, from: SocketAddr, data: &[u8]) {
        let Some(s) = self.socks[i].as_deref_mut() else { return };
        let room = s.o(NET_OPT_RECV_SIZE) as usize;
        let What::Datagram(d) = &mut s.what else { return };
        let cost = data.len() + DATAGRAM_COST;
        if d.read_over || d.bytes + cost > room || d.queue.try_reserve(1).is_err() {
            return;
        }
        let Ok(charge) = s.charge.more(cost) else { return };
        let mut copy = Vec::new();
        if copy.try_reserve_exact(data.len()).is_err() {
            return;
        }
        copy.extend_from_slice(data);
        d.queue.push_back(Letter { from, data: copy, _charge: Some(charge) });
        d.bytes += cost;
        self.publish(i);
    }

    pub fn shutdown(&mut self, id: Id, how: u64) -> Result<(), i64> {
        if !(1..=NET_SHUT_READ | NET_SHUT_WRITE).contains(&how) {
            return Err(EINVAL);
        }
        let (read, write) = (how & NET_SHUT_READ != 0, how & NET_SHUT_WRITE != 0);
        let mut end = None;
        match &mut self.sock(id)?.what {
            What::Stream(t) if t.phase == Phase::Open => {
                t.read_over |= read;
                if write && !t.write_over {
                    t.write_over = true;
                    end = t.at.as_ref().map(|(on, h, _)| (*on, *h));
                }
            }
            What::Datagram(d) if d.peer.is_some() => {
                d.read_over |= read;
                d.write_over |= write;
            }
            _ => return Err(ENOTCONN),
        }
        if let Some((on, h)) = end {
            self.link(on).tcp(h).close();
            self.rung = true;
        }
        Ok(())
    }

    /// Its own address, or the peer's, as its program sees it. `Ok(Err(family))`: it has none yet.
    pub fn address(&mut self, id: Id, which: u64) -> Result<Result<SocketAddr, u16>, i64> {
        match which {
            NET_ADDR_OWN => {
                let s = self.sock(id)?;
                Ok(s.local.map(|l| s.shown(l)).ok_or(if s.v6 { NET_V6 } else { NET_V4 }))
            }
            NET_ADDR_PEER => self.peer(id).map(Ok).ok_or(ENOTCONN),
            _ => Err(EINVAL),
        }
    }

    pub fn option(&mut self, id: Id, option: u64, set: Option<u64>) -> Result<u64, i64> {
        let readable = match &self.sock(id)?.what {
            What::Stream(Stream { at: Some((on, h, _)), .. }) => {
                let (on, h) = (*on, *h);
                self.link(on).tcp(h).recv_queue()
            }
            What::Datagram(d) => d.queue.front().map_or(0, |l| l.data.len()),
            _ => 0,
        };
        let s = self.sock(id)?;
        let stream = s.is_stream();
        let most = match option {
            NET_OPT_ERROR | NET_OPT_FAMILY | NET_OPT_KIND | NET_OPT_LISTENING | NET_OPT_READABLE if set.is_some() => return Err(EINVAL),
            NET_OPT_ERROR => return Ok(s.err.take().map_or(0, |e| e.unsigned_abs())),
            NET_OPT_FAMILY => return Ok(u64::from(if s.v6 { NET_V6 } else { NET_V4 })),
            NET_OPT_KIND => return Ok(if stream { NET_STREAM } else { NET_DATAGRAM }),
            NET_OPT_LISTENING => return Ok(u64::from(matches!(s.what, What::Listener(_)))),
            NET_OPT_READABLE => return Ok(readable as u64),
            NET_OPT_READ_TIMEOUT | NET_OPT_WRITE_TIMEOUT => 0..=i64::MAX as u64,
            NET_OPT_NODELAY | NET_OPT_KEEPALIVE if stream => 0..=1,
            NET_OPT_LINGER if stream => 0..=NET_LINGER_OFF,
            NET_OPT_KEEP_IDLE if stream => 1..=32_767,
            NET_OPT_KEEP_EVERY | NET_OPT_KEEP_COUNT if stream => return Err(ENOTSUP),
            NET_OPT_TOS_V4 => return Err(ENOTSUP),
            NET_OPT_TTL_V4 => 1..=255,
            NET_OPT_HOPS_V6 if s.v6 => 1..=255,
            NET_OPT_ONLY_V6 if s.v6 && (set.is_none() || s.local.is_none()) => 0..=1,
            NET_OPT_BROADCAST | NET_OPT_GROUP_LOOP_V4 if !stream => 0..=1,
            NET_OPT_GROUP_TTL_V4 if !stream => 0..=255,
            NET_OPT_GROUP_IFACE_V4 if !stream => 0..=u64::from(u32::MAX),
            NET_OPT_GROUP_LOOP_V6 if !stream && s.v6 => 0..=1,
            NET_OPT_GROUP_HOPS_V6 if !stream && s.v6 => 0..=255,
            NET_OPT_GROUP_IFACE_V6 if !stream && s.v6 => 0..=u64::from(NET_IFACE_WIRE),
            NET_OPT_SHARE_PORT => 0..=1,
            NET_OPT_RECV_SIZE | NET_OPT_SEND_SIZE => 0..=u64::MAX,
            _ => return Err(EINVAL),
        };
        let Some(v) = set else { return Ok(s.o(option)) };
        if !most.contains(&v) {
            return Err(EINVAL);
        }
        let v = match option {
            // A connection has its buffers from its beginning.
            NET_OPT_RECV_SIZE | NET_OPT_SEND_SIZE if matches!(s.what, What::Stream(Stream { at: Some(_), .. })) => return Ok(0),
            NET_OPT_RECV_SIZE | NET_OPT_SEND_SIZE => v.clamp(4 * 1024, 4 * 1024 * 1024),
            _ => v,
        };
        s.opt[option as usize] = v;
        if option == NET_OPT_LINGER {
            s.mark.linger.store(v, Relaxed);
        }
        Ok(0)
    }

    pub fn group(&mut self, id: Id, op: u64, group: IpAddr, iface: u32) -> Result<(), i64> {
        let there = iface == NET_IFACE_SELF || iface == NET_IFACE_WIRE && group.is_ipv4() && self.config().is_some();
        let s = self.sock(id)?;
        let v6 = s.v6;
        let What::Datagram(d) = &mut s.what else { return Err(EINVAL) };
        if !group.is_multicast() || group.is_ipv6() != v6 {
            return Err(EINVAL);
        }
        let at = d.groups.iter().position(|g| *g == (group, iface));
        match (op, at) {
            (NET_GROUP_JOIN, Some(_)) => Err(EADDRINUSE),
            (NET_GROUP_JOIN, None) if !there => Err(EADDRNOTAVAIL),
            (NET_GROUP_JOIN, None) => {
                d.groups.try_reserve(1).map_err(|_| ENOMEM)?;
                if let Some(w) = self.wire.as_mut().filter(|_| iface == NET_IFACE_WIRE) {
                    w.link.iface.join_multicast_group(group).map_err(|_| ENOMEM)?;
                }
                if let What::Datagram(d) = &mut self.sock(id)?.what {
                    d.groups.push((group, iface));
                }
                self.rung = true;
                Ok(())
            }
            (NET_GROUP_LEAVE, Some(at)) => {
                let g = d.groups.swap_remove(at);
                self.ungroup(g);
                Ok(())
            }
            (NET_GROUP_LEAVE, None) => Err(EADDRNOTAVAIL),
            _ => Err(EINVAL),
        }
    }

    /// A socket left a group: the card does too, with the last.
    fn ungroup(&mut self, g: (IpAddr, u32)) {
        let more = self.socks.iter().flatten().any(|s| matches!(&s.what, What::Datagram(d) if d.groups.contains(&g)));
        if let Some(w) = self.wire.as_mut().filter(|_| g.1 == NET_IFACE_WIRE && !more) {
            let _ = w.link.iface.leave_multicast_group(g.0);
            self.rung = true;
        }
    }

    // ---- what the packets changed ----

    /// smoltcp moved: what is over on link `on`, and why. After the packets came in an end is the peer's reset, and after ours
    /// went out it is that nobody answered (`why`).
    pub(super) fn settle(&mut self, on: On, why: i64) {
        for i in 0..self.socks.len() {
            let Some(mut s) = self.socks[i].take() else { continue }; // back below
            match &mut s.what {
                What::Stream(t) if t.at.as_ref().is_some_and(|a| a.0 == on) => {
                    let Some(h) = t.at.as_ref().map(|a| a.1) else { unreachable!() };
                    let silent = match (&self.wire, t.phase, t.peer) {
                        (Some(w), Phase::Connecting { since }, Some(p)) if on == On::Wire => w.silent(p.ip(), since),
                        _ => false,
                    };
                    let c = self.link(on).tcp(h);
                    let st = c.state();
                    match t.phase {
                        Phase::Connecting { since } => match st {
                            State::Closed | State::SynSent | State::SynReceived => {
                                let e = match st {
                                    State::Closed if why == ECONNRESET => Some(ECONNREFUSED),
                                    State::Closed => Some(why),
                                    State::SynSent if silent => Some(EHOSTUNREACH),
                                    _ if now_ms().saturating_sub(since) >= CONNECT_MS => Some(ETIMEDOUT),
                                    _ => None,
                                };
                                if let Some(e) = e {
                                    self.link(on).set.remove(h);
                                    s.failed(e);
                                }
                            }
                            _ => t.phase = Phase::Open,
                        },
                        _ if st == State::Closed && !matches!(t.was, State::Closed | State::LastAck | State::Closing | State::TimeWait) => s.err = Some(why),
                        _ => {}
                    }
                    if let What::Stream(t @ Stream { at: Some(_), .. }) = &mut s.what {
                        t.was = st;
                        s.dress(self.link(on).tcp(h), s.local.is_some_and(|l| l.is_ipv6()));
                    }
                }
                What::Listener(l) => {
                    // A connection that ended before it was one leaves the queue; one that was reset later too.
                    let mut k = 0;
                    while k < l.queue.len() {
                        if l.queue[k].on == on && matches!(self.link(on).tcp(l.queue[k].h).state(), State::Closed | State::Listen) {
                            if let Some(k) = l.queue.remove(k) {
                                self.link(on).set.remove(k.h);
                            }
                        } else {
                            if l.queue[k].on == on && up(self.link(on).tcp(l.queue[k].h).state()) {
                                self.link(on).tcp(l.queue[k].h).set_timeout(None);
                            }
                            k += 1;
                        }
                    }
                }
                _ => {}
            }
            self.socks[i] = Some(s);
        }
    }

    /// Which of `POLL_*` would not wait now.
    fn bits_of(&mut self, i: usize) -> u32 {
        let on = |b: bool, bit| if b { bit } else { 0 };
        let Some(s) = self.socks[i].as_deref() else { return 0 };
        let err = s.err.is_some();
        match &s.what {
            What::Listener(l) => {
                let all: Vec<_> = l.queue.iter().map(|k| (k.on, k.h)).collect();
                on(all.into_iter().any(|(at, h)| up(self.link(at).tcp(h).state())), POLL_READ)
            }
            What::Datagram(d) => {
                let full = |o: &Out| self.wire.as_ref().is_some_and(|w| {
                    let u = w.link.set.get::<udp::Socket>(o.h);
                    !u.can_send() || u.payload_send_capacity() - u.send_queue() < super::wire::DATAGRAM_MAX
                });
                let room = s.asking.is_none() && !d.out.as_ref().is_some_and(full);
                on(err || d.read_over || !d.queue.is_empty(), POLL_READ) | on(room, POLL_WRITE)
            }
            What::Stream(t) => match (t.phase, t.at.as_ref().map(|(on, h, _)| (*on, *h))) {
                (Phase::Fresh, _) => POLL_WRITE | POLL_END,
                (Phase::Connecting { .. }, _) => 0,
                (Phase::Failed, _) | (_, None) => POLL_READ | POLL_WRITE | POLL_END,
                (Phase::Open, Some((at, h))) => {
                    let (read_over, write_over) = (t.read_over, t.write_over);
                    let c = self.link(at).tcp(h);
                    let no_more_in = read_over || !c.may_recv();
                    let no_more_out = write_over || !c.may_send();
                    let room = c.send_capacity() - c.send_queue() >= c.send_capacity() / 4;
                    on(err || no_more_in || c.can_recv(), POLL_READ) | on(err || no_more_out || room, POLL_WRITE) | on(err || no_more_in && no_more_out, POLL_END)
                }
            },
        }
    }

    /// Wake who waits for socket `i`, if it is ready for something it was not.
    pub fn publish(&mut self, i: usize) {
        if i >= self.socks.len() {
            return;
        }
        let now = self.bits_of(i);
        if let Some(s) = self.socks[i].as_deref() {
            // The bits before the list: who puts itself on the list after this looks at the bits after that.
            if now & !s.mark.bits.swap(now, SeqCst) != 0 {
                let who = s.mark.watch.lock().take();
                for row in who.iter() {
                    self.woken.add(row);
                }
            }
        }
    }
}

/// Is there, or was there, a connection?
fn up(s: State) -> bool {
    !matches!(s, State::Closed | State::Listen | State::SynSent | State::SynReceived)
}

/// A socket: its place and its serial number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Id(pub usize, pub u64);
