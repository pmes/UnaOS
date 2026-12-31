// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the one network stack of both processors; no policy, no store)
//! NATIVENET: the network stack: smoltcp's interfaces, the sockets on them (`sock.rs`), una-abi's calls 121 to 132 (`calls.rs`).
//!
//! **One lock, and nobody waits for it masked.** The task that moves the packets holds [`STACK`] for a turn as an ordinary
//! task, which may be switched out. A call holds it only to look or to copy one piece, masked, so that it cannot be ended
//! inside; when it is taken the call sleeps ([`enter`]). So a call has no memory of its own on its stack when it asks for
//! the stack: it may be ended there. What may not sleep asks a socket's [`Mark`](sock::Mark) instead: its readiness, who waits for it, and
//! that its last handle is gone. No driver runs under the lock: packets wait in queues (`dev.rs`).
//!
//! **One task moves everything.** `net-stack` ([`task`]) sleeps on [`BELL`] until a call queued something, or until the time smoltcp
//! named. A call only changes its socket and rings.
//!
//! **Waking.** Who waits for a socket is on it, as a row of `childio`. After every change [`Stack::publish`] looks which of
//! `POLL_READ`, `POLL_WRITE`, `POLL_END` the socket gained, and wakes them for it.

pub mod calls;
mod dev;
mod names;
mod sock;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering::*};

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::socket::tcp::{self, State};
use smoltcp::socket::Socket;
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{HardwareAddress, IpAddress, IpCidr};
use una_abi::*;

use crate::childio::{self, Rows};
use crate::arch::IrqMask;
use crate::arch::sched::FutexWait;
use crate::sync::{Mutex, MutexGuard};
use crate::usermem::{self, Ask, Pool, What};
use sock::{Id, Sock};

/// Packets of one link handled in one hold of the lock.
const AT_ONCE: usize = 16;
/// How often a wait that smoltcp has no timer for is looked at (a connect's limit, a goodbye).
const LOOK_MS: u64 = 250;
/// smoltcp reads and writes packets on it. Deeper than a plain task's.
const TASK_STACK: usize = 64 * 1024;

static STACK: Mutex<Option<Box<Stack>>> = Mutex::new(None);
/// Somebody sleeps for the lock; counted up when it is free again.
static WANTED: AtomicBool = AtomicBool::new(false);
static FREE: AtomicU32 = AtomicU32::new(0);
/// A socket's last handle is gone ([`Stack::reap`]).
static GONE: AtomicBool = AtomicBool::new(false);
/// The longest hold in nanoseconds: by a call, which is masked, and by the task, which is not.
pub static MASKED_MOST: AtomicU64 = AtomicU64::new(0);
/// The line of `calls.rs` that was the longest masked one.
pub static MASKED_AT: AtomicU32 = AtomicU32::new(0);
pub static TURN_MOST: AtomicU64 = AtomicU64::new(0);
/// Counted up when there is something to do.
static BELL: AtomicU32 = AtomicU32::new(0);
static TASK: AtomicBool = AtomicBool::new(false);

/// The links. A connection lives on one of them for its whole life.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    /// The machine itself.
    Own,
}
const LINKS: [On; 1] = [On::Own];

struct Link {
    iface: Interface,
    set: SocketSet<'static>,
    dev: dev::Queue,
}

/// A closed connection that still says goodbye.
struct Orphan {
    on: On,
    h: SocketHandle,
    /// Bytes nobody read when it was closed. More after that go to nobody: the peer is told with a reset.
    unread: usize,
    /// `arch::ms()`.
    until: u64,
    _charge: Charge,
}

pub struct Stack {
    own: Link,
    socks: Vec<Option<Box<Sock>>>,
    serial: u64,
    orphans: Vec<Orphan>,
    /// Who is woken once the lock is free.
    woken: Rows,
    rung: bool,
}

/// Memory on a program's budget; it goes back with this.
pub struct Charge {
    slot: usize,
    sgen: u64,
    bytes: u64,
}

impl Charge {
    pub fn new(slot: usize, bytes: usize) -> Result<Charge, i64> {
        let ask = Ask { slot, pool: Pool::Heap, bytes: bytes as u64, kernel_extra: 0, limit: u64::MAX, what: What::Table };
        let grant = usermem::ask(ask).map_err(|_| ENOMEM)?;
        let sgen = grant.sgen();
        usermem::commit(grant);
        Ok(Charge { slot, sgen, bytes: bytes as u64 })
    }

    /// More for the program of `self`. When it has ended, its successor in the slot pays nothing: the kernel does.
    pub fn more(&self, bytes: usize) -> Result<Charge, i64> {
        let c = Charge::new(self.slot, bytes)?;
        if c.sgen == self.sgen { Ok(c) } else { Charge::new(usize::MAX, bytes) }
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        usermem::release_from(self.slot, self.sgen, Pool::Heap, What::Table, self.bytes);
    }
}

/// Sockets there are that somebody has a handle of.
pub fn sockets() -> usize {
    with(|s| s.socks.iter().flatten().filter(|s| !s.gone()).count())
}

pub fn now_ms() -> u64 {
    crate::arch::ms()
}

fn now() -> Instant {
    Instant::from_millis(crate::clock::stack_ms())
}

type Held = MutexGuard<'static, Option<Box<Stack>>>;

/// The lock for a call. It may sleep for it, and be ended there: the caller has nothing on its stack that must be dropped.
fn enter() -> (Held, IrqMask) {
    /// The other calls hold it for less than this many looks.
    const LOOKS: usize = 200;
    let look = || {
        let mask = IrqMask::new();
        STACK.try_lock().map(|g| (g, mask))
    };
    loop {
        for _ in 0..LOOKS {
            if let Some(g) = look() {
                return g;
            }
            core::hint::spin_loop();
        }
        let seen = FREE.load(Acquire);
        WANTED.store(true, SeqCst);
        fence(SeqCst); // the wish before the look: see `leave`
        if let Some(g) = look() {
            return g;
        }
        if let FutexWait::Killed = crate::arch::sched::futex_wait_until(word_key(&FREE), FREE.as_ptr() as u64, seen, crate::futex::NEVER) {
            crate::arch::sched::yield_now();
        }
    }
}

fn leave(g: Held) {
    drop(g);
    fence(SeqCst); // free before the question
    if WANTED.swap(false, SeqCst) {
        FREE.fetch_add(1, AcqRel);
        crate::arch::sched::futex_wake(word_key(&FREE), usize::MAX);
    }
}

/// `f` on the stack. Whoever is to be woken is, after it.
fn run_on<R>(mut g: Held, most: &AtomicU64, f: impl FnOnce(&mut Stack) -> R) -> R {
    let t = crate::arch::boot_ns();
    let s = g.get_or_insert_with(|| Box::new(Stack::new()));
    let r = f(s);
    let (woken, rung) = (s.woken.take(), core::mem::take(&mut s.rung));
    leave(g);
    most.fetch_max(crate::arch::boot_ns().saturating_sub(t), Relaxed);
    childio::wake(&woken);
    if rung {
        ring();
    }
    r
}

/// `f` on the stack, for a call: no more than a look, or the copy of one piece.
#[track_caller]
fn with<R>(f: impl FnOnce(&mut Stack) -> R) -> R {
    let (g, _mask) = enter();
    let before = MASKED_MOST.load(Relaxed);
    let r = run_on(g, &MASKED_MOST, f);
    if MASKED_MOST.load(Relaxed) > before {
        MASKED_AT.store(core::panic::Location::caller().line(), Relaxed);
    }
    r
}

fn word_key(word: &'static AtomicU32) -> u64 {
    crate::futex::kernel_key(word.as_ptr().cast())
}

/// There is something to do for the task.
pub fn ring() {
    BELL.fetch_add(1, AcqRel);
    crate::arch::sched::futex_wake(word_key(&BELL), usize::MAX);
}

/// Start the task that moves the packets, once.
fn begin() {
    if TASK.swap(true, AcqRel) {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // Off the core that draws, as `net-tick`.
        let cpu = crate::arch::smp::xhci_worker_cpu(0).or(crate::arch::smp::service_cpu()).unwrap_or(0);
        crate::arch::sched::spawn_stack("net-stack", task, 0, cpu, crate::arch::sched::PRIO_NORMAL, TASK_STACK);
    }
    #[cfg(target_arch = "aarch64")]
    {
        // Where there is no live tick (Orin, QEMU `virt`) the boot core is the one that never idles.
        let cpu = if crate::arch::timer::is_live() { crate::arch::sched::CPU_AUTO } else { 0 };
        crate::arch::sched::spawn_stack("net-stack", task, 0, cpu, TASK_STACK);
    }
}

fn task(_: usize) {
    loop {
        let seen = BELL.load(Acquire);
        // Whoever else has the lock is a call: masked on another core, and done in a moment.
        let until = match run_on(STACK.lock(), &TURN_MOST, Stack::run) {
            Some(0) => {
                crate::arch::sched::yield_now();
                continue;
            }
            Some(ms) => now_ms() + ms,
            None => crate::futex::NEVER,
        };
        crate::arch::sched::futex_wait_until(word_key(&BELL), BELL.as_ptr() as u64, seen, until);
    }
}

/// Is it this machine under one of its names? [`Stack::is_own`] knows its address on the network too.
pub fn is_self(ip: IpAddr) -> bool {
    ip.is_loopback() || ip.is_unspecified()
}

/// `0.0.0.0` and `::` as a destination are the machine itself.
fn meant(to: SocketAddr) -> SocketAddr {
    match to.ip() {
        ip if !ip.is_unspecified() => to,
        IpAddr::V4(_) => SocketAddr::new(Ipv4Addr::LOCALHOST.into(), to.port()),
        IpAddr::V6(_) => SocketAddr::new(Ipv6Addr::LOCALHOST.into(), to.port()),
    }
}

/// A random number below `n`.
fn random(n: u32) -> u32 {
    let mut b = [0; 4];
    crate::rand::drbg_fill(&mut b);
    u32::from_le_bytes(b) % n
}

impl Link {
    fn tcp(&mut self, h: SocketHandle) -> &mut tcp::Socket<'static> {
        self.set.get_mut(h)
    }

    /// The connection between these two ends.
    fn find(&self, here: SocketAddr, there: SocketAddr) -> Option<(SocketHandle, State)> {
        self.set.iter().find_map(|(h, s)| match s {
            Socket::Tcp(t) if t.local_endpoint() == Some(here.into()) && t.remote_endpoint() == Some(there.into()) => Some((h, t.state())),
            #[allow(unreachable_patterns)]
            _ => None,
        })
    }
}

impl Stack {
    fn new() -> Stack {
        let mut dev = dev::Queue::own();
        let mut config = Config::new(HardwareAddress::Ip);
        let mut seed = [0; 8];
        crate::rand::drbg_fill(&mut seed);
        config.random_seed = u64::from_le_bytes(seed); // the first sequence numbers come of it
        let mut iface = Interface::new(config, &mut dev, now());
        iface.update_ip_addrs(|a| {
            let _ = a.push(IpCidr::new(IpAddress::v4(127, 0, 0, 1), 8));
            let _ = a.push(IpCidr::new(IpAddress::from(IpAddr::V6(Ipv6Addr::LOCALHOST)), 128));
        });
        let own = Link { iface, set: SocketSet::new(Vec::new()), dev };
        Stack { own, socks: Vec::new(), serial: 0, orphans: Vec::new(), woken: Rows::new(), rung: false }
    }

    /// Close the sockets whose last handle is gone.
    fn reap(&mut self) {
        for i in 0..self.socks.len() {
            if let Some(id) = self.socks[i].as_ref().filter(|s| s.mark.gone.load(Acquire)).map(|s| Id(i, s.serial)) {
                self.close(id);
            }
        }
    }

    fn link(&mut self, on: On) -> &mut Link {
        match on {
            On::Own => &mut self.own,
        }
    }

    /// An address of this machine, which a packet reaches without a network.
    pub fn is_own(&self, ip: IpAddr) -> bool {
        is_self(ip)
    }

    /// The interface a group is heard on when the program does not say.
    fn first_iface(&self) -> u32 {
        NET_IFACE_SELF
    }

    /// The number of the interface that has the address `ip`.
    fn iface_of(&self, ip: IpAddr) -> Option<u32> {
        ip.is_loopback().then_some(NET_IFACE_SELF)
    }

    /// The link that leads to `ip`, and the address a packet to it comes from.
    fn way(&self, ip: IpAddr) -> Result<(On, IpAddr), i64> {
        match ip {
            _ if !self.is_own(ip) => Err(ENETUNREACH),
            IpAddr::V4(_) => Ok((On::Own, Ipv4Addr::LOCALHOST.into())),
            IpAddr::V6(_) => Ok((On::Own, ip)),
        }
    }

    /// smoltcp takes packets only for addresses it was told: 127.0.0.2 and its like are told when somebody uses them.
    fn hold(&mut self, ip: IpAddr) -> Result<(), i64> {
        let cidr = IpCidr::new(ip.into(), if ip.is_ipv4() { 32 } else { 128 });
        if ip.is_unspecified() || self.own.iface.has_ip_addr(ip) {
            return Ok(());
        }
        let used: Vec<IpAddress> = self.own.set.iter().filter_map(|(_, s)| match s {
            Socket::Tcp(t) => t.local_endpoint().map(|e| e.addr),
            #[allow(unreachable_patterns)]
            _ => None,
        }).chain(self.socks.iter().flatten().filter_map(|s| s.local.map(|l| l.ip().into()))).collect();
        let mut told = false;
        self.own.iface.update_ip_addrs(|a| {
            if a.is_full() {
                // The first two are its own for good.
                if let Some(i) = (2..a.len()).find(|&i| !used.contains(&a[i].address())) {
                    a.swap_remove(i);
                }
            }
            told = a.push(cidr).is_ok();
        });
        if told { Ok(()) } else { Err(EADDRNOTAVAIL) }
    }

    /// One turn: what came in, what it means for the sockets, what goes out. Milliseconds until the next; `None`: until the bell.
    fn run(&mut self) -> Option<u64> {
        let t = now();
        if GONE.swap(false, AcqRel) {
            self.reap();
        }
        self.dial();
        for on in LINKS {
            for _ in 0..AT_ONCE {
                if !self.take_in(on, t) {
                    break;
                }
            }
            self.settle(on, ECONNRESET);
            let l = self.link(on);
            while l.iface.poll_egress(t, &mut l.dev, &mut l.set) != smoltcp::iface::PollResult::None && l.dev.tx.len() < AT_ONCE {}
            self.settle(on, ETIMEDOUT);
        }
        self.own.dev.turn();
        self.part();
        for i in 0..self.socks.len() {
            self.publish(i);
        }
        if !self.own.dev.rx.is_empty() {
            return Some(0);
        }
        let mut next = None;
        for on in LINKS {
            let l = self.link(on);
            l.iface.poll_maintenance(t);
            if let Some(d) = l.iface.poll_delay(t, &l.set) {
                next = Some(next.unwrap_or(u64::MAX).min(d.total_millis().max(1)));
            }
        }
        if !self.orphans.is_empty() || self.socks.iter().flatten().any(|s| s.connecting()) {
            next = Some(next.unwrap_or(u64::MAX).min(LOOK_MS));
        }
        next
    }

    /// One packet from the link's queue. False: there was none.
    fn take_in(&mut self, on: On, t: Instant) -> bool {
        let Some(p) = self.link(on).dev.rx.front() else { return false };
        let new = match syn_of(p) {
            Some((from, to)) => match self.knock(on, from, to) {
                Ok(h) => h,
                Err(()) => {
                    self.link(on).dev.rx.pop_front(); // no room: it asks again
                    return true;
                }
            },
            None => None,
        };
        let l = self.link(on);
        l.iface.poll_ingress_single(t, &mut l.dev, &mut l.set);
        if let Some((i, h)) = new {
            if l.tcp(h).state() == State::Listen {
                self.unknock(i, h);
            }
        }
        true
    }

    /// Say goodbye for the program that closed it: what was written is sent, then the end.
    fn orphan(&mut self, on: On, h: SocketHandle, charge: Charge) {
        /// What a peer that has the end, or never answers, is given.
        const GOODBYE_MS: u64 = 60_000;
        let s = self.link(on).tcp(h);
        s.set_timeout(None);
        let unread = s.recv_queue();
        s.close();
        self.rung = true;
        self.orphans.push(Orphan { on, h, unread, until: now_ms() + GOODBYE_MS, _charge: charge });
    }

    /// The closed connections: those that are over go.
    fn part(&mut self) {
        /// A peer that takes what was written, however slowly, is not cut off before this.
        const WAITING_MAX: usize = 32;
        let t = now_ms();
        let mut i = 0;
        while i < self.orphans.len() {
            let Orphan { on, h, unread, until, .. } = self.orphans[i];
            let s = self.link(on).tcp(h);
            let over = match s.state() {
                State::Closed => s.remote_endpoint().is_none() || t >= until, // else a reset still goes out
                State::TimeWait => on == On::Own, // no packet of it is late here
                _ => {
                    if s.recv_queue() > unread || t >= until && s.send_queue() == 0 || t >= until + 15 * 60_000 {
                        s.abort();
                        self.rung = true;
                    }
                    false
                }
            };
            if over {
                self.link(on).set.remove(h);
                self.orphans.remove(i);
            } else {
                i += 1;
            }
        }
        self.thin(WAITING_MAX);
    }

    /// Keep at most `n` connections that are only remembered (TIME-WAIT), the youngest.
    fn thin(&mut self, n: usize) {
        let waiting = |s: &mut Stack, i: usize| {
            let (on, h) = (s.orphans[i].on, s.orphans[i].h);
            s.link(on).tcp(h).state() == State::TimeWait
        };
        let mut many = (0..self.orphans.len()).filter(|&i| waiting(self, i)).count();
        let mut i = 0;
        while many > n {
            if waiting(self, i) {
                let o = self.orphans.remove(i);
                self.link(o.on).set.remove(o.h);
                many -= 1;
            } else {
                i += 1;
            }
        }
    }

    /// Buffers for a connection, on the budget of `of`.
    fn buffers(&mut self, of: &Charge, rcv: usize, snd: usize) -> Result<(tcp::Socket<'static>, Charge), i64> {
        let charge = of.more(rcv + snd).or_else(|_| {
            self.thin(0);
            of.more(rcv + snd)
        })?;
        let ring = |n| usermem::try_zeroed_for(n, "socket").map(tcp::SocketBuffer::new).ok_or(ENOMEM);
        let mut s = tcp::Socket::new(ring(rcv)?, ring(snd)?);
        s.set_ack_delay(Some(Duration::from_millis(10)));
        Ok((s, charge))
    }
}

/// Is this IP packet the first of a connection? Who asks, and whom.
fn syn_of(p: &[u8]) -> Option<(SocketAddr, SocketAddr)> {
    const TCP: u8 = 6;
    let (from, to, tcp): (IpAddr, IpAddr, &[u8]) = match p.first()? >> 4 {
        4 => {
            let at = usize::from(p[0] & 15) * 4;
            if *p.get(9)? != TCP || u16::from_be_bytes([p[6], p[7]]) & 0x1FFF != 0 {
                return None;
            }
            let ip = |at: usize| p.get(at..at + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).map(IpAddr::from);
            (ip(12)?, ip(16)?, p.get(at..)?)
        }
        6 => {
            if *p.get(6)? != TCP {
                return None;
            }
            let ip = |at: usize| p.get(at..at + 16).and_then(|b| <[u8; 16]>::try_from(b).ok()).map(IpAddr::from);
            (ip(8)?, ip(24)?, p.get(40..)?)
        }
        _ => return None,
    };
    const FIN_SYN_RST_ACK: u8 = 0x17;
    const SYN: u8 = 2;
    if *tcp.get(13)? & FIN_SYN_RST_ACK != SYN {
        return None;
    }
    let port = |at: usize| u16::from_be_bytes([tcp[at], tcp[at + 1]]);
    Some((SocketAddr::new(from, port(0)), SocketAddr::new(to, port(2))))
}
