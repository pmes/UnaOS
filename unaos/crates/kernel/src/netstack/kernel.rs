// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: what the kernel itself asks of the network; no policy, no store)
//! The network for the kernel's own work: the time, a name, the shell's `nc`, `curl`, `ping` and `arp`.
//!
//! The caller sleeps until the stack changed something ([`until`]). A task may be ended in that sleep and drops nothing, so
//! what the kernel opens has a time after which the stack takes it back ([`Socket`], [`Echo`]).

use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering::*};

use smoltcp::iface::SocketHandle;
use smoltcp::phy::ChecksumCapabilities;
use smoltcp::socket::icmp;
use smoltcp::wire::{Icmpv4Packet, Icmpv4Repr};
use una_abi::*;

use super::calls::NetSocket;
use super::sock::PIECE;
use super::{look, now_ms, random, wire, with, word_key, On, Stack};
use crate::arch::sched::{self, FutexWait};

/// Counted up when the stack changed and somebody here waits.
static CHANGED: AtomicU32 = AtomicU32::new(0);
static WAITING: AtomicBool = AtomicBool::new(false);

/// After each hold of the stack that may have changed something.
pub(super) fn changed() {
    fence(SeqCst); // the change before the question
    if WAITING.swap(false, SeqCst) {
        CHANGED.fetch_add(1, AcqRel);
        sched::futex_wake(word_key(&CHANGED), usize::MAX);
    }
}

/// How often who waits has looked, here and in `calls.rs`: a waiter that does not sleep shows (the witness's).
pub static LOOKS: AtomicU64 = AtomicU64::new(0);

/// Ask `f` until it has an answer, for at most `ms`. `None`: it has none, or this task is to end.
pub fn until<T>(ms: u64, mut f: impl FnMut(&mut Stack) -> Option<T>) -> Option<T> {
    let end = now_ms().saturating_add(ms);
    loop {
        LOOKS.fetch_add(1, Relaxed);
        // Both under the lock: whoever changes something after this look finds the wish, and the number is new.
        let (v, seen) = look(|s| {
            let v = f(s);
            if v.is_none() {
                WAITING.store(true, SeqCst);
            }
            (v, CHANGED.load(Acquire))
        });
        if v.is_some() {
            changed(); // it took something
            return v;
        }
        if now_ms() >= end {
            return None;
        }
        match sched::futex_wait_until(word_key(&CHANGED), CHANGED.as_ptr() as u64, seen, end) {
            FutexWait::Killed => return None,
            // The boot path is no task, and the stack's own may not run before it is over.
            FutexWait::NoTask => super::turn_here(),
            _ => {}
        }
    }
}

/// A socket of the kernel's own.
pub struct Socket(NetSocket);

impl Socket {
    /// How long after its last use the stack takes it back from a task that was ended.
    const SPARE_MS: u64 = 10_000;

    fn open(kind: u64) -> Result<Socket, i64> {
        super::begin();
        with(|s| {
            let id = s.open(usize::MAX, NET_V4, kind)?;
            let mark = s.sock(id)?.mark.clone();
            mark.until.store(now_ms() + Self::SPARE_MS, Relaxed);
            Ok(Socket(NetSocket::new(id, mark)))
        })
    }

    pub fn datagram() -> Result<Socket, i64> {
        Self::open(NET_DATAGRAM)
    }

    /// A connection to `to`, made within `ms`.
    pub fn connect(to: SocketAddr, ms: u64) -> Result<Socket, i64> {
        let s = Self::open(NET_STREAM)?;
        let id = s.used(ms);
        with(|s| s.connect(id, to, None))?;
        until(ms, |s| s.connected(id).transpose()).unwrap_or(Err(ETIMEDOUT))?;
        Ok(s)
    }

    /// It will be used for `ms` more.
    fn used(&self, ms: u64) -> super::sock::Id {
        self.0.1.until.fetch_max(now_ms() + ms + Self::SPARE_MS, Relaxed);
        self.0.0
    }

    pub fn send_to(&self, to: SocketAddr, data: &[u8]) -> Result<usize, i64> {
        const ROOM_MS: u64 = 1_000;
        let id = self.used(ROOM_MS);
        until(ROOM_MS, |s| s.send(id, to, data).transpose()).unwrap_or(Err(EAGAIN))
    }

    /// The next datagram, within `ms`.
    pub fn recv_from(&self, ms: u64) -> Option<(SocketAddr, Vec<u8>)> {
        let id = self.used(ms);
        let l = until(ms, |s| s.letter(id, false).transpose())?.ok()??;
        Some((l.from, l.data))
    }

    /// All of `data`, as long as some goes within every `ms`.
    pub fn write(&self, mut data: &[u8], ms: u64) -> Result<(), i64> {
        while !data.is_empty() {
            let id = self.used(ms);
            let n = until(ms, |s| s.write(id, data).transpose()).unwrap_or(Err(ETIMEDOUT))?;
            data = &data[n..];
        }
        Ok(())
    }

    /// What came next, within `ms`; empty: the peer's end.
    pub fn read(&self, ms: u64) -> Result<Vec<u8>, i64> {
        let id = self.used(ms);
        until(ms, |s| {
            let got = s.look(id, PIECE).transpose()?;
            Some(got.inspect(|(at, b)| {
                s.take(id, *at, b.len());
            }))
        })
        .unwrap_or(Err(ETIMEDOUT))
        .map(|(_, b)| b)
    }

    /// Nothing more is said; the peer's own end is still read.
    pub fn finish(&self) {
        let id = self.0.0;
        let _ = with(|s| s.shutdown(id, NET_SHUT_WRITE));
    }
}

// ---- ping and the neighbours ----

/// One `ping`: its smoltcp socket, until it is given back or its time is over.
pub(super) struct Echo {
    on: On,
    h: SocketHandle,
    ident: u16,
    until: u64,
}

/// How a `ping` went.
#[derive(Clone, Copy, Default)]
pub struct Pinged {
    pub sent: u16,
    pub received: u16,
    /// The card of who took the packets: the host, or the router. `None`: nobody, or this machine itself.
    pub mac: Option<[u8; 6]>,
}

const PING: &[u8] = b"unaos-ping";

impl Stack {
    fn echo(&mut self, to: Ipv4Addr, ms: u64) -> Result<(On, SocketHandle, u16), i64> {
        let (on, _) = self.way(to.into())?;
        let buffer = || icmp::PacketBuffer::new(alloc::vec![icmp::PacketMetadata::EMPTY; 4], alloc::vec![0; 1_024]);
        let mut s = icmp::Socket::new(buffer(), buffer());
        let ident = random(0xFFFF) as u16 + 1;
        s.bind(icmp::Endpoint::Ident(ident)).map_err(|_| EINVAL)?;
        let h = self.link(on).set.add(s);
        self.echoes.push(Echo { on, h, ident, until: now_ms() + ms });
        Ok((on, h, ident))
    }

    /// Those whose time is over go; with `mine`, that one too.
    pub(super) fn echoes_end(&mut self, mine: Option<u16>) {
        let t = now_ms();
        for i in (0..self.echoes.len()).rev() {
            if t >= self.echoes[i].until || Some(self.echoes[i].ident) == mine {
                let e = self.echoes.swap_remove(i);
                self.link(e.on).set.remove(e.h);
            }
        }
    }

    /// The socket of the ping `ident`, while it is there.
    fn echo_of(&mut self, ident: u16) -> Option<&mut icmp::Socket<'static>> {
        let (on, h) = self.echoes.iter().find(|e| e.ident == ident).map(|e| (e.on, e.h))?;
        Some(self.link(on).set.get_mut(h))
    }

    fn echo_send(&mut self, ident: u16, seq_no: u16, to: Ipv4Addr) -> bool {
        let ask = Icmpv4Repr::EchoRequest { ident, seq_no, data: PING };
        let sent = self.echo_of(ident).and_then(|s| s.send(ask.buffer_len(), to.into()).ok()).map(|b| ask.emit(&mut Icmpv4Packet::new_unchecked(b), &ChecksumCapabilities::default()));
        self.rung |= sent.is_some();
        sent.is_some()
    }

    /// The number of the next answer from `from`.
    fn echo_heard(&mut self, ident: u16, from: Ipv4Addr) -> Option<u16> {
        let s = self.echo_of(ident)?;
        while let Ok((b, who)) = s.recv() {
            let Ok(p) = Icmpv4Packet::new_checked(b) else { continue };
            if let Ok(Icmpv4Repr::EchoReply { seq_no, data: PING, .. }) = Icmpv4Repr::parse(&p, &ChecksumCapabilities::default()) {
                if who == from.into() {
                    return Some(seq_no);
                }
            }
        }
        None
    }

    /// The card a packet to `ip` goes to, if it was heard.
    fn hop_mac(&self, ip: Ipv4Addr) -> Option<[u8; 6]> {
        let w = self.wire.as_ref()?;
        w.neighbour(w.config?.next_hop(ip)?).map(|n| n.0)
    }
}

/// `count` questions to `to`, a second at most for each. `Err`: there is no way to it. `each` hears the number of every
/// question and the milliseconds its answer took.
pub fn ping(to: Ipv4Addr, count: u16, mut each: impl FnMut(u16, Option<u64>)) -> Result<Pinged, i64> {
    const ANSWER_MS: u64 = 1_000;
    super::begin();
    let (_, _, ident) = with(|s| s.echo(to, (u64::from(count) + 5) * ANSWER_MS))?;
    let mut r = Pinged::default();
    for seq in 1..=count {
        let t = now_ms();
        if with(|s| s.echo_send(ident, seq, to)) {
            r.sent += 1;
        }
        let heard = until(ANSWER_MS, |s| {
            if s.echo_of(ident).is_none() {
                return Some(0); // its time is over
            }
            // An answer to an earlier question came too late.
            core::iter::from_fn(|| s.echo_heard(ident, to)).find(|n| *n == seq)
        });
        let took = heard.filter(|n| *n == seq).map(|_| now_ms().saturating_sub(t));
        r.received += u16::from(took.is_some());
        each(seq, took);
        if sched::current_kill_armed() {
            break;
        }
    }
    r.mac = with(|s| {
        s.echoes_end(Some(ident));
        s.hop_mac(to)
    });
    Ok(r)
}

/// The card with the address `ip`, if it was heard lately.
pub fn known(ip: Ipv4Addr) -> Option<([u8; 6], u64)> {
    with(|s| s.wire.as_ref()?.neighbour(ip)).filter(|n| n.1 < FRESH_MS)
}

/// How long a neighbour that was heard is believed.
const FRESH_MS: u64 = 60_000;

/// The card with the address `ip` on this network: heard lately, or asked for now. How long ago it was heard.
pub fn neighbour(ip: Ipv4Addr) -> Option<([u8; 6], u64)> {
    const ANSWER_MS: u64 = 2_000;
    super::begin();
    let near = with(|s| s.wire.as_ref().and_then(|w| w.config).filter(|c| c.next_hop(ip) == Some(ip)))?;
    if near.ip == ip {
        return wire::mac().map(|m| (m, 0));
    }
    let fresh = |s: &mut Stack| s.wire.as_ref().and_then(|w| w.neighbour(ip)).filter(|n| n.1 < FRESH_MS);
    if let Some(n) = with(fresh) {
        return Some(n);
    }
    // Any packet makes the stack ask for it.
    let (_, _, ident) = with(|s| s.echo(ip, ANSWER_MS + 1_000)).ok()?;
    with(|s| s.echo_send(ident, 1, ip));
    let n = until(ANSWER_MS, fresh);
    with(|s| s.echoes_end(Some(ident)));
    n
}

/// Is `ip` this machine?
pub fn is_own(ip: IpAddr) -> bool {
    with(|s| s.is_own(ip))
}

// ---- one question, one answer ----

/// How long a connect, a write and a silence may last for the shell.
const PATIENCE_MS: u64 = 10_000;

/// What the shell's `nc` and `curl` heard.
pub struct Talk {
    pub heard: Vec<u8>,
    /// The peer ended it.
    pub ended: bool,
}

/// Connect to `to`, say `words`, and hear what comes, up to `most` bytes. With `whole` to the peer's end, else its first
/// answer, after which this side ends.
pub fn talk(to: SocketAddr, words: &[u8], whole: bool, most: usize) -> Result<Talk, i64> {
    const LAST_MS: u64 = 2_000;
    let s = Socket::connect(to, PATIENCE_MS)?;
    let mut t = Talk { heard: Vec::new(), ended: false };
    s.write(words, PATIENCE_MS)?;
    let mut done = words.is_empty();
    if done {
        s.finish();
    }
    while t.heard.len() < most {
        let b = match s.read(if done { LAST_MS } else { PATIENCE_MS }) {
            Ok(b) => b,
            Err(_) => break, // silence, or a reset: what was heard stands
        };
        if b.is_empty() {
            t.ended = true;
            break;
        }
        t.heard.extend_from_slice(&b[..b.len().min(most - t.heard.len())]);
        if !whole && !done {
            done = true;
            s.finish();
        }
    }
    Ok(t)
}

/// One datagram to `to`; the first that comes back from there within a second or so.
pub fn ask(to: SocketAddr, words: &[u8]) -> Result<Option<Vec<u8>>, i64> {
    const ANSWER_MS: u64 = 1_500;
    let s = Socket::datagram()?;
    s.send_to(to, words)?;
    let end = now_ms() + ANSWER_MS;
    while let Some((from, b)) = s.recv_from(end.saturating_sub(now_ms())) {
        if from == to {
            return Ok(Some(b));
        }
    }
    Ok(None)
}
