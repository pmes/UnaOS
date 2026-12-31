// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! DISKCIPHER: where a new volume's key comes from. [`crate::UnaFS::format`] draws it here, so no maker of a volume can forget
//! to. The crate owns no generator: an embedder installs one with [`set_entropy_hook`] (the kernel: its DRBG); without one a
//! `std` build reads `/dev/urandom`, and a bare `no_std` build has none and makes no volume. The shape of [`crate::clock`].

use crate::keyslot::KeySlotError;
use core::sync::atomic::{AtomicUsize, Ordering};

/// The registered generator, a `fn(&mut [u8]) -> bool` as an address. 0 = none.
static HOOK: AtomicUsize = AtomicUsize::new(0);

/// Install the generator: it fills the whole buffer with random bytes and answers `true`, or answers `false`.
pub fn set_entropy_hook(hook: fn(&mut [u8]) -> bool) {
    HOOK.store(hook as usize, Ordering::Release);
}

fn fill(buf: &mut [u8]) -> bool {
    let raw = HOOK.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: the only writer is `set_entropy_hook`, which stores a valid `fn(&mut [u8]) -> bool`.
        let f: fn(&mut [u8]) -> bool = unsafe { core::mem::transmute::<usize, fn(&mut [u8]) -> bool>(raw) };
        return f(buf);
    }
    #[cfg(feature = "std")]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).is_ok()
    }
    #[cfg(not(feature = "std"))]
    {
        false
    }
}

/// Run `make` with the generator. A draw that failed anywhere in it is [`KeySlotError::NoEntropy`], and what was made is dropped.
pub fn with<R>(make: impl FnOnce(&mut dyn FnMut(&mut [u8])) -> Result<R, KeySlotError>) -> Result<R, KeySlotError> {
    let mut ok = true;
    let r = make(&mut |b| ok &= fill(b));
    if ok { r } else { Err(KeySlotError::NoEntropy) }
}
