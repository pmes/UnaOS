// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-LOOPBACK-GUARD (LEDGER SR1885): no test may contact another machine, and this makes the rule hold itself.
//!
//! Every test binary of aether has this module (`every_binary_is_guarded`, tests/testroot.rs). It is armed before the first test
//! starts. A request to anything but this computer panics with the address on the thread that asks; since that is often a thread
//! of the engine's own, whose panic no test sees, the binary also ends red and names every one at its end.

use gneiss_pal::api::{dial, http::Url};
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether a request for `url` stays on this computer.
pub fn near(url: &Url, at: &[SocketAddr]) -> bool {
    if !at.is_empty() {
        return at.iter().all(|a| a.ip().is_loopback());
    }
    let host = url.hostname().trim_end_matches('.').to_ascii_lowercase();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare == "localhost" || bare.ends_with(".localhost") || bare.parse::<IpAddr>().is_ok_and(|a| a.is_loopback())
}

/// Whether a test may fetch its vectors by a program of its own (curl, git), which the guard cannot see: only when a person says so,
/// with `UNAOS_TEST_FETCH=1` (LEDGER SR10575; `AETHER_TEST_FETCH=1` still works).
#[path = "../../../../unaos/libs/test_fetch.rs"]
pub mod test_fetch;

fn line(url: &Url) -> String {
    format!("{} (asked on '{}')", url.href(), std::thread::current().name().unwrap_or("a thread without a name"))
}

/// Panics for a request that would leave this computer.
pub fn judge(url: &Url, at: &[SocketAddr]) {
    if !near(url, at) {
        panic!("a test may contact this computer only, and this one asked for {}", line(url));
    }
}

thread_local! {
    static UNRECORDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For the guard's own test: a request of `f` on this thread still panics, but does not make the binary red.
#[allow(dead_code)]
pub fn unrecorded<R>(f: impl FnOnce() -> R) -> R {
    UNRECORDED.with(|u| u.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    UNRECORDED.with(|u| u.set(false));
    r.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn guard(url: &Url, at: &[SocketAddr]) {
    if !near(url, at) && !UNRECORDED.with(|u| u.get()) {
        ASKED.lock().unwrap_or_else(|e| e.into_inner()).push(line(url));
    }
    judge(url, at);
}

extern "C" fn arm() {
    dial::set_guard(guard);
}

/// After the last test: a request on a thread no test waited for still fails the binary.
extern "C" fn verdict() {
    let asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if asked.is_empty() {
        return;
    }
    eprintln!("\nLOOPBACK-GUARD: FAILED, {} request(s) to another machine:", asked.len());
    asked.iter().for_each(|a| eprintln!("LOOPBACK-GUARD: {a}"));
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    // The process is ending already: exit() may not be called from here. Not 101, which is libtest's own word for a failed test: with this
    // one cargo says how the binary ended, and unaos/scripts/test-count.py gives no count (SR10587).
    unsafe { _exit(102) }
}

#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_init_func"))]
static ARM: extern "C" fn() = arm;

#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".fini_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_term_func"))]
static VERDICT: extern "C" fn() = verdict;
