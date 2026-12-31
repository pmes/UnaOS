// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: calls 40 to 48 on the one stack, until their programs are moved; no policy, no store)
//! What calls 40 to 48 say about a socket: a slot, its generation and its owner's row. Each entry is a socket of the one
//! stack; the limits, the waits and the answers are the old ones. It goes with those calls.
//!
//! The table's lock is held for a few instructions with interrupts masked, and never while the stack is asked: [`free_row`]
//! runs where a program ends, which may not wait.

use core::net::{Ipv4Addr, SocketAddr};
use core::sync::atomic::{AtomicU32, Ordering::*};

use una_abi::*;

use super::calls::NetSocket;
use super::kernel::until;
use super::sock::{Id, PIECE};
use super::with;
use crate::arch::IrqMask;
use crate::net_tick::{note_send, Who};
use crate::sync::Mutex;

pub const NSOCK: usize = 32;
/// Sockets a program may have.
pub const ROW_MAX: usize = 6;
/// All programs together.
pub const PROGRAMS_MAX: usize = 24;
/// The longest datagram, and the longest piece of a stream.
pub const UDP_MAX_PAYLOAD: usize = 1_024;
pub const TCP_MAX_CHUNK: usize = 2_048;
/// How long a receive and a connect look for an answer before they say "not yet".
const WAIT_MS: u64 = 2_000;
/// Connections that wait for an accept.
const BACKLOG: u64 = 8;

struct Entry {
    socket: NetSocket,
    /// [`KERNEL`]: a test's or a witness's of the kernel.
    owner: usize,
    /// The kernel task that opened it; 0 for a program's.
    task: u64,
    stream: bool,
}

/// The owner of the kernel's own: no limit but the table.
pub const KERNEL: usize = usize::MAX;

static TABLE: Mutex<[Option<Entry>; NSOCK]> = Mutex::new([const { None }; NSOCK]);
/// Counted up when a slot is freed: a handle of an earlier socket in it is no longer good.
static GEN: [AtomicU32; NSOCK] = [const { AtomicU32::new(0) }; NSOCK];

fn table<R>(f: impl FnOnce(&mut [Option<Entry>; NSOCK]) -> R) -> R {
    let _mask = IrqMask::new();
    f(&mut TABLE.lock())
}

/// Why no socket was given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    NoNetwork,
    Program,
    Machine,
}

impl Refused {
    pub fn errno(self) -> i64 {
        match self {
            Refused::NoNetwork => ENODEV,
            Refused::Program => EMFILE,
            Refused::Machine => ENFILE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnectOutcome {
    Established,
    InProgress,
    Refused,
}

pub enum RecvOutcome {
    Data(usize),
    WouldBlock,
    Eof,
}

pub enum AcceptOutcome {
    Connected(usize),
    Pending,
    /// A peer is there, and there is no socket for it now. It waits.
    NoSocket(Refused),
    NotListening,
}

/// One caller's claim on a socket: another thread may have closed it, and somebody else opened the slot again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sock {
    pub sid: usize,
    /// `None`: whoever opened it asks (the kernel).
    row: Option<usize>,
    generation: u32,
}

fn held(t: &[Option<Entry>; NSOCK], owner: usize) -> usize {
    t.iter().flatten().filter(|e| e.owner == owner).count()
}

fn room_for(t: &[Option<Entry>; NSOCK], owner: usize) -> Result<usize, Refused> {
    if owner != KERNEL {
        if held(t, owner) >= ROW_MAX {
            return Err(Refused::Program);
        }
        if t.iter().flatten().count() - held(t, KERNEL) >= PROGRAMS_MAX {
            return Err(Refused::Machine);
        }
    }
    t.iter().position(|e| e.is_none()).ok_or(Refused::Machine)
}

/// A place in the table for socket `id`. When there is none any more, the socket goes.
fn put(id: Id, owner: usize, stream: bool) -> Result<usize, Refused> {
    let mark = with(|s| s.sock(id).map(|s| s.mark.clone())).map_err(|_| Refused::Machine)?;
    let task = if owner == KERNEL { crate::arch::sched::current_id().unwrap_or(0) } else { 0 };
    let mut e = Some(Entry { socket: NetSocket::new(id, mark), owner, task, stream });
    table(|t| {
        let sid = room_for(t, owner)?;
        t[sid] = e.take();
        Ok(sid)
    })
}

/// Take slot `sid` out if `mine` says so. The socket goes after the table is free again.
fn take(sid: usize, mine: impl FnOnce(&Entry) -> bool) -> bool {
    let gone = table(|t| {
        let e = t.get_mut(sid)?;
        if !e.as_ref().is_some_and(mine) {
            return None;
        }
        GEN[sid].fetch_add(1, AcqRel);
        e.take()
    });
    gone.is_some()
}

impl Sock {
    pub fn of(row: usize, sid: usize, generation: u32) -> Sock {
        Sock { sid, row: Some(row), generation }
    }

    pub fn open(owner: usize, stream: bool) -> Result<usize, Refused> {
        super::begin();
        if super::wire::mac().is_none() {
            return Err(Refused::NoNetwork);
        }
        table(|t| room_for(t, owner))?;
        let id = with(|s| {
            let id = s.open(owner, NET_V4, if stream { NET_STREAM } else { NET_DATAGRAM })?;
            if !stream {
                s.option(id, NET_OPT_SHARE_PORT, Some(1))?; // the old calls never refused a datagram port that is taken
            }
            Ok::<_, i64>(id)
        })
        .map_err(|_| Refused::Machine)?;
        put(id, owner, stream)
    }

    /// May `row` have one more?
    pub fn room(row: usize) -> bool {
        table(|t| held(t, row)) < ROW_MAX
    }

    fn id(self, stream: bool) -> Option<Id> {
        table(|t| {
            let e = t.get(self.sid)?.as_ref()?;
            (self.names(e) && e.stream == stream).then_some(e.socket.0)
        })
    }

    /// Who is said to have begun it; `None`: whoever the kernel's task works for.
    fn starter(self) -> Option<Who> {
        self.row.map(|_| Who::Ring3)
    }

    fn names(self, e: &Entry) -> bool {
        self.row.is_none_or(|r| r == e.owner) && GEN[self.sid].load(Acquire) == self.generation
    }

    pub fn valid(self) -> bool {
        self.id(true).or_else(|| self.id(false)).is_some()
    }

    pub fn close(self) -> bool {
        take(self.sid, |e| self.names(e))
    }

    pub fn bind(self, port: u16) -> Result<(), ()> {
        let id = self.id(false).filter(|_| port != 0).ok_or(())?;
        with(|s| s.bind(id, any(port))).map_err(|_| ())
    }

    pub fn send_to(self, ip: [u8; 4], port: u16, data: &[u8]) -> Result<usize, ()> {
        let id = self.id(false).ok_or(())?;
        let n = with(|s| {
            if s.sock(id)?.port() == 0 {
                return Err(EINVAL); // the old call wants a bind first
            }
            s.send(id, SocketAddr::from((ip, port)), data)
        });
        let n = n.ok().flatten().ok_or(())?;
        note_send(self.starter());
        Ok(n)
    }

    pub fn recv_from(self, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
        let id = self.id(false)?;
        until(WAIT_MS, |s| match s.letter(id, false) {
            Ok(None) => None,
            Ok(Some(Some(l))) => {
                let SocketAddr::V4(from) = l.from else { return None };
                let n = l.data.len().min(out.len());
                out[..n].copy_from_slice(&l.data[..n]);
                Some(Some((from.ip().octets(), from.port(), n)))
            }
            _ => Some(None),
        })
        .flatten()
    }

    /// Called again while it is under way, it only waits on.
    pub fn connect(self, ip: [u8; 4], port: u16) -> ConnectOutcome {
        let Some(id) = self.id(true) else { return ConnectOutcome::Refused };
        match with(|s| s.connect(id, SocketAddr::from((ip, port)), None)) {
            Ok(()) => crate::net_tick::connect_said(self.starter(), ip, port),
            Err(EALREADY | EISCONN) => {}
            Err(_) => return ConnectOutcome::Refused,
        }
        match until(WAIT_MS, |s| s.connected(id).transpose()) {
            Some(Ok(())) => ConnectOutcome::Established,
            Some(Err(_)) => ConnectOutcome::Refused,
            None => ConnectOutcome::InProgress,
        }
    }

    /// `Err(true)`: no room now.
    pub fn send(self, data: &[u8]) -> Result<usize, bool> {
        let id = self.id(true).ok_or(false)?;
        let n = with(|s| match s.connected(id) {
            Ok(Some(())) => s.write(id, data),
            _ => Err(ENOTCONN),
        });
        let n = n.map_err(|_| false)?.ok_or(true)?;
        note_send(self.starter());
        Ok(n)
    }

    /// `None`: it is not the caller's socket any more, which is no end of the stream.
    pub fn recv(self, out: &mut [u8]) -> Option<RecvOutcome> {
        let id = self.id(true)?;
        let len = out.len().min(PIECE);
        let got = until(WAIT_MS, |s| {
            if s.sock(id).is_err() {
                return Some(None);
            }
            match s.look(id, len) {
                Ok(None) => None,
                Ok(Some((at, b))) if !b.is_empty() => {
                    out[..b.len()].copy_from_slice(&b);
                    s.take(id, at, b.len());
                    Some(Some(RecvOutcome::Data(b.len())))
                }
                _ => Some(Some(RecvOutcome::Eof)),
            }
        });
        got.unwrap_or(Some(RecvOutcome::WouldBlock))
    }

    pub fn listen(self, port: u16) -> Result<(), ()> {
        let id = self.id(true).filter(|_| port != 0).ok_or(())?;
        with(|s| {
            s.bind(id, any(port))?;
            s.listen(id, BACKLOG)
        })
        .map_err(|_| ())
    }

    pub fn accept(self) -> AcceptOutcome {
        /// The old call looked this long on an e1000.
        const ACCEPT_MS: u64 = 20;
        let Some(id) = self.id(true) else { return AcceptOutcome::NotListening };
        let Some(owner) = table(|t| t.get(self.sid)?.as_ref().map(|e| e.owner)) else { return AcceptOutcome::NotListening };
        let mut full = None;
        let new = until(ACCEPT_MS, |s| match s.accept(id) {
            Ok(None) => None,
            Ok(Some((new, _))) => {
                full = table(|t| room_for(t, owner)).err();
                if full.is_some() {
                    s.unaccept(id, new);
                }
                Some(Ok(new))
            }
            Err(e) => Some(Err(e)),
        });
        match (new, full) {
            (None, _) => AcceptOutcome::Pending,
            (Some(Err(_)), _) => AcceptOutcome::NotListening,
            (_, Some(why)) => AcceptOutcome::NoSocket(why),
            (Some(Ok(new)), None) => put(new, owner, true).map_or_else(AcceptOutcome::NoSocket, AcceptOutcome::Connected),
        }
    }
}

fn any(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))
}

pub fn generation(sid: usize) -> u32 {
    GEN.get(sid).map_or(0, |g| g.load(Acquire))
}

/// The socket is `to`'s from now on. `None`: not now, `to` has as many as it may.
pub fn reassign(sid: usize, generation: u32, from: usize, to: usize) -> Option<bool> {
    table(|t| {
        let mine = |e: &Entry| e.owner == from && GEN[sid].load(Acquire) == generation;
        if !t.get(sid).and_then(|e| e.as_ref()).is_some_and(mine) {
            return Some(false);
        }
        if to != from && held(t, to) >= ROW_MAX {
            return None;
        }
        if let Some(e) = &mut t[sid] {
            e.owner = to;
        }
        Some(true)
    })
}

/// The program of `row` ended.
pub fn free_row(row: usize) {
    for sid in 0..NSOCK {
        take(sid, |e| e.owner == row);
    }
}

/// A kernel task was reaped, perhaps in a wait: what it had opened goes.
pub fn free_task(task: u64) {
    for sid in 0..NSOCK {
        take(sid, |e| e.owner == KERNEL && e.task == task && task != 0);
    }
}

impl From<usize> for Sock {
    fn from(sid: usize) -> Sock {
        Sock { sid, row: None, generation: generation(sid) }
    }
}

/// Sockets `row` has, sockets all programs have, connections that still say goodbye.
pub fn in_use(row: usize) -> (usize, usize, usize) {
    let (mine, all) = table(|t| (held(t, row), t.iter().flatten().count() - held(t, KERNEL)));
    (mine, all, with(|s| s.parting()))
}

const _: () = assert!(ROW_MAX <= PROGRAMS_MAX && PROGRAMS_MAX <= NSOCK);
