// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NOTRUN (LEDGER SR10716). A fixture that cannot be judged in this image says so, and is neither passed nor failed:
//! `:: <WORD>: <what is missing> -> NOT RUN ::`. Each answer is a fact of the build or of the machine, never a lane's name.
//! Compiled into witness images only: an image without this file judges every one of them.

/// `tests updateui`, `tests abimage`.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc", feature = "witness"))]
mod updwit;
/// `tests kelfstage`.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc", feature = "witness"))]
mod kelfwit;

/// `tests::call` and the partition fixture ask through this (`pathwit::ensure`): no file of an ordinary image names this one.
pub fn ensure() {
    *crate::tests::UNJUDGED.lock() = Some(|name, port| if name == "install" { root_disk(port) } else { said(name) });
    #[cfg(not(feature = "login"))]
    register();
}

/// The fixtures of this file and one more, once the sign-in they need is in place (`latewit`'s seat).
pub fn register() {
    #[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc"))]
    {
        crate::tests::register_root("abimage", updwit::abimage_selftest);
        crate::tests::register_root("kelfstage", kelfwit::kelfstage_selftest);
        crate::tests::register_root("updateui", updwit::updateui_selftest);
    }
    // the card's type registry may be built already, and then nothing of this boot stamps it
    crate::tests::register_root("rootacl", crate::fs::rootacl::selftest);
}

/// Is `name` a fixture this image cannot judge? Says so, once per run asked for.
fn said(name: &str) -> bool {
    let (word, why) = match name {
        // A witness image compiles the boot splash's scene out, and no takeover gave the desktop its picture.
        "startscene" if !picture() => ("STARTSCENE", "splash=absent"),
        "shimmeridle" if !picture() => ("SHIMMERIDLE", "splash=absent"),
        "veilcost" if !picture() => ("VEILCOST", "splash=absent"),
        // Every fixture of this image runs before the line this one counts up to.
        "verdicts" if cfg!(feature = "tests-at-boot") => ("VERDICTS", "tests=at-boot"),
        // The build was told to stage no sample files.
        "testf" if option_env!("UNAOS_TESTF") == Some("0") => ("TESTF", "samples=not-staged"),
        "prefsbusy" if settings_elsewhere() => ("PREFSBUSY", "settings=not-on-fat"),
        _ => return false,
    };
    serial_println!(":: {}: {} -> NOT RUN ::", word, why);
    true
}

/// The partition fixture's target would be the disk this machine runs from.
fn root_disk(port: u8) -> bool {
    #[cfg(feature = "ahciroot")]
    let own = crate::install::ahciroot::root_port() == Some(port);
    #[cfg(not(feature = "ahciroot"))]
    let own = false;
    if own {
        serial_println!(":: INSTALL: target=root-disk port={} -> NOT RUN ::", port);
    }
    own
}

/// Are the settings on another disk than the FAT volume whose loan `tests prefsbusy` takes?
fn settings_elsewhere() -> bool {
    crate::shell::vfs_mount_table().volume_name("/").is_ok_and(|n| n == "native")
}

/// Does the generated picture own the desktop's backdrop?
fn picture() -> bool {
    #[cfg(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    return crate::video::wallpaper::owns_backdrop();
    #[cfg(not(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    false
}

/// Two paints compared (`probe`) say nothing when a word of one fell to the bitmap face because the font lock was busy
/// (`text::contended`, FONTLOCKBUSY): compared again then, at most 16 times. A difference with the font to itself stands.
#[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub fn one_face<T>(probe: fn() -> T, ok: fn(&T) -> bool) -> T {
    let mut n = 0;
    loop {
        let busy = crate::video::text::contended();
        let r = probe();
        let fell = crate::video::text::contended() - busy;
        n += 1;
        if ok(&r) || fell == 0 || n == 16 {
            if n > 1 {
                serial_println!("[scrollview] compared n={} times, words in the other face the last time={}", n, fell);
            }
            return r;
        }
    }
}
