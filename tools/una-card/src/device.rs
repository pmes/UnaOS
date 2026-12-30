// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CARDSTRAIGHT (LEDGER SR2228): what is asked before the first byte goes to a device that `-o` names. Whether anything on it is in
//! use, and whether what is on it is somebody's. The path is the caller's, whole; no device is looked for.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use amber_core::block::{Block, read_vec};
use amber_core::{gpt, salt};

/// A device's number: major and minor.
pub type Number = (u32, u32);

/// The flag that says yes to losing what a disk holds.
pub const ERASE: &str = "--erase-foreign-disk";

/// Refused, with the reason, unless `path` is a whole disk of which nothing is mounted, swapped to or held by another device.
pub fn free(path: &Path) -> Result<(), String> {
    free_by(path, "/proc/self/mountinfo")
}

/// A list of mounts that cannot be read is no empty one: nobody can tell then, and the answer is no.
pub(crate) fn free_by(path: &Path, mountinfo: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let m = fs::metadata(path).map_err(|e| e.to_string())?;
        if !m.file_type().is_block_device() {
            return Err("it is no disk but a character device".into());
        }
        let read = |p: &str| fs::read_to_string(p).map_err(|e| format!("cannot tell whether it is mounted ({p}: {e}), so it is not written to; make a card file and copy it"));
        let (mounts, sys) = (read(mountinfo)?, Path::new("/sys"));
        let swaps = fs::read_to_string("/proc/swaps").unwrap_or_default();
        let number = |p: &str| fs::metadata(p).ok().filter(|m| m.file_type().is_block_device()).map(|m| split(m.rdev()));
        in_use(&with_its_parts(sys, split(m.rdev()))?, &mounts, &swaps, &number)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, mountinfo);
        Err("whether anything on it is mounted is known here only on Linux: make a card file, copy it onto the device, and then `una-card resalt` it".into())
    }
}

/// Linux's packing of a device's number (`gnu_dev_major` and `gnu_dev_minor`).
#[cfg(target_os = "linux")]
fn split(d: u64) -> Number {
    ((d >> 8 & 0xFFF | d >> 32 & 0xFFFF_F000) as u32, (d & 0xFF | d >> 12 & 0xFFFF_FF00) as u32)
}

fn number_in(dir: &Path) -> Option<Number> {
    let t = fs::read_to_string(dir.join("dev")).ok()?;
    let (a, b) = t.trim().split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The disk, its partitions, and every device that stands on one of them (an unlocked or a joined volume).
fn with_its_parts(sys: &Path, disk: Number) -> Result<BTreeSet<Number>, String> {
    let dir = fs::canonicalize(sys.join(format!("dev/block/{}:{}", disk.0, disk.1))).map_err(|e| format!("this system does not say what stands on it ({e})"))?;
    if dir.join("partition").exists() {
        return Err("it is a partition, and a card is a whole disk".into());
    }
    let (mut all, mut next) = (BTreeSet::new(), vec![dir]);
    while let Some(d) = next.pop() {
        let n = number_in(&d).ok_or_else(|| format!("{}: no device's number", d.display()))?;
        if !all.insert(n) {
            continue;
        }
        let list = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
        next.extend(list(&d).into_iter().filter(|p| p.join("partition").exists()));
        for h in list(&d.join("holders")) {
            next.push(fs::canonicalize(&h).map_err(|e| format!("{}: {e}", h.display()))?);
        }
    }
    Ok(all)
}

/// `number` says which device a path names, for a mount that has a number of its own (btrfs) and for swap.
fn in_use(parts: &BTreeSet<Number>, mounts: &str, swaps: &str, number: &dyn Fn(&str) -> Option<Number>) -> Result<(), String> {
    for l in mounts.lines() {
        // id parent major:minor root point options [tags] - type source options
        let w: Vec<&str> = l.split(' ').collect();
        let at = w.get(2).and_then(|n| n.split_once(':')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        let (Some(at), Some(point)) = (at, w.get(4)) else { return Err(format!("a line of mountinfo does not parse, so nobody knows what is mounted: {l:?}")) };
        let source = w.iter().skip(6).position(|x| *x == "-").and_then(|i| w.get(i + 8)).and_then(|s| number(s));
        if parts.contains(&at) || source.is_some_and(|s| parts.contains(&s)) {
            return Err(format!("it, or a part of it, is mounted at {}", point.replace("\\040", " ")));
        }
    }
    for l in swaps.lines().skip(1) {
        if l.split_whitespace().next().and_then(number).is_some_and(|s| parts.contains(&s)) {
            return Err("it, or a part of it, is in use as swap".into());
        }
    }
    Ok(())
}

/// What is on a disk, as far as its two ends tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
    /// Both ends are 0 throughout, or 0xFF: nothing was ever there, or it was erased.
    Nothing,
    /// A card of una-card, whole: what `resalt` takes.
    OurCard,
    /// Anything else, in words.
    Foreign(String),
}

/// How much of each end is looked at.
const END: u64 = 2048;

pub fn holds(dev: &mut dyn Block) -> Result<Holds, String> {
    let n = dev.sectors();
    let e = |e| format!("it cannot be read ({e})");
    let head = read_vec(dev, 0, END.min(n)).map_err(e)?;
    let tail = read_vec(dev, n - END.min(n), END.min(n)).map_err(e)?;
    let whole = |b: u8| head.iter().chain(&tail).all(|&c| c == b);
    if whole(0) || whole(0xFF) {
        return Ok(Holds::Nothing);
    }
    // Two draws, for one of them could be the very serial the card has.
    if [[1u8; salt::DRAW], [2; salt::DRAW]].iter().any(|d| salt::resalt(dev, d).is_ok()) {
        return Ok(Holds::OurCard);
    }
    let table = gpt::read_table_with(n, |lba, buf| dev.read(lba, buf).is_ok());
    let magic = |b: &[u8]| b.get(..8) == Some(b"EFI PART");
    Ok(Holds::Foreign(if let Ok(t) = table {
        let names: Vec<String> = t.entries.iter().map(|(_, e)| format!("{} ({}, {} MiB)", e.name_string(), gpt::type_name(&e.type_guid), amber_core::sectors_mib(e.sectors()))).collect();
        format!("a GPT that una-card did not write, with {} partitions: {}", names.len(), names.join(", "))
    } else if magic(&head[512..]) || magic(&tail[tail.len() - 512..]) || head.get(4096..).is_some_and(magic) {
        "a GPT that is damaged or of another sector size".into()
    } else if head[510..512] == [0x55, 0xAA] {
        "an MBR partition table, or a file system without one".into()
    } else {
        "data, and no partition table".into()
    }))
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;
