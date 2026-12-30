// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CODECSIZE (LEDGER SR10637, SR10639): the window's events. No picture decodes on the window's thread, so the loop always comes
// back for them; only an export stays in one call for long, and it looks here ([`left`]). An event stands in the store until the
// loop has taken it, so none is forgotten. A pointer that runs is one event, its newest place: the kernel's ring is 32 long and
// drops what comes when it is full, so it is emptied at every look, and no run of moves stands before a key or the close.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use una_abi::{input_ev_payload, input_ev_type, SYS_INPUT_POLL};

use crate::sys::{now_ms, sys};

/// Events kept; with none free the kernel keeps the rest.
const KEEP: usize = 64;
/// The most events one look takes out of the kernel.
const LOOK: usize = 256;
/// A long call looks this often (ms).
const LOOK_MS: u64 = 20;

// all of it the window's thread's alone
static KEPT: [AtomicU64; KEEP] = [const { AtomicU64::new(0) }; KEEP];
static FROM: AtomicUsize = AtomicUsize::new(0);
static TO: AtomicUsize = AtomicUsize::new(0);
static LOOKED: AtomicU64 = AtomicU64::new(0);

/// The next event, or a negative number: none.
pub fn next() -> i64 {
    look();
    let at = FROM.load(Relaxed);
    if at == TO.load(Relaxed) {
        return una_abi::EAGAIN;
    }
    FROM.store(at + 1, Relaxed);
    KEPT[at % KEEP].load(Relaxed) as i64
}

/// What the kernel holds, into the store.
fn look() {
    for _ in 0..LOOK {
        let (from, to) = (FROM.load(Relaxed), TO.load(Relaxed));
        if to - from == KEEP {
            return;
        }
        let ev = sys(SYS_INPUT_POLL, 0, 0, 0, 0);
        if ev < 0 {
            return;
        }
        let ev = ev as u64;
        match input_ev_type(ev) {
            una_abi::INPUT_EV_MOUSE_REL => {} // Stria goes by the place alone
            una_abi::INPUT_EV_MOUSE_ABS if to != from && input_ev_type(KEPT[(to - 1) % KEEP].load(Relaxed)) == una_abi::INPUT_EV_MOUSE_ABS => KEPT[(to - 1) % KEEP].store(ev, Relaxed),
            _ => {
                KEPT[to % KEEP].store(ev, Relaxed);
                TO.store(to + 1, Relaxed);
            }
        }
    }
}

/// Escape or the window's close was asked for, and nobody has answered it yet. For a call that stays long: it looks itself.
pub fn left() -> bool {
    let now = now_ms();
    if now.saturating_sub(LOOKED.load(Relaxed)) >= LOOK_MS {
        LOOKED.store(now, Relaxed);
        look();
    }
    (FROM.load(Relaxed)..TO.load(Relaxed)).any(|i| {
        let ev = KEPT[i % KEEP].load(Relaxed);
        match input_ev_type(ev) {
            una_abi::INPUT_EV_CLOSE_REQ => true,
            una_abi::INPUT_EV_KEY_DOWN => input_ev_payload(ev) as u8 == una_abi::KEY_ESC,
            _ => false,
        }
    })
}
