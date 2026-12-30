// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CODECSIZE (LEDGER SR10637): the window's events. A film decodes on a worker, so the window's thread always answers; an edit's
// pictures decode on that thread, and one hostile packet could keep it for seconds. So its decoders ask [`busy`] whether to
// stop: it reads the events that came meanwhile and keeps them for the loop, a close ends the program at once, and anything
// else a person does ends a packet that has already taken long.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use una_abi::{input_ev_payload, input_ev_type, SYS_INPUT_POLL};

use crate::sys::{exit, now_ms, sys};

/// Events kept; with none free the kernel keeps the rest.
const KEEP: usize = 64;
/// A packet of an edit is left for a person's act from here on (an honest one is done by then).
const LONG_MS: u64 = 500;
const LOOK_MS: u64 = 20;

// all of it the window's thread's alone
static KEPT: [AtomicU64; KEEP] = [const { AtomicU64::new(0) }; KEEP];
static FROM: AtomicUsize = AtomicUsize::new(0);
static TO: AtomicUsize = AtomicUsize::new(0);
static BEGAN: AtomicU64 = AtomicU64::new(0);
static LOOKED: AtomicU64 = AtomicU64::new(0);
static ACT: AtomicBool = AtomicBool::new(false);
static EXPORT: AtomicBool = AtomicBool::new(false);

/// The next event, or a negative number: none.
pub fn next() -> i64 {
    let at = FROM.load(Relaxed);
    if at != TO.load(Relaxed) {
        FROM.store(at + 1, Relaxed);
        return KEPT[at % KEEP].load(Relaxed) as i64;
    }
    sys(SYS_INPUT_POLL, 0, 0, 0, 0)
}

/// An export runs, or no more: then only a close or Escape is an act, and the export itself answers it.
pub fn exporting(on: bool) {
    EXPORT.store(on, Relaxed);
}

/// A packet begins on the window's thread.
pub fn packet() {
    BEGAN.store(now_ms(), Relaxed);
    ACT.store(false, Relaxed);
}

/// Whether the packet being decoded on the window's thread is to stop.
pub fn busy() -> bool {
    let now = now_ms();
    if now.saturating_sub(LOOKED.load(Relaxed)) >= LOOK_MS {
        LOOKED.store(now, Relaxed);
        look();
    }
    ACT.load(Relaxed) && (EXPORT.load(Relaxed) || now.saturating_sub(BEGAN.load(Relaxed)) >= LONG_MS)
}

fn look() {
    loop {
        let to = TO.load(Relaxed);
        if to - FROM.load(Relaxed) == KEEP {
            return;
        }
        let ev = sys(SYS_INPUT_POLL, 0, 0, 0, 0);
        if ev < 0 {
            return;
        }
        let (ev, p) = (ev as u64, input_ev_payload(ev as u64));
        KEPT[to % KEEP].store(ev, Relaxed);
        TO.store(to + 1, Relaxed);
        let export = EXPORT.load(Relaxed);
        let act = match input_ev_type(ev) {
            una_abi::INPUT_EV_CLOSE_REQ if !export => exit(0),
            una_abi::INPUT_EV_CLOSE_REQ => true,
            una_abi::INPUT_EV_KEY_DOWN => !export || p as u8 == una_abi::KEY_ESC,
            una_abi::INPUT_EV_WIN_RESIZE | una_abi::INPUT_EV_BUTTON | una_abi::INPUT_EV_ACTION | una_abi::INPUT_EV_MENU_PICK => !export,
            _ => false,
        };
        if act {
            ACT.store(true, Relaxed);
        }
    }
}
