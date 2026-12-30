// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERLOAD (LEDGER SR10736): the program's sockets, counted in one place. The kernel has 4 for all programs together, name lookups
// included (smolnet.rs `NSOCK`; aarch64 net_phy.rs), so this program holds [`SOCKETS`] at most: each lookup, each connection and each
// parked connection has a [`Permit`]. A parked one is closed for whoever needs it, after `fetchseq::IDLE_MS`, and once no page loads
// anything ([`tidy`], each frame). The kernel does not close a socket yet (QUEUE SOCKCLOSE): until then a closed one is lost to every
// program until this one ends.
//
// A page goes before pictures: while one waits for a permit ([`page_waits`]) the pictures under way end at their next wait and stand in
// the queue again (parts.rs `may_wait`).

use alloc::string::String;

use vein_ring3::net::Tcp;

use crate::net::{clock, fetchseq::Pool};
use crate::thread::Lock;

/// The sockets this program holds at one time.
pub const SOCKETS: usize = 2;
/// The kernel's word for "no socket is free".
pub const EMFILE: i64 = -24;
/// How long other programs' sockets are waited for.
pub const WAIT_MS: u64 = if cfg!(test) { 300 } else { 5_000 };

struct Table {
    used: usize,
    parked: Pool<Sock>,
    /// The pages that wait for a permit.
    pages: usize,
    #[cfg(test)]
    most: usize,
}

static TABLE: Lock<Table> = Lock::new(Table {
    used: 0,
    parked: Pool::new(),
    pages: 0,
    #[cfg(test)]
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

/// Wait for a socket while `go_on`; `EMFILE` when it says no. `page`: it is for a page, which goes first.
pub fn permit(page: bool, go_on: fn() -> bool) -> Result<Permit, i64> {
    let mut said = false;
    let r = loop {
        let old = {
            let mut t = TABLE.lock();
            if t.used < SOCKETS && (page || t.pages == 0) {
                t.used += 1;
                #[cfg(test)]
                {
                    t.most = t.most.max(t.used);
                }
                break Ok(Permit(()));
            }
            let old = if page || t.pages == 0 { t.parked.oldest() } else { None };
            if old.is_none() && page && !said {
                said = true;
                t.pages += 1;
            }
            old
        };
        if old.is_some() {
            continue; // closed here, and its permit is free
        }
        if !go_on() {
            break Err(EMFILE);
        }
        crate::sys::sleep_ms(10);
        #[cfg(test)]
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    if said {
        TABLE.lock().pages -= 1;
    }
    r
}

pub fn page_waits() -> bool {
    TABLE.lock().pages > 0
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
        let used = TABLE.lock().used;
        if SAID.swap(used, Ordering::Relaxed) != used {
            crate::Line::new(b":: AETHER: sockets used=").dec(used as i64).put(b" ::").wire();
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

/// Whether the kernel has no socket left, for this program or any other: one is asked for and given back.
pub fn none_free() -> bool {
    let h = crate::sys::sys(una_abi::SYS_SOCKET, 2, 1, 0, 0);
    if h >= 0 {
        crate::sys::sys(una_abi::SYS_CLOSE, h as u64, 0, 0, 0);
    }
    h == EMFILE
}

/// The sockets held, how many of them are parked, and the most held since the last call.
#[cfg(test)]
pub fn now() -> (usize, usize, usize) {
    let mut t = TABLE.lock();
    let used = t.used;
    (used, t.parked.len(), core::mem::replace(&mut t.most, used))
}
