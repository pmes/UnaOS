// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! CHARTER: Kernel — wm (the media keys' road to the program that plays: ring-3 STRIA.ELF, through its input ring)
//!
//! STRIACUT (LEDGER SR10301) — F7 / F8 / F9 and a headset's buttons, once the kernel plays no media itself. The press edge
//! ([`media_key`]: `fnrow`, under the HID pump, and `bt::avctp`, under the BT lock) only stores a latch; Quarry's service
//! pass ([`service`]) puts the key into the media program's input ring. THE MEDIA PROGRAM is one path,
//! `appres::STRIA_PATH`, as its launcher armed it (a program that only bears the name receives nothing). The run
//! that published last gets the key, in front or behind another window.
//!
//! What the program receives is a PICK of a row it published itself (`video::appmenu`): the menu "Playback", whose rows have
//! the ids [`PLAY`], [`PAUSE`], [`TO_START`], [`TO_END`]. So a media key types nothing into an open text line, and whether it
//! plays is the program's own word, not its sound stream's ([`sounding`]): the tree holds the row "Pause" while it plays and
//! "Play" while it does not, a silent film's too. Wire: `[media] key=<prev|playpause|next> owner=<n> delivered=<true|false>`, or
//! `[media] key=<…> -> none (no media program has anything open)`.

use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use una_abi::MenuWireItem;

use super::wm;
use crate::fs::appres::STRIA_PATH;

/// The rows' ids. HAND-KEPT PAIR with user-stria's `playback.rs`.
const PLAY: u32 = 0x4D4B_0001;
const PAUSE: u32 = 0x4D4B_0002;
const TO_START: u32 = 0x4D4B_0003;
const TO_END: u32 = 0x4D4B_0004;

/// `0` none, else key + 1.
static MEDIA: AtomicU8 = AtomicU8::new(0);
/// The run of the media program that published the menu (0: none has one, so nothing is open).
static OWNER: AtomicU64 = AtomicU64::new(0);
/// That menu's word: 1 = it plays.
static PLAYING: AtomicU8 = AtomicU8::new(0);

/// F7 (`0`), F8 (`1`), F9 (`2`) went down. Atomics only (the HID service's context, and the BT lock's).
pub fn media_key(k: u8) {
    if k <= 2 {
        MEDIA.store(k + 1, Ordering::Release);
    }
}

/// Take the pending key (`0` none, `1 + key`).
pub fn media_take() -> u8 {
    MEDIA.swap(0, Ordering::AcqRel)
}

/// Is `owner` a run of the media program: the path its launcher armed.
fn runs(owner: u64) -> bool {
    owner != 0 && !wm::is_kernel_owner(owner) && wm::app_path_with(owner, |p| p == STRIA_PATH).unwrap_or(false)
}

/// `owner` published `items` (`appmenu::verb_publish`, no lock held): the media program's rows say whether it plays.
pub fn published(owner: u64, items: &[MenuWireItem]) {
    let has = |id: u32| items.iter().any(|i| i.id == id);
    if !(has(PLAY) || has(PAUSE)) || !runs(owner) {
        return dropped(owner); // the tree that said so is replaced
    }
    PLAYING.store(has(PAUSE) as u8, Ordering::Release);
    OWNER.store(owner, Ordering::Release);
}

/// `owner`'s menu is gone (cleared, or the program closed: `appmenu::drop_owner`, interrupts masked). Atomics only.
pub fn dropped(owner: u64) {
    let _ = OWNER.compare_exchange(owner, 0, Ordering::AcqRel, Ordering::Relaxed);
}

/// Does the media program play (a silent film too)? Atomics only.
pub fn sounding() -> bool {
    OWNER.load(Ordering::Acquire) != 0 && PLAYING.load(Ordering::Acquire) != 0
}

fn push(owner: u64, ev: u64) -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86_64::syscall::user_input_push_owner(owner, ev);
    #[cfg(all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0")))]
    return crate::arch::aarch64::syscall::user_input_push_owner(owner, ev);
    #[allow(unreachable_code)]
    {
        let _ = (owner, ev);
        false
    }
}

/// The service pass: hand a latched key over. One swap when nothing is latched.
pub fn service() {
    let k = media_take();
    if k == 0 {
        return;
    }
    let on = sounding();
    let (name, id) = match k {
        1 => ("prev", TO_START),
        2 => ("playpause", if on { PAUSE } else { PLAY }),
        _ => ("next", TO_END),
    };
    let owner = OWNER.load(Ordering::Acquire);
    if owner == 0 {
        serial_println!("[media] key={} -> none (no media program has anything open)", name);
        return;
    }
    let delivered = push(owner, una_abi::input_ev_pack(una_abi::INPUT_EV_MENU_PICK, id as u64));
    if delivered {
        super::bezel::arm_transport(on != (k == 2)); // what the press lands on; F7 and F9 show the state they leave
    }
    serial_println!("[media] key={} owner={} delivered={}", name, owner, delivered);
}

/// `play <file>` / `play stop` at the shell. A film, a sound or an edit opens as a double-click in Quarry opens it; a bare
/// name the folder lacks is looked up in system/test-f. `stop` is the play / pause key, sent only while the media program
/// plays (a silent film too, both arches).
#[cfg(feature = "quarry")]
pub fn play_verb(args: &[&str], path: &str, console: &mut crate::console::Console) {
    let Some(&arg) = args.first() else {
        console.println("usage: play <film or sound> | play stop");
        return;
    };
    if arg == "stop" {
        let on = sounding();
        if on {
            media_key(1);
        }
        console.println(if on { "play: paused" } else { "play: nothing is playing" });
        return;
    }
    let mt = crate::shell::vfs_mount_table();
    let here = mt.stat(path).is_ok();
    let found = if here || arg.contains('/') { None } else { crate::fs::volumes::testf_find(&mt, arg) };
    let path = found.as_deref().unwrap_or(path);
    if !here && found.is_none() {
        console.println(&alloc::format!("play: {}: no such file", path));
        return;
    }
    let (mime, _) = crate::fs::filetype::type_of_in(&mt, path);
    if !(mime.starts_with("audio/") || mime.starts_with("video/") || mime == crate::fs::filetype::TEXT_EDL) {
        console.println(&alloc::format!("play: {}: not a film or a sound", path));
        return;
    }
    let (opener, _) = crate::fs::assoc::opener_for_in(&mt, path, &mime);
    let said = super::quarry::live::openers::open(&opener, path, &mime);
    console.println(&alloc::format!("play: {}", said));
}
