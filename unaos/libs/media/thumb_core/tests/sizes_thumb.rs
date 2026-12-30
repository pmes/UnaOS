// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2073): a sound's stated rate against the strip drawn of it. The runner is demux_core's
//! `sizes_kit`.

mod common;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use thumb_core::{Caps, Kind, Thumb, make};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A WAV of eight 16-bit channels that says `rate`, its data a megabyte.
fn wav(rate: u32) -> Vec<u8> {
    let fmt = [&1u16.to_le_bytes()[..], &8u16.to_le_bytes(), &rate.to_le_bytes(), &rate.wrapping_mul(16).to_le_bytes(), &16u16.to_le_bytes(), &16u16.to_le_bytes()].concat();
    let n = 1u32 << 20;
    [&b"RIFF"[..], &(n + 36).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &fmt, b"data", &n.to_le_bytes(), &vec![0; n as usize]].concat()
}

fn strip(b: &[u8]) {
    let t = make(Kind::Sound, Arc::new(b.to_vec()), &Caps::HOST, &Arc::new(AtomicBool::new(false)), &mut common::TestHost::new());
    eprintln!("{}", format!("{t:?}").chars().take(60).collect::<String>());
}

/// The control: a rate a sound has is drawn under the same ceiling.
#[test]
fn a_sound_of_a_real_rate_is_drawn() {
    within("a_sound_of_a_real_rate_is_drawn", 20, 64, || wav(8_000), strip);
}

#[test]
fn a_window_is_held_to_its_bytes() {
    within("a_window_is_held_to_its_bytes", 20, 64, || wav(u32::MAX), strip);
}

/// SR2077: a sound of any rate is drawn; past the stated one its windows are shorter.
#[test]
fn a_strip_is_drawn_at_any_rate() {
    // This tree reads the file again for each window (no SR1614): a third of a second of sound, forty times over.
    let caps = Caps { sound_bytes: 128 << 20, ..Caps::HOST };
    let of = |rate| make(Kind::Sound, Arc::new(wav(rate)), &caps, &Arc::new(AtomicBool::new(false)), &mut common::TestHost::new());
    // SR2115: how long a stretch each height is of: a quarter of a second, or what 192,000 frames are at a faster rate.
    for (rate, us) in [(8_000, 250_000), (192_000, 250_000), (thumb_core::strip::MAX_RATE, 250_000), (thumb_core::strip::MAX_RATE + 1, 249_999), (2_822_400, 68_027)] {
        assert!(matches!(of(rate), Thumb::Strip { ref peaks, window_us, .. } if peaks.len() == Caps::HOST.windows as usize && window_us == us), "{rate}: {:?}", of(rate));
    }
    // 65,536 frames at this rate are 15 us of sound: no strip can be placed in it, and its length is all there is to say.
    eprintln!("{:?}", of(u32::MAX));
}

