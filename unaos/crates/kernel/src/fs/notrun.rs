// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NOTRUN (LEDGER SR10716). A fixture that cannot be judged in this image says so, and is neither passed nor failed:
//! `:: <WORD>: <what is missing> -> NOT RUN ::`. Each answer is a fact of the build or of the machine, never a lane's name.
//! Compiled into witness images only: an image without this file judges every one of them.

/// Is `name` a fixture this image cannot judge? Says so, once per run asked for.
pub fn said(name: &str) -> bool {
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
#[cfg(feature = "ahciroot")]
pub fn root_disk(port: u8) -> bool {
    let own = crate::install::ahciroot::root_port() == Some(port);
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
