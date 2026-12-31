// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! CHARTER: Kernel — fs-core
//!
//! B302 M4: the timestamp source for the v6 inode meta trailer
//! (`ctime`/`mtime`/`atime`, unix seconds).
//!
//! The crate never owns a clock. An embedder installs one with
//! [`set_clock_hook`] (the kernel: its RTC-backed wall clock); without a hook a
//! `std` build reads `SystemTime`, and a bare `no_std` build stamps 0 — an
//! honest "unknown", never a guess. Same shape as [`crate::warnlog`]: a bare
//! `fn() -> u64` in an atomic, no lock, no dependency, last write wins.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The registered clock, stored as a `usize`-cast `fn() -> u64`. 0 = none.
static CLOCK_HOOK: AtomicUsize = AtomicUsize::new(0);
/// The same for the clock with nanoseconds, a `fn() -> Now`; it goes before [`CLOCK_HOOK`].
static FINE_HOOK: AtomicUsize = AtomicUsize::new(0);
/// QUEUECHECK (SR10912): a `fn() -> Option<u64>`, see [`set_look_hook`].
static LOOK_HOOK: AtomicUsize = AtomicUsize::new(0);
/// How long a look may take where a look hook is set, in ms. Below the time the kernel waits for a mount.
const LOOK_MS: u64 = 1000;

/// A moment as a volume keeps it: unix seconds and the nanoseconds inside the second. (0, 0) = unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub secs: u64,
    pub ns: u32,
}

impl Stamp {
    /// Nanoseconds from `earlier` to this; 0 when that is later.
    pub fn since(self, earlier: Stamp) -> u64 {
        let ns = |t: Stamp| t.secs as u128 * 1_000_000_000 + t.ns as u128;
        u64::try_from(ns(self).saturating_sub(ns(earlier))).unwrap_or(u64::MAX)
    }
}

/// One reading of the clock, seconds and nanoseconds together (two readings could lie either side of a second).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Now {
    pub at: Stamp,
    /// The clock has a part below the second. Without one, stamps are its seconds as they are, and no order is made in them.
    pub fine: bool,
    /// Someone set the clock (a time server, a person). A clock that only runs from a battery, or from nothing, never takes
    /// a volume's time back.
    pub sure: bool,
}

impl Now {
    /// A clock with nanoseconds that is there and could not be read this moment (its lock was held). The volume goes on from its
    /// last time, and nothing is said. With `sure` false the same means: no clock is set, which is said once a mount.
    pub const UNREAD: Now = Now { at: Stamp { secs: 0, ns: 0 }, fine: true, sure: true };

    /// Is it a time at all?
    pub fn is_reading(&self) -> bool {
        self.at != Stamp::default()
    }
}

/// What one bounded look at a clock behind a lock means (SR10918; the kernel's hook is this over its own look): `None` = the lock was
/// held, `Some(None)` = no clock is set, else seconds, nanoseconds and whether someone set it. A held lock is no reading: never
/// a time remembered from before, for the clock may have been corrected since (SR10904).
pub fn of_look(look: Option<Option<(u64, u32, bool)>>) -> Now {
    match look {
        None => Now::UNREAD,
        Some(None) => Now { at: Stamp::default(), fine: true, sure: false },
        Some(Some((secs, ns, sure))) => Now { at: Stamp { secs, ns }, fine: true, sure },
    }
}

/// 2026-01-01: below any true time of a volume that keeps nanoseconds.
const FLOOR_LEAST: u64 = 1_767_225_600;
static FLOOR: AtomicU64 = AtomicU64::new(FLOOR_LEAST);

/// The day this system was made, in unix seconds (SR10905): the first time given on a volume that has none while no clock is set.
/// A day before 2026 is taken as 2026-01-01.
pub fn set_floor(secs: u64) {
    FLOOR.store(secs.max(FLOOR_LEAST), Ordering::Relaxed);
}

/// That first time: a millisecond into the day, so that it is not taken for a round-up (`fs::lead_of`).
pub(crate) fn floor() -> Stamp {
    Stamp { secs: FLOOR.load(Ordering::Relaxed), ns: 1_000_000 }
}

/// Where a mount or a drop may look through the whole volume before it frees a deleted snapshot, and for how long: the hook answers a
/// running count of ms, or `None` = not here (a lock is held, interrupts are masked). Without a hook there is no limit.
pub fn set_look_hook(hook: fn() -> Option<u64>) {
    LOOK_HOOK.store(hook as usize, Ordering::Release);
}

/// The look's clock: when it began. `None` = not here.
pub(crate) fn look_from() -> Option<u64> {
    hook::<Option<u64>>(&LOOK_HOOK).map_or(Some(0), |f| f())
}

/// May the look that began at `from` go on?
pub(crate) fn look_on(from: u64) -> bool {
    hook::<Option<u64>>(&LOOK_HOOK).is_none_or(|f| f().is_some_and(|now| now.saturating_sub(from) < LOOK_MS))
}

/// Install a clock with nanoseconds.
pub fn set_fine_clock_hook(hook: fn() -> Now) {
    FINE_HOOK.store(hook as usize, Ordering::Release);
}

/// One reading of the installed clock, else of `SystemTime` under `std`, else 0.
pub fn read() -> Now {
    if let Some(f) = hook::<Now>(&FINE_HOOK) {
        return f();
    }
    if let Some(f) = hook::<u64>(&CLOCK_HOOK) {
        return Now { at: Stamp { secs: f(), ns: 0 }, fine: false, sure: false };
    }
    #[cfg(feature = "std")]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(Now::default(), |d| Now {
            at: Stamp { secs: d.as_secs(), ns: d.subsec_nanos() },
            fine: true,
            sure: true,
        })
    }
    #[cfg(not(feature = "std"))]
    {
        Now::default()
    }
}

fn hook<T>(slot: &'static AtomicUsize) -> Option<fn() -> T> {
    let raw = slot.load(Ordering::Acquire);
    // SAFETY: a slot holds 0 or what its one setter stored: `CLOCK_HOOK` a `fn() -> u64` (`set_clock_hook`), `FINE_HOOK` a
    // `fn() -> Now` (`set_fine_clock_hook`), and `T` is that type at both calls above; a fn pointer survives a usize unchanged.
    (raw != 0).then(|| unsafe { core::mem::transmute::<usize, fn() -> T>(raw) })
}

/// Install the wall clock (unix seconds) the crate stamps inodes with.
pub fn set_clock_hook(hook: fn() -> u64) {
    CLOCK_HOOK.store(hook as usize, Ordering::Release);
}

/// Remove an installed clock hook (tests; an embedder whose clock went bad).
pub fn clear_clock_hook() {
    CLOCK_HOOK.store(0, Ordering::Release);
    FINE_HOOK.store(0, Ordering::Release);
}

/// Now, in unix seconds: the hook if installed, else `SystemTime` under
/// `std`, else 0.
pub fn now() -> u64 {
    read().at.secs
}
