// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-LOOPBACK-GUARD (LEDGER SR1885): one place that hears of every host `api::http` is about to ask.
//!
//! Told before a request is handed to a connection and before a socket is opened, with the host the URL names and the addresses
//! the caller pinned for it, never with a proxy's: a proxy on this computer would make every host look near. The product sets no
//! guard and pays one load. A test binary sets one that panics, so that no test can reach another machine unseen.

use http_core::url::Url;
use std::net::SocketAddr;
use std::sync::OnceLock;

/// Told the URL, and the addresses its host was pinned to (none: the name will be looked up). It may panic: it runs on the thread
/// that asks.
pub type Guard = fn(&Url, &[SocketAddr]);

static GUARD: OnceLock<Guard> = OnceLock::new();

/// Set the process's guard. The first one stays: what follows cannot take it off.
pub fn set_guard(g: Guard) -> bool {
    GUARD.set(g).is_ok()
}

/// Whether a name may be looked up before a request is made. A name server is another machine too: where a guard is set, none is asked.
pub fn may_look_up() -> bool {
    GUARD.get().is_none()
}

/// The same for a request that says where it goes.
pub(crate) fn asked_for(req: &http_core::host::Request, pinned: &[(String, SocketAddr)]) {
    match GUARD.get() {
        Some(g) if !req.at.is_empty() => g(&req.url, &req.at),
        _ => asked(&req.url, pinned),
    }
}

pub(crate) fn asked(url: &Url, pinned: &[(String, SocketAddr)]) {
    let Some(g) = GUARD.get() else { return };
    let host = url.hostname();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let at: Vec<SocketAddr> = pinned.iter().filter(|(h, _)| h.trim_start_matches('[').trim_end_matches(']').eq_ignore_ascii_case(bare)).map(|(_, a)| *a).collect();
    g(url, &at);
}
