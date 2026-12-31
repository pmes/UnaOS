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
/// `tests deskfloor`.
#[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "wc", feature = "witness"))]
mod floorwit;
/// `tests fontcalm`.
#[cfg(all(target_arch = "x86_64", feature = "quarry", feature = "wc", feature = "witness"))]
mod fontwit;

/// `tests instrow`.
#[cfg(all(target_arch = "x86_64", feature = "instgui", feature = "wc", feature = "witness"))]
mod instwit;

/// `tests::call` and the partition fixture ask this through `pathwit`: no file of an ordinary image names this one. `port`:
/// the disk the fixture would use.
pub fn unjudged(name: &str, port: u8) -> bool {
    if name == "install" { root_disk(port) } else { said(name) }
}

/// Without a sign-in to wait for, the fixtures below are registered with `pathwit`'s own.
pub fn ensure() {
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
        crate::tests::register("deskfloor", floorwit::selftest);
    }
    #[cfg(all(target_arch = "x86_64", feature = "quarry", feature = "wc"))]
    crate::tests::register("fontcalm", fontwit::selftest);
    #[cfg(all(target_arch = "x86_64", feature = "instgui", feature = "wc"))]
    crate::tests::register("instrow", instwit::selftest);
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
        "prefsbusy" if native_root() => ("PREFSBUSY", "settings=not-on-fat"),
        // A disk that takes no writes keeps no setting and no program.
        "prefsbusy" if refuses(&crate::prefs::path()) => ("PREFSBUSY", "settings=refuse-writes"),
        "uninstall" if refuses(&crate::prefs::path()) => ("UNINSTALL", "settings=refuse-writes"),
        "dockpin" if refuses(&crate::prefs::path()) => ("DOCKPIN", "settings=refuse-writes"),
        "reask" if refuses(&crate::prefs::path()) => ("REASK", "settings=refuse-writes"),
        "textscale2" if refuses(&crate::prefs::path()) => ("TEXTSCALE2", "settings=refuse-writes"),
        "settingsmap-legs" if refuses(&crate::prefs::path()) => ("SETTINGSMAP", "legs=reload,switch settings=refuse-writes"),
        "textedit" if refuses("/") => ("TEXTEDIT", "volume=refuses-writes"),
        // Parts of the desktop this image is built without.
        "keychars-field" if cfg!(not(feature = "quarry")) => ("KEYCHARS", "leg=field quarry=absent"),
        "textscale" if cfg!(not(feature = "quarry")) => ("TEXTSCALE", "quarry=absent"),
        "appmenu-lock" if cfg!(not(feature = "login")) => ("APPMENU2", "leg=lock-screen accounts=absent"),
        // The owner rows this one asks about are kept on a native root only.
        "rootacl-rows" if !native_root() => ("ROOTACL", "root=not-native"),
        "settings-users" if cfg!(not(feature = "login")) => ("SETTINGS-USERS", "accounts=absent"),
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

/// Does the volume that holds `path` take no writes?
fn refuses(path: &str) -> bool {
    crate::fs::vfs::home_unwritable(&crate::shell::vfs_mount_table(), path).is_some()
}

/// Is the root the native volume? (Then the settings are on another disk than the FAT volume whose loan `tests prefsbusy` takes.)
fn native_root() -> bool {
    crate::shell::vfs_mount_table().volume_name("/").is_ok_and(|n| n == "native")
}

/// Does the generated picture own the desktop's backdrop?
fn picture() -> bool {
    #[cfg(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    return crate::video::wallpaper::owns_backdrop();
    #[cfg(not(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    false
}
