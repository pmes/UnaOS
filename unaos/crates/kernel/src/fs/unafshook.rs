// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! The clock hook the kernel gives to the UnaFS crate, cut out of `unafstime.rs` (SR10918), which says why it does what it does. A
//! host test includes this file with a clock of its own, so it names nothing but `crate::clock` and the crate `unafs`.

const LOOKS: u32 = 200;

/// The hook body: one reading, or that there is none; bounded.
pub fn kernel_now() -> ::unafs::clock::Now {
    use crate::clock::ClockSource;
    use ::unafs::clock::{Now, Stamp};
    #[cfg(feature = "witness")]
    if let secs @ 1.. = super::HOLD.load(core::sync::atomic::Ordering::Relaxed) {
        return Now { at: Stamp { secs, ns: 0 }, fine: true, sure: false };
    }
    match crate::clock::unix_fine_within(LOOKS) {
        Some(Some((secs, ns, source))) => {
            Now { at: Stamp { secs, ns }, fine: true, sure: matches!(source, ClockSource::Manual | ClockSource::Sntp { .. }) }
        }
        Some(None) => Now { at: Stamp::default(), fine: true, sure: false }, // no clock is set
        None => Now::UNREAD,
    }
}
