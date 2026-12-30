// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `tests deskfloor` (DESKFLOOR SR10994): with a banner up and no program's window open, the desktop comes to the front; a
//! window opened after that is on the glass. Test images only.

use crate::video::wm;

const OWNER: u64 = 0x735d;
static mut SURF: [u32; 64] = [0x0040_4040; 64];

/// `:: DESKFLOOR: banner=up window=seen -> PASS ::`; no banner within 5 s (no desktop program, or posts held): NOT RUN.
pub fn selftest() {
    let _ = crate::video::notify::post(b"Desk floor", b"tests deskfloor");
    let t0 = crate::arch::ms();
    while !wm::layers::any() && crate::arch::ms() - t0 < 5_000 {
        crate::arch::sched::yield_now();
    }
    if !wm::layers::any() {
        serial_println!(":: DESKFLOOR: banner=absent -> NOT RUN ::");
        return;
    }
    let saved = wm::focus_asid();
    wm::focus_changed(0);
    let up = wm::layers::any(); // still there when the desktop took its place
    let id = wm::create(OWNER, &raw const SURF as usize, core::mem::size_of_val(&raw const SURF), 8, 8, 32, b"deskfloor");
    let mut order = alloc::vec::Vec::new();
    wm::cycle_order(&mut order);
    let seen = id != wm::WIN_NONE && order.contains(&id);
    wm::close_owner(OWNER);
    wm::focus_changed(saved);
    if !up {
        serial_println!(":: DESKFLOOR: banner=gone -> NOT RUN ::");
        return;
    }
    serial_println!(":: DESKFLOOR: banner=up window={} -> {} ::", if seen { "seen" } else { "hidden" }, if seen { "PASS" } else { "FAIL" });
}
