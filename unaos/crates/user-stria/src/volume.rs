// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the bar's volume is the SYSTEM's, as the kernel Player's was: `system.audio.volume` (0 ..= 16) and
// `system.audio.mute` over the preference verbs any program of the session may set (prefs_core cap.rs). Settings applies a
// change to the mixer's master and its own slider; F10 to F12 and Settings' slider come back here as PREF_CHANGED. Only where the
// bus refuses (no session, a kernel without the verbs) does the slider set this program's own gain instead: never both.

use core::sync::atomic::{AtomicBool, Ordering};

use una_abi::{BUS_VERB_PREF_CHANGED, BUS_VERB_PREF_GET, BUS_VERB_PREF_SET, ENOENT};
use vein_ring3::bus::ask;

const LEVEL: &str = "system.audio.volume";
const MUTE: &str = "system.audio.mute";
/// The store's own default level when the key is unset (prefs_core schema.rs).
const LEVEL_DEFAULT: i32 = 12;
/// A held slider writes the store at most this often; its release writes at once.
const EACH_MS: u64 = 150;

/// A PREF_CHANGED frame came (main.rs `notice_path`, the mailbox's one reader): read the two keys again.
pub static CHANGED: AtomicBool = AtomicBool::new(false);

/// What the store holds, as this program last wrote or read it.
pub struct Volume {
    /// The bus answers: the slider is the system's.
    pub system: bool,
    held: (i32, bool),
    at: u64,
}

fn get(key: &str) -> Result<Option<([u8; 16], usize)>, i64> {
    let mut b = [0u8; 16];
    match ask(BUS_VERB_PREF_GET, key.as_bytes(), &mut b) {
        Ok(n) => Ok(Some((b, n))),
        Err(ENOENT) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `(level, muted)` in the store.
fn read() -> Result<(i32, bool), i64> {
    let level = get(LEVEL)?.and_then(|(b, n)| core::str::from_utf8(&b[..n]).ok()?.trim().parse().ok()).unwrap_or(LEVEL_DEFAULT);
    let muted = get(MUTE)?.is_some_and(|(b, n)| &b[..n] == b"true");
    Ok((level.clamp(0, crate::bar::VOL_MAX), muted))
}

fn set(key: &str, literal: &str) -> Result<(), i64> {
    ask(BUS_VERB_PREF_SET, alloc::format!("{}\0{}", key, literal).as_bytes(), &mut [0u8; 32]).map(|_| ())
}

impl Volume {
    /// Follow the system's volume from here on.
    pub fn open() -> Volume {
        let got = ask(BUS_VERB_PREF_CHANGED, b"system.audio.", &mut []).and_then(|_| read());
        if let Err(e) = got {
            crate::Line::new(b":: STRIA: volume own code=").dec(e).put(b" ::").wire();
        }
        Volume { system: got.is_ok(), held: got.unwrap_or((crate::bar::VOL_MAX, false)), at: 0 }
    }

    /// The level and the mute the bar starts with.
    pub fn now(&self) -> (i32, bool) {
        self.held
    }

    /// One pass: what the person set (`want`) goes to the store, `slides` holding it to one write each EACH_MS; else a
    /// change made elsewhere is read. `Some`: the bar takes this level and mute.
    pub fn pass(&mut self, now: u64, want: (i32, bool), slides: bool) -> Option<(i32, bool)> {
        if !self.system {
            return None;
        }
        if want != self.held {
            if slides && now.saturating_sub(self.at) < EACH_MS {
                return None;
            }
            self.at = now;
            let sent = if want.0 != self.held.0 { set(LEVEL, &alloc::format!("{}", want.0)) } else { Ok(()) };
            let sent = sent.and_then(|_| if want.1 != self.held.1 { set(MUTE, if want.1 { "true" } else { "false" }) } else { Ok(()) });
            match sent {
                Err(una_abi::EAGAIN) => {}
                Err(e) => {
                    crate::Line::new(b":: STRIA: volume own code=").dec(e).put(b" ::").wire();
                    self.system = false; // the caller's gain carries it from here on
                }
                Ok(()) => self.held = want,
            }
            return None;
        }
        if !CHANGED.swap(false, Ordering::AcqRel) {
            return None;
        }
        self.held = read().ok()?;
        (self.held != want).then_some(self.held)
    }
}
