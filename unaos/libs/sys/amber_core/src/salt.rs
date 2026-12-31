// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SALT (SELFFAT-TWINS, LEDGER SR2191): what tells one written card from another of the same build. An image is a function
//! of its content; a card is not an image copy, and two of them in one machine must differ, or the kernel cannot say which
//! it booted from (it knows a volume by its FAT serial) and other systems take them for one disk (by the GUIDs).
//!
//! ONE draw of [`DRAW`] random bytes gives all of it: bytes 0..4 salt the FAT serial ([`serial`]), and 4..20, 20..36 and
//! 36..52 are the disk's and the two partitions' GUIDs, their version and variant bits set ([`guid`]). Where the bytes come
//! from is the caller's affair.
//!
//! [`resalt`] gives a card that was laid unsalted (a file, and then dd) its own identity in place. It is strict: the
//! table must be, byte for byte, the one [`gpt::Image::build`] lays for the entries it holds, those the two of the x86 card,
//! and p1's boot sector ours with an equal backup. It writes nothing itself; [`Resalted::write`] does. The table is encoded
//! by `gpt::Image` alone, here as everywhere.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::block::{Block, read_vec};
use crate::crc32::crc32;
use crate::fat32::BACKUP_BOOT_SECTOR;
use crate::fat32_format::FormatParams;
use crate::gpt::{self, ENTRIES, ENTRY_SIZE, Entry, Header, SECTOR};
use crate::plan::{PartKind, Plan};
use crate::plan_apply::SectorWrite;

/// Bytes of one draw.
pub const DRAW: usize = 4 + 3 * 16;
/// The names of the x86 card's two partitions.
pub const CARD_PARTS: [&str; 2] = ["UNAOS-ESP", "UNAOS-UNAFS"];
/// BS_VolID.
const SERIAL_AT: usize = 67;

/// The serial of a volume once salted: the CRC-32 of the old serial and the salt, both little-endian. Never 0, which the
/// kernel reads as "no serial". One rule for a volume laid salted and for one salted later.
pub fn serial(old: u32, salt: [u8; 4]) -> u32 {
    let mut b = [0u8; 8];
    b[..4].copy_from_slice(&old.to_le_bytes());
    b[4..].copy_from_slice(&salt);
    crc32(&b).max(1)
}

/// The FAT salt of a draw.
pub fn fat(draw: &[u8; DRAW]) -> [u8; 4] {
    [draw[0], draw[1], draw[2], draw[3]]
}

/// GUID `n` of a draw (0 the disk's, 1 and 2 the partitions'): RFC 9562 version 4, in the GPT's mixed-endian bytes.
pub fn guid(draw: &[u8; DRAW], n: usize) -> [u8; 16] {
    let mut g = [0u8; 16];
    g.copy_from_slice(&draw[4 + 16 * n..20 + 16 * n]);
    g[7] = g[7] & 0x0F | 0x40; // the high byte of the third field, which GPT stores little-endian
    g[8] = g[8] & 0x3F | 0x80;
    g
}

/// The GUIDs of a card's plan, from a draw.
pub fn plan(p: &mut Plan, draw: &[u8; DRAW]) {
    p.disk_guid = guid(draw, 0);
    for (i, part) in p.parts.iter_mut().enumerate().take(2) {
        part.guid = guid(draw, 1 + i);
    }
}

/// One field that moves.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Change {
    pub what: &'static str,
    pub old: String,
    pub new: String,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:<22} {} -> {}", self.what, self.old, self.new)
    }
}

/// A card's new identity, not yet written.
#[derive(Clone, Debug)]
pub struct Resalted {
    pub old_serial: u32,
    pub new_serial: u32,
    pub changes: Vec<Change>,
    /// In this order: the copies first, then what is read first.
    pub writes: Vec<SectorWrite>,
}

/// What the card on `dev` (which may be larger than the card) becomes with this draw. Refused by name, and nothing is
/// written in any case.
pub fn resalt(dev: &mut dyn Block, draw: &[u8; DRAW]) -> Result<Resalted, String> {
    let mut read = |lba: u64, sectors: u64, what: &str| read_vec(dev, lba, sectors).map_err(|e| format!("{what} cannot be read: {e}"));
    let first = read(1, 1, "the GPT header")?;
    // The card's own size, not the device's: the header says where its last sector is.
    let mut last = [0u8; 8];
    last.copy_from_slice(&first[32..40]);
    let total = u64::from_le_bytes(last).saturating_add(1);
    let h = Header::decode(&first, total).map_err(|e| format!("not a card of una-card: the primary GPT header: {e}"))?;
    if h.num_entries != ENTRIES || h.entry_size != ENTRY_SIZE || h.entries_lba != 2 {
        return Err("not a card of una-card: its GPT has another layout".into());
    }
    let raw = read(2, gpt::ARRAY_SECTORS, "the GPT entries")?;
    let entries = gpt::decode_array(&raw, &h).map_err(|e| format!("not a card of una-card: the GPT entries: {e}"))?;
    let kinds = [PartKind::Esp, PartKind::UnaFS];
    let ours = entries.len() == 2 && entries.iter().enumerate().all(|(i, (slot, e))| *slot as usize == i && e.type_guid == kinds[i].type_guid() && e.name_string() == CARD_PARTS[i]);
    if !ours {
        return Err("not a card of una-card: its partitions are not UNAOS-ESP and UNAOS-UNAFS alone".into());
    }
    let mut entries: Vec<Entry> = entries.into_iter().map(|(_, e)| e).collect();
    let bad = |e| format!("not a card of una-card: {e}");
    let was = gpt::Image::build(total, h.disk_guid, &entries).map_err(bad)?;
    for (lba, bytes) in was.writes() {
        if read(lba, (bytes.len() / SECTOR) as u64, "the GPT")? != bytes {
            return Err(format!("not a card of una-card, or one half written: sector {lba} of its GPT is not what its other half says"));
        }
    }

    let p1 = entries[0];
    let mut boot = read(p1.first_lba, 1, "p1's boot sector")?;
    let copy = read(p1.first_lba + BACKUP_BOOT_SECTOR as u64, 1, "p1's backup boot sector")?;
    let u32at = |o: usize| u32::from_le_bytes([boot[o], boot[o + 1], boot[o + 2], boot[o + 3]]);
    for (right, why) in [
        (boot[510..512] == [0x55, 0xAA] && &boot[82..90] == b"FAT32   ", "p1 is no FAT32 volume"),
        (&boot[3..11] == b"UNAOS   ", "p1 was not made by UnaOS (its OEM name)"),
        (boot[71..82] == FormatParams::label_from("UNAOS"), "p1 is not labelled UNAOS"),
        (u32at(28) as u64 == p1.first_lba && u32at(32) as u64 == p1.sectors(), "p1's boot sector is of another place or size"),
        (copy == boot, "p1's backup boot sector is not equal to the first"),
        (u32at(SERIAL_AT) != 0, "p1 has no serial"),
    ] {
        if !right {
            return Err(why.into());
        }
    }

    let old_serial = u32at(SERIAL_AT);
    let new_serial = serial(old_serial, fat(draw));
    if old_serial == new_serial {
        return Err("this draw gives the serial the card has: draw again".into());
    }
    boot[SERIAL_AT..SERIAL_AT + 4].copy_from_slice(&new_serial.to_le_bytes());
    let g = gpt::guid_string;
    let mut changes = Vec::new();
    let mut change = |what, old: String, new: String| changes.push(Change { what, old, new });
    change("FAT serial (2 copies)", format!("{old_serial:08x}"), format!("{new_serial:08x}"));
    change("disk GUID", g(&h.disk_guid), g(&guid(draw, 0)));
    for (i, what) in ["p1 GUID", "p2 GUID"].into_iter().enumerate() {
        change(what, g(&entries[i].unique_guid), g(&guid(draw, 1 + i)));
        entries[i].unique_guid = guid(draw, 1 + i);
    }
    let new = gpt::Image::build(total, guid(draw, 0), &entries).map_err(bad)?;
    let crc = |b: &[u8], at: usize| format!("{:08x}", u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
    for (what, a, b, at) in [
        ("primary header CRC", &was.primary, &new.primary, 16),
        ("primary entries CRC", &was.primary, &new.primary, 88),
        ("backup header CRC", &was.backup, &new.backup, 16),
        ("backup entries CRC", &was.backup, &new.backup, 88),
    ] {
        change(what, crc(a, at), crc(b, at));
    }
    let [_, primary, array, backup_array, backup] = new.writes();
    let mut writes = Vec::new();
    for ((lba, bytes), what) in [(backup_array, "backup entries"), (backup, "backup header"), (array, "primary entries"), (primary, "primary header")] {
        writes.push(SectorWrite::bytes(lba, what, bytes.to_vec()));
    }
    writes.push(SectorWrite::bytes(p1.first_lba + BACKUP_BOOT_SECTOR as u64, "p1's backup boot sector", boot.clone()));
    writes.push(SectorWrite::bytes(p1.first_lba, "p1's boot sector", boot));
    Ok(Resalted { old_serial, new_serial, changes, writes })
}

impl Resalted {
    /// Write it, read all of it back and compare. An error says what the card is now.
    pub fn write(&self, dev: &mut dyn Block) -> Result<(), String> {
        let state = |n: usize| {
            let names = |w: &[SectorWrite]| w.iter().map(|w| w.what).collect::<Vec<_>>().join(", ");
            match n {
                0 => String::from("nothing was written before it, but this write itself may have been begun: write the card's image again and then resalt it"),
                // The GPT is whole and new, p1 whole and old, unless this very write was begun.
                4 => String::from("the GPT is new and p1 still has its old serial: resalt the card again; if that is refused, write its image again first"),
                n => format!("HALF WRITTEN: new are {}; old are {}. Write the card's image again and then resalt it", names(&self.writes[..n]), names(&self.writes[n..])),
            }
        };
        for (n, w) in self.writes.iter().enumerate() {
            w.issue(dev).map_err(|e| format!("{} could not be written ({e}); {}", w.what, state(n)))?;
        }
        dev.flush().map_err(|e| format!("everything was written, but the device did not say that it holds it ({e}): write the card's image again and then resalt it"))?;
        for w in &self.writes {
            let back = read_vec(dev, w.lba, w.sectors()).map_err(|e| format!("everything was written, but {} cannot be read back ({e})", w.what))?;
            if back != w.data {
                return Err(format!("everything was written, but {} reads back differently: do not trust this device", w.what));
            }
        }
        Ok(())
    }
}
