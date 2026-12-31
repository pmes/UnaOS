// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FAT32 CHECK (SELFFAT, LEDGER SR2163): read a whole FAT32 volume by the text of Microsoft's specification (fatgen103, by
//! its headings) and refuse it at the first thing that is not as the text has it. It is as strict as the strictest reader we
//! must please: a card's first reader is the machine's firmware, which we cannot run here. A volume another system has
//! used for years may fail it (a lost cluster, a stale FSInfo) and still be readable; this judges what WE lay.
//!
//! It shares names and field offsets with the writer and none of its decisions: every number is taken from the medium.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use crate::block::{Block, read_vec};
use crate::fat32_format::ATTR_VOLUME_ID;
use crate::fat32_tree::{ATTR_FOLDER, ATTR_LONG, ENTRY, FOLDER_MAX, UNIT_AT, folded, name_ok, short_char, short_sum};
use crate::gpt::SECTOR;

/// A file of the volume.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Found {
    pub path: String,
    pub short: String,
    pub size: u32,
    /// Its clusters, in order.
    pub clusters: Vec<u32>,
}

/// A volume that passed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Checked {
    pub files: Vec<Found>,
    pub folders: Vec<String>,
    pub label: [u8; 11],
    pub volume_id: u32,
    pub hidden: u32,
    pub sectors_per_cluster: u32,
    pub data_start: u32,
    pub clusters: u32,
    pub free: u32,
}

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

macro_rules! must {
    ($ok:expr, $($why:tt)*) => {
        if !$ok {
            return Err(alloc::format!($($why)*));
        }
    };
}

struct Volume {
    spc: u32,
    data: u32,
    clusters: u32,
    fat: Vec<u8>,
    seen: BTreeSet<u32>,
}

impl Volume {
    fn next(&self, c: u32) -> u32 {
        u32at(&self.fat, c as usize * 4) & 0x0FFF_FFFF
    }

    /// "FAT Data Structure": a chain, every cluster of it in the volume and in no other chain, closed by an end mark.
    fn chain(&mut self, what: &str, first: u32) -> Result<Vec<u32>, String> {
        let (mut v, mut c) = (Vec::new(), first);
        loop {
            must!((2..self.clusters + 2).contains(&c), "{what}: cluster {c} is outside the volume");
            must!(self.seen.insert(c), "{what}: cluster {c} is in two chains");
            v.push(c);
            c = self.next(c);
            if c >= 0x0FFF_FFF8 {
                return Ok(v);
            }
        }
    }

    fn read(&self, vol: &mut dyn Block, cluster: u32) -> Result<Vec<u8>, String> {
        read_vec(vol, self.data as u64 + (cluster as u64 - 2) * self.spc as u64, self.spc as u64).map_err(|e| alloc::format!("cluster {cluster}: {e}"))
    }
}

/// "FAT Directory Structure", the date format: a day that exists, or none.
fn date_ok(d: u16) -> bool {
    let (day, month) = (d & 31, (d >> 5) & 15);
    d == 0 || ((1..=31).contains(&day) && (1..=12).contains(&month))
}

/// Judge the whole of `vol`.
pub fn check(vol: &mut dyn Block) -> Result<Checked, String> {
    let io = |e: crate::block::BlockError| alloc::format!("{e}");
    let reserved = read_vec(vol, 0, 1).map_err(io)?;
    let b = &reserved[..];
    // "Boot Sector and BPB".
    must!(b[510..512] == [0x55, 0xAA], "boot sector: no 55 AA at byte 510");
    must!((b[0] == 0xEB && b[2] == 0x90) || b[0] == 0xE9, "BS_jmpBoot is no jump");
    must!(u16at(b, 11) == 512, "BPB_BytsPerSec {}", u16at(b, 11));
    let spc = b[13] as u32;
    must!(spc.is_power_of_two() && spc * 512 <= 32_768, "BPB_SecPerClus {spc}: not a power of two, or a cluster over 32 KiB");
    let rsvd = u16at(b, 14) as u32;
    must!(rsvd >= 9, "BPB_RsvdSecCnt {rsvd} does not hold the backup boot sectors");
    must!(b[16] == 2, "BPB_NumFATs {}", b[16]);
    must!(u16at(b, 17) == 0 && u16at(b, 19) == 0 && u16at(b, 22) == 0, "RootEntCnt, TotSec16 and FATSz16 are 0 on FAT32");
    let media = b[21];
    must!(media == 0xF0 || media >= 0xF8, "BPB_Media {media:#04x}");
    let total = u32at(b, 32);
    must!(total as u64 == vol.sectors(), "BPB_TotSec32 {total} of {} sectors", vol.sectors());
    let fat_sz = u32at(b, 36);
    must!(u16at(b, 40) == 0 && u16at(b, 42) == 0, "ExtFlags (both FATs live) and FSVer (0.0) are 0");
    let root = u32at(b, 44);
    must!(u16at(b, 48) == 1, "BPB_FSInfo {}", u16at(b, 48));
    must!(u16at(b, 50) == 6, "BPB_BkBootSec {}", u16at(b, 50));
    must!(b[52..64].iter().all(|&x| x == 0), "BPB_Reserved is not zero");
    must!(b[64] == 0x80 && b[65] == 0 && b[66] == 0x29, "DrvNum, Reserved1, BootSig");
    must!(&b[82..90] == b"FAT32   ", "BS_FilSysType");
    // "FAT Type Determination": the count of clusters alone says FAT32.
    let data = 2u64 * fat_sz as u64 + rsvd as u64;
    must!(fat_sz != 0 && data < total as u64, "no room for data after the FATs");
    let data = data as u32;
    let clusters = (total - data) / spc;
    must!((65_525..=0x0FFF_FFF4).contains(&clusters), "{clusters} clusters: a reader takes this for another FAT");
    must!((clusters as u64 + 2) * 4 <= fat_sz as u64 * 512, "the FAT is too short for {clusters} clusters");

    // "FAT32 FSInfo Sector Structure and Backup Boot Sector": three sectors, and their copy at 6.
    let r = read_vec(vol, 0, 9).map_err(io)?;
    must!(r[..3 * SECTOR] == r[6 * SECTOR..], "the backup boot sectors differ");
    let i = &r[SECTOR..2 * SECTOR];
    must!(u32at(i, 0) == 0x4161_5252 && u32at(i, 484) == 0x6141_7272 && u32at(i, 508) == 0xAA55_0000, "FSInfo signatures");
    must!(i[4..484].iter().chain(&i[496..508]).all(|&x| x == 0), "FSInfo reserved bytes");
    let (free, hint) = (u32at(i, 488), u32at(i, 492));

    // "FAT Data Structure".
    let fat = read_vec(vol, rsvd as u64, fat_sz as u64).map_err(io)?;
    must!(fat == read_vec(vol, (rsvd + fat_sz) as u64, fat_sz as u64).map_err(io)?, "the two FATs differ");
    must!(u32at(&fat, 0) == 0x0FFF_FF00 | media as u32, "FAT[0] {:#010x} does not hold the media byte", u32at(&fat, 0));
    must!(u32at(&fat, 4) == 0x0FFF_FFFF, "FAT[1] {:#010x}: not closed clean", u32at(&fat, 4));
    must!(fat[(clusters as usize + 2) * 4..].iter().all(|&x| x == 0), "FAT entries past the last cluster");

    let mut v = Volume { spc, data, clusters, fat, seen: BTreeSet::new() };
    let mut out = Checked { files: Vec::new(), folders: Vec::new(), label: [0; 11], volume_id: u32at(b, 67), hidden: u32at(b, 28), sectors_per_cluster: spc, data_start: data, clusters, free };
    out.label.copy_from_slice(&b[71..82]);
    // (path, own cluster, parent's cluster as `..` says it)
    let mut open = alloc::vec![(String::new(), root, 0u32)];
    let mut labels = 0;
    while let Some((path, first, parent)) = open.pop() {
        let at = if path.is_empty() { "the root folder" } else { &path };
        let mut d = Vec::new();
        for c in v.chain(at, first)? {
            d.extend(v.read(vol, c)?);
            must!(d.len() <= FOLDER_MAX, "{at}: longer than 65,536 entries");
        }
        let mut long: Option<(u8, u8, Vec<u16>)> = None; // slots still to come, checksum, units so far
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut ended = false;
        for (n, e) in d.chunks_exact(ENTRY).enumerate() {
            if ended || e[0] == 0 {
                must!(e.iter().all(|&x| x == 0), "{at}: entry {n} after the end of the folder");
                ended = true;
                continue;
            }
            must!(e[0] != 0xE5, "{at}: a deleted entry");
            // "FAT Long Directory Entries".
            if e[11] == ATTR_LONG {
                must!(e[12] == 0 && u16at(e, 26) == 0, "{at}: entry {n}: LDIR_Type and LDIR_FstClusLO are 0");
                let units: Vec<u16> = UNIT_AT.iter().map(|&o| u16at(e, o)).collect();
                let order = e[0] & 0x3F;
                let (mut had, last) = match long.take() {
                    None => (Vec::new(), true),
                    Some((left, sum, had)) => {
                        must!(order == left && e[13] == sum, "{at}: entry {n}: a long name's slot out of its order, or of another name");
                        (had, false)
                    }
                };
                must!((e[0] & 0x40 != 0) == last && (1..=20).contains(&order), "{at}: entry {n}: long-name order {:#04x}", e[0]);
                let end = units.iter().position(|&u| u == 0).unwrap_or(13);
                must!(end > 0 && (end == 13 || last) && units[(end + 1).min(13)..].iter().all(|&u| u == 0xFFFF), "{at}: entry {n}: a long name's end");
                had.splice(0..0, units[..end].iter().copied());
                long = Some((order - 1, e[13], had));
                continue;
            }
            // "FAT Directory Structure".
            must!(e[11] & 0xC0 == 0 && e[12] == 0, "{at}: entry {n}: reserved bits set");
            must!([16, 18, 24].iter().all(|&o| date_ok(u16at(e, o))), "{at}: entry {n}: a date that is none");
            let cluster = (u16at(e, 20) as u32) << 16 | u16at(e, 26) as u32;
            let size = u32at(e, 28);
            if e[11] & ATTR_VOLUME_ID != 0 {
                must!(path.is_empty() && e[11] == ATTR_VOLUME_ID && cluster == 0 && size == 0 && long.is_none(), "{at}: a volume label where none may be");
                must!(e[..11] == out.label, "the root folder's label is not the boot sector's");
                labels += 1;
                continue;
            }
            let folder = e[11] & ATTR_FOLDER != 0;
            must!(!folder || size == 0, "{at}: entry {n}: a folder with a size");
            if !path.is_empty() && n < 2 {
                let (dots, to) = if n == 0 { (b".          ", first) } else { (b"..         ", parent) };
                must!(&e[..11] == dots && folder && cluster == to && long.is_none(), "{path}: its first two entries are not . and ..");
                continue;
            }
            for part in [&e[..8], &e[8..11]] {
                let len = part.iter().position(|&c| c == b' ').unwrap_or(part.len());
                must!(part[..len].iter().all(|&c| short_char(c)) && part[len..].iter().all(|&c| c == b' '), "{at}: entry {n}: short name {:?}", String::from_utf8_lossy(&e[..11]));
            }
            must!(e[0] != b' ', "{at}: entry {n}: an empty short name");
            let trim = |s: &[u8]| String::from_utf8_lossy(s).trim_end().to_ascii_uppercase();
            let (base, ext) = (trim(&e[..8]), trim(&e[8..11]));
            let short = if ext.is_empty() { base } else { alloc::format!("{base}.{ext}") };
            let name = match long.take() {
                None => short.clone(),
                Some((left, sum, units)) => {
                    must!(left == 0 && sum == short_sum(&e[..11]), "{at}: {short}: the long name before it is another's");
                    String::from_utf16(&units).map_err(|_| alloc::format!("{at}: {short}: the long name is no UTF-16"))?
                }
            };
            must!(name_ok(&name), "{at}: {name:?} is no name");
            must!(names.insert(folded(&name)) && (folded(&name) == short || names.insert(short.clone())), "{at}: {name} is there twice");
            let full = if path.is_empty() { name } else { alloc::format!("{path}/{name}") };
            if folder {
                open.push((full.clone(), cluster, if path.is_empty() { 0 } else { first }));
                out.folders.push(full);
                continue;
            }
            must!((size == 0) == (cluster == 0), "{full}: size {size} at cluster {cluster}");
            let chain = if size == 0 { Vec::new() } else { v.chain(&full, cluster)? };
            must!(chain.len() as u64 == (size as u64).div_ceil(spc as u64 * 512), "{full}: {size} bytes in {} clusters", chain.len());
            out.files.push(Found { path: full, short, size, clusters: chain });
        }
        must!(long.is_none(), "{at}: a long name without its entry");
        must!(path.is_empty() || d[ENTRY] != 0, "{path}: no . and ..");
    }
    must!(labels <= 1, "{labels} volume labels");
    let used = (2..clusters + 2).filter(|&c| v.next(c) != 0).count();
    must!(used == v.seen.len(), "{} clusters are in use and in no file", used - v.seen.len());
    must!(free == clusters - used as u32, "FSI_Free_Count {free} of {}", clusters - used as u32);
    must!(if free == 0 { hint == u32::MAX } else { (2..clusters + 2).contains(&hint) && v.next(hint) == 0 }, "FSI_Nxt_Free {hint}");
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    out.folders.sort();
    Ok(out)
}

impl Checked {
    /// The bytes of a file, piece by piece.
    pub fn read(&self, vol: &mut dyn Block, f: &Found, take: &mut dyn FnMut(&[u8])) -> Result<(), String> {
        let mut left = f.size as usize;
        for &c in &f.clusters {
            let at = self.data_start as u64 + (c as u64 - 2) * self.sectors_per_cluster as u64;
            let d = read_vec(vol, at, self.sectors_per_cluster as u64).map_err(|e| alloc::format!("{}: {e}", f.path))?;
            let n = left.min(d.len());
            take(&d[..n]);
            left -= n;
        }
        Ok(())
    }
}
