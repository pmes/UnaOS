// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Test support for fatswap_core (FATCHAINSWAP, SR1300): a RAM FAT32 image, a `ChainVolume` over it
//! that counts every sector write and can cut, fail, answer Busy or hold writes in a volatile cache,
//! the landings of that cache, and an INDEPENDENT checker that reads the image with its own BPB parse.
//!
//! The image is laid by amber_core's FAT32 formatter (`fat32_format::writes`, one sector per cluster,
//! the smallest FAT32 it allows) onto a SPARSE sector map: an absent sector reads as zeros, so a
//! clone per case costs the populated sectors only.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use amber_core::fat32_format::{self, FormatParams};
use fatswap_core::{BarrierKind, ChainVolume, EntryFacts, EntryVolume, Fault, Lookup, Publish, PublishNew, Stage, SECTOR};

pub type Sector = [u8; SECTOR];

/// A sparse image: volume-relative LBA -> sector; absent = zeros.
#[derive(Clone, Default)]
pub struct Img {
    pub s: BTreeMap<u64, Sector>,
}

impl Img {
    pub fn get(&self, lba: u64) -> Sector {
        self.s.get(&lba).copied().unwrap_or([0u8; SECTOR])
    }
    pub fn put(&mut self, lba: u64, d: Sector) {
        if d.iter().all(|&b| b == 0) {
            self.s.remove(&lba);
        } else {
            self.s.insert(lba, d);
        }
    }
}

pub const VOLUME_SECTORS: u64 = 66_600;
pub const EOC: u32 = 0x0FFF_FFFF;

/// The geometry the DEVICE side uses (taken from the formatter). The checker does not use it.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub fat_start: u64,
    pub fat_sz: u64,
    pub data_start: u64,
    pub count: u32,
    pub spc: u64,
}

impl Geo {
    pub fn cluster_lba(&self, c: u32) -> u64 {
        self.data_start + (c as u64 - 2) * self.spc
    }
    pub fn cluster_bytes(&self) -> u32 {
        (self.spc as usize * SECTOR) as u32
    }
}

/// A directory slot: (sector LBA, byte offset of the 32-byte 8.3 entry).
pub type Slot = (u64, usize);

/// A freshly formatted volume.
pub fn format() -> (Img, Geo) {
    let p = FormatParams { label: *b"SWAPTEST   ", volume_id: 0x5357_4150, sectors_per_cluster: Some(1), hidden: 0 };
    let (g, ws) = fat32_format::writes(VOLUME_SECTORS, &p).expect("format");
    let mut img = Img::default();
    for w in ws {
        if w.zeros > 0 {
            continue; // absent = zero on a fresh map
        }
        for (i, ch) in w.data.chunks(SECTOR).enumerate() {
            let mut s = [0u8; SECTOR];
            s[..ch.len()].copy_from_slice(ch);
            img.put(w.lba + i as u64, s);
        }
    }
    let geo = Geo {
        fat_start: g.fat_start as u64,
        fat_sz: g.fat_sz as u64,
        data_start: g.data_start as u64,
        count: g.count_of_clusters,
        spc: g.spc as u64,
    };
    (img, geo)
}

fn fat_get(img: &Img, geo: &Geo, copy: u64, c: u32) -> u32 {
    let off = c as u64 * 4;
    let s = img.get(geo.fat_start + copy * geo.fat_sz + off / SECTOR as u64);
    let w = (off % SECTOR as u64) as usize;
    u32::from_le_bytes(s[w..w + 4].try_into().unwrap()) & 0x0FFF_FFFF
}

/// A deterministic byte pattern.
pub fn pattern(seed: u32, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// Lay a file directly on the image (setup only, not counted): FAT entries in both copies, data,
/// and a root 8.3 entry in the first free slot of the root cluster. `clusters` must be free.
pub fn lay_file(img: &mut Img, geo: &Geo, name: &[u8; 11], clusters: &[u32], bytes: &[u8]) -> Slot {
    let cb = geo.cluster_bytes() as usize;
    assert_eq!(clusters.len(), bytes.len().div_ceil(cb));
    set_chain(img, geo, clusters);
    for (i, &c) in clusters.iter().enumerate() {
        for s in 0..geo.spc {
            let at = i * cb + s as usize * SECTOR;
            let mut sec = [0u8; SECTOR];
            if at < bytes.len() {
                let n = (bytes.len() - at).min(SECTOR);
                sec[..n].copy_from_slice(&bytes[at..at + n]);
            }
            img.put(geo.cluster_lba(c) + s, sec);
        }
    }
    let root = geo.cluster_lba(2);
    let mut sec = img.get(root);
    let slot = (0..SECTOR / 32).find(|&i| sec[i * 32] == 0 || sec[i * 32] == 0xE5).expect("root slot");
    let o = slot * 32;
    let first = clusters.first().copied().unwrap_or(0);
    sec[o..o + 32].fill(0);
    sec[o..o + 11].copy_from_slice(name);
    sec[o + 11] = 0x20;
    sec[o + 20..o + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    sec[o + 26..o + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
    sec[o + 28..o + 32].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    img.put(root, sec);
    (root, o)
}

/// Chain `clusters` in order, EOC on the last, in both FAT copies (setup only).
pub fn set_chain(img: &mut Img, geo: &Geo, clusters: &[u32]) {
    for (i, &c) in clusters.iter().enumerate() {
        let v = clusters.get(i + 1).copied().unwrap_or(EOC);
        for copy in 0..2 {
            let off = c as u64 * 4;
            let lba = geo.fat_start + copy * geo.fat_sz + off / SECTOR as u64;
            let mut s = img.get(lba);
            let w = (off % SECTOR as u64) as usize;
            s[w..w + 4].copy_from_slice(&v.to_le_bytes());
            img.put(lba, s);
        }
    }
}

/// Every free cluster from 3 up, in order (setup only).
pub fn free_clusters(img: &Img, geo: &Geo) -> Vec<u32> {
    (3..geo.count + 2).filter(|&c| fat_get(img, geo, 0, c) == 0).collect()
}

// ---------------------------------------------------------------------------------------------
// The device
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevErr {
    /// The power was cut: the call did nothing.
    Cut,
    /// A deliberate failure.
    Failed,
    /// A chain walk found a broken chain (never expected in these tests).
    Broken,
}

pub type F = Fault<DevErr>;

/// A `ChainVolume` over an `Img`, with the knobs every enumeration needs.
pub struct Ram {
    pub medium: Img,
    /// Volatile writes in issue order (cache mode only).
    pub overlay: Vec<(u64, Sector)>,
    pub geo: Geo,
    pub cache: bool,
    pub kind: BarrierKind,
    // counters
    pub writes: u32,
    pub calls: u32,
    pub reads: u32,
    pub barriers: u32,
    pub publishes: u32,
    // knobs
    pub cut: bool,
    pub cut_after_write: Option<u32>,
    pub cut_after_barrier: Option<u32>,
    pub fail_write: Option<(u32, bool)>,
    pub busy_call: Option<u32>,
    pub fail_barrier: Option<u32>,
    pub fail_read: Option<u32>,
    pub corrupt_read: Option<u32>,
    /// MEDDLE: at the publish, before the compare, a concurrent writer sets the entry's size to this
    /// (durably, straight to the medium).
    pub meddle: Option<u32>,
    pub meddled: bool,
    // FATCREATE (SR1307) knobs
    /// MEDDLE_NAME: (1 = at the stage, 2 = at the publish; an 8.3 name; its bytes): before the check,
    /// someone else creates that name straight to the medium.
    pub meddle_name: Option<(u8, String, Vec<u8>)>,
    /// STEAL: at the stage, before the check, someone creates this (8.3, empty) file in the first free slot.
    pub steal: Option<String>,
    /// TAMPER: at the publish, before the check, someone tombstones the first staged component slot.
    pub tamper: bool,
    /// FIXED_ROOT: the directory cannot grow (a FAT16 fixed root): lookup answers Full.
    pub fixed_root: bool,
    pub stages: u32,
}

impl Ram {
    pub fn new(medium: Img, geo: Geo) -> Self {
        Ram {
            medium,
            overlay: Vec::new(),
            geo,
            cache: false,
            kind: BarrierKind::Durable,
            writes: 0,
            calls: 0,
            reads: 0,
            barriers: 0,
            publishes: 0,
            cut: false,
            cut_after_write: None,
            cut_after_barrier: None,
            fail_write: None,
            busy_call: None,
            fail_barrier: None,
            fail_read: None,
            corrupt_read: None,
            meddle: None,
            meddled: false,
            meddle_name: None,
            steal: None,
            tamper: false,
            fixed_root: false,
            stages: 0,
        }
    }

    fn call(&mut self) -> Result<(), F> {
        if self.cut {
            return Err(Fault::Device(DevErr::Cut));
        }
        self.calls += 1;
        if self.busy_call == Some(self.calls) {
            return Err(Fault::Busy);
        }
        Ok(())
    }

    fn get(&self, lba: u64) -> Sector {
        if let Some((_, s)) = self.overlay.iter().rev().find(|(l, _)| *l == lba) {
            return *s;
        }
        self.medium.get(lba)
    }

    fn put(&mut self, lba: u64, s: Sector) -> Result<(), F> {
        if self.cut {
            return Err(Fault::Device(DevErr::Cut));
        }
        self.writes += 1;
        if let Some((k, applied)) = self.fail_write {
            if k == self.writes {
                if applied {
                    self.store(lba, s);
                }
                return Err(Fault::Device(DevErr::Failed));
            }
        }
        self.store(lba, s);
        if self.cut_after_write == Some(self.writes) {
            self.cut = true;
        }
        Ok(())
    }

    fn store(&mut self, lba: u64, s: Sector) {
        if self.cache {
            self.overlay.push((lba, s));
        } else {
            self.medium.put(lba, s);
        }
    }

    fn fat(&self, copy: u64, c: u32) -> u32 {
        let off = c as u64 * 4;
        let s = self.get(self.geo.fat_start + copy * self.geo.fat_sz + off / SECTOR as u64);
        let w = (off % SECTOR as u64) as usize;
        u32::from_le_bytes(s[w..w + 4].try_into().unwrap()) & 0x0FFF_FFFF
    }

    /// Set FAT entries (cluster -> value) in copy 0 then copy 1, one sector write per touched sector.
    fn set_fat(&mut self, ents: &[(u32, u32)]) -> Result<(), F> {
        let mut by_sec: BTreeMap<u64, Vec<(usize, u32)>> = BTreeMap::new();
        for &(c, v) in ents {
            let off = c as u64 * 4;
            by_sec.entry(off / SECTOR as u64).or_default().push(((off % SECTOR as u64) as usize, v));
        }
        for copy in 0..2u64 {
            for (sec, list) in &by_sec {
                let lba = self.geo.fat_start + copy * self.geo.fat_sz + sec;
                let mut s = self.get(lba);
                for &(w, v) in list {
                    let ex = u32::from_le_bytes(s[w..w + 4].try_into().unwrap());
                    s[w..w + 4].copy_from_slice(&((ex & 0xF000_0000) | (v & 0x0FFF_FFFF)).to_le_bytes());
                }
                self.put(lba, s)?;
            }
        }
        Ok(())
    }

    fn chain(&self, first: u32) -> Result<Vec<u32>, F> {
        let mut out = Vec::new();
        let mut c = first;
        loop {
            if c < 2 || c >= self.geo.count + 2 || out.len() > self.geo.count as usize {
                return Err(Fault::Device(DevErr::Broken));
            }
            out.push(c);
            let n = self.fat(0, c);
            if n >= 0x0FFF_FFF8 {
                return Ok(out);
            }
            c = n;
        }
    }

    fn sector_of(&self, chain: &[u32], byte: u64) -> Result<u64, F> {
        let cb = self.geo.cluster_bytes() as u64;
        let c = *chain.get((byte / cb) as usize).ok_or(Fault::Device(DevErr::Broken))?;
        Ok(self.geo.cluster_lba(c) + (byte % cb) / SECTOR as u64)
    }

    fn entry_facts(s: &Sector, o: usize) -> EntryFacts {
        let e = &s[o..o + 32];
        let live = e[0] != 0 && e[0] != 0xE5;
        let attr = e[11];
        let first = (u16::from_le_bytes([e[20], e[21]]) as u32) << 16 | u16::from_le_bytes([e[26], e[27]]) as u32;
        let size = u32::from_le_bytes([e[28], e[29], e[30], e[31]]);
        EntryFacts { first, size, is_file: live && attr != 0x0F && attr & 0x18 == 0 }
    }

    /// The unflushed writes grouped by sector: (lba, versions in issue order).
    pub fn unflushed(&self) -> Vec<(u64, Vec<Sector>)> {
        let mut m: BTreeMap<u64, Vec<Sector>> = BTreeMap::new();
        for (l, s) in &self.overlay {
            m.entry(*l).or_default().push(*s);
        }
        m.into_iter().collect()
    }
}

impl ChainVolume for Ram {
    type Entry = Slot;
    type Error = DevErr;

    fn cluster_bytes(&self) -> u32 {
        self.geo.cluster_bytes()
    }

    fn barrier_kind(&self) -> BarrierKind {
        self.kind
    }

    fn read_entry(&mut self, at: Slot) -> Result<EntryFacts, F> {
        self.call()?;
        Ok(Self::entry_facts(&self.get(at.0), at.1))
    }

    fn claim_chain(&mut self, n: u32) -> Result<u32, F> {
        self.call()?;
        let mut got = Vec::new();
        let mut c = 3u32;
        while got.len() < n as usize && c < self.geo.count + 2 {
            if self.fat(0, c) == 0 {
                got.push(c);
            }
            c += 1;
        }
        if got.len() < n as usize {
            return Err(Fault::NoSpace); // nothing written
        }
        let ents: Vec<(u32, u32)> =
            got.iter().enumerate().map(|(i, &c)| (c, got.get(i + 1).copied().unwrap_or(EOC))).collect();
        self.set_fat(&ents)?;
        Ok(got[0])
    }

    fn write_span(&mut self, first: u32, offset: u32, data: &[u8]) -> Result<(), F> {
        self.call()?;
        assert!(offset as usize % SECTOR == 0 && data.len() % SECTOR == 0, "core writes whole sectors");
        let chain = self.chain(first)?;
        for (i, ch) in data.chunks(SECTOR).enumerate() {
            let lba = self.sector_of(&chain, offset as u64 + (i * SECTOR) as u64)?;
            self.put(lba, ch.try_into().unwrap())?;
        }
        Ok(())
    }

    fn read_span(&mut self, first: u32, offset: u32, out: &mut [u8]) -> Result<(), F> {
        self.call()?;
        self.reads += 1;
        if self.fail_read == Some(self.reads) {
            return Err(Fault::Device(DevErr::Failed));
        }
        let chain = self.chain(first)?;
        let mut done = 0usize;
        while done < out.len() {
            let byte = offset as u64 + done as u64;
            let s = self.get(self.sector_of(&chain, byte)?);
            let within = (byte % SECTOR as u64) as usize;
            let n = (SECTOR - within).min(out.len() - done);
            out[done..done + n].copy_from_slice(&s[within..within + n]);
            done += n;
        }
        if self.corrupt_read == Some(self.reads) && !out.is_empty() {
            out[out.len() / 2] ^= 0x5A;
        }
        Ok(())
    }

    fn barrier(&mut self) -> Result<(), F> {
        self.call()?;
        self.barriers += 1;
        if self.fail_barrier == Some(self.barriers) {
            return Err(Fault::Device(DevErr::Failed));
        }
        for (l, s) in std::mem::take(&mut self.overlay) {
            self.medium.put(l, s);
        }
        if self.cut_after_barrier == Some(self.barriers) {
            self.cut = true;
        }
        Ok(())
    }

    fn publish_if(&mut self, at: Slot, old: EntryFacts, first: u32, size: u32) -> Result<Publish, F> {
        self.call()?;
        self.publishes += 1;
        if let Some(sz) = self.meddle.take() {
            let mut s = self.medium.get(at.0);
            s[at.1 + 28..at.1 + 32].copy_from_slice(&sz.to_le_bytes());
            self.medium.put(at.0, s);
            self.meddled = true;
        }
        let mut s = self.get(at.0);
        let seen = Self::entry_facts(&s, at.1);
        if !seen.is_file || seen.first != old.first || seen.size != old.size {
            return Ok(Publish::Changed(seen));
        }
        let o = at.1;
        s[o + 20..o + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        s[o + 26..o + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
        s[o + 28..o + 32].copy_from_slice(&size.to_le_bytes());
        self.put(at.0, s)?;
        Ok(Publish::Done)
    }

    fn free_chain(&mut self, first: u32) -> Result<(), F> {
        self.call()?;
        if first == 0 {
            return Ok(());
        }
        let chain = self.chain(first)?; // collected before anything is freed
        let ents: Vec<(u32, u32)> = chain.iter().map(|&c| (c, 0)).collect();
        self.set_fat(&ents)
    }
}

// ---------------------------------------------------------------------------------------------
// Landings of an unflushed cache
// ---------------------------------------------------------------------------------------------

/// Every landing to check of `ram`'s unflushed writes on its medium: each unflushed sector stays
/// untouched or takes ONE of its unflushed versions (any subset in any order). Exhaustive when the
/// product of choices is <= `cap`; otherwise none-landed, all-landed (last version), every
/// single-sector-missing, every single-sector-only, and `sample` seeded random landings.
pub fn landings(ram: &Ram, cap: usize, sample: usize, seed: u64) -> Vec<Img> {
    let groups = ram.unflushed();
    let mut out = Vec::new();
    let build = |choice: &[usize]| {
        let mut img = ram.medium.clone();
        for (g, &c) in groups.iter().zip(choice) {
            if c > 0 {
                img.put(g.0, g.1[c - 1]);
            }
        }
        img
    };
    let product = groups.iter().try_fold(1usize, |p, g| p.checked_mul(g.1.len() + 1).filter(|&p| p <= cap));
    if let Some(total) = product {
        for mut n in 0..total {
            let choice: Vec<usize> = groups
                .iter()
                .map(|g| {
                    let k = g.1.len() + 1;
                    let c = n % k;
                    n /= k;
                    c
                })
                .collect();
            out.push(build(&choice));
        }
        return out;
    }
    let last: Vec<usize> = groups.iter().map(|g| g.1.len()).collect();
    let none = vec![0usize; groups.len()];
    out.push(build(&none));
    out.push(build(&last));
    for i in 0..groups.len() {
        let mut m = last.clone();
        m[i] = 0;
        out.push(build(&m));
        let mut o = none.clone();
        o[i] = last[i];
        out.push(build(&o));
    }
    let mut x = seed | 1;
    for _ in 0..sample {
        let choice: Vec<usize> = groups
            .iter()
            .map(|g| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % (g.1.len() as u64 + 1)) as usize
            })
            .collect();
        out.push(build(&choice));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The independent checker
// ---------------------------------------------------------------------------------------------

/// What the checker found.
#[derive(Debug)]
pub struct Report {
    /// Every live file in the root: 8.3 name (11 bytes) -> its bytes.
    pub files: BTreeMap<[u8; 11], Vec<u8>>,
    /// Clusters allocated (a non-zero entry in EITHER FAT copy) and reachable from no entry.
    pub lost: usize,
    /// Clusters whose entry is 0 in copy 0.
    pub free: usize,
    /// FATCREATE: every live file by the name a reader shows: the long name when a valid VFAT run
    /// precedes the short entry, else the 8.3 text (`NAME.EXT`).
    pub names: BTreeMap<String, Vec<u8>>,
    /// FATCREATE: long-name component slots no valid run consumed (orphans: legal, not an error).
    pub orphan_lfn: usize,
    /// FATCREATE: directory-chain tails whose two FAT copies disagree as a cut link leaves them (one
    /// copy EOC, the other naming a cluster); the walk followed copy 0. Never on a file chain.
    pub mirror_tails: usize,
}

/// Check `img` as a FAT32 volume, reading it with its OWN parse of the boot sector (it shares no
/// code with the device above). It FAILS (Err) on:
/// * a cluster reachable from the root chain or from a live entry that is out of range, or whose
///   two FAT copies differ, or that is reached twice (a CROSS-LINK), or whose chain loops, or runs
///   into a free (0) or bad entry, or whose length is not ceil(size / cluster);
/// * a live entry with size > 0 and first cluster 0.
///
/// Everything else allocated is LOST: a cluster with a non-zero entry in either copy that no entry
/// reaches is counted in `lost`, INCLUDING a chain fragment whose next pointer runs into a free
/// cluster and a cluster whose two copies disagree, because no entry names it. So "at most lost
/// clusters" is the sentence `check(..).is_ok()`: nothing reachable is broken, and the rest is lost.
pub fn check(img: &Img) -> Result<Report, String> {
    let bs = img.get(0);
    let rd16 = |o: usize| u16::from_le_bytes([bs[o], bs[o + 1]]) as u64;
    let rd32 = |o: usize| u32::from_le_bytes([bs[o], bs[o + 1], bs[o + 2], bs[o + 3]]) as u64;
    if bs[510] != 0x55 || bs[511] != 0xAA || rd16(11) != 512 {
        return Err("boot sector".into());
    }
    let spc = bs[13] as u64;
    let rsvd = rd16(14);
    let nfats = bs[16] as u64;
    let tot = rd32(32);
    let fatsz = rd32(36);
    let root = rd32(44) as u32;
    let data = rsvd + nfats * fatsz;
    let count = ((tot - data) / spc) as u32;
    let cbytes = (spc * 512) as usize;
    if nfats != 2 {
        return Err("two FATs expected".into());
    }
    let entry = |copy: u64, c: u32| -> u32 {
        let off = c as u64 * 4;
        let s = img.get(rsvd + copy * fatsz + off / 512);
        let w = (off % 512) as usize;
        u32::from_le_bytes(s[w..w + 4].try_into().unwrap()) & 0x0FFF_FFFF
    };
    let clus_lba = |c: u32| data + (c as u64 - 2) * spc;
    let mut reached: BTreeSet<u32> = BTreeSet::new();
    // Walk a chain from `first`; Err on anything a reachable chain must not be.
    // FATCREATE: `dir` = a directory chain, whose TAIL may carry the one mirror mismatch a link
    // can leave (two FAT copies are two sector writes): one copy EOC, the other naming a cluster.
    // Followed by copy 0, as the kernel reads it (fat.rs `fat_entry_copy(tail, 0)`), and counted.
    let mirror_tails = std::cell::Cell::new(0usize);
    // The index in the directory chain of the first cluster past a tolerated mismatch.
    let mirror_cell: std::cell::Cell<Option<usize>> = std::cell::Cell::new(None);
    let walk = |first: u32, what: &str, reached: &mut BTreeSet<u32>, dir: bool| -> Result<Vec<u32>, String> {
        let mut out = Vec::new();
        let mut c = first;
        loop {
            if c < 2 || c >= count + 2 {
                return Err(format!("{what}: cluster {c} out of range"));
            }
            if !reached.insert(c) {
                return Err(format!("{what}: cluster {c} reached twice (cross-link or loop)"));
            }
            let (mut a, b) = (entry(0, c), entry(1, c));
            if a != b {
                let eoc = |v: u32| v >= 0x0FFF_FFF8;
                let names = |v: u32| v >= 2 && v < count + 2;
                if dir && mirror_cell.get().is_none() && ((eoc(b) && names(a)) || (eoc(a) && names(b))) {
                    mirror_tails.set(mirror_tails.get() + 1);
                    mirror_cell.set(Some(out.len() + 1));
                    if eoc(a) {
                        a = 0x0FFF_FFFF; // copy 0 ends the chain here
                    }
                } else {
                    return Err(format!("{what}: cluster {c} FAT copies differ ({a:#x} vs {b:#x})"));
                }
            }
            out.push(c);
            if a >= 0x0FFF_FFF8 {
                return Ok(out);
            }
            if a == 0 || a == 0x0FFF_FFF7 || a == 1 {
                return Err(format!("{what}: cluster {c} runs into a free or bad entry ({a:#x})"));
            }
            c = a;
        }
    };
    let root_chain = walk(root, "root", &mut reached, true)?;
    let mirror_at = mirror_cell.get();
    // Past a tolerated mismatch a link appended only what one create wrote: at most ONE live short
    // entry may sit in the clusters beyond it, else the mismatch is not at the directory's tail.
    let mut past_mirror = 0usize;
    let mut files = BTreeMap::new();
    // FATCREATE: the checker's OWN VFAT reading (it shares no code with the device's encoder).
    let mut names: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut seen_short: BTreeSet<[u8; 11]> = BTreeSet::new();
    let mut seen_fold: BTreeSet<String> = BTreeSet::new();
    let mut run: Vec<[u8; 32]> = Vec::new();
    let mut orphan_lfn = 0usize;
    'dir: for &rc in &root_chain {
        for s in 0..spc {
            let sec = img.get(clus_lba(rc) + s);
            for i in 0..16 {
                let e = &sec[i * 32..i * 32 + 32];
                if e[0] == 0 {
                    break 'dir;
                }
                if e[0] == 0xE5 || (e[11] & 0x0F != 0x0F && e[11] & 0x08 != 0) {
                    orphan_lfn += run.len();
                    run.clear();
                    continue;
                }
                if e[11] & 0x0F == 0x0F {
                    let slot: [u8; 32] = e.try_into().unwrap();
                    let ord = slot[0] & 0x1F;
                    if slot[0] & 0x40 != 0 {
                        orphan_lfn += run.len();
                        run.clear();
                        run.push(slot);
                    } else if run.last().is_some_and(|p| p[0] & 0x1F == ord + 1 && p[13] == slot[13]) && ord >= 1 {
                        run.push(slot);
                    } else {
                        orphan_lfn += run.len() + 1;
                        run.clear();
                    }
                    continue;
                }
                let name: [u8; 11] = e[..11].try_into().unwrap();
                if mirror_at.is_some_and(|m| root_chain.iter().position(|&x| x == rc).unwrap() >= m) {
                    past_mirror += 1;
                    if past_mirror > 1 {
                        return Err("root: FAT mirror mismatch not at the directory's tail".into());
                    }
                }
                let long = chk_long(&run, &name);
                if long.is_none() {
                    orphan_lfn += run.len();
                }
                run.clear();
                let short = chk_short_text(&name);
                let shown = long.clone().unwrap_or_else(|| short.clone());
                if !seen_short.insert(name) {
                    return Err(format!("duplicate short field {short:?}"));
                }
                let mut folds = BTreeSet::new();
                folds.insert(short.to_ascii_lowercase());
                folds.insert(shown.to_ascii_lowercase());
                for f in folds {
                    if !seen_fold.insert(f.clone()) {
                        return Err(format!("duplicate name {f:?} (case-folded)"));
                    }
                }
                let first = (u16::from_le_bytes([e[20], e[21]]) as u32) << 16 | u16::from_le_bytes([e[26], e[27]]) as u32;
                let size = u32::from_le_bytes([e[28], e[29], e[30], e[31]]) as usize;
                let label = String::from_utf8_lossy(&name).into_owned();
                if e[11] & 0x10 != 0 {
                    return Err(format!("{label}: directories not expected in this image"));
                }
                if first == 0 {
                    if size != 0 {
                        return Err(format!("{label}: size {size} with no chain"));
                    }
                    files.insert(name, Vec::new());
                    names.insert(shown, Vec::new());
                    continue;
                }
                let chain = walk(first, &label, &mut reached, false)?;
                if chain.len() != size.div_ceil(cbytes) {
                    return Err(format!("{label}: chain {} clusters for size {size}", chain.len()));
                }
                let mut bytes = Vec::with_capacity(chain.len() * cbytes);
                for &c in &chain {
                    for s in 0..spc {
                        bytes.extend_from_slice(&img.get(clus_lba(c) + s));
                    }
                }
                bytes.truncate(size);
                names.insert(shown, bytes.clone());
                files.insert(name, bytes);
            }
        }
    }
    // Lost and free: only FAT sectors present in the map can hold a non-zero entry.
    let mut alloc: BTreeSet<u32> = BTreeSet::new();
    let mut nonzero0 = 0usize;
    for copy in 0..2u64 {
        let lo = rsvd + copy * fatsz;
        for (&lba, sec) in img.s.range(lo..lo + fatsz) {
            for w in 0..128u64 {
                let c = ((lba - lo) * 128 + w) as u32;
                if c < 2 || c >= count + 2 {
                    continue;
                }
                let v = u32::from_le_bytes(sec[w as usize * 4..w as usize * 4 + 4].try_into().unwrap()) & 0x0FFF_FFFF;
                if v != 0 {
                    alloc.insert(c);
                    if copy == 0 {
                        nonzero0 += 1;
                    }
                }
            }
        }
    }
    orphan_lfn += run.len();
    let lost = alloc.iter().filter(|c| !reached.contains(c)).count();
    Ok(Report { files, lost, free: count as usize - nonzero0, names, orphan_lfn, mirror_tails: mirror_tails.get() })
}

/// FATCREATE: `check`, then every live name must be one of `allowed` (ASCII case-insensitive). So a
/// short entry carrying the alias of a long name with no valid run in front of it is RED here: its
/// name is the alias, which nobody asked for.
pub fn check_names(img: &Img, allowed: &[String]) -> Result<Report, String> {
    let rep = check(img)?;
    for k in rep.names.keys() {
        if !allowed.iter().any(|a| a.eq_ignore_ascii_case(k)) {
            return Err(format!("unexpected name {k:?} on the volume"));
        }
    }
    Ok(rep)
}

/// The checker's own short-field checksum (the FAT spec's rotate-right sum).
fn chk_sum(s: &[u8; 11]) -> u8 {
    s.iter().fold(0u8, |a, &b| (a >> 1 | a << 7).wrapping_add(b))
}

/// The checker's own 8.3 text: base and extension with the space padding removed.
fn chk_short_text(s: &[u8; 11]) -> String {
    let base = String::from_utf8_lossy(&s[..8]).trim_end().to_string();
    let ext = String::from_utf8_lossy(&s[8..]).trim_end().to_string();
    if ext.is_empty() { base } else { format!("{base}.{ext}") }
}

/// The checker's own run validation: `run` is the component slots directly before a short entry,
/// highest ordinal first. Valid = LAST bit on the first, ordinals n..1 contiguous, one checksum equal
/// to the short field's.
fn chk_long(run: &[[u8; 32]], short: &[u8; 11]) -> Option<String> {
    let n = run.len();
    if n == 0 || run[0][0] & 0x40 == 0 || (run[0][0] & 0x1F) as usize != n {
        return None;
    }
    let sum = chk_sum(short);
    let mut units: Vec<u16> = Vec::new();
    for (i, slot) in run.iter().rev().enumerate() {
        if (slot[0] & 0x1F) as usize != i + 1 || slot[13] != sum {
            return None;
        }
        for o in [1usize, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30] {
            units.push(u16::from_le_bytes([slot[o], slot[o + 1]]));
        }
    }
    if let Some(z) = units.iter().position(|&u| u == 0) {
        units.truncate(z);
    }
    String::from_utf16(&units).ok()
}

// ---------------------------------------------------------------------------------------------
// FATCREATE (SR1307): the device side of a first save — names, runs, LFN slots, the alias
// ---------------------------------------------------------------------------------------------

/// The FAT32 root cluster amber_core's formatter lays.
pub const ROOT: u32 = 2;
/// The FAT spec's directory cap.
pub const MAX_DIR_SLOTS: usize = 65_536;
const LFN_OFFS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// The device's short-field checksum.
pub fn lfn_checksum(s: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for &b in s {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(b);
    }
    sum
}

/// An 8.3-clean name (upper case, digits, `_ - ~`, base 1-8, extension 0-3) as its 11-byte field.
pub fn field_83(name: &str) -> Option<[u8; 11]> {
    let (base, ext) = match name.split_once('.') {
        Some((b, e)) => (b, e),
        None => (name, ""),
    };
    let ok = |s: &str| s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"_-~".contains(&b));
    if base.is_empty() || base.len() > 8 || ext.len() > 3 || ext.contains('.') || !ok(base) || !ok(ext) {
        return None;
    }
    let mut f = [b' '; 11];
    f[..base.len()].copy_from_slice(base.as_bytes());
    f[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
    Some(f)
}

pub fn short_text(f: &[u8; 11]) -> String {
    let base = String::from_utf8_lossy(&f[..8]).trim_end().to_string();
    let ext = String::from_utf8_lossy(&f[8..]).trim_end().to_string();
    if ext.is_empty() { base } else { format!("{base}.{ext}") }
}

/// The component slots of a long name for `short`, in on-disk order (highest ordinal first).
pub fn lfn_slots(long: &str, short: &[u8; 11]) -> Vec<[u8; 32]> {
    let units: Vec<u16> = long.encode_utf16().collect();
    let n = units.len().div_ceil(13);
    let sum = lfn_checksum(short);
    (0..n)
        .map(|p| {
            let ord = n - p;
            let mut e = [0u8; 32];
            e[0] = ord as u8 | if p == 0 { 0x40 } else { 0 };
            e[11] = 0x0F;
            e[13] = sum;
            for (k, &o) in LFN_OFFS.iter().enumerate() {
                let i = (ord - 1) * 13 + k;
                let u = if i < units.len() { units[i] } else if i == units.len() { 0 } else { 0xFFFF };
                e[o..o + 2].copy_from_slice(&u.to_le_bytes());
            }
            e
        })
        .collect()
}

/// The `BASIS~n.EXT` alias for a long name, `n` chosen against the short fields in use.
pub fn alias(long: &str, used: &[[u8; 11]]) -> [u8; 11] {
    let (b, e) = match long.rfind('.') {
        Some(i) if i > 0 => (&long[..i], &long[i + 1..]),
        _ => (long, ""),
    };
    let clean = |s: &str, n: usize| -> String {
        s.bytes().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase() as char).take(n).collect()
    };
    let mut basis = clean(b, 6);
    if basis.is_empty() {
        basis.push('_');
    }
    let ext = clean(e, 3);
    for n in 1..1000u32 {
        let tail = format!("~{n}");
        let head: String = basis.chars().take(8 - tail.len()).collect();
        let cand = if ext.is_empty() { format!("{head}{tail}") } else { format!("{head}{tail}.{ext}") };
        let f = field_83(&cand).expect("alias is 8.3");
        if !used.contains(&f) {
            return f;
        }
    }
    panic!("alias space exhausted");
}

/// Slots a name needs: 1 for an 8.3-clean name, else its components + the short entry.
pub fn slots_needed(name: &str) -> usize {
    if field_83(name).is_some() { 1 } else { name.encode_utf16().count().div_ceil(13) + 1 }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Free,
    Comp,
    Live,
}

pub fn kind_of(e: &[u8]) -> Kind {
    if e[0] == 0 || e[0] == 0xE5 {
        Kind::Free
    } else if e[11] & 0x0F == 0x0F {
        Kind::Comp
    } else {
        Kind::Live
    }
}

/// The first run of `need` free slots under the PLACEMENT RULE: a run never starts right after a
/// component slot; there it claims one more slot in front, written as a 0xE5 spacer. Returns the
/// run's first slot and whether that slot is the spacer.
pub fn find_run(kinds: &[Kind], need: usize) -> Option<(usize, bool)> {
    for i in 0..kinds.len() {
        if kinds[i] != Kind::Free {
            continue;
        }
        let spacer = i > 0 && kinds[i - 1] == Kind::Comp;
        let total = need + spacer as usize;
        if i + total <= kinds.len() && kinds[i..i + total].iter().all(|&k| k == Kind::Free) {
            return Some((i, spacer));
        }
    }
    None
}

/// What the stage chose: the run's first slot index (in directory order), its length INCLUDING the
/// spacer and the short entry, whether it starts with the spacer, and the short field.
#[derive(Clone, Copy, Debug)]
pub struct StagedRun {
    pub start: usize,
    pub len: usize,
    pub spacer: bool,
    pub short: [u8; 11],
}

/// A live entry as the device's own lookup sees it.
pub struct Named {
    pub at: Slot,
    pub long: Option<String>,
    pub short: [u8; 11],
    pub facts: EntryFacts,
}

impl Ram {
    /// Every slot of a directory's chain, in directory order (dir 0 = the root).
    pub fn dir_slots(&self, dir: u32) -> Result<Vec<Slot>, F> {
        let start = if dir == 0 { ROOT } else { dir };
        let mut v = Vec::new();
        for c in self.chain(start)? {
            for s in 0..self.geo.spc {
                let lba = self.geo.cluster_lba(c) + s;
                for i in 0..SECTOR / 32 {
                    v.push((lba, i * 32));
                }
            }
        }
        Ok(v)
    }

    pub fn slot_bytes(&self, at: Slot) -> [u8; 32] {
        self.get(at.0)[at.1..at.1 + 32].try_into().unwrap()
    }

    /// The live entries up to the 0x00 terminator, with their long names when a valid run precedes.
    pub fn named(&self, slots: &[Slot]) -> Vec<Named> {
        let mut out = Vec::new();
        let mut run: Vec<[u8; 32]> = Vec::new();
        for &at in slots {
            let e = self.slot_bytes(at);
            if e[0] == 0 {
                break;
            }
            match kind_of(&e) {
                Kind::Free => run.clear(),
                Kind::Comp => run.push(e),
                Kind::Live if e[11] & 0x08 != 0 => run.clear(),
                Kind::Live => {
                    let short: [u8; 11] = e[..11].try_into().unwrap();
                    let n = run.len();
                    let sum = lfn_checksum(&short);
                    let valid = n > 0
                        && run[0][0] == 0x40 | n as u8
                        && run.iter().enumerate().all(|(p, r)| (r[0] & 0x1F) as usize == n - p && r[13] == sum);
                    let long = valid.then(|| {
                        let mut u: Vec<u16> = Vec::new();
                        for r in run.iter().rev() {
                            for &o in &LFN_OFFS {
                                u.push(u16::from_le_bytes([r[o], r[o + 1]]));
                            }
                        }
                        let end = u.iter().position(|&x| x == 0).unwrap_or(u.len());
                        String::from_utf16_lossy(&u[..end])
                    });
                    run.clear();
                    out.push(Named { at, long, short, facts: Self::entry_facts(&self.get(at.0), at.1) });
                }
            }
        }
        out
    }

    fn find_name<'a>(named: &'a [Named], name: &str) -> Option<&'a Named> {
        named.iter().find(|n| {
            short_text(&n.short).eq_ignore_ascii_case(name) || n.long.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(name))
        })
    }

    /// The run's slots in front of the short entry (the spacer, then the components).
    fn run_payload(name: &str, st: &StagedRun) -> Vec<[u8; 32]> {
        let mut v = Vec::new();
        if st.spacer {
            let mut e = [0u8; 32];
            e[0] = 0xE5;
            v.push(e);
        }
        if field_83(name).is_none() {
            v.extend(lfn_slots(name, &st.short));
        }
        v
    }

    /// A concurrent writer's sector change: straight to the medium AND into every unflushed version
    /// of that sector, so neither the device's view nor any landing loses it.
    fn raw_edit(&mut self, lba: u64, f: impl Fn(&mut Sector)) {
        let mut s = self.medium.get(lba);
        f(&mut s);
        self.medium.put(lba, s);
        for (l, v) in self.overlay.iter_mut() {
            if *l == lba {
                f(v);
            }
        }
    }

    /// Someone else creates the 8.3 file `name` holding `bytes` in the root's first free slot.
    pub fn lay_raw(&mut self, name: &str, bytes: &[u8]) {
        let field = field_83(name).expect("meddler names are 8.3");
        let cb = self.geo.cluster_bytes() as usize;
        let need = bytes.len().div_ceil(cb);
        let mut cl = Vec::new();
        let mut c = self.geo.count + 1;
        while cl.len() < need {
            if self.fat(0, c) == 0 {
                cl.push(c);
            }
            c -= 1;
        }
        for (i, &c) in cl.iter().enumerate() {
            let v = cl.get(i + 1).copied().unwrap_or(EOC);
            for copy in 0..2u64 {
                let off = c as u64 * 4;
                let lba = self.geo.fat_start + copy * self.geo.fat_sz + off / SECTOR as u64;
                let w = (off % SECTOR as u64) as usize;
                self.raw_edit(lba, |s| s[w..w + 4].copy_from_slice(&v.to_le_bytes()));
            }
            let mut sec = [0u8; SECTOR];
            let at = i * cb;
            let n = (bytes.len() - at).min(SECTOR);
            sec[..n].copy_from_slice(&bytes[at..at + n]);
            self.raw_edit(self.geo.cluster_lba(c), |s| *s = sec);
        }
        let slots = self.dir_slots(0).expect("root");
        let at = *slots.iter().find(|&&a| kind_of(&self.slot_bytes(a)) == Kind::Free).expect("a free slot");
        let first = cl.first().copied().unwrap_or(0);
        let size = bytes.len() as u32;
        self.raw_edit(at.0, |s| {
            let o = at.1;
            s[o..o + 32].fill(0);
            s[o..o + 11].copy_from_slice(&field);
            s[o + 11] = 0x20;
            s[o + 20..o + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
            s[o + 26..o + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
            s[o + 28..o + 32].copy_from_slice(&size.to_le_bytes());
        });
    }

    fn meddle_now(&mut self, when: u8) {
        if self.meddle_name.as_ref().is_some_and(|m| m.0 == when) {
            let (_, name, bytes) = self.meddle_name.take().unwrap();
            self.lay_raw(&name, &bytes);
            self.meddled = true;
        }
    }
}

impl EntryVolume for Ram {
    type Dir = u32;
    type Staged = StagedRun;

    fn lookup_name(&mut self, dir: u32, name: &str) -> Result<Lookup<Slot>, F> {
        self.call()?;
        let slots = self.dir_slots(dir)?;
        let named = self.named(&slots);
        if let Some(n) = Self::find_name(&named, name) {
            return Ok(Lookup::Present { at: n.at, facts: n.facts });
        }
        if self.fixed_root {
            return Ok(Lookup::Full);
        }
        let need = slots_needed(name);
        let per = self.geo.spc as usize * SECTOR / 32;
        let mut kinds: Vec<Kind> = slots.iter().map(|&a| kind_of(&self.slot_bytes(a))).collect();
        for g in 0..=need / per + 2 {
            if slots.len() + g * per > MAX_DIR_SLOTS {
                return Ok(Lookup::Full);
            }
            if find_run(&kinds, need).is_some() {
                return Ok(Lookup::Absent { grow: g as u32 });
            }
            kinds.extend(std::iter::repeat(Kind::Free).take(per));
        }
        Ok(Lookup::Full)
    }

    fn link_dir(&mut self, dir: u32, first: u32) -> Result<(), F> {
        self.call()?;
        let chain = self.chain(if dir == 0 { ROOT } else { dir })?;
        let tail = *chain.last().unwrap();
        if self.fat(0, tail) < 0x0FFF_FFF8 {
            return Err(Fault::Device(DevErr::Broken));
        }
        self.set_fat(&[(tail, first)])
    }

    fn stage_name(&mut self, dir: u32, name: &str) -> Result<Stage<Slot, StagedRun>, F> {
        self.call()?;
        self.stages += 1;
        self.meddle_now(1);
        if let Some(thief) = self.steal.take() {
            self.lay_raw(&thief, &[]);
        }
        let slots = self.dir_slots(dir)?;
        let named = self.named(&slots);
        if let Some(n) = Self::find_name(&named, name) {
            return Ok(Stage::Present { at: n.at, facts: n.facts });
        }
        let short = match field_83(name) {
            Some(f) => f,
            None => alias(name, &named.iter().map(|n| n.short).collect::<Vec<_>>()),
        };
        let kinds: Vec<Kind> = slots.iter().map(|&a| kind_of(&self.slot_bytes(a))).collect();
        let Some((start, spacer)) = find_run(&kinds, slots_needed(name)) else {
            return Ok(Stage::NoRoom);
        };
        let mut st = StagedRun { start, len: 0, spacer, short };
        let payload = Self::run_payload(name, &st);
        st.len = payload.len() + 1;
        let short_lba = slots[start + st.len - 1].0;
        // STAGE: the run's slots in sectors OTHER than the short entry's, one write per sector.
        let mut separate = false;
        let mut i = 0;
        while i < payload.len() {
            let lba = slots[start + i].0;
            if lba == short_lba {
                break; // the rest share the short entry's sector: the publish writes them
            }
            let mut s = self.get(lba);
            let mut j = i;
            while j < payload.len() && slots[start + j].0 == lba {
                let o = slots[start + j].1;
                s[o..o + 32].copy_from_slice(&payload[j]);
                j += 1;
            }
            self.put(lba, s)?;
            separate = true;
            i = j;
        }
        Ok(Stage::Staged { staged: st, separate })
    }

    fn publish_staged(&mut self, dir: u32, name: &str, st: StagedRun, first: u32, size: u32) -> Result<PublishNew<Slot>, F> {
        self.call()?;
        self.publishes += 1;
        self.meddle_now(2);
        let slots = self.dir_slots(dir)?;
        if self.tamper {
            self.tamper = false;
            let at = slots[st.start + st.spacer as usize];
            self.raw_edit(at.0, |s| s[at.1] = 0xE5);
        }
        let named = self.named(&slots);
        if let Some(n) = Self::find_name(&named, name) {
            return Ok(PublishNew::Present { at: n.at, facts: n.facts });
        }
        if named.iter().any(|n| n.short == st.short) || st.start + st.len > slots.len() {
            return Ok(PublishNew::Disturbed);
        }
        let payload = Self::run_payload(name, &st);
        let short_at = slots[st.start + st.len - 1];
        for (k, want) in payload.iter().enumerate() {
            let at = slots[st.start + k];
            let have = self.slot_bytes(at);
            if at.0 != short_at.0 {
                if have != *want {
                    return Ok(PublishNew::Disturbed);
                }
            } else if kind_of(&have) != Kind::Free {
                return Ok(PublishNew::NoRoom);
            }
        }
        if kind_of(&self.slot_bytes(short_at)) != Kind::Free {
            return Ok(PublishNew::NoRoom);
        }
        // THE COMMIT: the short entry's sector, once.
        let mut s = self.get(short_at.0);
        for (k, want) in payload.iter().enumerate() {
            let at = slots[st.start + k];
            if at.0 == short_at.0 {
                s[at.1..at.1 + 32].copy_from_slice(want);
            }
        }
        let o = short_at.1;
        s[o..o + 32].fill(0);
        s[o..o + 11].copy_from_slice(&st.short);
        s[o + 11] = 0x20;
        s[o + 20..o + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
        s[o + 26..o + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
        s[o + 28..o + 32].copy_from_slice(&size.to_le_bytes());
        self.put(short_at.0, s)?;
        Ok(PublishNew::Done(short_at))
    }
}

// ---------------------------------------------------------------------------------------------
// FATCREATE setup helpers (direct image edits, not counted)
// ---------------------------------------------------------------------------------------------

/// The root directory's chain read straight from the image (copy 0).
pub fn root_chain(img: &Img, geo: &Geo) -> Vec<u32> {
    let mut v = vec![ROOT];
    loop {
        let n = fat_get(img, geo, 0, *v.last().unwrap());
        if n >= 0x0FFF_FFF8 {
            return v;
        }
        v.push(n);
    }
}

/// Every root slot in directory order.
pub fn root_slots(img: &Img, geo: &Geo) -> Vec<Slot> {
    let mut v = Vec::new();
    for c in root_chain(img, geo) {
        for s in 0..geo.spc {
            for i in 0..SECTOR / 32 {
                v.push((geo.cluster_lba(c) + s, i * 32));
            }
        }
    }
    v
}

pub fn put_slot(img: &mut Img, at: Slot, e: &[u8; 32]) {
    let mut s = img.get(at.0);
    s[at.1..at.1 + 32].copy_from_slice(e);
    img.put(at.0, s);
}

pub fn short_slot(field: &[u8; 11], first: u32, size: u32) -> [u8; 32] {
    let mut e = [0u8; 32];
    e[..11].copy_from_slice(field);
    e[11] = 0x20;
    e[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    e[26..28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
    e[28..32].copy_from_slice(&size.to_le_bytes());
    e
}

/// The first free root slot index (setup only; ignores the placement rule on purpose).
pub fn first_free(img: &Img, geo: &Geo) -> usize {
    try_first_free(img, geo).expect("a free root slot")
}

pub fn try_first_free(img: &Img, geo: &Geo) -> Option<usize> {
    let slots = root_slots(img, geo);
    (0..slots.len()).find(|&i| kind_of(&img.get(slots[i].0)[slots[i].1..]) == Kind::Free)
}

/// Lay an 8.3 file (its chain `clusters`, which must be free) in the first free root slot.
pub fn lay_named(img: &mut Img, geo: &Geo, name: &str, clusters: &[u32], bytes: &[u8]) -> Slot {
    let cb = geo.cluster_bytes() as usize;
    assert_eq!(clusters.len(), bytes.len().div_ceil(cb));
    set_chain(img, geo, clusters);
    for (i, &c) in clusters.iter().enumerate() {
        let mut sec = [0u8; SECTOR];
        let at = i * cb;
        let n = (bytes.len() - at).min(SECTOR);
        sec[..n].copy_from_slice(&bytes[at..at + n]);
        img.put(geo.cluster_lba(c), sec);
    }
    let at = root_slots(img, geo)[first_free(img, geo)];
    let first = clusters.first().copied().unwrap_or(0);
    put_slot(img, at, &short_slot(&field_83(name).expect("8.3"), first, bytes.len() as u32));
    at
}

/// STALE: fill each free cluster in `range` with sectors that parse as directory entries naming an
/// out-of-range cluster, as a freed directory's leftovers would. A cluster linked into a directory
/// without being zeroed turns the checker red.
pub fn fill_stale(img: &mut Img, geo: &Geo, range: std::ops::RangeInclusive<u32>) {
    let mut sec = [0u8; SECTOR];
    for i in 0..SECTOR / 32 {
        let mut name = *b"STALE00 BIN";
        name[5] = b'0' + (i / 10) as u8;
        name[6] = b'0' + (i % 10) as u8;
        sec[i * 32..i * 32 + 32].copy_from_slice(&short_slot(&name, 0x0FFF_FFF0, 1000));
    }
    for c in range {
        if fat_get(img, geo, 0, c) == 0 {
            for s in 0..geo.spc {
                img.put(geo.cluster_lba(c) + s, sec);
            }
        }
    }
}
