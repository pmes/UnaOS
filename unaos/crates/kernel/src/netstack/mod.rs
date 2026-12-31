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
//! named. A call only changes its socket and rings. It alone reads and writes the card (`wire.rs`).
//!
//! **Waking.** Who waits for a socket is on it, as a row of `childio`. After every change [`Stack::publish`] looks which of
//! `POLL_READ`, `POLL_WRITE`, `POLL_END` the socket gained, and wakes them for it.

pub mod calls;
mod dev;
pub mod kernel;
pub mod lease;
pub mod leave;
pub mod names;
mod sock;
pub mod old;
pub mod wire;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering::*};

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::socket::tcp::{self, State};
use smoltcp::socket::{udp, Socket};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{HardwareAddress, IpAddress, IpCidr};
use una_abi::*;

use crate::childio::{self, Rows};
use crate::arch::IrqMask;
use crate::arch::sched::FutexWait;
use crate::frames::Run;
use crate::sync::{Mutex, MutexGuard};
use crate::usermem::{self, Ask, Pool, What};
use sock::{Id, Sock};

/// Packets of one link handled in one hold of the lock.
const AT_ONCE: usize = 16;
/// How often a wait that smoltcp has no timer for is looked at (a connect's limit, a goodbye).
const LOOK_MS: u64 = 250;
/// How often the card is looked at while it is used: just now, or not for a while; and while it is not.
const CARD_MS: u64 = 1;
const CARD_QUIET_MS: u64 = 25;
const CARD_IDLE_MS: u64 = 250;
/// Is there a card, or another one?
const CARD_NEW_MS: u64 = 1_000;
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
    /// The network card. There is none until a driver has one, and then for good.
    Wire,
}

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

/// Datagrams a closed socket had sent, on their way to the card.
struct Leaving {
    h: SocketHandle,
    until: u64,
    _charge: Charge,
}

pub struct Stack {
    own: Link,
    wire: Option<wire::Wire>,
    socks: Vec<Option<Box<Sock>>>,
    serial: u64,
    orphans: Vec<Orphan>,
    leaving: Vec<Leaving>,
    echoes: Vec<kernel::Echo>,
    /// Who is woken once the lock is free.
    woken: Rows,
    rung: bool,
}

/// Memory on a program's budget; it goes back with this.
pub struct Charge {
    slot: usize,
    sgen: u64,
    bytes: u64,
    pool: Pool,
    /// The pages themselves, for a connection's buffers.
    pages: Option<Run>,
}

impl Charge {
    pub fn new(slot: usize, bytes: usize) -> Result<Charge, i64> {
        Self::of(slot, bytes, Pool::Heap)
    }

    fn of(slot: usize, bytes: usize, pool: Pool) -> Result<Charge, i64> {
        let ask = Ask { slot, pool, bytes: bytes as u64, kernel_extra: 0, limit: u64::MAX, what: What::Table };
        let grant = usermem::ask(ask).map_err(|_| ENOMEM)?;
        let sgen = grant.sgen();
        usermem::commit(grant);
        Ok(Charge { slot, sgen, bytes: bytes as u64, pool, pages: None })
    }

    /// More for the program of `self`. When it has ended, its successor in the slot pays nothing: the kernel does.
    pub fn more(&self, bytes: usize) -> Result<Charge, i64> {
        self.more_of(bytes, Pool::Heap)
    }

    fn more_of(&self, bytes: usize, pool: Pool) -> Result<Charge, i64> {
        let c = Charge::of(self.slot, bytes, pool)?;
        if c.sgen == self.sgen { Ok(c) } else { Charge::of(usize::MAX, bytes, pool) }
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        if let Some(r) = self.pages.take() {
            crate::frames::free_run(r);
        }
        usermem::release_from(self.slot, self.sgen, self.pool, What::Table, self.bytes);
    }
}

/// What the last connection's end put on its program's books, in bytes (the witness's).
pub static END_COST: AtomicU64 = AtomicU64::new(0);

/// Connections whose program closed them and that still hold their buffers.
pub fn parting() -> usize {
    with(|s| s.parting())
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
pub(crate) fn with<R>(f: impl FnOnce(&mut Stack) -> R) -> R {
    let r = look(f);
    kernel::changed();
    r
}

/// [`with`], for who only waits: the others that wait are not told, or none of them would ever sleep.
#[track_caller]
fn look<R>(f: impl FnOnce(&mut Stack) -> R) -> R {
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
pub fn begin() {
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

/// Between the card and the stack.
struct Mover {
    buf: Vec<u8>,
    out: VecDeque<Vec<u8>>,
    mac: Option<[u8; 6]>,
    /// When the card was last looked for, and when it last had something to do.
    looked: Option<u64>,
    used: u64,
}

static MOVER: Mutex<Mover> = Mutex::new(Mover { buf: Vec::new(), out: VecDeque::new(), mac: None, looked: None, used: 0 });

fn task(_: usize) {
    loop {
        let seen = BELL.load(Acquire);
        let (wait, uses) = MOVER.lock().turn();
        // Without a tick (Orin, QEMU `virt`) no sleep ends by itself, and this core has nothing better to do.
        if wait == 0 || wait != crate::futex::NEVER && uses != Some(false) && !ticks() {
            crate::arch::sched::yield_now();
            continue;
        }
        let until = now_ms().saturating_add(wait);
        crate::arch::sched::futex_wait_until(word_key(&BELL), BELL.as_ptr() as u64, seen, until);
    }
}

/// One turn from the boot path, where nobody sleeps. The task has it already: then nothing.
fn turn_here() {
    if let Some(mut m) = MOVER.try_lock() {
        m.turn();
    }
    core::hint::spin_loop();
}

impl Mover {
    /// Take in, turn, send out. How long until the next (0: at once), and whether anybody waits for the card.
    fn turn(&mut self) -> (u64, Option<bool>) {
        let t = now_ms();
        if self.looked.is_none_or(|at| t >= at + CARD_NEW_MS) {
            (self.mac, self.looked) = (wire::mac().filter(|_| crate::boot::services_gate("net")), Some(t));
        }
        let came = wire::receive(AT_ONCE, &mut self.buf);
        let more = came.len() == AT_ONCE;
        if !came.is_empty() {
            self.used = t;
        }
        crate::net_tick::note_poll();
        // Whoever else has the lock is a call: masked on another core, and done in a moment.
        let (next, uses, asks) = run_on(STACK.lock(), &TURN_MOST, |s| {
            s.card(self.mac, came);
            let next = s.run();
            if let Some(w) = s.wire.as_mut().filter(|_| self.out.is_empty()) {
                core::mem::swap(&mut self.out, &mut w.link.dev.tx);
            }
            (next, s.uses_card(), s.questions())
        });
        kernel::changed();
        if !self.out.is_empty() {
            self.used = t;
        }
        let stuck = !wire::send(&mut self.out);
        let card = match uses {
            None => crate::futex::NEVER,
            Some(_) if stuck => CARD_MS,
            Some(false) => CARD_IDLE_MS,
            Some(true) if t < self.used + 1_000 => CARD_MS,
            Some(true) => CARD_QUIET_MS,
        };
        let mut wait = if more { 0 } else { next.unwrap_or(crate::futex::NEVER).min(card) };
        if !asks.is_empty() {
            wait = wait.min(LOOK_MS); // another question may be on the screen first
            for (id, ask) in asks {
                match ask.again() {
                    Ok(false) => {}
                    r => {
                        run_on(STACK.lock(), &TURN_MOST, |s| s.told(id, r.map(|_| ())));
                        kernel::changed();
                        wait = 0;
                    }
                }
            }
        }
        (wait, uses)
    }
}

/// `tests netlock`: the stack is held as the task holds it, while `f` runs.
#[cfg(feature = "witness")]
pub fn hold(f: impl FnOnce()) {
    run_on(STACK.lock(), &AtomicU64::new(0), |_| f());
}

fn ticks() -> bool {
    #[cfg(target_arch = "aarch64")]
    return crate::arch::timer::is_live();
    #[cfg(target_arch = "x86_64")]
    true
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

/// For an interface whose first sequence numbers nobody can guess.
fn seeded(addr: HardwareAddress) -> Config {
    let mut config = Config::new(addr);
    let mut seed = [0; 8];
    crate::rand::drbg_fill(&mut seed);
    config.random_seed = u64::from_le_bytes(seed);
    config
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
        let mut iface = Interface::new(seeded(HardwareAddress::Ip), &mut dev, now());
        iface.update_ip_addrs(|a| {
            let _ = a.push(IpCidr::new(IpAddress::v4(127, 0, 0, 1), 8));
            let _ = a.push(IpCidr::new(IpAddress::from(IpAddr::V6(Ipv6Addr::LOCALHOST)), 128));
        });
        let own = Link { iface, set: SocketSet::new(Vec::new()), dev };
        Stack { own, wire: None, socks: Vec::new(), serial: 0, orphans: Vec::new(), leaving: Vec::new(), echoes: Vec::new(), woken: Rows::new(), rung: false }
    }

    /// The card, and what came in there.
    fn card(&mut self, mac: Option<[u8; 6]>, came: Vec<Vec<u8>>) {
        let Some(mac) = mac else { return };
        match &mut self.wire {
            Some(w) => w.card(mac),
            None => {
                self.wire = Some(wire::Wire::new(mac, now()));
                self.first_lease();
            }
        }
        if let Some(w) = &mut self.wire {
            w.link.dev.rx.extend(came);
        }
    }

    /// Connections that say goodbye without a socket.
    pub fn parting(&self) -> usize {
        self.orphans.len()
    }

    /// Does anybody wait for the card? `None`: there is none.
    fn uses_card(&self) -> Option<bool> {
        let w = self.wire.as_ref()?;
        let asks = w.config.is_none() && w.dhcp.is_some();
        Some(asks || !self.echoes.is_empty() || !self.leaving.is_empty() || self.orphans.iter().any(|o| o.on == On::Wire) || self.socks.iter().flatten().any(|s| s.on_wire()))
    }

    fn links(&self) -> impl Iterator<Item = On> + use<> {
        [Some(On::Own), self.wire.is_some().then_some(On::Wire)].into_iter().flatten()
    }

    fn config(&self) -> Option<wire::Config> {
        self.wire.as_ref()?.config
    }

    /// Close the sockets whose last handle is gone, and the kernel's own whose task was ended with them.
    fn reap(&mut self) {
        let t = now_ms();
        let over = |s: &sock::Sock| s.mark.gone.load(Acquire) || matches!(s.mark.until.load(Relaxed), u if u != 0 && t >= u);
        for i in 0..self.socks.len() {
            if let Some(id) = self.socks[i].as_ref().filter(|s| over(s)).map(|s| Id(i, s.serial)) {
                self.close(id);
            }
        }
    }

    fn link(&mut self, on: On) -> &mut Link {
        match on {
            On::Own => &mut self.own,
            On::Wire => match &mut self.wire {
                Some(w) => &mut w.link,
                None => unreachable!(), // nothing is on it before it is there, and it stays
            },
        }
    }

    /// An address of this machine, which a packet reaches without a network.
    pub fn is_own(&self, ip: IpAddr) -> bool {
        is_self(ip) || self.config().is_some_and(|c| ip == c.ip)
    }

    /// The interface a group is heard on when the program does not say.
    fn first_iface(&self, v6: bool) -> u32 {
        if v6 || self.config().is_none() { NET_IFACE_SELF } else { NET_IFACE_WIRE }
    }

    /// The number of the interface that has the address `ip`.
    fn iface_of(&self, ip: IpAddr) -> Option<u32> {
        if ip.is_loopback() {
            return Some(NET_IFACE_SELF);
        }
        self.config().filter(|c| ip == c.ip).map(|_| NET_IFACE_WIRE)
    }

    /// The link that leads to `ip`, and the address a packet to it comes from.
    fn way(&self, ip: IpAddr) -> Result<(On, IpAddr), i64> {
        match ip {
            IpAddr::V4(v4) if v4.is_loopback() || v4.is_unspecified() => Ok((On::Own, Ipv4Addr::LOCALHOST.into())),
            _ if self.is_own(ip) => Ok((On::Own, ip)),
            IpAddr::V4(v4) => match self.config() {
                Some(c) if v4.is_broadcast() || c.next_hop(v4).is_some() => Ok((On::Wire, c.ip.into())),
                _ => Err(ENETUNREACH),
            },
            IpAddr::V6(_) => Err(ENETUNREACH), // the network has none for this machine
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
        if GONE.swap(false, AcqRel) || self.socks.iter().flatten().any(|s| s.mark.until.load(Relaxed) != 0) {
            self.reap();
        }
        self.lease_turn();
        self.dial();
        for on in self.links() {
            for _ in 0..AT_ONCE {
                if !self.take_in(on, t) {
                    break;
                }
            }
            self.settle(on, ECONNRESET);
            if on == On::Wire {
                self.post();
            }
            let l = self.link(on);
            while l.iface.poll_egress(t, &mut l.dev, &mut l.set) != smoltcp::iface::PollResult::None && l.dev.tx.len() < AT_ONCE {}
            self.settle(on, ETIMEDOUT);
        }
        self.own.dev.turn();
        self.part();
        self.echoes_end(None);
        for i in 0..self.socks.len() {
            self.publish(i);
        }
        let mut links = self.links();
        if links.any(|on| !self.link(on).dev.rx.is_empty()) {
            return Some(0);
        }
        let mut next = None;
        for on in self.links() {
            let l = self.link(on);
            l.iface.poll_maintenance(t);
            if let Some(d) = l.iface.poll_delay(t, &l.set) {
                next = Some(next.unwrap_or(u64::MAX).min(d.total_millis().max(1)));
            }
        }
        if !self.orphans.is_empty() || !self.leaving.is_empty() || !self.echoes.is_empty() || self.socks.iter().flatten().any(|s| s.waits()) {
            next = Some(next.unwrap_or(u64::MAX).min(LOOK_MS));
        }
        next
    }

    /// One packet from the link's queue. False: there was none.
    fn take_in(&mut self, on: On, t: Instant) -> bool {
        let me = self.config().map(|c| IpAddr::from(c.ip));
        let p = match on {
            On::Own => self.own.dev.rx.front().map(|p| Ok(Some(&p[..]))),
            On::Wire => self.wire.as_mut().and_then(|w| w.look()),
        };
        let syn = match p {
            None => return false,
            Some(Err(())) => {
                self.link(on).dev.rx.pop_front();
                return true;
            }
            Some(Ok(p)) => p.and_then(syn_of).filter(|(_, to)| on == On::Own || Some(to.ip()) == me),
        };
        let new = match syn {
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
        if on == On::Wire {
            self.hand_out();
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
        for i in (0..self.leaving.len()).rev() {
            let h = self.leaving[i].h;
            let Some(w) = &mut self.wire else { break };
            if t >= self.leaving[i].until || w.link.set.get::<udp::Socket>(h).send_queue() == 0 {
                w.link.set.remove(h);
                self.leaving.swap_remove(i);
            }
        }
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

    /// Buffers for a connection, on the budget of `of`: from the pool programs' own memory is from, since the kernel's heap is
    /// small on some boards (35 MiB free on the Pi, where 40 connections within the machine want 20). The charge that comes
    /// back holds them: it goes after the socket left its set.
    fn buffers(&mut self, of: &Charge, rcv: usize, snd: usize) -> Result<(tcp::Socket<'static>, Charge), i64> {
        let pool = usermem::program_pool();
        let before = usermem::held(of.slot, pool);
        let mut charge = of.more_of(rcv + snd, pool).or_else(|_| {
            self.thin(0);
            of.more_of(rcv + snd, pool)
        })?;
        let (r, w) = if pool == Pool::Frames {
            let run = crate::frames::alloc_run((rcv + snd) as u64).ok_or(ENOMEM)?;
            crate::frames::zero_run(&run, || ());
            // SAFETY: the run is identity-mapped, zeroed, `rcv + snd` long and nobody else's. `charge` owns it and is kept with
            // the socket's handle under the stack's lock; whoever drops it has taken the socket out of its set.
            let all = unsafe { core::slice::from_raw_parts_mut(crate::frames::run_pa(&run) as *mut u8, rcv + snd) };
            charge.pages = Some(run);
            let (r, w) = all.split_at_mut(rcv);
            (tcp::SocketBuffer::new(r), tcp::SocketBuffer::new(w))
        } else {
            let ring = |n| usermem::try_zeroed_for(n, "socket").map(tcp::SocketBuffer::new).ok_or(ENOMEM);
            (ring(rcv)?, ring(snd)?)
        };
        END_COST.store(usermem::held(of.slot, pool).saturating_sub(before), Relaxed);
        let mut s = tcp::Socket::new(r, w);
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
