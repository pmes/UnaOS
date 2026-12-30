// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERLOAD (LEDGER SR10736): the program's sockets, counted in one place. The kernel gives one program 6 (smolnet.rs `ROW_MAX`;
// aarch64 net_phy.rs) and all programs together 24, so this program holds [`SOCKETS`] at most: each lookup, each connection and each
// parked connection has a [`Permit`]. (A lookup's socket comes beside the 6, 2 for one program; it has a permit all the same: the worker that
// waits for a name connects next. net.rs `Turn` keeps one of the two for pages.) A parked one is closed for whoever needs it, after `fetchseq::IDLE_MS`, and once no page loads
// anything ([`tidy`], each frame).
//
// A page goes before pictures, and the page the tab on view waits for goes before those of other tabs ([`PART`], [`PAGE`], [`FRONT`]):
// while one waits for a permit, the pictures under way end at their next wait and stand in the queue again (parts.rs `may_wait`). A page
// under way never does. Each worker holds one permit at most and there is a worker for each, one of them kept for the tab on view (parts.rs
// `Road::room`), so what the tabs in the back load never has the last.

use alloc::string::String;

use vein_ring3::net::Tcp;

use crate::net::clock;
use crate::net::fetchseq::Pool;
use crate::thread::Lock;

/// The sockets this program holds at one time: four, and one more that is kept for the page the tab on view waits for. It is under the
/// kernel's 6 because each has a worker (thread.rs), of which aarch64 has 8 for all programs.
pub const SOCKETS: usize = 5;
/// A part of a page gets one only while fewer than this are held.
pub const PARTS: usize = SOCKETS - 1;
/// The kernel's word for "this program has all the sockets it may have".
pub const EMFILE: i64 = -24;
/// And for "the machine has none left for programs".
pub const ENFILE: i64 = -23;
/// This program's own [`SOCKETS`] are all in use, and stayed so.
pub const BUSY: i64 = -16;
/// Who asks for a socket, the last before the others: a part of a page, a page, the page the tab on view waits for.
pub const PART: usize = 0;
pub const PAGE: usize = 1;
pub const FRONT: usize = 2;
/// How long the kernel is asked again for a socket.
pub const WAIT_MS: u64 = if cfg!(test) { 300 } else { 5_000 };

struct Table {
    used: usize,
    parked: Pool<Sock>,
    /// Who waits for a permit, by rank.
    waiting: [usize; FRONT + 1],
    /// The most permits out at one time. Permits, not the kernel's sockets.
    most: usize,
}

impl Table {
    fn above(&self, rank: usize) -> bool {
        self.waiting[rank + 1..].iter().any(|n| *n > 0)
    }
}

static TABLE: Lock<Table> = Lock::new(Table {
    used: 0,
    parked: Pool::new(),
    waiting: [0; FRONT + 1],
    most: 0,
});

/// The right to one socket; given back when dropped.
pub struct Permit(());

impl Drop for Permit {
    fn drop(&mut self) {
        TABLE.lock().used -= 1;
    }
}

/// A connection with its permit; dropped, it is closed first. Never dropped under [`TABLE`]'s lock, which the permit takes.
pub struct Sock {
    /// `None` in the host's test, which has no sockets.
    pub tcp: Option<Tcp>,
    _permit: Permit,
}

impl Sock {
    pub fn new(tcp: Option<Tcp>, permit: Permit) -> Sock {
        Sock { tcp, _permit: permit }
    }
}

/// Wait for a socket while `go_on`; [`BUSY`] when it says no. `rank` may change meanwhile: a tab comes to the front.
pub fn permit(rank: fn() -> usize, go_on: fn() -> bool) -> Result<Permit, i64> {
    let mut said: Option<usize> = None;
    let r = loop {
        let rank = rank();
        let old = {
            let mut t = TABLE.lock();
            if let Some(as_) = said.take() {
                t.waiting[as_] -= 1;
            }
            let first = !t.above(rank);
            if t.used < (if rank == PART { PARTS } else { SOCKETS }) && first {
                t.used += 1;
                t.most = t.most.max(t.used);
                break Ok(Permit(()));
            }
            let old = if first { t.parked.oldest() } else { None };
            if old.is_none() {
                t.waiting[rank] += 1;
                said = Some(rank);
            }
            old
        };
        if old.is_some() {
            continue; // closed here, and its permit is free
        }
        if !go_on() {
            break Err(BUSY);
        }
        crate::sys::sleep_ms(10);
        #[cfg(test)]
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    if let Some(as_) = said {
        TABLE.lock().waiting[as_] -= 1;
    }
    r
}

/// Whether something waits that goes before `rank`.
pub fn waits_above(rank: usize) -> bool {
    TABLE.lock().above(rank)
}

pub fn parked(origin: &str) -> Option<Sock> {
    TABLE.lock().parked.take(clock(), origin)
}

pub fn park(origin: String, s: Sock, per_origin: usize) {
    let old = TABLE.lock().parked.park(clock(), origin, s, per_origin);
    drop(old); // the lock is free again
}

/// Close what is parked too long, and everything when nothing loads.
pub fn tidy(loading: bool) {
    if crate::PAGES_LANE {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static SAID: AtomicUsize = AtomicUsize::new(0);
        let (used, most) = {
            let t = TABLE.lock();
            (t.used, t.most)
        };
        if SAID.swap(used, Ordering::Relaxed) != used {
            crate::Line::new(b":: AETHER: sockets used=").dec(used as i64).put(b" permits_most=").dec(most as i64).put(b" ::").wire();
        }
    }
    loop {
        let old = {
            let mut t = TABLE.lock();
            if loading { t.parked.stale(clock()) } else { t.parked.oldest() }
        };
        if old.is_none() {
            return;
        }
    }
}

/// The sockets held, how many of them are parked, and the most held since the last call.
#[cfg(test)]
pub fn now() -> (usize, usize, usize) {
    let mut t = TABLE.lock();
    let used = t.used;
    (used, t.parked.len(), core::mem::replace(&mut t.most, used))
}
