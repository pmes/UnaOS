// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — fs-core (NATIVEFILE: a rename that replaces, on FAT)
//!
//! A file (or folder) takes the name of another. ONE sector write is the whole step: the 32-byte entry of the name that is taken
//! gets the chain, the length and the times of the one that comes; its name, its long-name slots, its lowercase flags and its owner
//! mark stay. Then the entry that came is retired, and the chain that was there is freed, at the last close of whoever has it open.
//! No cluster is allocated, so it works on a full disk.
//!
//! A cut before that write leaves both files. A cut after it leaves both names on one chain, which [`FatFs::resolve_duplicates`]
//! mends before the volume is written again; it must know which name goes. So the entry that comes is told apart first: its
//! last-access DATE is set to 0, which the FAT specification gives the meaning "not kept", and the one write gives the name that stays
//! a date. [`stays_first`] reads that, and only of two entries on one chain. Where another system gave the entry that goes a date again
//! after the cut, the resolver's older rule holds (the entry that lies lower on the disk stays): the contents stay then too, but `to`
//! can be the name that goes. On x86 a volume whose clean mark nobody keeps is marked not clean around the two writes, so that the next
//! boot walks it only then. When both entries are in one sector the retire is part of the one write, and there is no such
//! state. The old chain is then marked used and has no name: lost clusters, which cost room and nothing else.

use super::replace::{self, SlotAt};
use super::{lfn_retire_in_sector, with_dir_lock_src, BlockSource, FatError, FatFs, FatKind, SECTOR_SIZE};
use crate::fs::openobj;
use crate::fs::vfs::{fat_err, row_err, VfsError, BUSY, IN_USE};

/// The date words of an entry.
const ACCESSED: core::ops::Range<usize> = 18..20;
/// 1980-01-01, where there is no clock.
const FIRST_DAY: u16 = 0x0021;

/// Byte 12: the name is shown in lower case (its base, its extension).
const LOWER: u8 = 0x18;

/// One name, as located.
#[derive(Clone, Copy)]
struct End {
    at: SlotAt,
    first: u32,
    size: u32,
}

impl End {
    fn slot(&self) -> (u64, usize) {
        (self.at.lba, self.at.off)
    }
    /// Is `buf` a sector in which this name still has these contents?
    fn is(&self, buf: &[u8], first: u32, size: u32) -> bool {
        replace::slot_entry_is(buf, self.at.off, Some(&self.at.name), Some(first)) && super::u32le(buf, self.at.off + 28) == size
    }
}

/// Two raw entries with one chain, one of which came by a cut [`over`]: does the first of them stay? `None`: not such a pair.
pub(super) fn stays_first(x: &[u8], y: &[u8]) -> Option<bool> {
    let same = x[11] == y[11] && x[13..18] == y[13..18] && x[20..32] == y[20..32];
    let none = |e: &[u8]| e[ACCESSED] == [0, 0];
    (same && none(x) != none(y)).then(|| none(y))
}

impl FatFs {
    fn end(&self, dir: u32, leaf: &str) -> Result<(End, bool), VfsError> {
        let (de, lba, off) = self.locate_in_dir(dir, leaf).map_err(fat_err)?;
        let raw = self.entry_raw_at(lba, off).map_err(fat_err)?;
        if !replace::slot_entry_is(&raw, 0, None, Some(de.first_cluster())) {
            return Err(VfsError::Backend(BUSY)); // another entry than the one located: asked again
        }
        let mut name = [0u8; 11];
        name.copy_from_slice(&raw[..11]);
        Ok((End { at: SlotAt { lba, off, name }, first: de.first_cluster(), size: de.size }, de.is_dir))
    }

    /// What the name says now: `Some(true)` it has these contents, `Some(false)` it has not, `None` it cannot be read.
    fn says(&self, e: &End, first: u32, size: u32) -> Option<bool> {
        let mut b = [0u8; SECTOR_SIZE];
        self.rd_sector(e.at.lba, &mut b).ok().map(|()| e.is(&b, first, size))
    }

    /// The bytes 11..32 of the name `d` become `fields`, if it still has the contents `(first, size)`. What it had.
    fn fields_put(&self, d: &End, (first, size): (u32, u32), fields: &[u8; 21]) -> Result<[u8; 21], FatError> {
        with_dir_lock_src(self.source, "name_over", || {
            let mut b = [0u8; SECTOR_SIZE];
            self.rd_sector(d.at.lba, &mut b)?;
            if !d.is(&b, first, size) {
                return Err(FatError::Stale);
            }
            let at = d.at.off + 11..d.at.off + 32;
            let mut was = [0u8; 21];
            was.copy_from_slice(&b[at.clone()]);
            b[at].copy_from_slice(fields);
            let w = self.wr_sector(d.at.lba, &b);
            replace::seq_moved();
            w.map(|()| was)
        })
    }

    /// `s`'s bytes 11..32, with the flags of `d`'s own name: byte 12 is about the name, not the contents.
    fn fields_for(&self, s: &End, d: &End) -> Result<[u8; 21], FatError> {
        let (sr, dr) = (self.entry_raw_at(s.at.lba, s.at.off)?, self.entry_raw_at(d.at.lba, d.at.off)?);
        let mut f = [0u8; 21];
        f.copy_from_slice(&sr[11..32]);
        f[1] = dr[12];
        Ok(f)
    }

    /// The step on the disk. `Err`: both names have what they had, but for [`FatError::HalfMoved`], after which both may name the new
    /// contents until the volume is mended; nothing is freed then.
    fn name_over(&self, s: &End, d: &End, since: u32) -> Result<(), FatError> {
        let fields = self.fields_for(s, d)?;
        if s.at.lba == d.at.lba {
            let r = with_dir_lock_src(self.source, "name_over_one", || {
                let mut b = [0u8; SECTOR_SIZE];
                self.rd_sector(d.at.lba, &mut b)?;
                if !d.is(&b, d.first, d.size) || !s.is(&b, s.first, s.size) {
                    return Err(FatError::Stale);
                }
                b[d.at.off + 11..d.at.off + 32].copy_from_slice(&fields);
                let trail = lfn_retire_in_sector(&mut b, s.at.off, None);
                let w = self.wr_sector(d.at.lba, &b);
                replace::seq_moved();
                Ok((w, trail))
            });
            let (w, trail) = r?;
            if let Err(e) = w {
                // The disk said no: did it do it?
                match self.says(d, s.first, s.size) {
                    Some(true) => {}
                    Some(false) => return Err(e),
                    None => return Err(FatError::HalfMoved),
                }
            }
            self.lfn_retire_prior(s.at.lba, trail);
            return Ok(());
        }

        let mark = self.unclean()?;
        let r = self.name_over_two(s, d, fields, since);
        if mark && r != Err(FatError::HalfMoved) && replace::barrier(self.source, since, true).is_ok() {
            let _ = self.clean_put(true); // left not clean, the next boot looks at the volume: no harm
        }
        r
    }

    /// The clean mark of the volume, entry 1 of the FAT.
    fn clean_put(&self, clean: bool) -> Result<(), FatError> {
        let bit = if self.kind == FatKind::Fat32 { 0x0800_0000 } else { 0x8000 };
        let e = self.fat_entry_copy(1, 0)?;
        self.set_fat_entry(1, if clean { e | bit } else { e & !bit })
    }

    /// Does the volume say that it was closed cleanly?
    pub(super) fn is_clean(&self) -> Result<bool, FatError> {
        let bit = if self.kind == FatKind::Fat32 { 0x0800_0000 } else { 0x8000 };
        self.fat_entry_copy(1, 0).map(|e| e & bit != 0)
    }

    /// Before the two writes: `true` when the volume was marked clean and is marked not clean now. A removable disk has its own keeper
    /// of the mark (`removable::RemFat`); on aarch64 every boot walks the volume.
    fn unclean(&self) -> Result<bool, FatError> {
        if !cfg!(target_arch = "x86_64") || crate::fs::removable::owns(self.source) || !self.is_clean()? {
            return Ok(false);
        }
        self.clean_put(false).map(|()| true)
    }

    /// The step for two names in two sectors.
    fn name_over_two(&self, s: &End, d: &End, mut fields: [u8; 21], since: u32) -> Result<(), FatError> {
        const DAY: core::ops::Range<usize> = ACCESSED.start - 11..ACCESSED.end - 11;
        // The name that goes is told apart, and that is on the disk before the step. It also takes the lowercase flags of the name
        // that stays: the two entries then differ in the date alone, and a mender that knows no more than that finds them equal.
        let (sr, dr) = (self.entry_raw_at(s.at.lba, s.at.off)?, self.entry_raw_at(d.at.lba, d.at.off)?);
        let (mut own, mut was) = ([0u8; 21], [0u8; 21]);
        own.copy_from_slice(&sr[11..32]);
        was.copy_from_slice(&dr[11..32]);
        let mut told = own;
        told[DAY].fill(0);
        told[1] = own[1] & !LOWER | was[1] & LOWER;
        // Not done after all: `from` as it was. At worst it has lost its last-access date.
        let undone = |e: FatError| {
            let _ = self.fields_put(s, (s.first, s.size), &own);
            Err(e)
        };
        if let Err(e) = self.fields_put(s, (s.first, s.size), &told).and_then(|_| replace::barrier(self.source, since, false)) {
            return undone(e);
        }
        let day = match crate::clock::fat_stamp().1 {
            0 => FIRST_DAY,
            d => d,
        };
        fields[DAY].copy_from_slice(&day.to_le_bytes());

        // The step.
        if let Err(e) = self.fields_put(d, (d.first, d.size), &fields) {
            match self.says(d, s.first, s.size) {
                Some(true) if e != FatError::Stale => {}
                Some(_) => return undone(e),
                None => return Err(FatError::HalfMoved),
            }
        }
        // It is on the disk before the other name goes, or the disk could keep the second write alone.
        let back = |e: FatError| match self.fields_put(d, (s.first, s.size), &was) {
            Ok(_) => undone(e),
            Err(_) => Err(FatError::HalfMoved),
        };
        if let Err(e) = replace::barrier(self.source, since, true) {
            return back(e);
        }
        if let Err(e) = self.mark_dir_deleted_if(s.at.lba, s.at.off, Some(&s.at.name), s.first) {
            match self.says(s, s.first, s.size) {
                Some(false) => {}
                Some(true) => return back(e),
                None => return Err(FatError::HalfMoved),
            }
        }
        Ok(())
    }
}

/// `from` (parent, leaf) takes the name `to`, which is taken. The caller asked the authority, holds the volume lock, and knows that
/// they are two entries.
pub(crate) fn over(fs: &FatFs, from: (u32, &str), to: (u32, &str)) -> Result<(), VfsError> {
    let src: BlockSource = fs.source;
    super::settle_dirent(src).map_err(fat_err)?;
    let since = replace::losses(src);
    let ((s, s_dir), (d, d_dir)) = (fs.end(from.0, from.1)?, fs.end(to.0, to.1)?);
    match (s_dir, d_dir) {
        (false, true) => return Err(VfsError::IsADirectory),
        (true, false) => return Err(VfsError::NotADirectory),
        (true, true) => {
            if from.0 != to.0 || d.first == 0 {
                return Err(VfsError::Unsupported); // a folder that changes its parent, as in `rename`
            }
            if fs.read_dir(d.first).map_err(fat_err)?.iter().any(|e| !matches!(e.name(), "." | "..")) {
                return Err(VfsError::Backend("not-empty"));
            }
        }
        _ => {}
    }
    if s.first != 0 && s.first == d.first {
        return Err(VfsError::Backend("io")); // two names on one chain already: for a checker, and never a chain to free
    }
    if d.first != 0 {
        fs.chain_clusters(d.first).map_err(fat_err)?; // a chain that cannot be walked is not one to free
    }
    let gone_row = replace::acl_token(fs, src, s.at.lba, s.at.off);
    let ns = replace::ns_hold(src);
    if replace::slot_open(src, s.at.lba, s.at.off) {
        return Err(VfsError::Backend(IN_USE));
    }
    // The name keeps the owner row it had; the row corroborates the first cluster, which changes.
    let row = replace::acl_load(fs, src, d.at.lba, d.at.off, d.first).map_err(row_err)?;
    let mut adm = replace::admit_old(&ns, d.at.lba, d.at.off).map_err(|()| VfsError::Backend(BUSY))?;
    if let Some(marked) = row {
        if !replace::acl_zero(src, d.at.lba, d.at.off, marked) {
            return Err(VfsError::Backend("acl"));
        }
    }
    // Who has the old contents open keeps them; who has the new ones open keeps those, under the other name.
    let pinned = if d_dir { openobj::fat_slot_gone(src, d.at.lba, d.at.off); false } else { openobj::fat_begin_unlink(src, d.at.lba, d.at.off, d.first, d.size) };
    let follows = openobj::fat_begin_unlink(src, s.at.lba, s.at.off, s.first, s.size);
    let r = fs.name_over(&s, &d, since);
    let orphan = pinned && openobj::fat_end_unlink(src, d.at.lba, d.at.off, r.is_ok());
    if follows {
        match r {
            Ok(()) => openobj::fat_moved(src, s.slot(), d.slot(), fs.entry_raw_at(d.at.lba, d.at.off).ok()),
            Err(_) => { openobj::fat_end_unlink(src, s.at.lba, s.at.off, false); }
        }
    }
    if let Some(marked) = row {
        let first = if r.is_ok() { s.first } else { d.first };
        if !replace::acl_rekey(src, d.at.lba, d.at.off, first, marked) {
            serial_println!("[fat] rename-over: the owner row of {}:{} was not renewed", d.at.lba, d.at.off);
        }
    }
    r.map_err(fat_err)?;
    replace::acl_gone(src, s.at.lba, s.at.off);
    let held = !d_dir && replace::defer_old(&ns, &mut adm, src, d.at.lba, d.at.off, d.first, false);
    drop(ns);
    replace::acl_drop(src, s.at.lba, s.at.off, gone_row);
    if d.first != 0 && !held && !orphan {
        if let Err(e) = fs.free_chain(d.first) {
            serial_println!("[fat] rename-over: the old chain {} was not freed err={:?} (lost clusters)", d.first, e);
        }
    }
    Ok(())
}

/// `tests fatover`: every cut of the step, on the removable FAT disk that is there. Both files are written new, the rename loses
/// power at its k-th write, the volume is mended as at its next mount, and then: `to` is whole, old or new; the new contents are
/// under one name at least; and removing `from`, where it is still there, does not hurt `to`.
#[cfg(feature = "witness")]
pub mod fixture {
    use super::super::replace::wrhook;
    use crate::fs::vfs::{Keep, MountTable, KERNEL_PRINCIPAL as K};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    fn bytes(n: u32, base: u8, step: u32) -> Vec<u8> {
        (0..n).map(|i| base + (i % step) as u8).collect()
    }

    /// The whole of `p`, or why not.
    fn whole(mt: &MountTable, p: &str) -> Option<Vec<u8>> {
        let st = mt.stat(p).ok()?;
        mt.read(p, 0, st.size as usize).ok().filter(|b| b.len() as u64 == st.size)
    }

    /// One pair of names, cut at each write in turn: how many writes, how many cuts left two names, and what went wrong first.
    fn sweep(mt: &MountTable, src: super::BlockSource, from: &str, to: &str) -> (u32, u32, Option<String>) {
        let (old, new) = (bytes(9000, b'a', 23), bytes(13000, b'A', 19));
        let (mut k, mut twice) = (0u32, 0u32);
        loop {
            if mt.put_file(to, &old, K).is_err() || mt.put_file(from, &new, K).is_err() {
                return (k, twice, Some(format!("k={} not-written", k)));
            }
            wrhook::arm(src, wrhook::CUT, k, None);
            let r = mt.rename_over(from, to, K, K, Keep::Program);
            let writes = wrhook::disarm();
            let Ok(fs) = super::super::mount_source(src) else { return (k, twice, Some(format!("k={} mount", k))) };
            let two = mt.stat(from).is_ok() && whole(mt, to).as_ref() == Some(&new);
            let res = fs.resolve_duplicates("fixture");
            let (f, t) = (whole(mt, from), whole(mt, to));
            let good = !res.skipped
                && match (&f, &t) {
                    (Some(f), Some(t)) => *f == new && *t == old,
                    (None, Some(t)) => *t == new && mt.stat(from).is_err(),
                    _ => false,
                };
            if !good {
                return (k, twice, Some(format!("k={} from={:?} to={:?} rc={:?}", k, f.map(|v| v.len()), t.map(|v| v.len()), r)));
            }
            twice += two as u32;
            if f.is_some() {
                let kept = whole(mt, to);
                if mt.unlink(from, K).is_err() || whole(mt, to) != kept {
                    return (k, twice, Some(format!("k={} removing from hurt to", k)));
                }
            }
            // The same write refused, and refused though it was done, with the power on: all or nothing, with nothing to mend.
            for mode in [wrhook::ERR, wrhook::ERR_AFTER] {
                if mt.put_file(to, &old, K).is_err() || mt.put_file(from, &new, K).is_err() {
                    return (k, twice, Some(format!("k={} mode={} not-written", k, mode)));
                }
                wrhook::arm(src, mode, k, None);
                let r = mt.rename_over(from, to, K, K, Keep::Program);
                wrhook::disarm();
                let (f, t) = (whole(mt, from), whole(mt, to));
                let good = if r.is_ok() { f.is_none() && t.as_ref() == Some(&new) } else { f.as_ref() == Some(&new) && t.as_ref() == Some(&old) };
                if !good {
                    return (k, twice, Some(format!("k={} mode={} from={:?} to={:?} rc={:?}", k, mode, f.map(|v| v.len()), t.map(|v| v.len()), r)));
                }
            }
            let _ = mt.unlink(from, K);
            if writes <= k {
                return (k, twice, r.err().map(|e| format!("whole run: {:?}", e))); // no write was cut: the last run was a whole one
            }
            k += 1;
        }
    }

    /// Two files of one size and one time that have nothing to do with each other, one with no access date: the mender leaves both.
    fn healthy(mt: &MountTable, src: super::BlockSource, x: &str, y: &str) -> bool {
        let body = bytes(5000, b'a', 23);
        if mt.put_file(x, &body, K).is_err() || mt.put_file(y, &body, K).is_err() {
            return false;
        }
        let raw = |p: &str| mt.fat_slot(p).and_then(|r| r.ok()).map(|(_, l, o, raw)| (l, o, raw));
        let (Some((l, o, rx)), Some((_, _, ry)), Ok(fs)) = (raw(x), raw(y), super::super::mount_source(src)) else { return false };
        // `y`'s times and a date; `x` the same times and none.
        let mut f = [0u8; 21];
        f.copy_from_slice(&rx[11..32]);
        f[2..7].copy_from_slice(&ry[13..18]);
        f[11..15].copy_from_slice(&ry[22..26]);
        f[super::ACCESSED.start - 11..super::ACCESSED.end - 11].fill(0);
        let first = super::super::replace::slot_first(&rx, 0);
        let mut name = [0u8; 11];
        name.copy_from_slice(&rx[..11]);
        let e = super::End { at: super::SlotAt { lba: l, off: o, name }, first, size: body.len() as u32 };
        if fs.fields_put(&e, (first, body.len() as u32), &f).is_err() {
            return false;
        }
        let before = (raw(x), raw(y));
        let res = fs.resolve_duplicates("fixture");
        !res.skipped && res.pairs == 0 && res.retired == 0 && (raw(x), raw(y)) == before && before.0.is_some() && whole(mt, x).as_ref() == Some(&body) && whole(mt, y).as_ref() == Some(&body)
    }

    pub fn selftest() {
        let skip = |why: &str| serial_println!(":: FATOVER: -> SKIP reason={} ::", why);
        let mt = crate::shell::vfs_mount_table();
        let names = crate::fs::removable::mounted_names();
        let Some((vol, src)) = names.iter().find_map(|n| {
            let s = crate::fs::removable::source_named(n)?;
            super::super::mount_source(s).ok()?.write_veto().is_none().then(|| (format!("/volumes/{}", n), s))
        }) else {
            return skip("no removable FAT disk that can be written");
        };
        let mut fx = match crate::fs::fixture::Fx::open(&mt, &vol, "FATOVER") {
            Ok(fx) => fx,
            Err(why) => return skip(&why),
        };
        // A before B on the disk, and long names whose slots lie before the entry.
        let (Some(a), Some(b)) = (fx.mkdir(&mt, "A"), fx.mkdir(&mt, "B")) else {
            fx.close(&mt);
            return skip("no folders");
        };
        let dir = String::from(fx.dir());
        let healthy = healthy(&mt, src, &format!("{}/H1.TXT", a), &format!("{}/H2.TXT", b));
        let legs = [
            ("up", format!("{}/F.TXT", b), format!("{}/T.TXT", a)),
            ("down", format!("{}/F.TXT", a), format!("{}/T.TXT", b)),
            ("long", format!("{}/a new file with a long name.txt", b), format!("{}/The Name That Stays.txt", a)),
            ("one", format!("{}/F.TXT", dir), format!("{}/T.TXT", dir)),
        ];
        let (mut line, mut bad) = (format!("healthy={} ", if healthy { "ok" } else { "FAIL" }), !healthy);
        for (name, from, to) in &legs {
            let (writes, twice, why) = sweep(&mt, src, from, to);
            bad |= why.is_some();
            line.push_str(&format!("{}={} writes={} two-names={} ", name, if why.is_none() { "ok" } else { "FAIL" }, writes, twice));
            if let Some(w) = why {
                serial_println!("[fatover] leg={} {}", name, w);
            }
        }
        if let Ok(fs) = super::super::mount_source(src) {
            let t0 = crate::arch::ms();
            let res = fs.resolve_duplicates("fixture");
            line.push_str(&format!("walk entries={} ms={} ", res.scanned, crate::arch::ms().saturating_sub(t0)));
        }
        fx.own_tree(&mt);
        fx.close(&mt);
        serial_println!(":: FATOVER: {}-> {} ::", line, if bad { "FAIL" } else { "PASS" });
    }
}
