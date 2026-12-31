// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! MEMCARD (LEDGER SR10809): the person is told before a Linux program has to end for want of memory: one card with a button that
//! stops the run, and the same words in the terminal it runs in. Asked by the run's own loop, never in a page fault. Every sentence a
//! person reads about it is in this file.

use alloc::{string::String, sync::Arc};
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{Acquire, Relaxed, Release}};

use super::{fd, proc, proc::ProcInfo, vm, PAGE};

const TITLE: &str = "Memory is almost full";
const BUTTON: &str = "Stop";

fn using(name: &Name, held: u64, all: u64) -> String {
    alloc::format!("{} is using {} MB of {} MB.", name, Num(held >> 20), Num(all >> 20))
}

/// Tell the terminal of a program that was ended so that the others could go on ([`super::oom`]). In a page fault: nothing here asks the
/// kernel heap (SR10940).
/// `disk`: memory of others should have come back and did not, for the disk does not take the changes they made to their files (SR11025).
pub(super) fn ended(i: &ProcInfo, disk: bool) {
    let mut s = Line { b: [0; 128], n: 0 };
    let _ = write!(s, "{} was stopped: the memory for programs is full{}.\n", name(i), if disk { ", and the disk does not take the changes of others" } else { "" });
    fd::out_push(&s.b[..s.n]);
}

/// Its memory has gone back: how much there is more of, which is less than it held when others have a part of it too (SR10973).
pub(super) fn came_back(i: &ProcInfo, bytes: u64) {
    let mut s = Line { b: [0; 128], n: 0 };
    let _ = write!(s, "{} gave back {} MB.\n", name(i), Num(bytes >> 20));
    fd::out_push(&s.b[..s.n]);
}

/// A sentence with room for the longest there is: 16 characters of a name and a number.
struct Line {
    b: [u8; 128],
    n: usize,
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let to = self.b.get_mut(self.n..self.n + s.len()).ok_or(core::fmt::Error)?;
        to.copy_from_slice(s.as_bytes());
        self.n += s.len();
        Ok(())
    }
}

fn by_the_card(name: impl core::fmt::Display) -> String {
    alloc::format!("{} was stopped from the memory card.\n", name)
}

/// 4821 as `4,821`.
struct Num(u64);

impl core::fmt::Display for Num {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 < 1000 { write!(f, "{}", self.0) } else { write!(f, "{},{:03}", Num(self.0 / 1000), self.0 % 1000) }
    }
}

/// The name of a program's file as a card has room for it: its last part, 16 plain characters at most. It is made where the program starts,
/// so that no one who reads it asks the heap or holds a lock with interrupts on (SR10940).
#[derive(Clone, Copy)]
pub struct Name([u8; 16], u8);

impl Name {
    pub fn of(path: &str) -> Name {
        let mut n = Name([0; 16], 0);
        for (to, c) in n.0.iter_mut().zip(path.rsplit('/').next().unwrap_or("").bytes().filter(|c| (b' '..=b'~').contains(c))) {
            *to = c;
            n.1 += 1;
        }
        n
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.pad(core::str::from_utf8(&self.0[..self.1 as usize]).unwrap_or(""))
    }
}

pub fn name(i: &ProcInfo) -> Name {
    x86_64::instructions::interrupts::without_interrupts(|| *i.name.lock())
}

/// `i` runs the program at `path` from now on.
pub(super) fn rename(i: &ProcInfo, path: &str) {
    let n = Name::of(path);
    x86_64::instructions::interrupts::without_interrupts(|| *i.name.lock() = n);
}

pub fn held(i: &ProcInfo) -> u64 {
    i.books.size()
}

/// The live program that holds the most; of those that hold the same, the oldest: a child that has just been made holds what its parent does.
fn largest() -> Option<Arc<ProcInfo>> {
    proc::snapshot().into_iter().filter(|i| i.is_live()).max_by_key(|i| (held(i), core::cmp::Reverse(i.pid)))
}

/// The run now going, counted from 1; the run whose card's button was pressed.
static RUN: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicU64 = AtomicU64::new(0);
static TOLD: AtomicBool = AtomicBool::new(false);
static LOOKED: AtomicU64 = AtomicU64::new(0);
/// The sizes of the programs were kept then, for the line that says who ended (SR11029).
static SAMPLED: AtomicU64 = AtomicU64::new(0);
/// Not before this moment are kept pages dropped for the kernel heap again.
static DROP_AT: AtomicU64 = AtomicU64::new(0);
/// Cards posted since boot.
pub static CARDS: AtomicU64 = AtomicU64::new(0);

/// A run begins: a card of the one before stops nothing of it.
pub fn begin() {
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
/// Told when less than a quarter of the reserve is left to Linux programs, with the kept pages that nobody maps counted as left (SR10939); told
/// again only after more than half of it was.
pub fn look() -> bool {
    if STOP.load(Acquire) == RUN.load(Relaxed) {
        STOP.store(0, Relaxed);
        fd::out_push(largest().map_or_else(|| by_the_card("The program"), |i| by_the_card(name(&i))).as_bytes());
        return true;
    }
    let now = crate::arch::ms();
    if now < LOOKED.load(Relaxed) + 100 {
        return false;
    }
    LOOKED.store(now, Relaxed);
    if now >= SAMPLED.load(Relaxed) + 5_000 {
        SAMPLED.store(now, Relaxed);
        super::holders::sample();
    }
    if vm::heap_low() && now >= DROP_AT.load(Relaxed) {
        // The list of kept pages is on the kernel heap: some go for its sake. When that gives it nothing it is low for another reason, and a
        // build would read its libraries again and again for that (SR11024).
        let had = crate::allocator::heap_free();
        crate::usermem::make_whole();
        DROP_AT.store(if crate::allocator::heap_free() > had { 0 } else { now + 10_000 }, Relaxed);
    }
    let (room, kept) = (crate::usermem::room_linux(), super::pages::idle_bytes());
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
