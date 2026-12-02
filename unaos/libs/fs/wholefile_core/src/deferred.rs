// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! BUSYACCOUNTS (LEDGER SR10241): the busy retry for a caller that may NOT sleep.
//!
//! [`crate::retry_busy`] pauses between asks; a caller that must not pause (the kernel's service loop, which paints the
//! glass, and a page fault taken under the process lock) asks again at its own next opportunity instead: the next pass
//! of its loop, or the next fault on the same page. [`Deferred`] keeps that caller's state against the SAME [`Budget`]
//! semantics as `retry_busy`: the deadline counts from the FIRST busy answer and is never re-armed by a later busy, so
//! a busy that outlasts the budget is a verdict ([`Phase::Unreadable`]) and not an endless wait. After that verdict, or
//! after any non-busy error, the caller keeps asking at a slow cadence so a store that becomes readable is found again
//! with no reboot. Nothing here sleeps or reads a clock: the caller passes `now`.

use crate::Budget;

/// What one ask answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The read succeeded.
    Ok,
    /// The storage-busy refusal (retryable).
    Busy,
    /// Any other read error.
    Error,
}

/// What the caller now knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The read succeeded: the answer is known.
    Known,
    /// Busy, inside the budget: ask again at the next opportunity; publish nothing yet.
    Waiting,
    /// A non-busy error, or a busy that outlasted the budget: say so; ask again every cadence.
    Unreadable,
}

/// The state of one deferred read (one per thing read).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deferred {
    budget: Budget,
    cadence_ms: u64,
    first_busy: Option<u64>,
    tries: u32,
    unreadable: bool,
    next_ask: u64,
}

impl Deferred {
    /// A fresh state: the first ask is due at once.
    pub const fn new(budget: Budget, cadence_ms: u64) -> Self {
        Deferred { budget, cadence_ms, first_busy: None, tries: 0, unreadable: false, next_ask: 0 }
    }

    /// Is an ask due at `now`? Always while Waiting (or before the first ask); every `cadence_ms` once Unreadable.
    pub fn due(&self, now: u64) -> bool {
        !self.unreadable || now >= self.next_ask
    }

    /// Has the budget been spent (or a hard error seen) since the last success?
    pub fn unreadable(&self) -> bool {
        self.unreadable
    }

    /// When the first busy answer of this episode came (`None` = no busy since the last success).
    pub fn first_busy(&self) -> Option<u64> {
        self.first_busy
    }

    /// Record the answer of one ask made at `now`, and say what the caller knows.
    pub fn answer(&mut self, now: u64, o: Outcome) -> Phase {
        match o {
            Outcome::Ok => {
                *self = Deferred::new(self.budget, self.cadence_ms);
                Phase::Known
            }
            Outcome::Error => self.spent(now),
            Outcome::Busy => {
                if self.unreadable {
                    return self.spent(now); // the budget is spent once: a later busy never re-arms it
                }
                let t0 = *self.first_busy.get_or_insert(now);
                self.tries = self.tries.saturating_add(1);
                if now.saturating_sub(t0) >= self.budget.ms || self.tries > self.budget.tries {
                    return self.spent(now);
                }
                Phase::Waiting
            }
        }
    }

    fn spent(&mut self, now: u64) -> Phase {
        self.unreadable = true;
        self.next_ask = now.saturating_add(self.cadence_ms);
        Phase::Unreadable
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BUSY_BUDGET;

    #[test]
    fn ok_first_is_known() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        assert!(d.due(0));
        assert_eq!(d.answer(0, Outcome::Ok), Phase::Known);
        assert!(!d.unreadable());
    }

    #[test]
    fn busy_inside_the_budget_waits_and_each_pass_is_due() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        assert_eq!(d.answer(100, Outcome::Busy), Phase::Waiting);
        assert!(d.due(101));
        assert_eq!(d.answer(1500, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.first_busy(), Some(100));
        assert_eq!(d.answer(2099, Outcome::Busy), Phase::Waiting);
    }

    #[test]
    fn busy_past_the_budget_is_unreadable_and_paced() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        assert_eq!(d.answer(100, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(2100, Outcome::Busy), Phase::Unreadable);
        assert!(d.unreadable());
        assert!(!d.due(2101));
        assert!(!d.due(3099));
        assert!(d.due(3100));
    }

    #[test]
    fn a_later_busy_never_re_arms_the_spent_budget() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        d.answer(0, Outcome::Busy);
        assert_eq!(d.answer(2000, Outcome::Busy), Phase::Unreadable);
        assert_eq!(d.answer(3000, Outcome::Busy), Phase::Unreadable);
        assert_eq!(d.answer(4000, Outcome::Busy), Phase::Unreadable);
        assert!(!d.due(4999));
    }

    #[test]
    fn a_hard_error_is_unreadable_at_once() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        assert_eq!(d.answer(50, Outcome::Error), Phase::Unreadable);
        assert!(!d.due(60));
        assert!(d.due(1050));
    }

    #[test]
    fn recovery_resets_everything() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        d.answer(0, Outcome::Error);
        assert_eq!(d.answer(1000, Outcome::Ok), Phase::Known);
        assert!(!d.unreadable());
        assert_eq!(d.first_busy(), None);
        assert!(d.due(1001));
        // a new episode gets the whole budget again
        assert_eq!(d.answer(5000, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(6999, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(7000, Outcome::Busy), Phase::Unreadable);
    }

    #[test]
    fn the_try_cap_ends_the_wait_too() {
        let mut d = Deferred::new(Budget { ms: 2000, tries: 3 }, 1000);
        assert_eq!(d.answer(0, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(1, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(2, Outcome::Busy), Phase::Waiting);
        assert_eq!(d.answer(3, Outcome::Busy), Phase::Unreadable);
    }

    #[test]
    fn a_clock_that_goes_backwards_never_ends_the_wait_early() {
        let mut d = Deferred::new(BUSY_BUDGET, 1000);
        d.answer(5000, Outcome::Busy);
        assert_eq!(d.answer(10, Outcome::Busy), Phase::Waiting);
    }

    #[test]
    fn wall_only_budget_for_a_pauseless_caller() {
        let mut d = Deferred::new(Budget { ms: 2000, tries: u32::MAX }, 0);
        for t in 0..1999 {
            assert_eq!(d.answer(t, Outcome::Busy), Phase::Waiting);
        }
        assert_eq!(d.answer(2000, Outcome::Busy), Phase::Unreadable);
    }
}
