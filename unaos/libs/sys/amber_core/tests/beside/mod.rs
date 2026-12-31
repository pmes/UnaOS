// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CARDBESIDE (LEDGER SR2241): disks that are not ours alone, for whoever reads a partition table: amber_core's tests, una-card's and
// the builder's take this one file. A disk with macOS on it has Apple's EFI system partition first, then its own volumes, and
// what UnaOS was installed as comes after. The bench's kernel took the first FAT partition for its own there; until then
// every disk our tests built had our partitions and no others, so nothing could show it.
//
// Made by the tree's own writers: gpt::Image, fat32_tree. The stranger's file system is FAT32 as another formatter leaves it:
// its own OEM name, label, serial and files. Of the APFS partition only the type is true.
#![allow(dead_code)]

use amber_core::block::{Block, MemBlock, Window};
use amber_core::fat32::BACKUP_BOOT_SECTOR;
use amber_core::fat32_format::FormatParams;
use amber_core::fat32_tree::Tree;
use amber_core::gpt::{self, Entry, ESP_TYPE, SECTOR, UNAFS_TYPE};

/// 7C3457EF-0000-11AA-AA11-00306543ECAC, as a GPT stores it.
pub const APFS_TYPE: [u8; 16] = [0xEF, 0x57, 0x34, 0x7C, 0, 0, 0xAA, 0x11, 0xAA, 0x11, 0, 0x30, 0x65, 0x43, 0xEC, 0xAC];
pub const DISK_GUID: [u8; 16] = *b"the disk of both";
const MIB: u64 = 2048;
/// Every FAT here: the least that FAT32 may be, and some.
pub const FAT_MIB: u64 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// "EFI System Partition": the stranger's, FAT32.
    TheirEsp,
    /// "Macintosh HD": APFS by its type.
    TheirVolume,
    /// UNAOS-ESP, as una-card writes it.
    OurEsp,
    /// UNAOS-UNAFS, with the bytes the caller gives.
    OurVolume,
    /// A second ESP of ours, under the same name and with other files.
    OurSecondEsp,
}
use Kind::*;

/// Theirs first, then ours: a laptop that had macOS on it.
pub const BESIDE_MACOS: [Kind; 4] = [TheirEsp, TheirVolume, OurEsp, OurVolume];
pub const OURS_FIRST: [Kind; 4] = [OurEsp, OurVolume, TheirEsp, TheirVolume];
pub const TWO_FATS_OF_OURS: [Kind; 3] = [OurEsp, OurVolume, OurSecondEsp];
pub const SECOND_FAT_FIRST: [Kind; 3] = [OurSecondEsp, OurEsp, OurVolume];

pub struct Disk {
    pub data: Vec<u8>,
    /// In slot order: what each is and where.
    pub parts: Vec<(Kind, Entry)>,
}

impl Disk {
    /// The bytes of one partition.
    pub fn of(&self, kind: Kind) -> &[u8] {
        let e = self.parts.iter().find(|p| p.0 == kind).unwrap().1;
        &self.data[e.first_lba as usize * SECTOR..(e.last_lba as usize + 1) * SECTOR]
    }
    pub fn first(&self, kind: Kind) -> u64 {
        self.parts.iter().find(|p| p.0 == kind).unwrap().1.first_lba
    }
}

/// A disk with these partitions in this order, from slot 0 and from 1 MiB; `volume`: what our UnaFS partition holds.
pub fn disk(kinds: &[Kind], volume: &[u8]) -> Disk {
    assert_eq!(gpt::guid_string(&ESP_TYPE).to_uppercase(), "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
    assert_eq!(gpt::guid_string(&APFS_TYPE).to_uppercase(), "7C3457EF-0000-11AA-AA11-00306543ECAC");
    let mut at = MIB;
    let mut parts = Vec::new();
    for (i, &k) in kinds.iter().enumerate() {
        let (ty, name, n) = match k {
            TheirEsp => (ESP_TYPE, "EFI System Partition", FAT_MIB * MIB),
            TheirVolume => (APFS_TYPE, "Macintosh HD", 3 * MIB),
            OurEsp | OurSecondEsp => (ESP_TYPE, "UNAOS-ESP", FAT_MIB * MIB),
            OurVolume => (UNAFS_TYPE, "UNAOS-UNAFS", (volume.len() / SECTOR) as u64),
        };
        parts.push((k, Entry::new(ty, [0x51 + i as u8 * 0x11; 16], at, at + n - 1, name)));
        at = (at + n).next_multiple_of(MIB);
    }
    let mut dev = MemBlock::new(at + MIB);
    let entries: Vec<Entry> = parts.iter().map(|p| p.1).collect();
    for (l, b) in gpt::Image::build(dev.sectors(), DISK_GUID, &entries).unwrap().writes() {
        dev.write(l, b).unwrap();
    }
    for (k, e) in &parts {
        let mut w = Window::new(&mut dev, e.first_lba, e.sectors()).unwrap();
        match k {
            TheirEsp => their_fat(&mut w, e.first_lba),
            TheirVolume => w.write(0, &[0xA5; 4096]).unwrap(),
            OurEsp => fat(&mut w, FormatParams::installer_esp(e.first_lba), &[("kernel.elf", 70_000), ("EFI/BOOT/BOOTX64.EFI", 900)]),
            OurSecondEsp => fat(&mut w, FormatParams::installer_esp(e.first_lba), &[("EFI/BOOT/BOOTX64.EFI", 901)]),
            OurVolume => w.write(0, volume).unwrap(),
        }
    }
    Disk { data: dev.data, parts }
}

fn fat(w: &mut Window, p: FormatParams, files: &[(&str, u64)]) {
    let mut t = Tree::new();
    for (i, (f, n)) in files.iter().enumerate() {
        t.file(f, *n, i + 1).unwrap();
    }
    t.plan(w.sectors(), &FormatParams { sectors_per_cluster: None, ..p }).unwrap().write(w, &mut |id, _, b| {
        b.fill(id as u8);
        true
    }).unwrap();
}

fn their_fat(w: &mut Window, first: u64) {
    fat(w, FormatParams::installer_esp(first), &[("EFI/APPLE/FIRMWARE/x.scap", 5000), ("EFI/BOOT/BOOTX64.EFI", 700)]);
    // As another's formatter signs it, in both boot sectors.
    for s in [0, BACKUP_BOOT_SECTOR as u64] {
        let mut b = [0u8; SECTOR];
        w.read(s, &mut b).unwrap();
        b[3..11].copy_from_slice(b"BSD  4.4");
        b[67..71].copy_from_slice(&0x6766_1234u32.to_le_bytes());
        b[71..82].copy_from_slice(b"EFI        ");
        w.write(s, &b).unwrap();
    }
    // The label stands once more, as the first entry of the root folder.
    let mut b = [0u8; SECTOR];
    let root = (0..w.sectors()).find(|&s| {
        w.read(s, &mut b).unwrap();
        &b[..12] == b"UNAOS      \x08"
    });
    b[..11].copy_from_slice(b"EFI        ");
    w.write(root.unwrap(), &b).unwrap();
}
