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
use fatswap_core::{BarrierKind, ChainVolume, EntryFacts, Fault, Publish, SECTOR};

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
    let walk = |first: u32, what: &str, reached: &mut BTreeSet<u32>| -> Result<Vec<u32>, String> {
        let mut out = Vec::new();
        let mut c = first;
        loop {
            if c < 2 || c >= count + 2 {
                return Err(format!("{what}: cluster {c} out of range"));
            }
            if !reached.insert(c) {
                return Err(format!("{what}: cluster {c} reached twice (cross-link or loop)"));
            }
            let (a, b) = (entry(0, c), entry(1, c));
            if a != b {
                return Err(format!("{what}: cluster {c} FAT copies differ ({a:#x} vs {b:#x})"));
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
    let root_chain = walk(root, "root", &mut reached)?;
    let mut files = BTreeMap::new();
    'dir: for &rc in &root_chain {
        for s in 0..spc {
            let sec = img.get(clus_lba(rc) + s);
            for i in 0..16 {
                let e = &sec[i * 32..i * 32 + 32];
                if e[0] == 0 {
                    break 'dir;
                }
                if e[0] == 0xE5 || e[11] == 0x0F || e[11] & 0x08 != 0 {
                    continue;
                }
                let name: [u8; 11] = e[..11].try_into().unwrap();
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
                    continue;
                }
                let chain = walk(first, &label, &mut reached)?;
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
    let lost = alloc.iter().filter(|c| !reached.contains(c)).count();
    Ok(Report { files, lost, free: count as usize - nonzero0 })
}
