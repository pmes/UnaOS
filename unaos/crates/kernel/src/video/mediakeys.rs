// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! CHARTER: Kernel — wm (the media keys' road to the program that plays: ring-3 STRIA.ELF, through its input ring)
//!
//! STRIACUT (LEDGER SR10301) — F7 / F8 / F9 and a headset's buttons, once the kernel plays no media itself. The press edge
//! ([`media_key`]: `fnrow`, under the HID pump, and `bt::avctp`, under the BT lock) only stores a latch; Quarry's service
//! pass ([`service`]) picks the program and puts the key into its input ring. The program is the focused window's owner
//! when that is the media program, else the running media program behind it: play / pause reaches Stria from behind another
//! window. The media program is the first registrant of `video/mp4`.
//!
//! What the program receives: previous = the line-start action (15, to the start), play / pause = Space, next = the
//! line-end action (16, to the end). Whether it is sounding is the mixer's word on its ring-3 stream ([`sounding`]): Stria
//! closes its stream when it pauses. Wire: `[media] key=<prev|playpause|next> owner=<n> delivered=<true|false>`, or
//! `[media] key=<…> -> none (no media program is running)`.

use alloc::string::String;
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use super::keymap::Action;
use super::wm;

/// `0` none, else key + 1.
static MEDIA: AtomicU8 = AtomicU8::new(0);
/// The media program's owner key, noted when it opens a sound stream (0: it has opened none).
static STREAM_OWNER: AtomicU64 = AtomicU64::new(0);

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

/// Is `owner` a run of the program at `path`: its launch path, else the name its launcher armed.
fn runs(owner: u64, path: &str) -> bool {
    if owner == 0 || wm::is_kernel_owner(owner) {
        return false;
    }
    wm::app_path_with(owner, |p| p == path).unwrap_or_else(|| {
        let mut b = [0u8; wm::MAX_TITLE];
        let n = wm::app_name_of(owner, &mut b);
        n > 0 && b[..n].eq_ignore_ascii_case(wm::program_name(path).as_bytes())
    })
}

/// The media program: the first registrant of `video/mp4` that is a program.
fn program() -> Option<String> {
    let mt = crate::shell::vfs_mount_table();
    crate::fs::assoc::registrants_in(&mt, crate::fs::filetype::VIDEO_MP4).into_iter().map(|r| r.opener).find(|o| o.starts_with('/'))
}

/// The owner a media key goes to.
fn pick() -> Option<u64> {
    let path = program()?;
    let focus = wm::focus_asid();
    if runs(focus, &path) {
        return Some(focus);
    }
    let mut ring = alloc::vec::Vec::new();
    wm::focus_ring(&mut ring);
    ring.into_iter().find(|&o| runs(o, &path))
}

/// The program that owns `owner` opened a sound stream (the arch's SYS_AUDIO_OPEN, no lock held).
pub fn note_stream(owner: u64) {
    if runs(owner, crate::fs::appres::STRIA_PATH) {
        STREAM_OWNER.store(owner, Ordering::Release);
    } else {
        let _ = STREAM_OWNER.compare_exchange(owner, 0, Ordering::AcqRel, Ordering::Relaxed); // another program has the slot now
    }
}

/// Is the media program's stream sounding? Atomics only.
pub fn sounding() -> bool {
    let o = STREAM_OWNER.load(Ordering::Acquire);
    o != 0 && stream_live(o)
}

#[cfg(all(target_arch = "x86_64", any(feature = "hda-tone", feature = "uvc")))]
fn stream_live(owner: u64) -> bool {
    crate::audio::mixer::r3_live(owner as usize - 1) // x86's owner key is the slot row + 1
}
#[cfg(not(all(target_arch = "x86_64", any(feature = "hda-tone", feature = "uvc"))))]
fn stream_live(_owner: u64) -> bool {
    false // no ring-3 sink in this build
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
    let (name, ev) = match k {
        1 => ("prev", una_abi::input_ev_pack(una_abi::INPUT_EV_ACTION, super::clipboard::action_code(Action::CursorLineStart))),
        2 => ("playpause", una_abi::input_ev_pack(una_abi::INPUT_EV_KEY_DOWN, b' ' as u64)),
        _ => ("next", una_abi::input_ev_pack(una_abi::INPUT_EV_ACTION, super::clipboard::action_code(Action::CursorLineEnd))),
    };
    let Some(owner) = pick() else {
        serial_println!("[media] key={} -> none (no media program is running)", name);
        return;
    };
    let was = sounding();
    let delivered = push(owner, ev);
    if k == 2 && delivered && STREAM_OWNER.load(Ordering::Acquire) == owner {
        super::bezel::arm_transport(!was); // what the press lands on; a program that never opened a stream shows no bezel
    }
    serial_println!("[media] key={} owner={} delivered={}", name, owner, delivered);
}

/// `play <file>` / `play stop` at the shell. A film, a sound or an edit opens as a double-click in Quarry opens it; a bare
/// name the folder lacks is looked up in system/test-f. `stop` is the play / pause key, sent only while the media program
/// sounds.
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
