// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — fs-core
//!
//! LNXZEROPAGE (LEDGER SR10336) — a disk that is BUSY is waited for; it is never an answer about the file.
//!
//! A busy volume refuses at once a caller that runs with interrupts masked (a syscall, a page fault): the refusal says
//! nothing about the bytes. Callers that turned it into "no bytes" mapped a page of zeros as program code. [`run`] asks
//! again after one tick of `drivers::block::busy_park` (the one sleeping wait for a busy disk: it probes the task's kill
//! before it sleeps), for at most [`BOUND_MS`]. Every other error is returned at once, unchanged. aarch64 never parks:
//! there `run` is one ask, as before.

use super::vfs::{is_busy, VfsError};
use crate::drivers::block::{busy_park, ParkScope, ParkStep, PARK_SITE_CLAIM};

/// The longest a caller waits for one answer. A park scope's own bound is about 6 s; one legal commit has been seen to
/// hold the native volume for 10 s, so the scope is renewed inside this bound.
pub const BOUND_MS: u64 = 30_000;
/// A park scope is renewed before its own deadline passes.
const RENEW_MS: u64 = 3_000;

/// One bounded, killable wait. The caller holds no lock another task of its core spins for.
pub struct Wait {
    t0: Option<u64>,
    opened: u64,
    scope: Option<ParkScope>,
}

impl Wait {
    pub const fn new() -> Wait {
        Wait { t0: None, opened: 0, scope: None }
    }

    /// Sleep one tick before the next ask. `false` = stop asking: the bound passed, the task is being ended, or this
    /// task may not sleep here.
    pub fn again(&mut self) -> bool {
        let now = crate::arch::ms();
        if now.saturating_sub(*self.t0.get_or_insert(now)) >= BOUND_MS {
            return false;
        }
        if self.scope.is_none() || now.saturating_sub(self.opened) >= RENEW_MS {
            self.scope = None; // the slot goes back before the new scope asks for one
            self.scope = Some(ParkScope::open());
            self.opened = now;
        }
        busy_park(PARK_SITE_CLAIM) == ParkStep::Slept
    }
}

/// Ask the disk through `f`; while it answers busy, wait and ask again. `f` changed nothing when it answered busy.
pub fn run<T>(f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
    run_in(Some(&mut Wait::new()), f)
}

/// [`run`] inside a wait the caller owns: one bound for all the asks made in it. `None` = one ask, no wait.
pub fn run_in<T>(mut w: Option<&mut Wait>, mut f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
    loop {
        match f() {
            Err(e) if is_busy(&e) && w.as_deref_mut().is_some_and(Wait::again) => {}
            r => return r,
        }
    }
}
