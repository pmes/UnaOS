//! CHARTER: Kernel — shared-core (the kernel's calls out to desktop code: a registered function each, and no name of a program here)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//!
//! CALLOUT (LEDGER SR10671): the scheduler, the memory accounts, the path door and the service loops each have a moment that
//! desktop code must hear of. The desktop code registers one function for it (`shell::callouts`, before the first ring-3
//! spawn) and the kernel calls what is registered, or nothing. One load per call; no lock, no heap, callable with
//! interrupts masked when the function it reaches is.
use core::sync::atomic::{AtomicPtr, Ordering::{Acquire, Release}};

macro_rules! calls {
    ($($(#[$doc:meta])* $on:ident, $fire:ident, $slot:ident: fn($($a:ident: $t:ty),*);)*) => {$(
        static $slot: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
        pub fn $on(f: fn($($t),*)) {
            $slot.store(f as *mut (), Release);
        }
        $(#[$doc])*
        #[inline]
        pub fn $fire($($a: $t),*) {
            let p = $slot.load(Acquire);
            if !p.is_null() {
                // SAFETY: the only store is the one above, of a function of this type.
                let f: fn($($t),*) = unsafe { core::mem::transmute(p) };
                f($($a),*)
            }
        }
    )*};
}
calls! {
    /// Task `tid` ended or was reaped (the scheduler, interrupts masked on the reap road).
    on_task_gone, task_gone, TASK_GONE: fn(tid: u64);
    /// The program in `slot` was closed by memory.
    on_oom_end, oom_end, OOM_END: fn(slot: usize);
    /// One turn of a service loop that has no desktop pass.
    on_pass, pass, PASS: fn();
    /// The loops are up: start what runs beside them, on `cpu` where it is not placed by load.
    on_spawn, spawn, SPAWN: fn(cpu: usize);
    /// One turn of the loop that carries the posts.
    on_posts, posts, POSTS: fn();
    /// The desktop program's slow work (a start, a kill), in the task made for it.
    on_desk_work, desk_work, DESK_WORK: fn();
}

macro_rules! asks {
    ($($(#[$doc:meta])* $on:ident, $ask:ident, $slot:ident: fn($($a:ident: $t:ty),*) -> $r:ty, else $none:expr;)*) => {$(
        static $slot: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
        pub fn $on(f: fn($($t),*) -> $r) {
            $slot.store(f as *mut (), Release);
        }
        $(#[$doc])*
        #[inline]
        pub fn $ask($($a: $t),*) -> $r {
            let p = $slot.load(Acquire);
            if p.is_null() {
                return $none;
            }
            // SAFETY: the only store is the one above, of a function of this type.
            let f: fn($($t),*) -> $r = unsafe { core::mem::transmute(p) };
            f($($a),*)
        }
    )*};
}
asks! {
    /// `SYS_PATH_READ` / `SYS_PATH_WRITE` before the volume sees it: `(nr, header and bytes, window-owner key, slot generation)`.
    /// `Some(rc)`: the call was for a program the desktop started, and is answered.
    on_path, path, PATH: fn(nr: u64, inb: &[u8], owner: u64, tenancy: u64) -> Option<i64>, else None;
    /// A `SYS_SHELL` op, AFTER `wmcap` found the caller to be the holder.
    on_desk_op, desk_op, DESK_OP: fn(op: u64, a1: u64, a2: u64, a3: u64) -> i64, else una_abi::EACCES;
    /// NOTIFY (B418): a post for the person, from anywhere (a driver, the net stack, the panic marker): queue only, no heap, no
    /// `wm`. `app` empty = the system; `act` is a `notify::ACT_*` code (0 = no button). `false` where nothing keeps posts.
    on_post, post, POST: fn(app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> bool, else false;
    /// The same for a program's own word: `(window-owner key, its name, the text)`.
    on_program_post, program_post, PROGRAM_POST: fn(owner: u64, name: &[u8], text: &[u8]) -> bool, else false;
}
/// What of the menu bar's a press at `(x, y)` is on.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
asks! {
    on_bar_spot, bar_spot, BAR_SPOT: fn(x: i32, y: i32) -> crate::video::wm::layers::BarSpot, else crate::video::wm::layers::BarSpot::None;
}
