// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FAT32 TREE (SELFFAT, LEDGER SR2163): a whole FAT32 volume with folders and files in it, written through a [`Block`].
//! The layout is [`crate::fat32_format`]'s; this module puts a tree into it.
//!
//! [`Tree`] takes paths, sizes and a number per file. [`Tree::plan`] places everything (or refuses by name) before a
//! sector is touched; [`Planned::write`] then lays it, asking the caller for each file's bytes by its number. Folders
//! come first, then the files, each in ONE run of clusters. Nothing in it reads a clock or the order of the calls: the
//! same files give the same volume, byte for byte. The volume serial is the CRC-32 of the content, because the loader and
//! the kernel tell one FAT volume from another by it. Every date is the one the caller gives ([`Tree::date`]); it is no part of
//! the content, so it moves the date fields and nothing else.
//!
//! Microsoft's "FAT32 File System Specification" (fatgen103) is cited by its headings: "FAT Directory Structure" (the
//! 32-byte entry, `.` and `..`, the upper-case 8.3 name), "FAT Long Directory Entries" (the 13-unit slots, last first,
//! and their checksum), "The Basis-Name Generation Algorithm" and "The Numeric-Tail Generation Algorithm" (NAME~1).
//! What is written is read back and judged by [`crate::fat32_check`].

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::block::{Block, BlockError};
use crate::crc32::Crc32;
use crate::fat32::{BACKUP_BOOT_SECTOR, BACKUP_FSINFO_SECTOR, FSINFO_SECTOR, FatError, NUM_FATS, ROOT_CLUSTER};
use crate::fat32_format::{self, ATTR_VOLUME_ID, FormatError, FormatParams, Geometry};
use crate::gpt::SECTOR;

pub(crate) const ATTR_FOLDER: u8 = 0x10;
pub(crate) const ATTR_FILE: u8 = 0x20;
pub(crate) const ATTR_LONG: u8 = 0x0F;
pub(crate) const ENTRY: usize = 32;
/// Time and date of an entry where the caller gives none: 1980-01-01 00:00, the first FAT can hold.
const NO_DATE: Stamp = Stamp { time: 0, date: 0x0021 };
/// "Notes Relating to FAT Directories": a folder is at most 65,536 entries long.
pub(crate) const FOLDER_MAX: usize = 65_536 * ENTRY;
/// Bytes asked of the caller at once.
const PIECE: usize = 1 << 20;

/// Why a tree cannot be laid.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TreeError {
    /// A name FAT cannot hold.
    BadName(String),
    /// 4 GiB or more.
    TooLarge(String),
    /// More than 65,536 entries.
    FolderTooLarge(String),
    /// One name for a file and a folder.
    FileAndFolder(String),
    /// More clusters needed than the volume has.
    Full { need: u64, have: u64 },
    /// The volume cannot be FAT32.
    Fat(FatError),
    Block(BlockError),
    /// The caller could not give a file's bytes.
    Unread(String),
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TreeError::BadName(p) => write!(f, "{p:?}: FAT cannot hold this name"),
            TreeError::TooLarge(p) => write!(f, "{p}: FAT32 holds no file of 4 GiB or more"),
            TreeError::FolderTooLarge(p) => write!(f, "{p:?}: more than 65,536 entries in a folder"),
            TreeError::FileAndFolder(p) => write!(f, "{p}: a file and a folder of one name"),
            TreeError::Full { need, have } => write!(f, "the volume is too small: {need} clusters needed, {have} there"),
            TreeError::Fat(e) => write!(f, "{e}"),
            TreeError::Block(e) => write!(f, "{e}"),
            TreeError::Unread(p) => write!(f, "{p}: its bytes could not be read, or are not as many as before"),
        }
    }
}

enum What {
    Folder(BTreeMap<String, Node>),
    File { size: u32, id: usize },
}

struct Node {
    name: String,
    what: What,
}

/// Folders and files to lay, by path. Names match as FAT matches them: `EFI` and `efi` are one folder.
pub struct Tree {
    root: BTreeMap<String, Node>,
    stamp: Stamp,
    salt: Option<[u8; 4]>,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

/// The form names are compared in ("Name Matching": case is ignored).
pub(crate) fn folded(name: &str) -> String {
    name.chars().flat_map(char::to_uppercase).collect()
}

/// "Long Directory Entries", name limits: 255 UTF-16 units; no control character and none of `"*/:<>?\|`; no closing dot
/// or space (which readers drop).
pub(crate) fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.encode_utf16().count() <= 255 && !name.ends_with(['.', ' ']) && !name.chars().any(|c| c < ' ' || c == '\u{7f}' || "\"*/:<>?\\|".contains(c))
}

/// A character of a short name ("FAT Directory Structure", DIR_Name), upper case only.
pub(crate) fn short_char(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || b"$%'-_@~`!(){}^#&".contains(&c)
}

/// The 11 bytes of a name that IS 8.3 once in upper case.
fn plain_short(name: &str) -> Option<[u8; 11]> {
    let (base, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    if base.is_empty() || base.len() > 8 || ext.len() > 3 || (ext.is_empty() && name.contains('.')) {
        return None;
    }
    let mut s = [b' '; 11];
    for (slot, c) in s[..8].iter_mut().zip(base.bytes()) {
        *slot = c.to_ascii_uppercase();
    }
    for (slot, c) in s[8..].iter_mut().zip(ext.bytes()) {
        *slot = c.to_ascii_uppercase();
    }
    let fits = s.iter().enumerate().all(|(i, &c)| short_char(c) || (c == b' ' && (if i < 8 { i >= base.len() } else { i - 8 >= ext.len() })));
    fits.then_some(s)
}

/// The basis name and the first free numeric tail.
fn tailed_short(name: &str, taken: &BTreeSet<[u8; 11]>) -> [u8; 11] {
    let clean = |s: &str| -> Vec<u8> {
        s.chars().filter(|c| !matches!(c, ' ' | '.')).map(|c| if c.is_ascii() && short_char(c.to_ascii_uppercase() as u8) { c.to_ascii_uppercase() as u8 } else { b'_' }).collect()
    };
    let name = name.trim_start_matches('.');
    let (base, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let (base, ext) = (clean(base), clean(ext));
    let mut n = 1u32;
    loop {
        let tail = alloc::format!("~{n}");
        let keep = base.len().min(8 - tail.len());
        let mut s = [b' '; 11];
        s[..keep].copy_from_slice(&base[..keep]);
        s[keep..keep + tail.len()].copy_from_slice(tail.as_bytes());
        for (slot, c) in s[8..].iter_mut().zip(&ext) {
            *slot = *c;
        }
        if !taken.contains(&s) {
            return s;
        }
        n += 1; // at most 65,536 names in a folder: the tail never passes six digits
    }
}

/// "Long Directory Entries", ChkSum.
pub(crate) fn short_sum(short: &[u8]) -> u8 {
    short.iter().fold(0u8, |s, &c| s.rotate_right(1).wrapping_add(c))
}

/// Where the 13 units of a long-name slot stand.
pub(crate) const UNIT_AT: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// The slots of a long name, last piece first.
fn long_slots(name: &str, short: &[u8; 11], out: &mut Vec<u8>) {
    let units: Vec<u16> = name.encode_utf16().collect();
    let count = units.len().div_ceil(13);
    for n in (0..count).rev() {
        let mut e = [0u8; ENTRY];
        e[0] = (n + 1) as u8 | if n + 1 == count { 0x40 } else { 0 };
        e[11] = ATTR_LONG;
        e[13] = short_sum(short);
        for (i, at) in UNIT_AT.iter().enumerate() {
            // A name that ends inside a slot is closed by one zero, then 0xFFFF.
            let u = match units.len().checked_sub(n * 13 + i) {
                Some(1..) => units[n * 13 + i],
                Some(0) => 0,
                None => 0xFFFF,
            };
            e[*at..at + 2].copy_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&e);
    }
}

/// "FAT Directory Structure", the time format (two seconds to a step) and the date format (years from 1980).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Stamp {
    time: u16,
    date: u16,
}

impl Stamp {
    /// Seconds since 1970, UTC. Before 1980 and past 2107 it is the first or the last moment FAT can hold.
    fn of(unix: u64) -> Stamp {
        let (days, s) = (unix / 86_400, unix % 86_400);
        // The civil date by eras of 400 years that begin on a 1st of March (Howard Hinnant's civil_from_days).
        let z = days + 719_468;
        let (era, doe) = (z / 146_097, z % 146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let m = (5 * doy + 2) / 153;
        let (day, month) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
        match (yoe + era * 400 + (month <= 2) as u64).checked_sub(1980) {
            None => NO_DATE,
            Some(128..) => Stamp { time: 23 << 11 | 59 << 5 | 29, date: 127 << 9 | 12 << 5 | 31 },
            Some(y) => Stamp { time: ((s / 3600) << 11 | (s / 60 % 60) << 5 | s % 60 / 2) as u16, date: (y << 9 | month << 5 | day) as u16 },
        }
    }

    /// Into every entry of a folder's image. A long-name slot has no dates, and of a label's only the last write is defined.
    fn into(self, image: &mut [u8]) {
        for e in image.chunks_exact_mut(ENTRY).take_while(|e| e[0] != 0).filter(|e| e[11] != ATTR_LONG) {
            let all = [(22, self.time), (24, self.date), (14, self.time), (16, self.date), (18, self.date)];
            for (at, v) in &all[..if e[11] == ATTR_VOLUME_ID { 2 } else { 5 }] {
                e[*at..at + 2].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
}

fn entry(short: &[u8; 11], attr: u8, cluster: u32, size: u32) -> [u8; ENTRY] {
    let mut e = [0u8; ENTRY];
    e[..11].copy_from_slice(short);
    e[11] = attr;
    e[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    e[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    e[28..32].copy_from_slice(&size.to_le_bytes());
    e
}

impl Tree {
    pub fn new() -> Self {
        Self { root: BTreeMap::new(), stamp: NO_DATE, salt: None }
    }

    /// The date of everything on the volume, in seconds since 1970, UTC. Without one it is 1980-01-01.
    pub fn date(&mut self, unix: u64) {
        self.stamp = Stamp::of(unix);
    }

    /// Mix a salt into the serial ([`crate::salt::serial`]), for a volume that is written to a device and not to a file.
    pub fn salt(&mut self, salt: [u8; 4]) {
        self.salt = Some(salt);
    }

    /// The map a path's last name goes into, its folders made on the way.
    fn folder_of(&mut self, path: &str) -> Result<(&mut BTreeMap<String, Node>, String), TreeError> {
        let mut at = &mut self.root;
        let (folders, name) = path.rsplit_once('/').map_or((None, path), |(f, n)| (Some(f), n));
        for part in folders.into_iter().flat_map(|f| f.split('/')) {
            if !name_ok(part) {
                return Err(TreeError::BadName(path.into()));
            }
            let n = at.entry(folded(part)).or_insert_with(|| Node { name: part.into(), what: What::Folder(BTreeMap::new()) });
            at = match &mut n.what {
                What::Folder(m) => m,
                What::File { .. } => return Err(TreeError::FileAndFolder(path.into())),
            };
        }
        if !name_ok(name) {
            return Err(TreeError::BadName(path.into()));
        }
        Ok((at, name.into()))
    }

    /// A folder (and the ones above it).
    pub fn folder(&mut self, path: &str) -> Result<(), TreeError> {
        let (at, name) = self.folder_of(path)?;
        match at.entry(folded(&name)).or_insert(Node { name, what: What::Folder(BTreeMap::new()) }).what {
            What::Folder(_) => Ok(()),
            What::File { .. } => Err(TreeError::FileAndFolder(path.into())),
        }
    }

    /// A file of `size` bytes, called `id` when its bytes are asked for. A file already at `path` is replaced.
    pub fn file(&mut self, path: &str, size: u64, id: usize) -> Result<(), TreeError> {
        let size = u32::try_from(size).map_err(|_| TreeError::TooLarge(path.into()))?;
        let (at, name) = self.folder_of(path)?;
        if let Some(Node { what: What::Folder(_), .. }) = at.get(&folded(&name)) {
            return Err(TreeError::FileAndFolder(path.into()));
        }
        at.insert(folded(&name), Node { name, what: What::File { size, id } });
        Ok(())
    }

    /// Place the tree on a volume of `sectors` sectors. `p.volume_id` is not used: the serial is the content's.
    pub fn plan(&self, sectors: u64, p: &FormatParams) -> Result<Planned, TreeError> {
        let spc = p.sectors_per_cluster.unwrap_or_else(|| fat32_format::default_spc(sectors));
        let g = Geometry::new(sectors, spc).map_err(TreeError::Fat)?;
        let bytes = spc as u64 * SECTOR as u64;
        let mut out = Planned { g, p: *p, stamp: self.stamp, salt: self.salt, folders: Vec::new(), files: Vec::new(), next: ROOT_CLUSTER };

        // Folders breadth first: each one's clusters are known from its names alone, its image once its children are placed.
        struct Open<'a> {
            path: String,
            parent: u32,
            map: &'a BTreeMap<String, Node>,
            first: u32,
            shorts: Vec<([u8; 11], bool)>,
            len: usize,
        }
        let mut need = 0u64;
        let mut open: Vec<Open> = Vec::new();
        let mut waiting = alloc::vec![(String::new(), 0usize, &self.root)];
        let mut i = 0;
        while i < waiting.len() {
            let (path, parent, map) = (waiting[i].0.clone(), waiting[i].1, waiting[i].2);
            let shorts = shorts(map);
            // The label in the root, `.` and `..` elsewhere; then the names with their long slots.
            let own = if i == 0 { 1 } else { 2 };
            let len = ENTRY * (own + map.values().zip(&shorts).map(|(n, (_, long))| 1 + if *long { n.name.encode_utf16().count().div_ceil(13) } else { 0 }).sum::<usize>());
            if len > FOLDER_MAX {
                return Err(TreeError::FolderTooLarge(path));
            }
            let first = out.take(len as u64, bytes, &mut need);
            for n in map.values() {
                if let What::Folder(m) = &n.what {
                    waiting.push((join(&path, &n.name), i, m));
                }
            }
            let parent = if parent == 0 { 0 } else { open[parent].first }; // `..` of a folder in the root says 0
            open.push(Open { path, parent, map, first, shorts, len });
            i += 1;
        }
        let mut below = 1; // the folders inside folders, in the order they were queued
        for o in &open {
            let mut image = Vec::with_capacity(o.len.next_multiple_of(bytes as usize));
            if o.first == ROOT_CLUSTER {
                image.extend_from_slice(&entry(&p.label, ATTR_VOLUME_ID, 0, 0));
            } else {
                image.extend_from_slice(&entry(b".          ", ATTR_FOLDER, o.first, 0));
                image.extend_from_slice(&entry(b"..         ", ATTR_FOLDER, o.parent, 0));
            }
            for (n, (short, long)) in o.map.values().zip(&o.shorts) {
                if *long {
                    long_slots(&n.name, short, &mut image);
                }
                let (attr, first, size) = match &n.what {
                    What::Folder(_) => {
                        below += 1;
                        (ATTR_FOLDER, open[below - 1].first, 0)
                    }
                    What::File { size, id } => {
                        let first = if *size == 0 { 0 } else { out.take(*size as u64, bytes, &mut need) };
                        out.files.push(Placed { path: join(&o.path, &n.name), id: *id, size: *size, first });
                        (ATTR_FILE, first, *size)
                    }
                };
                image.extend_from_slice(&entry(short, attr, first, size));
            }
            image.resize(o.len.next_multiple_of(bytes as usize), 0);
            NO_DATE.into(&mut image); // as the serial is made of it
            out.folders.push((o.first, image));
        }
        if need > g.count_of_clusters as u64 {
            return Err(TreeError::Full { need, have: g.count_of_clusters as u64 });
        }
        Ok(out)
    }
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { alloc::format!("{folder}/{name}") }
}

/// The short name of every child, and whether it needs its long name beside it.
fn shorts(map: &BTreeMap<String, Node>) -> Vec<([u8; 11], bool)> {
    let plain: Vec<_> = map.values().map(|n| plain_short(&n.name)).collect();
    let mut taken: BTreeSet<[u8; 11]> = plain.iter().flatten().copied().collect();
    map.values()
        .zip(plain)
        .map(|(n, s)| match s {
            // `kernel.elf` is KERNEL.ELF to a reader of short names and itself to the others.
            Some(s) => (s, n.name.bytes().any(|c| c.is_ascii_lowercase())),
            None => {
                let s = tailed_short(&n.name, &taken);
                taken.insert(s);
                (s, true)
            }
        })
        .collect()
}

struct Placed {
    path: String,
    id: usize,
    size: u32,
    first: u32,
}

/// A tree with a place for everything.
pub struct Planned {
    g: Geometry,
    p: FormatParams,
    stamp: Stamp,
    salt: Option<[u8; 4]>,
    /// First cluster and whole-cluster image.
    folders: Vec<(u32, Vec<u8>)>,
    files: Vec<Placed>,
    next: u32,
}

/// What was laid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Laid {
    pub geometry: Geometry,
    pub volume_id: u32,
    pub free_clusters: u32,
}

impl Planned {
    /// The next run, for `len` bytes. Past the end of the volume only `need` counts on; the plan is then refused.
    fn take(&mut self, len: u64, cluster: u64, need: &mut u64) -> u32 {
        let n = len.div_ceil(cluster);
        let first = self.next;
        *need += n;
        self.next = u32::try_from(first as u64 + n).unwrap_or(u32::MAX);
        first
    }

    /// Lay the volume on the whole of `vol` (a [`crate::block::Window`] for a partition) and flush it. `read` fills the
    /// buffer from file `id` at a byte offset, or answers false.
    pub fn write(&self, vol: &mut dyn Block, read: &mut dyn FnMut(usize, u64, &mut [u8]) -> bool) -> Result<Laid, TreeError> {
        let blk = TreeError::Block;
        let g = &self.g;
        if vol.sectors() != g.tot_sec as u64 {
            return Err(blk(BlockError::OutOfRange));
        }
        fat32_format::format(vol, &self.p).map_err(|e| match e {
            FormatError::Fat(e) => TreeError::Fat(e),
            FormatError::Block(e) => blk(e),
        })?;
        let cluster = g.spc as usize * SECTOR;
        let mut fat = alloc::vec![0u8; (self.next as usize * 4).next_multiple_of(SECTOR)];
        fat[..SECTOR].copy_from_slice(&crate::fat32::fat0());
        let mut chain = |first: u32, bytes: u64| {
            let n = bytes.div_ceil(cluster as u64) as u32;
            for c in first..first + n {
                let v = if c + 1 == first + n { 0x0FFF_FFFF } else { c + 1 };
                fat[c as usize * 4..][..4].copy_from_slice(&v.to_le_bytes());
            }
        };

        let mut content = Crc32::new();
        for (first, image) in &self.folders {
            chain(*first, image.len() as u64);
            content.update(image);
            let mut dated = image.clone();
            self.stamp.into(&mut dated);
            vol.write(g.cluster_sector(*first) as u64, &dated).map_err(blk)?;
        }
        let mut buf = alloc::vec![0u8; PIECE];
        for f in self.files.iter().filter(|f| f.size > 0) {
            chain(f.first, f.size as u64);
            let mut at = 0u64;
            while at < f.size as u64 {
                let n = (f.size as u64 - at).min(PIECE as u64) as usize;
                if !read(f.id, at, &mut buf[..n]) {
                    return Err(TreeError::Unread(f.path.clone()));
                }
                content.update(&buf[..n]);
                // The rest of the last cluster is zero: nothing of an older medium shows, and the bytes are always the same.
                let whole = n.next_multiple_of(cluster);
                buf[n..whole].fill(0);
                vol.write(g.cluster_sector(f.first) as u64 + at / SECTOR as u64, &buf[..whole]).map_err(blk)?;
                at += n as u64;
            }
        }
        for n in 0..NUM_FATS {
            vol.write((g.fat_start + n * g.fat_sz) as u64, &fat).map_err(blk)?;
        }

        let free = g.count_of_clusters + ROOT_CLUSTER - self.next;
        let mut info = fat32_format::fsinfo(g);
        info[488..492].copy_from_slice(&free.to_le_bytes());
        // "FSInfo", FSI_Nxt_Free: a full volume has no next free cluster.
        info[492..496].copy_from_slice(&if free == 0 { u32::MAX } else { self.next }.to_le_bytes());
        let own = content.finish().max(1); // the kernel reads 0 as "no serial"
        let volume_id = self.salt.map_or(own, |s| crate::salt::serial(own, s));
        let boot = fat32_format::boot_sector(g, &FormatParams { volume_id, ..self.p });
        for (sector, bytes) in [(FSINFO_SECTOR, &info), (BACKUP_FSINFO_SECTOR, &info), (BACKUP_BOOT_SECTOR, &boot), (0, &boot)] {
            vol.write(sector as u64, bytes).map_err(blk)?;
        }
        vol.flush().map_err(blk)?;
        Ok(Laid { geometry: *g, volume_id, free_clusters: free })
    }
}
