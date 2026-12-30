// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! MEMCARD (LEDGER SR10809): the person is told before a Linux program has to end for want of memory: one card with a button that
//! stops the run, and the same words in the terminal it runs in. Asked by the run's own loop, never in a page fault. Every sentence a
//! person reads about it is in this file.

use alloc::{string::String, sync::Arc};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{Acquire, Relaxed, Release}};

use super::{fd, proc, proc::ProcInfo, vm, PAGE};

const TITLE: &str = "Memory is almost full";
const BUTTON: &str = "Stop it";

fn using(name: &str, held: u64, all: u64) -> String {
    alloc::format!("{} is using {} MB of {} MB.", name, Num(held >> 20), Num(all >> 20))
}

/// What the terminal says of a program that was ended so that the others could go on ([`super::oom`]).
pub(super) fn ended(i: &ProcInfo) -> String {
    alloc::format!("{} was stopped: the memory for programs is full. It held {} MB.\n", name(i), Num(held(i) >> 20))
}

fn by_the_card(name: &str) -> String {
    alloc::format!("{} was stopped from the memory card.\n", name)
}

/// 4821 as `4,821`.
struct Num(u64);

impl core::fmt::Display for Num {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 < 1000 { write!(f, "{}", self.0) } else { write!(f, "{},{:03}", Num(self.0 / 1000), self.0 % 1000) }
    }
}

/// The program's file name, 16 characters at most, as a card has room for.
pub fn name(i: &ProcInfo) -> String {
    let n = i.name.lock();
    n.rsplit('/').next().unwrap_or("").chars().filter(|c| (' '..='~').contains(c)).take(16).collect()
}

pub fn held(i: &ProcInfo) -> u64 {
    i.held.load(Relaxed) as u64 * PAGE
}

/// The largest live program of the run.
fn largest() -> Option<Arc<ProcInfo>> {
    proc::snapshot().into_iter().filter(|i| i.is_live()).max_by_key(|i| (held(i), i.pid))
}

/// The run now going, counted from 1; the run whose card's button was pressed.
static RUN: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicU64 = AtomicU64::new(0);
static TOLD: AtomicBool = AtomicBool::new(false);
static LOOKED: AtomicU64 = AtomicU64::new(0);
/// Cards posted since boot.
pub static CARDS: AtomicU64 = AtomicU64::new(0);

/// A run begins: a card of the one before stops nothing of it.
pub(super) fn begin() {
    RUN.fetch_add(1, Relaxed);
    TOLD.store(false, Relaxed);
}

/// The card's button, or `k` in Activity. `run` = the run it was shown for.
pub fn stop(run: u64) -> &'static str {
    if run == 0 || run != RUN.load(Relaxed) || !super::ACTIVE.load(Acquire) {
        return "already over";
    }
    STOP.store(run, Release);
    "stopping"
}

/// What a press on the card's button does, for the test: the same action with the same argument.
pub(super) fn press() -> &'static str {
    let arg = RUN.load(Relaxed).to_le_bytes();
    #[cfg(feature = "wc")]
    return crate::video::notify::run_stop_linux(&arg);
    #[cfg(not(feature = "wc"))]
    return stop(u64::from_le_bytes(arg));
}

/// Activity's `k` on a Linux program: its owner, or root.
pub fn stop_from_list() -> &'static str {
    let who = super::sys::who();
    #[cfg(feature = "login")]
    let root = crate::fs::users::root_session();
    #[cfg(not(feature = "login"))]
    let root = true;
    if !root && !proc::snapshot().iter().any(|i| i.is_live() && i.owner == who) {
        return "denied: not yours";
    }
    stop(RUN.load(Relaxed))
}

/// One look of the run's loop. `true` = the person asked for the run to end.
///
/// Told when less than a quarter of the reserve is left to Linux programs, with the pages the cache can give back counted as left; told
/// again only after more than half of it was.
pub(super) fn look() -> bool {
    if STOP.load(Acquire) == RUN.load(Relaxed) {
        STOP.store(0, Relaxed);
        fd::out_push(by_the_card(&largest().map_or(String::from("The program"), |i| name(&i))).as_bytes());
        return true;
    }
    let now = crate::arch::ms();
    if now < LOOKED.load(Relaxed) + 100 {
        return false;
    }
    LOOKED.store(now, Relaxed);
    let (room, kept) = (crate::usermem::room_linux(), super::pages::kept_bytes());
    let reserve = crate::usermem::reserve(crate::frames::pool_total());
    if reserve == 0 || room + kept > reserve / 2 {
        TOLD.store(false, Relaxed);
    }
    if reserve == 0 || room + kept >= reserve / 4 || TOLD.swap(true, Relaxed) {
        return false;
    }
    let Some(i) = largest() else { return false };
    let line = using(&name(&i), held(&i), vm::POOL_PAGES_USED.load(Relaxed) * PAGE + room);
    fd::out_push(alloc::format!("{}: {}\n", TITLE, line).as_bytes());
    #[cfg(feature = "wc")]
    let shown = crate::video::notify::post_full(b"", TITLE.as_bytes(), line.as_bytes(), BUTTON.as_bytes(), crate::video::notify::ACT_STOP_LINUX, &RUN.load(Relaxed).to_le_bytes());
    #[cfg(not(feature = "wc"))]
    let shown = crate::callout::post(b"", TITLE.as_bytes(), line.as_bytes(), b"", 0, b"");
    CARDS.fetch_add(shown as u64, Relaxed);
    serial_println!("[linuxabi] memory low: card={} pid={} {}", shown, i.pid, line);
    false
}
