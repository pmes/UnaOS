// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFFAT-TWINS (LEDGER SR2191): the host's half of `amber_core::salt`: where the random bytes come from, how a device is
// opened, and `una-card resalt`. A device is only ever the path the caller gave: none is looked for.
use std::fs::File;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read};
use std::path::Path;

use amber_core::file_block::FileBlock;
use amber_core::salt::{self, DRAW};

/// The path names a device and not a file.
pub fn is_device(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(p).is_ok_and(|m| m.file_type().is_block_device() || m.file_type().is_char_device())
    }
    #[cfg(not(unix))]
    {
        p.to_string_lossy().starts_with(r"\\.\")
    }
}

/// Read and write, no more than what is there. On Linux a disk that is in use (one of its volumes is mounted) is refused by
/// the kernel: open(2), O_EXCL without O_CREAT on a block device.
pub fn open(p: &Path) -> io::Result<File> {
    let mut o = File::options();
    o.read(true).write(true);
    #[cfg(target_os = "linux")]
    if is_device(p) {
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, 0o200);
    }
    o.open(p)
}

/// The bytes of one draw: the system's, or else what std seeds its hash maps with. Never the clock: two cards written in one
/// second would be twins.
pub fn draw() -> Result<[u8; DRAW], String> {
    draw_from(Path::new("/dev/urandom"), &|b| {
        // One hasher's seed is random; its answers to different questions are what a hash map trusts.
        let seed = RandomState::new();
        for (i, b) in b.chunks_mut(8).enumerate() {
            b.copy_from_slice(&seed.hash_one(i).to_ne_bytes()[..b.len()]);
        }
    })
}

fn draw_from(system: &Path, std: &dyn Fn(&mut [u8])) -> Result<[u8; DRAW], String> {
    let good = |b: &[u8; DRAW]| b.iter().any(|&c| c != b[0]);
    let mut b = [0u8; DRAW];
    if File::open(system).and_then(|mut f| f.read_exact(&mut b)).is_ok() && good(&b) {
        return Ok(b);
    }
    std(&mut b);
    if good(&b) { Ok(b) } else { Err(format!("neither {} nor std gives random bytes; without them a card has no identity of its own", system.display())) }
}

/// Give the card at `path` an identity of its own, or only say what would change.
pub fn resalt(path: &Path, dry: bool) -> Result<(), String> {
    resalt_with(path, dry, &draw()?).map(|said| said.iter().for_each(|l| println!("{l}")))
}

fn resalt_with(path: &Path, dry: bool, draw: &[u8; DRAW]) -> Result<Vec<String>, String> {
    if !dry && cfg!(target_os = "linux") && is_device(path) {
        crate::device::free(path).map_err(|e| format!("{e}; the card is untouched"))?;
    }
    let open = if dry { File::open(path) } else { open(path) };
    let mut card = open.and_then(|f| FileBlock::from_file(f, None)).map_err(|e| format!("not opened: {e}; the card is untouched"))?;
    // A disk that is not ours alone (UnaOS beside macOS) is no card: it has one GUID for all who are on it.
    let new = salt::resalt(&mut card, draw).map_err(|e| match crate::device::holds(&mut card) {
        Ok(crate::device::Holds::Foreign(what)) => format!("{e}; it holds {what}; the card is untouched"),
        _ => format!("{e}; the card is untouched"),
    })?;
    let mut said: Vec<String> = new.changes.iter().map(|c| format!("  {c}")).collect();
    let serials = format!("serial {:08x} -> {:08x}", new.old_serial, new.new_serial);
    if dry {
        for w in &new.writes {
            said.push(format!("  would write sector {}, {} of them: {}", w.lba, w.sectors(), w.what));
        }
        said.push(format!("una-card: {}: {serials}; --dry: nothing was written", path.display()));
        return Ok(said);
    }
    new.write(&mut card)?;
    said.push(format!("una-card: {}: {serials}; written, read back and equal", path.display()));
    Ok(said)
}

#[cfg(test)]
#[path = "twins_tests.rs"]
mod tests;
