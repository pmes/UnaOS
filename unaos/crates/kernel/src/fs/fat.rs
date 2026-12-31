// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! FAT16 / FAT32 reader (+ U9 in-place writer, + U10 grow/create allocator) built on the generic
//! block device.
//!
//! PI-FS-3: the read walkers parse VFAT **long filenames** (the 0x0F-attribute LFN component slots that
//! precede a short 8.3 entry) — accumulated across sector/cluster boundaries by [`LfnBuf`], checksum-
//! validated against the short entry, and decoded UTF-16→UTF-8 into `DirEntry`'s inline long-name buffer.
//! [`DirEntry::name`] returns the long name when present (else the 8.3 short name); `eq_name` matches
//! EITHER spelling. **Subdirectory traversal** to arbitrary depth is served by [`FatFs::read_dir`] (the
//! FAT16 fixed root, the FAT32 root cluster chain, and any subdirectory cluster chain all resolve through
//! one API — a directory's `first_cluster()` is the chain head). PI-FS-3 was READ-only; **FATLFN** (2026-09-22) adds the inverse — see the §FATLFN block at the FILE TAIL.
//!
//! Handles both a **superfloppy** (the FAT BPB sits at LBA 0, no partition table) and an
//! **MBR-partitioned** disk (an MBR at LBA 0 whose partition entry points at the BPB). All
//! multi-byte on-disk fields are little-endian. Parsing is read-only — a mis-parse can at worst
//! report garbage, never corrupt a volume. The mutating entry points are [`FatFs::write_at`]
//! (U9: a bounded **in-place overwrite** — read-modify-writes only data sectors already in an
//! existing chain; never grows, allocates, frees, or touches the FAT/directory) and, since U10,
//! [`FatFs::write_grow`] (extend a file: allocate + zero-fill + chain new clusters, then bump the
//! directory `size`) and [`FatFs::create_in_root`] (add a fresh 0-length root-directory entry). The
//! U10 allocation invariants are FAT-safety-critical: **every FAT mutation writes ALL `num_fats` copies**
//! ([`FatFs::set_fat_entry`]); the free search is **bounded** and returns `NoSpace` when full
//! ([`FatFs::alloc_cluster`]); a new cluster is **zero-filled before it joins a chain**; and the
//! directory `size` (the reader's truth) is bumped **last**, so a crash mid-grow leaves a consistent
//! smaller file. FAT type is determined strictly by the data-cluster count per the Microsoft FAT
//! specification (the only correct method). FAT12 and non-512-byte logical sectors are rejected.
//!
//! **FATGROW (2026-08-22) — directories grow too.** Until this arc, allocation had a file half and no
//! directory half: `write_grow` extended a FILE's cluster chain, but a DIRECTORY whose every 32-byte slot
//! held a live entry answered `NoSpace` forever, and four doc-comments said so ("extending a directory
//! chain is out of scope"). That is reachable, not theoretical — a 4 KiB cluster is 128 slots and a VFAT
//! long name spends `1 + ceil(chars / 13)` of them, so an ordinary directory fills its first cluster after
//! a few dozen creates. [`FatFs::grow_dir_chain`] closes it by composing the SAME primitives `write_grow`
//! uses — `alloc_cluster` (claim in all FAT copies, then **zero-fill**) then one `set_fat_entry` to link
//! the old tail — so the U10 invariants above extend to directories unchanged. Two things make a
//! directory grow SAFER than a file grow rather than riskier: a directory has no `size` field to publish,
//! so there is nothing that can outrun its data; and an appended all-`0x00` cluster is itself a correct
//! end-of-directory marker, so the volume is consistent at every instant of the operation. The variants
//! differ where the FORMAT differs, not where this driver chooses to: the FAT32 root is an ordinary chain
//! and grows, while the FAT16 fixed root is sized at format time by `BPB_RootEntCnt` and **cannot** —
//! that `NoSpace` is permanent and correct. Growth stops at the spec's 65 536-entry directory cap.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering};
// aarch64: the F2 M3 witness counter. x86 + `witness`: the roster tripwire's overlap tallies.
#[cfg(any(target_arch = "aarch64", feature = "witness"))]
use core::sync::atomic::AtomicU32;

/// Logical sector size we support. This equals the USB block device's block size (512 on every
/// stick we target); the BPB's `bytes_per_sector` must agree, so one FAT sector maps 1:1 onto one
/// device block and the LBA math stays exact.
const SECTOR_SIZE: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatError {
    /// No block device is registered (storage not brought up).
    NoDisk,
    /// A block read failed or returned short.
    Io,
    /// No recognizable FAT16/FAT32 volume (neither superfloppy nor MBR partition).
    NotFat,
    /// A FAT variant we do not implement (FAT12, or a non-512-byte logical sector).
    Unsupported,
    /// The named entry was not found in the directory.
    NotFound,
    /// The entry is a directory where a file was expected.
    IsDirectory,
    /// The cluster chain is malformed (free/bad cluster mid-chain, or a loop).
    BadChain,
    /// U10: no free space — the free-cluster search found no free cluster (volume full). FATGROW: a directory
    /// that is merely out of SLOTS no longer lands here, because a cluster-chain directory now grows; what
    /// still does is the FAT16 fixed root (which cannot grow, by the format) and a directory that has reached
    /// the FAT spec's 65 536-entry cap. Surfaces as `-ENOSPC`.
    NoSpace,
    /// PARTITION (GR9): a derived LBA fell outside THIS volume's own extent (`part_lba .. part_lba +
    /// vol_sectors`). Distinct from [`FatError::Io`] on purpose: `Io` means the medium refused a legal
    /// access, this means the filesystem asked for a sector that is not its to touch — a bug or a corrupt
    /// on-disk field, caught before it reached the medium. Never returned on a healthy volume, because
    /// [`parse_bpb`] rejects at mount time any BPB whose total-sector claim exceeds its partition.
    OutOfVolume,
    /// WEDGE-8 (F3): the storage driver is busy (the xHCI controller loan is held by another
    /// context) and this call refused to wait for it — a masked span must NEVER block on a driver
    /// lock (that wait is the F3 deadlock), and an unmasked one already waited its bounded budget.
    /// The RMW wrappers ([`with_fat_lock_src`]/[`with_dir_lock_src`]) retry it OUTSIDE the masked
    /// span; exhaustion surfaces as `-EAGAIN` — the caller may retry, nothing was mutated.
    Busy, NoMemory, Stale, // FATREPLACE (SR10253): `Stale` = a size/chain publish refused because the entry no longer names the chain the writer started from (a replace landed); nothing was published. `NoMemory` (BUSYACCOUNTS SR10241) = the buffer for a whole-file read could not be allocated: retryable, never "unsupported"/"oversize"
    /// SR10299: a move whose old entry could not be removed, nor seen again (or the new one not taken back): both names may be on the
    /// disk, on one cluster chain.
    HalfMoved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatKind {
    Fat16,
    Fat32,
}

/// PI-FS-3: the widest long name we carry inline. A VFAT LFN is at most 255 UTF-16 code units; its
/// UTF-8 encoding can be up to 3 bytes per BMP unit, so a fully-3-byte 255-unit name needs 765 bytes.
/// We store the decoded UTF-8 inline (keeps `DirEntry: Copy` and `name() -> &str` — no signature churn
/// on the presentation callers); a name whose UTF-8 would not fit falls back to its 8.3 short name.
const LNAME_MAX: usize = 768;

/// LAYOUT (orin 18): the on-medium directory that holds the launchable programs — the ESP's
/// `APPS/`, bound in the namespace at `/apps` (`shell::EXEC_ROOT`). An 8.3 SHORT name by
/// construction — and it stays one by CHOICE now rather than by the driver's limit: FATLFN gave the
/// create path VFAT long names (§FATLFN, file tail), but the staging scripts (`arroyo`, `builder`,
/// `make-fat-img.sh`) spell it this way and every lookup is case-insensitive, so `apps`/`Apps`/`APPS` reach it.
pub const APPS_DIR: &str = "APPS";

/// A parsed directory entry. Carries the on-disk short (8.3) name (uppercase, e.g. `KERNEL.ELF`) and,
/// when VFAT long-file-name (LFN) entries preceded it and validated (PI-FS-3), the decoded UTF-8 long
/// name. `name()` returns the long name when present, else the short; `eq_name` matches EITHER, so a
/// lookup by the long spelling OR the 8.3 short both resolve.
#[derive(Clone, Copy)]
pub struct DirEntry {
    name: [u8; 12], // 8.3 short name: "NAME.EXT", NUL-padded (max 8 + '.' + 3 = 12)
    name_len: u8,
    /// PI-FS-3: decoded UTF-8 long name; `lname_len == 0` means "no LFN — use the 8.3 short name".
    lname: [u8; LNAME_MAX],
    lname_len: u16,
    pub is_dir: bool,
    pub size: u32,
    first_cluster: u32,
    // JD16: raw FAT last-write timestamp, kept as the two packed on-disk words (time @0x16, date @0x18)
    // so read-side parsing costs nothing and existing callers stay byte-identical. Decoded on demand via
    // `mtime()`. An all-zero pair (host tools sometimes leave the field 0, and a kernel-created entry has
    // no RTC to stamp) means "no timestamp" — see `FatTimestamp::is_zero`.
    mtime_time: u16,
    mtime_date: u16,
}

/// A decoded FAT last-write timestamp (JD16). FAT stores the moment as two packed 16-bit words with
/// **2-second resolution and NO timezone** (the on-disk value is wall-clock local time as whatever tool
/// wrote it saw it; there is no stored UTC offset to correct by, so we present the packed fields
/// verbatim). The FAT epoch is **1980-01-01**; the packed year field is an offset from 1980. An all-zero
/// on-disk pair decodes to the sentinel year 1980 with month/day 0 — a value that never occurs in a real
/// stamp — so callers use `is_zero()` to render those honestly rather than printing a bogus date.
#[derive(Clone, Copy)]
pub struct FatTimestamp {
    pub year: u16, // full year, e.g. 2026 (1980 + packed offset)
    pub month: u8, // 1..=12 (0 only in the all-zero sentinel)
    pub day: u8,   // 1..=31 (0 only in the all-zero sentinel)
    pub hour: u8,  // 0..=23
    pub min: u8,   // 0..=59
    pub sec: u8,   // 0..=58, even (FAT stores seconds/2)
}

impl FatTimestamp {
    /// True when the on-disk stamp was all-zero — no meaningful last-write time was recorded (a host
    /// tool that left the field 0, or a kernel-written entry, which has no RTC to stamp — see §JD16).
    pub fn is_zero(&self) -> bool {
        self.month == 0 && self.day == 0
    }
}

impl DirEntry {
    /// The entry's short (8.3) name as text (e.g. `"KERNEL.ELF"`).
    fn short_name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("?")
    }

    /// The display name: the decoded VFAT long name when one is present (PI-FS-3), else the 8.3 short
    /// name. The long-name bytes are always valid UTF-8 (built by `LfnBuf::decode_into`), so the
    /// `unwrap_or` fallback to the short name never triggers in practice.
    pub fn name(&self) -> &str {
        if self.lname_len > 0 {
            core::str::from_utf8(&self.lname[..self.lname_len as usize]).unwrap_or_else(|_| self.short_name())
        } else {
            self.short_name()
        }
    }

    /// Case-insensitive match against EITHER the long name or the 8.3 short name. Short names are stored
    /// uppercase on disk (so `cat hello.txt` finds `HELLO.TXT`); with PI-FS-3 a lookup by the long
    /// spelling (`cat .fseventsd`) also resolves. The long compare is ASCII-case-insensitive byte-wise —
    /// exact for the ASCII names our callers use; non-ASCII long names match only by identical bytes.
    fn eq_name(&self, other: &str) -> bool {
        let short = &self.name[..self.name_len as usize];
        if short.len() == other.len()
            && short.iter().zip(other.bytes()).all(|(a, b)| a.eq_ignore_ascii_case(&b))
        {
            return true;
        }
        if self.lname_len > 0 {
            let long = &self.lname[..self.lname_len as usize];
            return long.len() == other.len()
                && long.iter().zip(other.bytes()).all(|(a, b)| a.eq_ignore_ascii_case(&b));
        }
        false
    }

    /// The entry's first data cluster — the chain head a `read_at` walk starts from (U6b: `SYS_OPEN`
    /// stores this in its per-task file-descriptor table so a later `SYS_READ` needs no re-scan of the
    /// directory). Read-only accessor; `0` for an empty/zero-length file (never a valid data cluster).
    pub fn first_cluster(&self) -> u32 {
        self.first_cluster
    }

    /// JD16: decode the entry's FAT last-write timestamp from its two packed on-disk words. Packing
    /// (FAT spec): the DATE word holds `year-1980` in bits 15..9, month (1..12) in bits 8..5, day
    /// (1..31) in bits 4..0; the TIME word holds hour in bits 15..11, minute in bits 10..5, and
    /// seconds/2 in bits 4..0 (hence the 2-second resolution). No timezone is stored. An all-zero pair
    /// decodes to the `is_zero()` sentinel (month/day 0).
    pub fn mtime(&self) -> FatTimestamp {
        let d = self.mtime_date;
        let t = self.mtime_time;
        FatTimestamp {
            year: 1980 + (d >> 9),
            month: ((d >> 5) & 0x0F) as u8,
            day: (d & 0x1F) as u8,
            hour: (t >> 11) as u8,
            min: ((t >> 5) & 0x3F) as u8,
            sec: ((t & 0x1F) * 2) as u8,
        }
    }
}

/// A classified 32-byte directory slot: `End` (a 0x00 marker — stop scanning this directory), `Skip` (a
/// deleted 0xE5, long-file-name component, or volume-label slot — not a real entry), or `Entry` (a parsed
/// 8.3 file/dir entry). The single source of truth for the on-disk dirent format, so the read walkers
/// (`scan_dir_sector`) and the U10 write-side locator (`locate_in_*`) never diverge on how a slot is parsed.
enum DirSlot {
    End,
    Skip,
    Entry(DirEntry),
}

/// Classify one 32-byte directory slot per the FAT short-entry rules.
fn classify_dir_slot(e: &[u8]) -> DirSlot {
    match e[0] {
        0x00 => return DirSlot::End,  // no more entries in this directory
        0xE5 => return DirSlot::Skip, // deleted entry
        _ => {}
    }
    let attr = e[11];
    if attr & 0x0F == 0x0F {
        return DirSlot::Skip; // long-file-name component
    }
    if attr & 0x08 != 0 {
        return DirSlot::Skip; // volume label
    }
    // 8.3 name: base (8) '.' ext (3), each with trailing spaces trimmed. 0x05 in byte 0 is an
    // escaped 0xE5 (a legitimate leading byte, distinct from the deleted marker).
    let mut name = [0u8; 12];
    let mut n = 0usize;
    let mut base = 8usize;
    while base > 0 && e[base - 1] == b' ' {
        base -= 1;
    }
    for k in 0..base {
        name[n] = if k == 0 && e[0] == 0x05 { 0xE5 } else { e[k] };
        n += 1;
    }
    let mut ext = 3usize;
    while ext > 0 && e[8 + ext - 1] == b' ' {
        ext -= 1;
    }
    if ext > 0 {
        name[n] = b'.';
        n += 1;
        for k in 0..ext {
            name[n] = e[8 + k];
            n += 1;
        }
    }
    DirSlot::Entry(DirEntry {
        name,
        name_len: n as u8,
        lname: [0u8; LNAME_MAX],
        lname_len: 0,
        is_dir: attr & 0x10 != 0,
        size: u32le(e, 28),
        first_cluster: ((u16le(e, 20) as u32) << 16) | u16le(e, 26) as u32,
        // JD16 read-side: last-write time @0x16 (22), last-write date @0x18 (24). Stored raw; decoded
        // by DirEntry::mtime(). Creation time (@0x0E/0x10) is left unread — mtime is what `ls -l` shows.
        mtime_time: u16le(e, 22),
        mtime_date: u16le(e, 24),
    })
}

/// U10: one legal 8.3 character (upcased), or `None` if the byte cannot appear in a short name. The reserved
/// set (`" * + , . / : ; < = > ? [ \ ] |`), spaces, and control bytes are rejected; letters are upcased so a
/// created name matches how `classify_dir_slot` reads it back (short names are stored uppercase on disk).
fn to_upper_83(b: u8) -> Option<u8> {
    let up = b.to_ascii_uppercase();
    match up {
        b'A'..=b'Z'
        | b'0'..=b'9'
        | b'_'
        | b'-'
        | b'~'
        | b'!'
        | b'#'
        | b'$'
        | b'%'
        | b'&'
        | b'\''
        | b'('
        | b')'
        | b'@'
        | b'^'
        | b'{'
        | b'}' => Some(up),
        _ => None,
    }
}

/// U10: format an 8.3 name (e.g. `"FRESH.BIN"`) into the on-disk 11-byte space-padded field (`"FRESH   BIN"`),
/// or `None` if it is not a representable short name (LFN, subdirectory paths, and multi-dot names are out of
/// scope this arc). Base is 1..=8 chars, extension 0..=3, each a legal 8.3 char. The result re-parses (via
/// `classify_dir_slot`) to the same textual name, so a freshly created entry is found by the same `eq_name`.
fn format_83(name: &str) -> Option<[u8; 11]> {
    let mut out = [b' '; 11];
    let bytes = name.as_bytes();
    let (base, ext): (&[u8], &[u8]) = match name.find('.') {
        Some(i) => {
            let ext = &bytes[i + 1..];
            // Reject a trailing dot ("FILE.") or a second dot ("A.B.C"): neither is a distinct 8.3 name.
            // "FILE." would store as "FILE" and never re-parse (classify_dir_slot) back to "FILE.", so a later
            // find_located("FILE.") would miss it and create_in_root would write a DUPLICATE "FILE" entry.
            if ext.is_empty() || ext.contains(&b'.') {
                return None;
            }
            (&bytes[..i], ext)
        }
        None => (bytes, &[][..]),
    };
    if base.is_empty() || base.len() > 8 || ext.len() > 3 {
        return None;
    }
    for (k, &b) in base.iter().enumerate() {
        out[k] = to_upper_83(b)?;
    }
    for (k, &b) in ext.iter().enumerate() {
        out[8 + k] = to_upper_83(b)?;
    }
    Some(out)
}

/// PI-FS-3: the VFAT long-file-name checksum — computed over a short entry's 11 on-disk name bytes
/// (Microsoft FAT spec). Every LFN component slot stores this checksum at offset 13; a component whose
/// checksum disagrees with the short entry it precedes is orphaned (from a deleted/renamed file) and is
/// discarded, so a stale LFN run can never mislabel a live short entry.
fn lfn_checksum(short11: &[u8; 11]) -> u8 {
    let mut sum: u8 = 0;
    for &b in short11.iter() {
        sum = (((sum & 1) << 7).wrapping_add(sum >> 1)).wrapping_add(b);
    }
    sum
}

/// PI-FS-3: accumulates the VFAT long-file-name component slots (attribute 0x0F) that physically PRECEDE
/// a short (8.3) entry, then decodes them into a UTF-8 long name once the short entry is reached. LFN
/// components appear in REVERSE order — the LAST component first, flagged by bit 6 (0x40) in its ordinal
/// byte — so we see the highest ordinal first and place each component's 13 UTF-16 units at
/// `(ordinal-1)*13`. A run is accepted only when it is contiguous (ordinals N..1 with no gap), every
/// component carries the same checksum, and that checksum matches the short entry's name field. Any
/// inconsistency (out-of-range ordinal, checksum split, non-descending sequence, a deleted/volume-label
/// slot interrupting the run) marks the buffer broken and the entry falls back to its 8.3 short name.
struct LfnBuf {
    /// Up to 20 components × 13 UTF-16 code units (VFAT caps a name at 255 chars → ≤ 20 components).
    units: [u16; 20 * 13],
    max_ord: usize, // highest ordinal seen (0 = no active run)
    prev_ord: usize, // last ordinal consumed, for the descend-by-one contiguity check
    checksum: u8,
    broken: bool,
}

impl LfnBuf {
    fn new() -> Self {
        LfnBuf { units: [0u16; 20 * 13], max_ord: 0, prev_ord: 0, checksum: 0, broken: false }
    }

    /// Drop any partially-accumulated run (a live short entry with no LFN, a deleted slot, a volume
    /// label, or an inconsistency all break the run).
    fn reset(&mut self) {
        self.max_ord = 0;
        self.prev_ord = 0;
        self.broken = false;
    }

    /// Consume one 0x0F long-name component slot `e` (32 bytes).
    fn push(&mut self, e: &[u8]) {
        let b0 = e[0];
        let is_last = b0 & 0x40 != 0;
        let ord = (b0 & 0x1F) as usize;
        let cksum = e[13];
        if ord == 0 || ord > 20 {
            self.broken = true; // impossible ordinal — poison the run
            return;
        }
        if is_last {
            // Start a fresh run: the last component (highest ordinal) leads the reversed sequence.
            self.reset();
            self.max_ord = ord;
            self.checksum = cksum;
            self.prev_ord = ord + 1; // so the contiguity check below accepts this first component
        }
        if self.max_ord == 0 {
            self.broken = true; // a non-last component with no active run — orphan
            return;
        }
        if cksum != self.checksum || ord + 1 != self.prev_ord {
            self.broken = true; // checksum split, or a gap / non-descending ordinal
            return;
        }
        self.prev_ord = ord;
        // The 13 UTF-16 units live at three disjoint spans within the slot (offsets 1, 14, 28).
        const OFFS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
        let base = (ord - 1) * 13;
        for (k, &o) in OFFS.iter().enumerate() {
            self.units[base + k] = u16le(e, o);
        }
    }

    /// The short entry `short11` (its 11 on-disk name bytes) has been reached: if a complete, checksum-
    /// matching LFN run accumulated, decode it into `de`'s long name. Consumes (resets) the run either
    /// way, so the next entry starts clean.
    fn attach(&mut self, short11: &[u8; 11], de: &mut DirEntry) {
        let ok = self.max_ord != 0
            && !self.broken
            && self.prev_ord == 1 // descended contiguously all the way to component 1
            && lfn_checksum(short11) == self.checksum;
        if ok {
            self.decode_into(de);
        }
        self.reset();
    }

    /// Decode the accumulated UTF-16 units (up to the 0x0000 terminator) into `de.lname` as UTF-8. On a
    /// name whose UTF-8 would overflow `LNAME_MAX`, leaves `de` untouched (falls back to the 8.3 name).
    fn decode_into(&self, de: &mut DirEntry) {
        let total = self.max_ord * 13;
        let mut n = 0usize;
        while n < total && self.units[n] != 0x0000 {
            n += 1; // stop at the NUL terminator; trailing 0xFFFF padding sits beyond it
        }
        let mut buf = [0u8; LNAME_MAX];
        let mut len = 0usize;
        for ch in core::char::decode_utf16(self.units[..n].iter().copied()) {
            let c = ch.unwrap_or('\u{FFFD}');
            let mut tmp = [0u8; 4];
            let s = c.encode_utf8(&mut tmp);
            if len + s.len() > LNAME_MAX {
                return; // too long to carry inline — keep the 8.3 fallback
            }
            buf[len..len + s.len()].copy_from_slice(s.as_bytes());
            len += s.len();
        }
        if len == 0 {
            return;
        }
        de.lname = buf;
        de.lname_len = len as u16;
    }
}

/// Parse one 512-byte directory sector, appending real file/dir entries to `out`, threading the VFAT
/// long-name accumulator `lfn` across sector (and cluster) boundaries so a long name split across the
/// slot preceding a short entry is reassembled correctly. Returns `true` if a 0x00 (end-of-directory)
/// marker was reached, telling the caller to stop scanning. LFN component slots (attr 0x0F) feed `lfn`;
/// a deleted slot or volume label breaks any run in progress; each real short entry consumes the run.
fn scan_dir_sector(
    sec: &[u8; SECTOR_SIZE],
    out: &mut alloc::vec::Vec<DirEntry>,
    lfn: &mut LfnBuf,
) -> bool {
    // FATLFN: the per-slot sequence that used to be written out here is now `classify_dir_slot_lfn`
    // (§FATLFN, file tail), because the write-side LOCATOR has to run the IDENTICAL one and did not.
    // `locate_in_dir_sectors` classified each slot with the bare `classify_dir_slot`, which never
    // attaches a long name, so `locate_in_dir(dir, "<a long name>")` answered `NotFound` for an entry
    // `read_dir` listed by that exact spelling — the two walkers disagreed about what a directory holds,
    // and `prtscr`'s no-overwrite rule (screenshot.md §5, "the lookup goes through the filesystem
    // because `locate_in_dir` matches on both the 8.3 short name and any long name") was asserting a
    // property the locator did not have. One function, two callers, no second copy of the rule.
    for i in 0..(SECTOR_SIZE / 32) {
        match classify_dir_slot_lfn(&sec[i * 32..i * 32 + 32], lfn) {
            DirSlot::End => return true, // end of directory
            DirSlot::Skip => continue,
            DirSlot::Entry(de) => out.push(de),
        }
    }
    false
}

/// A mounted FAT volume: the fully-resolved geometry needed to walk the FAT, the root directory,
/// and cluster chains. All LBAs are **absolute** (device-relative), already offset by the
/// partition start, so callers pass them straight to `block::read_block`.
pub struct FatFs {
    kind: FatKind,
    /// Absolute LBA of the volume's boot sector (0 for a superfloppy).
    part_lba: u64,
    bytes_per_sec: u32,
    sec_per_clus: u32,
    reserved: u32,
    num_fats: u32,
    /// Sectors per FAT.
    fat_sz: u32,
    /// Absolute LBA of the first FAT.
    fat_start: u64,
    /// Absolute LBA of cluster 2 (start of the data region).
    data_start: u64,
    /// FAT32 root directory's first cluster (0 on FAT16).
    root_cluster: u32,
    /// FAT16 fixed root directory: absolute start LBA and length in sectors (0 on FAT32).
    root_dir_lba: u64,
    root_dir_sectors: u32,
    /// Number of data clusters. Valid cluster numbers are `2 ..= count_of_clusters + 1`.
    count_of_clusters: u32,
    /// K1 M2.2: `BS_VolID`, the volume serial number the formatter stamped into the boot sector (offset 0x27 on
    /// FAT16, 0x43 on FAT32). Read-only; exposed via [`FatFs::volume_fingerprint`] as one half of the UNAFS.ATR
    /// volume binding (a FOREIGN volume or a REFORMAT — a different serial/cluster-count — is rejected, so its
    /// rows never attach to this volume; a full byte-for-byte clone preserves both and is NOT rejected — offline
    /// tampering is out of scope).
    vol_id: u32,
    /// PI-FS-5: `BS_VolLab`, the 11-byte volume label the formatter stamped into the boot sector (offset 0x2B on
    /// FAT16, 0x47 on FAT32). Read-only; space-padded on disk, surfaced trimmed by [`FatFs::label`] for `fdiskfo`.
    /// A blank/`NO NAME    ` field renders as empty (the caller shows a `-` then).
    vol_label: [u8; 11],
    /// PIUSB-27: which block device every sector read of this volume routes to. `Default` for the
    /// globally-registered device (SD on the Pi); `Usb` for a read-only mount of the USB stick read
    /// straight through the xHCI controller.
    source: BlockSource,
    /// PARTITION (GR9): this volume's extent in sectors, measured from `part_lba`. It is the BPB's
    /// own `tot_sec`, and at mount time it was proven `<=` the containing partition's declared length
    /// (see [`parse_bpb`]), so `part_lba .. part_lba + vol_sectors` is a sub-range of the partition.
    /// Every sector access this file makes is checked against it by [`FatFs::in_extent`] — that check,
    /// not the arithmetic, is what makes a FAT on partition 1 incapable of reaching partition 2.
    vol_sectors: u64, top: u32, pub(crate) ns_pub: bool, // FATREPLACE R16: `write_grow`'s publish takes the aarch64 EL0 volume's NAMESPACE around itself (a FatBackend write/truncate sets it; EL0 callers that already hold NAMESPACE never do)
    /// PARTITION (GR9): the MBR primary slot this volume was mounted from (1..=4), or 0 for a volume
    /// that did not come from an MBR entry (a superfloppy at LBA 0, or a GPT partition). Carried for
    /// the mount witness and `describe()` only; nothing keys behaviour off it.
    part_slot: u8,
    /// PARTITION (GR9): the containing partition as the block layer describes it, when this volume
    /// was found through a partition entry (`None` for a superfloppy — there is no container). It is
    /// consulted by [`FatFs::in_extent`] as a SECOND, independent bound: `vol_sectors` is what the
    /// volume's own BPB claims, this is what the partition table claims, and the two are written by
    /// different tools at different times. Agreeing at mount time (`parse_bpb` refuses a BPB larger
    /// than its partition) does not make one redundant at access time — a derived address is checked
    /// against both, so a wrong `vol_sectors` cannot by itself let an access leave the partition.
    range: Option<crate::drivers::block::PartitionRange>,
}

// ---- little-endian field readers ------------------------------------------------------------

#[inline]
fn u16le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

#[inline]
fn u32le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[allow(dead_code)] fn u64le(b: &[u8], off: usize) -> u64 {
    (u32le(b, off) as u64) | ((u32le(b, off + 4) as u64) << 32)
}

/// PIUSB-27: which block device a `FatFs` reads through. `Default` is the globally-registered block device
/// (`crate::drivers::block::read_block` — the microSD on the Pi, the USB stick on x86/QEMU); `Usb` reads the
/// USB mass-storage stick DIRECTLY through the xHCI controller (`read_block_usb`), independent of the block
/// layer's backend selector — so on the Pi (where the SD backend owns the global device) the USB stick can be
/// mounted alongside the SD-hosted unafs volume.
///
/// USBFALL F3 (was PIUSB-27): a `Usb`-sourced mount is NO LONGER read-only — USB-WRITE routed `write_sector`'s
/// `Usb` arm to the verified BOT WRITE(10) path (`drivers::block::write_block_usb`), so FAT, directory and data
/// writes DO reach the stick. Two consequences the rest of this file now states explicitly rather than assuming
/// away: the per-source lock-span cost documented on [`with_fat_lock`] (a `Usb` RMW is held under masked IRQs
/// for up to the BOT deadline, not for a polled sector transfer), and USBFALL F1 in `drivers::block`, which
/// stops a missing SD backend from silently redirecting `Default` writes onto this same stick.
///
/// SDHC-4b: `Sdhc` reads the card in the machine's INTERNAL SD slot directly through the SDHCI driver
/// (`drivers::block::read_block_sdhc`), independent of the backend selector — so on x86 the internal card
/// can be mounted alongside the USB stick that IS the boot volume, without either of them moving.
/// **It is READ-ONLY, unconditionally, in this arc**: [`write_sector`] and [`write_sectors`] refuse it with
/// a one-shot witness. That is the same blanket refusal PIUSB-27 shipped for `Usb`, and it is here for the
/// reason set out at length in `flight_recorder.rs` §SINGLE FAT WRITER — [`with_fat_lock`] / [`with_dir_lock`]
/// were INERT on x86 when this was written (real since FATREPLACE R12/R14), so a second MUTATOR there was a proven corruption generator
/// (A/B-measured cross-linked chains and stolen delete-witness snapshots), and adding a second mountable
/// volume must not quietly recreate it. As a READER a `Sdhc` mount cannot interact with anything: it is a
/// separate by-value `FatFs` sharing no state with the boot volume's mount, and the one cross-volume global
/// in this file (`ALLOC_HINT`) is read only by the cluster ALLOCATOR, which a read-only mount never enters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockSource {
    Default,
    Usb,
    /// USBREG (SO33): the USB block registry's SECOND and later disks — `UsbN(1)` is registry index
    /// 1, `UsbN(2)` index 2, and so on up to `drivers::block::MAX_USB_DISKS - 1`.
    ///
    /// ### Why an extra variant and not an index on `Usb`
    /// [`BlockSource::Usb`] means registry INDEX 0 and it means it everywhere — `read_block_usb`,
    /// [`crate::drivers::block::BlockHandle::Usb`], `/fs/usb`, the installer's USB row, the capture
    /// ladder's rung 2, every `mount_source(BlockSource::Usb)` in the tree. On the one-disk machine
    /// that is every x86 bench, every Pi bench and every QEMU leg, index 0 IS the disk, so those
    /// callers keep their exact pre-USBREG behaviour by keeping their exact spelling. Turning `Usb`
    /// into `Usb(0)` would have rewritten two dozen call sites to say the same thing, and each
    /// rewrite is a chance to say it wrong.
    ///
    /// ### What it costs, stated rather than hidden
    /// `handle_of(UsbN(_))` is [`crate::drivers::block::BlockHandle::Usb`], because `BlockHandle` is
    /// matched EXHAUSTIVELY in four modules outside this arc's lane and a fifth variant there is a
    /// build error in each. So a `UsbN` volume's `PartitionRange` and its `mbr_census` line are
    /// attributed to the USB handle without the index. That is a REPORTING limit, not a routing one:
    /// every sector of a `UsbN(n)` volume is read and written through this file's own dispatch, which
    /// carries the index into `drivers::block::read_block_usb_ix(n, …)`. Giving `BlockHandle` an
    /// index is the next arc, and `PartitionRange` is the reason to want it.
    UsbN(u8),
    /// SDHC-4b (x86, `sdhcblk` knob): the internal SD card, READ-ONLY. See the note above.
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    Sdhc,
    /// TEGRA-SDBLK (aarch64, `tegra` + `sdmmc`): the Orin devkit's microSD card, READ-ONLY.
    ///
    /// The aarch64 twin of `Sdhc`, and it exists for one reason: `BlockSource` is total over
    /// `crate::drivers::block::BlockHandle`, and that enum gained `SdMmc`. The gate is the same
    /// triple the block layer puts on the handle and on its four entry points, so on x86 and on the
    /// Pi this variant does not exist and this file is byte-identical to its pre-variant self.
    ///
    /// Read-only is not a policy stated here, it is the block layer's: `write_block_tegra_sd` refuses
    /// in every cfg (the card's only writer is the armed `sdmmc_arm` ladder in `sdmmc_tegra.rs`), so
    /// the write arms below cannot reach the medium even if [`BlockSource::write_veto`] were wrong.
    /// Nothing constructs this source today — `block::program_source` never returns the handle — so
    /// it routes a mount that only `mount_source` could ask for; binding one is
    /// `docs/dev/OS/10_INSTALL/orin-unafs-root.md` §3 item 4's job, behind its own knob.
    #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
    SdMmc, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] /** AHCIBOOT (x86, `ahci` knob): an internal SATA disk, addressed by its HBA PORT — the SAME number [`crate::drivers::block::BlockHandle::Ahci`] carries, so [`handle_of`] and [`source_of`] are a lossless bijection and neither enum can name a disk the other cannot. READ-ONLY, unconditionally: the block layer refuses every write and `drivers/ahci.rs` compiles no ATA write opcode. Unlike `UsbN` the number is NOT a registry index — see the block layer's AHCIBOOT section. */ Ahci(u8), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] /** NVMEBOOT (zenbook-ledger Z9): the NVMe namespace 1 — the SAME disk [`crate::drivers::block::BlockHandle::Nvme`] names, so [`handle_of`] / [`source_of`] stay a bijection. A FAT volume on it is READ-ONLY: the block layer admits a write only inside the boot's NVMe root grant, which is one UnaFS extent and never a FAT volume. */ Nvme,
}

impl BlockSource {
    /// FATVERB: this handle's name, spelled exactly as [`crate::drivers::block::SourceCensus`]
    /// spells it — so a refusal that prints both reads as one sentence
    /// ("source=sdhc ... handles=global=absent sdhc=present") instead of in two vocabularies.
    pub fn name(&self) -> &'static str {
        match self {
            BlockSource::Default => "global",
            BlockSource::Usb => "usb",
            // USBREG: `usb1`, `usb2`, `usb3` — the registry index, which is the only thing that
            // separates two cards in one reader by a name a person can read. A `&'static str` table
            // rather than a formatted string because this function's contract is `&'static str` and
            // an allocation in a witness path is a boot hazard; the table is indexed by the SAME
            // number the source carries, and an out-of-range index (impossible from
            // `live_sources`, which only emits live registry entries) renders as `usb?` instead of
            // panicking — a witness must never be the thing that stops a boot.
            BlockSource::UsbN(n) => match n {
                1 => "usb1",
                2 => "usb2",
                3 => "usb3",
                _ => "usb?",
            },
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            BlockSource::Sdhc => "sdhc",
            // Spelled exactly as `mbr_census` spells the same handle, for the same one-vocabulary
            // reason the `sdhc` arm above gives.
            #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
            BlockSource::SdMmc => "tegra-sd", #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => ahci_source_name(*p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => "nvme",
        }
    }

    /// FATVERB: may an ORDINARY FILE MUTATION (create / write / delete / mkdir) reach a volume
    /// mounted through this source? `None` = yes. `Some(reason)` = no, and the reason names the
    /// mechanism that says no.
    ///
    /// **On the source, not on the volume, and there is exactly one of these.** It answers a
    /// question about the HANDLE, not about any particular BPB, so a `FatFs` and a
    /// [`crate::fs::vfs::FatBackend`] mounted through the same handle cannot disagree about whether
    /// it is writable — which they could, and did, when `FatBackend::read_only` carried its own copy
    /// of the `Default` arm. [`FatFs::write_veto`] and `FatBackend::read_only` are both forwards to
    /// this function now.
    ///
    /// Why it exists: LAUNCH-AR pointed the exec legs at [`mount_program_source`], and FATVERB
    /// pointed the shell's twenty-five file verbs at the same call, because a shell where `ls` and
    /// `vug` disagree about which volume is the volume is not a shell. On a machine booted from the
    /// internal SD reader that call binds [`BlockSource::Sdhc`], which is READ-ONLY outside the
    /// reserved flight-recorder extent. Without a gate, `rm FOO` there would walk a real directory
    /// mutation down to [`write_sector`], collect [`FatError::Unsupported`] from SDHC-4c's permit,
    /// and surface as a per-sector I/O error on a volume that was never writable — and a multi-step
    /// verb (`write`'s delete-then-recreate, `mv`) would get PART-WAY. This is the layer that can
    /// say no in advance, before a half-finished mutation exists to be rolled back.
    ///
    /// **A prediction of the block layer's answer, not a second copy of it.** The `Default` arm
    /// asks [`crate::drivers::block::default_writable`] — the same predicate `write_block` itself
    /// enforces — so it cannot drift from it. The `Sdhc` arm is NOT a forward: it states SDHC-4c's
    /// standing answer for a span OUTSIDE the reserved extent, which is every span a file verb can
    /// name (the reserved file is staged by the host; the kernel never creates, grows or deletes
    /// it). The `Usb` arm defers to nothing at all — it is a flat assertion that USB-WRITE F3's BOT
    /// WRITE(10) path is verified and routed, and if that ever stops being true this arm is where
    /// the lie will be, not in the block layer.
    ///
    /// Conservative in one direction only. A `Some` can cost a write the permit would in principle
    /// have admitted (a file verb landing inside the reserved extent — unreachable, since reaching
    /// it means mutating the FAT or a directory entry, which SDHC-4c counts as a finding). A `None`
    /// cannot admit a write the block layer would refuse: `Default` defers, `Sdhc` never returns
    /// `None`, and `Usb` has an unconditional write path.
    pub fn write_veto(&self) -> Option<&'static str> {
        match self {
            // USBFALL F1 / FRGUARD: the global slot is refused in exactly one state — the boot
            // volume positively found on the OTHER handle. `unknown` and `unproven` fail OPEN.
            BlockSource::Default => {
                if crate::drivers::block::default_writable() {
                    None
                } else {
                    Some(DEFAULT_VETO)
                }
            }
            // USB-WRITE (F3): the stick's BOT WRITE(10) path is verified and routed.
            // USBREG: and it is the SAME path for every registry entry — `write_block_usb_ix` is
            // what `write_block_usb` calls with index 0 — so a second card cannot have a different
            // write posture from the first by accident. One arm, both spellings.
            BlockSource::Usb | BlockSource::UsbN(_) => None,
            // SDHCPOST (B155): a FORWARD to `drivers::block`'s §SDHCPOST — the ONE definition, which
            // `handle_write_veto`'s `Sdhc` arm also forwards to, so leg 8 of `sdwrite_posture_selftest` agrees BY CONSTRUCTION. This arm keeps its OWN string (it is printed about a FAT MOUNT; the block layer's twin is printed about the native root), and that string is ALSO condition 1's answer. SDHCRW (B166, R59, 2026-09-22): the POLARITY inverted under it — the callee's DEFAULT twin now ADMITS, and this string is reached only on the `sdw-ro` opt-out (or an image with no `sdw` ladder), so on a plain `./arroyo test` this arm returns `None` and a file verb reaches the card. It was an UNCONDITIONAL `Some(…)` — which is what flight 11's screenshot ran into.
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            BlockSource::Sdhc => crate::drivers::block::sdhc_write_veto(
                "the internal SD reader is mounted READ-ONLY \u{2014} this build carries the \
                 `sdw-ro` opt-out (UNAOS_SDW_RO=1), or no `sdw` write path at all; R59 makes rw \
                 the default and this string is what the EXCEPTION says",
            ),
            // TEGRA-SDBLK: a flat NO, and unlike the `Sdhc` arm there is no reserved extent to carve
            // an exception for — the block layer's `write_block_tegra_sd` refuses in EVERY cfg. This
            // arm is a forward to that standing answer, not a second policy.
            #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
            BlockSource::SdMmc => if crate::drivers::block::tegra_sd_writes_admitted() { None } else { Some(TEGRA_SD_VETO) }, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(_) => Some(AHCI_VETO), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => Some(NVME_VETO), // SDWRITE (A60): still a FORWARD, never a second policy — the block layer decides, this arm reports. AHCIBOOT: the `Ahci` arm is a flat NO with no reserved extent to carve an exception for — `write_block_ahci` refuses in EVERY cfg and the image compiles no ATA write opcode. A forward too, never a second policy.
        }
    }
}

/// TEGRA-SDBLK: the Orin microSD's standing write refusal, as [`BlockSource::write_veto`] reports it.
#[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
const TEGRA_SD_VETO: &str = "the Orin microSD is mounted READ-ONLY \u{2014} the block layer refuses \
                             every write to it, and the card's only writer is the armed sdmmc_arm \
                             ladder in sdmmc_tegra.rs (TEGRA-SDBLK)";

// FATVERB: the `Default` refusal names the guard that ACTUALLY refuses on this target, because
// there are two of them and they refuse for different reasons. Naming the wrong one in an operator-
// facing line sends the reader to the wrong forensics: on the Pi the question is "is the SD backend
// selected", on the rMBP it is "did the boot volume turn up on the other handle". A single blended
// string would have been false on both.
/// FRGUARD (x86 + `sdhcblk`): the boot volume was positively found on the other handle.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
const DEFAULT_VETO: &str = "the boot volume was found on another handle, so the block layer \
                            refuses writes through the global slot (FRGUARD / USBFALL F1)";
/// USBFALL F1 (aarch64 bare-metal): no SD backend is selected, so `write_block` fails closed
/// rather than substituting the USB stick.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const DEFAULT_VETO: &str = "the SD backend is not selected, so the block layer fails writes closed \
                            rather than substituting the USB stick (USBFALL F1)";
/// Targets with no canonical backend outside the global slot: `default_writable()` is a constant
/// `true` there, so this arm is unreachable and the string is never printed. Present for totality.
#[cfg(not(any(
    all(target_arch = "x86_64", feature = "sdhcblk"),
    all(target_arch = "aarch64", feature = "baremetal")
)))]
const DEFAULT_VETO: &str = "the block layer refuses writes through the global slot";

/// SDHC-4c: the internal SD card's write decision, in ONE place — superseding SDHC-4b's
/// `refuse_sdhc_write`, which returned `Unsupported` unconditionally from these same two call sites.
///
/// The seam is deliberately unchanged in shape: one function, both write entry points go through
/// it, one-shot witness, [`FatError::Unsupported`] on refusal (a refusal is policy, not a device
/// fault). What changed is the answer — it is now "yes IF the span lies inside the reserved
/// extent", which is a STRICTER statement than 4b's blanket no was a loose one: 4b refused at the
/// FAT layer and left `PartitionRange::write_block` as an unbounded route to the card, while this
/// bound is checked in absolute LBAs at the point the CMD24 is about to be issued.
///
/// See [`crate::fs::sdhc4c`] for the writable set and why it is closed.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
#[inline]
fn permit_sdhc_write(site: &str, lba: u64, count: u64) -> Result<(), FatError> {
    crate::fs::sdhc4c::permit_write(site, lba, count)
}

/// Read one 512-byte sector at absolute `lba` into `buf` from `source`. Treats a short copy as I/O error, so
/// callers can assume a full sector on success.
fn read_sector(source: BlockSource, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), FatError> {
    let r = match source {
        BlockSource::Default => crate::drivers::block::read_block(lba, buf),
        BlockSource::Usb => crate::drivers::block::read_block_usb(lba, buf),
        // USBREG: the index travels with the source into the block layer, which addresses the
        // transfer at that registry entry's own (slot, LUN). See `BlockSource::UsbN`.
        BlockSource::UsbN(n) => crate::drivers::block::read_block_usb_ix(n as usize, lba, buf),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::read_block_sdhc(lba, buf),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::read_block_tegra_sd(lba, buf), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::read_block_ahci_port(p, lba, buf), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::read_block_nvme(lba, buf),
    };
    match r {
        Ok(n) if n >= SECTOR_SIZE => { #[cfg(all(feature = "fatperf", target_arch = "aarch64"))] crate::fs::fatperf::note_sectors(1); Ok(()) } // FATFIX M2: read funnel #1
        // WEDGE-8 (F3): Busy is not an I/O failure — the controller is loaned out and this context
        // refused (masked) or exhausted (unmasked) its wait. Kept distinct so the RMW wrappers can
        // retry outside the masked span and user mode sees `-EAGAIN`, never a false `-EIO`.
        Err(crate::drivers::block::BlockError::Busy) => Err(FatError::Busy),
        _ => Err(FatError::Io),
    }
}

/// U9: write one full 512-byte sector at absolute `lba` from `buf`. The write half of `read_sector`; the
/// caller supplies a whole sector (a read-modify-write already merged the changed bytes). Any block error
/// is `FatError::Io`. Used ONLY by `write_at`, which passes only LBAs it walked out of an existing chain.
/// USB-WRITE (supersedes PIUSB-27's blanket refusal): a `Usb`-sourced volume routes to the verified
/// BOT WRITE(10) path (`write_block_usb`, MISSION-gated with an RMW+restore witness); any source
/// without a verified write path would still be refused here.
fn write_sector(source: BlockSource, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), FatError> { crate::fs::bootfat::raw_guard(source, "write_sector", lba)?; let fx = replace::wrhook::take(source, lba); if fx & 0x7f == 1 { return Err(FatError::Io); } if fx & 0x7f == 4 { return Err(FatError::Busy); } /* FATREPLACE (SR10253): `tests replace`'s write-fault hook, witness builds only (a constant 0 otherwise) */ // BOOTFATSEAM (B453, R99): the one place every FAT write passes refuses the sacred boot FAT unless `fat_unlock` is held
    // SDHC-4c: the internal SD card admits a write ONLY inside the reserved extent. Checked BEFORE
    // the block call, so a refused write issues no CMD24 and takes no card lock, however the volume
    // was mounted. Unarmed (the default, and every failure of the reserve pass) => refuses exactly
    // as SDHC-4b did.
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    if source == BlockSource::Sdhc {
        permit_sdhc_write("write_sector", lba, 1)?;
    }
    let r = match source {
        BlockSource::Default => crate::drivers::block::write_block(lba, buf),
        BlockSource::Usb => crate::drivers::block::write_block_usb(lba, buf),
        // USBREG: see `read_sector` — the index is the address, not a hint.
        BlockSource::UsbN(n) => crate::drivers::block::write_block_usb_ix(n as usize, lba, buf),
        // Reachable ONLY with the permit armed and this exact LBA inside the reserved extent — the
        // guard above returned otherwise.
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::write_block_sdhc(lba, buf),
        // TEGRA-SDBLK: `write_block_tegra_sd` IS the refusal (one-shot witness + `NotReady`), so this
        // arm cannot write. It is a forward to that refusal rather than a local `Err`, so there is
        // exactly one place in the tree that decides the Orin card's write answer.
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::write_block_tegra_sd(lba, buf), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::write_block_ahci_port(p, lba, buf), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::write_block_nvme(lba, buf), // AHCIBOOT: the block layer IS the refusal; forwarded so one place decides.
    };
    replace::wrhook::after(fx); let r = if fx & 0x7f == 2 && r.is_ok() { SECTOR_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed); Err(crate::drivers::block::BlockError::Io) } else { r }; /* FATREPLACE: written, then answered an error (err-after) */ if r.is_ok() { SECTOR_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed); } r.map_err(|e| match e { // LFNMV2 M2: counted on device Ok, folded onto this line (line-sensitive file)
        // WEDGE-8 (F3): see `read_sector` — Busy stays Busy so it can be retried, not mourned.
        crate::drivers::block::BlockError::Busy => FatError::Busy,
        _ => FatError::Io,
    })
}

// ===================== MULTIBLK (2026-07-29) — counted sector runs =====================
//
// Every writer below this point used to be a per-sector read-modify-write loop, and
// usb_xhci.md §12.1 priced exactly what that costs on real hardware: one flight-recorder
// reservation is ~730 BOT transactions and ~1460 awaited USB completion events, because the driver
// could move 512 bytes per round trip and this file dutifully asked it to, one sector at a time.
// That amplification (mechanism M1) is not itself the wedge — mechanism M2, a LOST completion event,
// is, and it remains unexplained. What M1 does is multiply M2's per-transaction hazard by a thousand
// until it is certain to be hit. Cutting the transaction count is therefore the structural repair
// available to us while M2's cause is still open, and it shrinks the exposure proportionally.
//
// Two independent wins, and it is worth keeping them separate because they compound:
//   1. CONTIGUITY — sectors inside one cluster are always consecutive on disk, and consecutive
//      clusters are consecutive LBAs, so a run can be handed to the block layer as ONE counted
//      transfer instead of N.
//   2. NO READ ON A FULL-SECTOR OVERWRITE — the old loop read every sector before writing it, even
//      when the caller's data covered the whole sector. That read exists only to preserve the bytes
//      OUTSIDE the written range, so it is needed only for a partial head or tail sector. Dropping
//      it on the interior is a further 2x on every data write.
//
// The seam is deliberately narrow: `read_sector` / `write_sector` above are untouched and still
// serve every partial-sector RMW, every FAT-entry mutation and every directory-slot mutation, so
// those paths keep the exact shape they were audited in. Only whole-sector RUNS come through here.

/// MULTIBLK: where the next `alloc_cluster` free search STARTS. This is the in-memory equivalent of
/// FAT32's FSInfo `FSI_Nxt_Free` field, and it exists for the reason every real driver keeps one:
/// restarting the scan at cluster 2 for every allocation makes allocating a run of clusters
/// quadratic in FAT sector reads, and on a USB stick each of those reads is a full BOT transaction.
/// It is advisory ONLY — `alloc_cluster` validates it into range, wraps back to cluster 2 when it
/// reaches the end, and still claims under the F3-M1 compare-and-claim — so a stale value (including
/// one left by a different volume, since this is a single global) can cost an extra wrap and can
/// never cost correctness. Deliberately not persisted to FSInfo: writing that sector would be a new
/// on-disk mutation on the destructive path, which this arc does not take.
static ALLOC_HINT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(2);

/// MULTIBLK: read a run of whole sectors starting at absolute `lba` into `buf`, chunked against the
/// block layer's published `MAX_BLOCKS_PER_OP`. `buf.len()` must be a non-zero multiple of
/// [`SECTOR_SIZE`]; anything else is a caller bug and returns `Io` rather than a partial result.
fn read_sectors(source: BlockSource, lba: u64, buf: &mut [u8]) -> Result<(), FatError> {
    if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
        return Err(FatError::Io);
    }
    let step = crate::drivers::block::MAX_BLOCKS_PER_OP * SECTOR_SIZE;
    let mut off = 0usize;
    while off < buf.len() {
        let take = core::cmp::min(step, buf.len() - off);
        let at = lba + (off / SECTOR_SIZE) as u64;
        let chunk = &mut buf[off..off + take];
        let r = match source {
            BlockSource::Default => crate::drivers::block::read_blocks(at, chunk),
            BlockSource::Usb => crate::drivers::block::read_blocks_usb(at, chunk),
            BlockSource::UsbN(n) => crate::drivers::block::read_blocks_usb_ix(n as usize, at, chunk),
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            BlockSource::Sdhc => crate::drivers::block::read_blocks_sdhc(at, chunk),
            #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
            BlockSource::SdMmc => crate::drivers::block::read_blocks_tegra_sd(at, chunk), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::read_blocks_ahci_port(p, at, chunk), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::read_blocks_nvme(at, chunk),
        };
        match r {
            Ok(n) if n == take => { #[cfg(all(feature = "fatperf", target_arch = "aarch64"))] crate::fs::fatperf::note_sectors((take / SECTOR_SIZE) as u64); } // FATFIX M2: read funnel #2
            Err(crate::drivers::block::BlockError::Busy) => return Err(FatError::Busy), _ => return Err(FatError::Io), // short read == error, exactly as `read_sector`. AETHERFONT (SR10231): Busy stays Busy, as `read_sector` keeps it — retryable; it reached ring 3 as -EIO (LINE-NEUTRAL fold, code first)
        }
        off += take;
    }
    Ok(())
}

/// MULTIBLK: write a run of whole sectors starting at absolute `lba` from `buf`, chunked against
/// `MAX_BLOCKS_PER_OP`. The write twin of [`read_sectors`], with the same whole-sector precondition.
/// Callers reach this ONLY for spans they have proven are fully covered by `buf`, which is what
/// makes it sound to issue the write with no preceding read.
fn write_sectors(source: BlockSource, lba: u64, buf: &[u8]) -> Result<(), FatError> { crate::fs::bootfat::raw_guard(source, "write_sectors", lba)?; let fx = replace::wrhook::take(source, lba); if fx & 0x7f == 1 { return Err(FatError::Io); } if fx & 0x7f == 4 { return Err(FatError::Busy); } /* FATREPLACE (SR10253): the write-fault hook, as `write_sector` (Busy: the first piece refused, nothing written) */ // BOOTFATSEAM (B453, R99): see `write_sector`
    if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
        return Err(FatError::Io);
    }
    // SDHC-4c: the WHOLE run is checked against the reserved extent before the loop starts, so a run
    // that is only partly inside it is refused ENTIRELY rather than half-written and then stopped.
    // Each chunk is then re-checked inside the loop against the same predicate — the run check is
    // the atomicity property, the per-chunk check is the bound, and neither is derived from the
    // other. See `write_sector`.
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    if source == BlockSource::Sdhc {
        crate::fs::sdhc4c::permit_span(
            "write_sectors(run)",
            lba,
            (buf.len() / SECTOR_SIZE) as u64,
        )?;
    }
    let step = crate::drivers::block::MAX_BLOCKS_PER_OP * SECTOR_SIZE;
    let mut off = 0usize;
    while off < buf.len() {
        let take = core::cmp::min(step, buf.len() - off);
        let at = lba + (off / SECTOR_SIZE) as u64;
        let chunk = &buf[off..off + take];
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        if source == BlockSource::Sdhc {
            permit_sdhc_write("write_sectors", at, (take / SECTOR_SIZE) as u64)?;
        }
        let r = match source {
            BlockSource::Default => crate::drivers::block::write_blocks(at, chunk),
            BlockSource::Usb => crate::drivers::block::write_blocks_usb(at, chunk),
            BlockSource::UsbN(n) => crate::drivers::block::write_blocks_usb_ix(n as usize, at, chunk),
            // Reachable ONLY with the permit armed and this chunk inside the reserved extent.
            #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
            BlockSource::Sdhc => crate::drivers::block::write_blocks_sdhc(at, chunk),
            // TEGRA-SDBLK: refuses, as the single-sector twin does. See `write_sector`.
            #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
            BlockSource::SdMmc => crate::drivers::block::write_blocks_tegra_sd(at, chunk), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::write_blocks_ahci_port(p, at, chunk), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::write_blocks_nvme(at, chunk), // AHCIBOOT: refuses, as the single-sector twin does.
        };
        if r.is_ok() { SECTOR_WRITES.fetch_add((take / SECTOR_SIZE) as u64, core::sync::atomic::Ordering::Relaxed); } if off + take >= buf.len() { replace::wrhook::after(fx); if fx & 0x7f == 2 && r.is_ok() { return Err(FatError::Io); } } r.map_err(|e| if off == 0 && e == crate::drivers::block::BlockError::Busy { FatError::Busy } else { FatError::Io })?; /* BLKBUSY (SR10274): Busy only when the FIRST chunk was refused (nothing written: fatswap_core's Busy contract); a later refusal stays Io */ // LFNMV2 M2: counted on device Ok, folded onto this line. FATREPLACE: the hook's callback after the run's last chunk; err-after = the whole run written, then Io
        off += take;
    }
    Ok(())
}

/// F2 (SMP-hardening): the FAT-table mutation lock. Serializes the read-modify-write of a FAT sector so two
/// cores mutating entries that fall in the SAME sector cannot interleave read/write and lose an update — and
/// so the mirrored FAT copies never diverge under concurrency. See [`with_fat_lock`] for the lock-span and the
/// arch reasoning; the flag it closes is the U11-M2b reaper's downstream `set_fat_entry` RMW (docs/MILESTONES).
///
/// aarch64-only on purpose. ⚠ PH-3 (2026-07-27) CORRECTED the reason: this comment previously claimed "the
/// aarch64 storage path is fully POLLED (emmc2)". That is NOT an invariant of any aarch64 build — the xHCI
/// BOT path IS reachable under this lock. `with_fat_lock` is gated on `target_arch` alone (no `baremetal`),
/// while `block::write_block`/`read_block` route to `emmc2` only under `cfg(baremetal)` AND only once the
/// runtime `BACKEND` atomic has been flipped by `emmc2::finish` → `block::register_sd`. So on aarch64-virt
/// (no `emmc2` compiled at all) BOT is the ONLY path, and on Pi metal a failed card init leaves BACKEND_XHCI
/// with a later-enumerated USB stick owning `BLOCK_DEVICE` (`block::publish_usb_geometry`).
///
/// THE REAL INVARIANT that makes the IRQ-masked span safe on aarch64 — it holds for BOTH backends:
///   (a) emmc2 is a bounded busy-poll; and
///   (b) the xHCI BOT pump (`xhci::pump_until_bot_done`) drains its event ring by POLLING, never from an IRQ
///       handler, and is bounded by a `now_cycles`/`hw_wait_budget` WALL-CLOCK deadline (CNTVCT keeps
///       advancing with the timer masked); its idle step is `arch::hlt`, whose `wfi` WAKES ON A PENDING
///       PHYSICAL INTERRUPT EVEN WITH PSTATE.I SET, and which is never a scheduler yield.
/// x86 is EXCLUDED because its `hlt` under a cleared IF never wakes — masking IRQs across it would hang; the
/// x86 side carries its own U11x concurrency model in `arch/x86_64` regardless. Full traced citation chain:
/// `docs/dev/OS/01_BOOT_HAL/arch_arm64.md` ("PH-3 — is the aarch64 block-write path 'fully polled emmc2'?").
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))] // FATREPLACE R12 (SR10253): both arches take it now (x86 under preempt-off, never masked)
static FAT_MUTATION: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

/// Run `f` under the FAT-table mutation lock (aarch64), or unchanged (other arches).
///
/// IRQ-masked via `arch::without_interrupts` so the hold is NON-PREEMPTIBLE: aarch64 EL0 syscalls run
/// I-unmasked and the U11-M2b reaper task is preemptible, so a metal timer preempt of a lock holder followed
/// by a re-entry into the FAT writer on that same core would deadlock (run queues never migrate → the
/// preempted holder never releases). Masking makes `FAT_MUTATION` a proper IRQ-safe spinlock at any core
/// count — the exact discipline the reaper's `IrqGuard` established. `without_interrupts` SAVES and restores
/// DAIF, so this nests correctly inside an already-masked caller (it never blindly unmasks).
///
/// LOCK SPAN: callers hold this ONLY across a single FAT-sector RMW (`set_fat_entry`'s bounded `num_fats`
/// read+write loop) — never across a free-search (`alloc_cluster`), a data-cluster zero-fill/write loop, or a
/// `mount()`. That structural rule is unchanged; what the span COSTS, however, is a property of the
/// [`BlockSource`] the RMW runs through, and USBFALL F2 states it per-source rather than as one blanket claim:
///
/// - [`BlockSource::Default`] — the pre-USB-WRITE premise, and still true. On Pi bare-metal the backend is the
///   microSD (`emmc2`, a polled CMD17/CMD24 busy-poll; USBFALL F1 now REFUSES a `Default` write when no SD
///   registered, so this arm can no longer be silently substituted by the stick). Under the QEMU raspi4b/virt
///   models the spin-loop degrades to a spin. Either way: a couple of bounded polled sector transfers, no
///   scheduler yield, microsecond-to-millisecond scale.
/// - [`BlockSource::Usb`] — NOT "a couple of bounded polled sector transfers". USB-WRITE made this source
///   writable (`write_sector` → `drivers::block::write_block_usb` → `xhci.storage_write10` → `scsi_write10` →
///   `bot_transfer` → `pump_until_bot_done`), whose wall-clock deadline is `arch::hw_wait_budget() * 3`
///   = 450_000_000 CNTVCT ticks (~8 s at the Pi's 54 MHz CNTFRQ), and whose pump body calls `crate::hlt()` —
///   i.e. a `wfi` executed with `PSTATE.I` MASKED by this very hold. It is bounded and it is NOT a deadlock
///   (WFI wakes on a pending physical interrupt even with I set — `arch/aarch64/mod.rs`), and the deadline is
///   honoured, so the volume stays consistent. But on a FAILING transfer the worst case is a multi-second,
///   non-preemptible hold (×`num_fats`): the scheduler cannot run, user mode is frozen, panel/input tasks stall.
///
/// The span is therefore honest-but-expensive on `Usb`, not "safe because polled". This is deliberately left
/// as a documented cost rather than a restructure: narrowing the span for one source would fork the RMW's
/// atomicity argument, and shortening the deadline belongs to the xHCI/BOT layer (out of this lane). What
/// USBFALL adds instead is EVIDENCE — see [`note_masked_usb_hold`], which witnesses the first masked-IRQ hold
/// taken on a `Usb` source so the cost is observable at the bench instead of inferred. Callers reach the lock
/// through [`with_fat_lock_src`]/[`with_dir_lock_src`], which carry the source explicitly: any NEW
/// `BlockSource` must answer this paragraph before it can be held across the RMW.
#[cfg(target_arch = "aarch64")]
#[inline]
fn with_fat_lock<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::sched::preemptoff::scoped(|| { // PREEMPTOFFARM (zenbook-ledger Z67): preempt-off, PSTATE.I as the caller had it (was without_interrupts; the doc above predates it: no ISR takes the lock, the claimants inside treat a preempt-off holder as masked). LINE-NEUTRAL fold
        let _guard = FAT_MUTATION.lock();
        f()
    })
}

/// Non-aarch64 (x86): the FAT-mutation lock — a passthrough until FATREPLACE R12, REAL since (preempt-off, never IRQ-masked:
/// see [`FAT_MUTATION`] for why masking across the x86 `hlt`-driven xHCI FAT path would hang). The rule at the end of this doc.
///
/// ⚠ THE X86 INVARIANT, STATED HONESTLY (2026-07-26; ROSTER AUDITED 2026-07-27; row 9 added 2026-08-21 — see the block below).
/// (Written when this was a passthrough; since R12/R14 both locks serialize each RMW, but a writer's LOCATED facts are not.) What keeps
/// the volume consistent is a discipline held ABOVE `fat.rs`, by its callers. That discipline is now written
/// down as a ROSTER, because it is caller-side and therefore only as good as the next caller added to it.
///
/// # THE X86 FAT-MUTATOR ROSTER (every x86 path that allocates/frees a cluster, writes a FAT entry, or
/// RMWs a directory sector). Full derivation + the interleavings in
/// `docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md` ("x86 FAT concurrency audit").
///
/// | # | Mutator | Context (core) | Gate | Serialized by |
/// |---|---------|----------------|------|---------------|
/// | 1 | `flight_recorder::reserve_log` — `delete_located` + `create_in_root` + one `write_grow` | BSP main loop, IF=1, NOT a scheduled task | always (x86); ONE-SHOT for the whole boot | PROGRAM ORDER: its call site (`main.rs`) precedes every `U*_probe_once` and `install_probe_once` in the same iteration, and all of them gate on the same `block::info()` that has only just become `Some`. No other mutator can exist yet. |
/// | 2 | `flight_recorder::write_log` — `write_at` only | BSP main loop | always | NOT A MUTATOR. Bounded to clusters already in the reserved chain; writes no FAT entry and no directory sector, so it cannot interact with any writer at all. |
/// | 3 | storage service task — `create_in_root` / `write_grow` / `delete_located` / `write_at` (`drivers/xhci/irqstorage.rs`) | `storage-svc` task, AP[0], PRIO_HIGH | `irqstorage` | ONE task draining `REQ_QUEUE` one request at a time; every submitter blocks on the request's `done` semaphore. A real single writer for everything that reaches it. |
/// | 4 | demo-chain pre-flights — `u10x_preflight_grow_file`, `u10_preflight_absent` (`arch/x86_64/syscall.rs`) | the `u6bx-launch`/`u7x-launch` LAUNCHER task, AP[1], PRIO_NORMAL | `witness` **and** `HELLO_STAGED` | PROGRAM ORDER on the ONE launcher task: each stage spins on the previous stage's `*_LAUNCH_DONE` before it starts, and mutates only BEFORE it spawns its fixture. |
/// | 5 | demo-chain drains — `u10_drain_{grow,create_grow,create_grow_delete,delete}`, `flush_drain_one` | same launcher task | `witness` | ditto — reached only after the launcher has observed its fixture's teardown (`cleared`). |
/// | 6 | `openf_release` / `u11m2_phase` — `submit_grow` / `submit_delete` | launcher task / fixture teardown | `irqstorage` | routed through row 3 (they are submitters, not mutators). |
/// | 7 | **`shell::dispatch_command`** — `create_in_dir`, `create_dir`, `write_grow`, `delete_located`, `remove_dir`, `rename_entry`, `move_entry`, and a raw `write <lba> <byte>` | **BSP GUI main loop, INLINE** (`main.rs`'s `handle_key`), NOT a scheduled task | **NONE — compiled unconditionally** | **NOTHING.** See the rule below. |
/// | 8 | `install::write_sectors` — raw GPT/FAT32 format writes | **ONE of two mutually exclusive contexts** — `kernel_main`'s inline GUI loop on the BSP (`main.rs:1755`) OR the `x86_usb_pump` service task on `svc_cpu` (`main.rs:5633`). NEVER both: see SPLIT-EXCLUSIVITY below | `installdemo` | PROGRAM ORDER **within whichever context is live** — not "on the BSP loop", which is only half true. Its blank-scratch-disk configuration independently leaves `HELLO_STAGED` false (rows 4/5 skip) and permanently fails row 1's reserve, and THAT clause is what carries this row's safety in both contexts. |
/// | 9 | **`holocron::flush_if_dirty`** — `create_in_dir` + `write_grow` + `delete_located` + `rename_entry` (the bond store's publish/swap) | **TWO contexts, on the same SPLIT-EXCLUSIVITY as row 8.** Its three storage-ready passes are NOT one context: `main.rs:1182` (BSP, *before* the split divergence and before any task is spawned), `main.rs:1651` (BSP inline GUI loop — split-declined only), and `main.rs:5559` (**`x86_usb_pump` on `svc_cpu`** — split-live only) | `holocron` | PROGRAM ORDER against rows 1/2/8 **because the live context is shared with them, whichever one it is** — pass `1651` sits in the same inline BSP loop as row 8's `1755`, and pass `5559` sits in the same `x86_usb_pump` body as row 8's `5633`. Pass `1182` precedes every spawn, so no other mutator exists yet. **NOT serialized against rows 3/4/5**, which run on APs — so an armed `holocron` build that ALSO carries `witness`/`irqstorage` has the same second-writer window row 7 documents, for the same reason (mutation concurrent with AP-side mutation, nothing between them). Default-quiet media leaves `witness` OFF and `holocron` OFF, so neither exists in a shipping boot. Note the store additionally DEFERS its flush while `EHCI_HID` is busy — that is a re-entrancy guard against the HID service pass, NOT serialization against rows 3/4/5, and must not be read as one. |
/// | 10 | `selfup_tegra::selfup_service` — `create_in_dir` + `write_grow` + `rename_entry` + `delete_located` (ORIN-SELFUP's whole-ESP stage-beside → flip) | **tegra boot core, inside `tegra_early_stop`, PRE-SCHEDULER** — the first non-x86 row, kept on this table because its subject is "what else can be mutating at the same time" for these SHARED verbs, and this arc gave them a new BOOT-TIME context (previously shell/syscall runtime only) | `tegra` **and** `selfup` — no x86 configuration compiles this context, so x86 timing is untouched | PROGRAM ORDER, single-threaded PROVEN not asserted: the one call site (`main.rs:2479`, appended to the ORIN-INSTALL-2 statement) runs BEFORE `start_secondaries` (`main.rs:2583`) issues the first PSCI `CPU_ON` and BEFORE the EL1 drop (`main.rs:2644`) — at that point exactly one core in the machine executes kernel code and no scheduler is running (it has not yet been entered — tasks can be enqueued, not dispatched). The invariant, stated exactly (rmbp's row-check correction 2026-08-25): before any spawned task is DISPATCHED — the JD2 console task is already spawned at `main.rs:2457`, but its own margin note (`main.rs:2492`) records it is not dispatched until `run_capstone_boot_core` — and before any second core is powered. NOT row 9's "precedes every spawn"; "before any dispatch" is the clause that catches a future scheduler-entry move, "before any spawn" was already false and would have stayed silently false. Anchors are the CONSTRUCTS (the ORIN-INSTALL-2 line / `start_secondaries` / `boot_tegra::drop_to_el1`); the line numbers were re-verified in the commit that added this row (2026-08-25) and drift with edits — re-verify before citing them onward. |
/// | 11 | `fs::geodew::job` (GEODEBACKUP B740, row added by GEODEMOD SR157) — `create` + `write` (`write_grow`) of the archive file and, on a refused backup, `unlink` (`delete_located`), all through the `MountTable` on `/volumes/<stick>`, a REMOVABLE FAT volume, never the boot FAT (R99's veto); a restore only READS the stick | the one-shot `geode` task, `smp::xhci_worker_cpu(0)` (never `hidstall::pump_cpu()`), PRIO_NORMAL; no worker core = `refused:no-worker-core`, never inline | `unafs` (x86) — its only submitter is Settings > Storage (`video/settings.rs` `backup`, `wc` + `unafs`) | `job::BUSY`: ONE geode job at a time, against ITSELF ONLY. **NOT serialized against row 7** (a shell write to the same stick from the BSP loop) **nor rows 3/4/5** on other APs — the same second-writer window rows 7 and 9 document, for the same reason; a default-quiet build (no `witness`/`irqstorage`) leaves row 7 the only other x86 writer, and only an operator typing into the same stick during a backup opens it. Recorded honestly, not fixed here (the rule below). | ROW 12 (FATREPLACE, LEDGER SR10253): every `FatBackend` mutator and `FatBackend::replace` hold ONE FAT volume try-lock (`fs/fat/replace.rs` `vol_lock`, bounded wait, busy past it), so they are serialized among themselves (row 11 included); NOT against rows 3, 4/5, 7, 9 nor the direct `FatFs` writers named there.
/// VERDICT: rows 1–6 and 8 are genuinely sequenced. Row 7 is NOT — the shell mutates the volume from the BSP
/// main loop with nothing between it and rows 3/4/5, which run on APs. It is unreachable in the QEMU
/// batteries (headless `-display none`: no HID key event ever reaches `handle_key` on x86 — the `poll_input`
/// feed in the main loop is aarch64-only) and harmless in shipping GUI/media builds (DEFAULT-QUIET leaves
/// `witness` OFF, so rows 4–6 do not exist and the shell is the sole writer). It becomes a REAL second-writer
/// window in exactly one configuration: an attended GUI boot built WITH `witness` (and/or `irqstorage`),
/// where a keystroke dispatched while the launcher chain is mid-`write_grow` interleaves two unsynchronized
/// cluster-chain mutations. Do not "fix" that here — see the rule.
///
/// SPLIT-EXCLUSIVITY — WHY ROWS 8 AND 9 ARE SEQUENCED WITHOUT EITHER OF THEM OWNING THE BSP LOOP.
///
/// Rows 8 and 9 each have TWO x86 call sites, and the roster used to describe both rows as "BSP main
/// loop". That was wrong for one site of each, and the row's stale line numbers hid it. The two sites
/// are mutually exclusive, and the mechanism is `run_bsp`'s divergence:
///
/// * `main.rs` decides the render/service split from `smp::online_aps()` — TWO DISTINCT CORES OR
///   NOTHING. On the taken branch it spawns `x86_render_service` and `x86_usb_pump` and the BSP then
///   calls `sched::run_bsp(0)`, whose signature is `-> !` and whose call site says so outright:
///   "Diverges — nothing below this line runs on this path." Everything later in `kernel_main` —
///   row 9's pass at `main.rs:1651` and row 8's site at `main.rs:1755` — is therefore UNREACHABLE
///   whenever the split is live.
/// * On the declined branch (`":: SCHED-X86: … the render/service split needs 2 distinct cores; GUI
///   stays inline on the BSP ::"`) `x86_usb_pump` is NEVER SPAWNED, so row 9's pass at `main.rs:5559`
///   and row 8's site at `main.rs:5633` — both inside that task's body — cannot run at all.
///
/// So exactly one context is live per boot, and in EITHER of them rows 8 and 9 are adjacent
/// statements in one loop body: `1651`/`1755` in the inline BSP loop, or `5559`/`5633` in
/// `x86_usb_pump`. Program order holds — but it holds because the CONFIGURATIONS ARE EXCLUSIVE, not
/// because either row runs on the BSP. A future reader who "fixes" row 8 by moving it onto the BSP
/// loop for consistency would break the exclusivity that is doing the work.
///
/// WHAT THIS DOES NOT BUY. In the split-live configuration rows 8 and 9 run on `svc_cpu`, a
/// PREEMPTIBLE scheduled task — so their mutual serialization is program order within one task body,
/// and nothing more. It is still no defence against rows 3/4/5 on other APs, exactly as row 9 says.
///
/// (Found by orin 3 in review of the row-9 addition, extended here: orin caught row 8's site, and
/// checking the claim turned up that row 9's own third pass is in `x86_usb_pump` too.)
///
/// THE RULE FOR A NEW X86 FAT WRITER: join one of the schemes above (submit through the storage service task,
/// or run in program order on the BSP main loop ahead of the launchers), and add yourself to this roster.
/// FATREPLACE R12 (SR10253) MADE THIS LOCK REAL, WITHOUT MASKING: x86 takes `FAT_MUTATION` under this CPU's preempt-off hold, interrupts as the caller had them (the old objection was to MASKING across the `hlt`-driven BOT pump, which this does not do). Every FAT-table write on x86 (set_fat_entry, alloc_cluster's and claim_run's compare-and-claim) is therefore exclusive across CPUs whoever the caller is (rows 1-12 alike); a dead holder is released by `sync::release_task`; a waiter spins preempt-off, bounded by the holder's device calls (a failing stick's per-sector BOT deadline is the worst case), as on aarch64. The witness tripwire below counts INSIDE the lock, so its FAT-table overlap count now reads 0 by construction (the directory count is still evidence).
#[cfg(all(not(target_arch = "aarch64"), not(feature = "witness")))]
#[inline(always)]
fn with_fat_lock<R>(f: impl FnOnce() -> R) -> R {
    let h = crate::arch::sched::preemptoff::hold(); let r = { let _guard = FAT_MUTATION.lock(); f() }; crate::arch::sched::preemptoff::put(h); r // FATREPLACE R12: the real x86 FAT lock (see the rule above)
}

/// Witness-build x86 [`with_fat_lock`]: the real R12 lock PLUS the roster tripwire (see
/// [`x86_rmw_tripwire`]). Behaviourally identical — it only counts.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
#[inline]
fn with_fat_lock<R>(f: impl FnOnce() -> R) -> R {
    let h = crate::arch::sched::preemptoff::hold(); let r = { let _guard = FAT_MUTATION.lock(); x86_rmw_tripwire(&FAT_RMW_INFLIGHT, &FAT_RMW_OVERLAPS, "FAT-table", f) }; crate::arch::sched::preemptoff::put(h); r // FATREPLACE R12: the real lock, the tripwire inside it
}

/// F3-M2: the DIRECTORY-sector mutation lock — the twin of [`FAT_MUTATION`] for EVERY directory-sector read-modify-write
/// in this file (the thirteen `with_dir_lock_src` bodies, the PEND paths since FATREPLACE R14, and the swap's
/// read-back before its free). FATREPLACE R14 (SR10253) made it REAL ON BOTH ARCHES: x86 had it as a passthrough,
/// so a direct writer's RMW could erase a swap's publish. Since R14 every directory write ALSO re-checks, under
/// this lock, the bytes it overwrites (`Stale` when they moved): the lock orders RMWs, the compare stops located
/// facts from landing late. One lock for the FAT and one for directories: a dir body never takes the FAT lock (the
/// fixture's `nametie_cb`, inside claim_run's FAT hold, is the one FAT -> DIR edge; the fixture runs it from one task).
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
static DIR_MUTATION: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

/// Run `f` under the directory-sector lock, both arches: this CPU preempt-off (interrupts as the caller had them,
/// never masked here), then RE-ENTRANT BY OWNER (`replace::me()`: the task id, or `cpu | 1<<63` outside a task;
/// ids are monotonic, so a dead holder's id never matches). THE NEST RULE: a nested holder (same owner) runs only
/// BEFORE the outer body's read (`rd_sector`'s PEND flush) or AFTER its write (a witness callback; the R14 holds
/// of `move_entry` / `rename_lfn_in_dir`, whose inner steps are whole RMWs in sequence). No ISR takes it (aarch64
/// refuses to nest from IRQ context and takes the plain path). LOCK SPAN: one sector RMW, or one R14 hold (at most
/// slots+2 RMWs of one directory, FAT reads only). A dead holder: x86 `sync::release_task`; aarch64 still leaks it.
#[cfg(target_arch = "aarch64")]
#[inline]
fn with_dir_lock<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::sched::preemptoff::scoped(|| { // PREEMPTOFFARM (zenbook-ledger Z67): preempt-off, PSTATE.I as the caller had it
        dir_lock_body(crate::arch::exceptions::in_irq(), f) // FATREPLACE R14: the owner-keyed re-entrant body (file tail)
    })
}

/// x86 [`with_dir_lock`] (FATREPLACE R14): the same owner-keyed re-entrant lock under this CPU's preempt-off hold
/// (`hold`/`put`, interrupts left as the caller had them — the old objection was to MASKING across the hlt-driven
/// BOT pump, which this does not do); the witness build keeps the roster tripwire INSIDE it (its directory
/// overlap count is expected to read 0 because it is counted inside the lock, as the FAT one has since R12).
#[cfg(all(not(target_arch = "aarch64"), not(feature = "witness")))]
#[inline]
fn with_dir_lock<R>(f: impl FnOnce() -> R) -> R {
    let h = crate::arch::sched::preemptoff::hold(); let r = dir_lock_body(false, f); crate::arch::sched::preemptoff::put(h); r
}

/// Witness-build x86 [`with_dir_lock`]: the R14 lock, the roster tripwire inside it (see [`x86_rmw_tripwire`]).
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
#[inline]
fn with_dir_lock<R>(f: impl FnOnce() -> R) -> R {
    let h = crate::arch::sched::preemptoff::hold(); let r = dir_lock_body(false, f); crate::arch::sched::preemptoff::put(h); r // the tripwire runs inside `dir_lock_body`, at depth 0 only
}

// ---------------------------------------------------------------------------------------------------------
// X86 ROSTER TRIPWIRE (`witness` builds only) — make a violation of the caller-side single-writer discipline
// documented on `with_fat_lock` SELF-REPORTING instead of showing up as a mystery cross-linked chain three
// arcs later.
//
// WHAT IT WATCHES: the two seams that ARE real locks on aarch64 — the FAT-sector RMW (`with_fat_lock`) and the
// directory-sector RMW (`with_dir_lock`). Those are precisely the spans where a second concurrent mutator
// corrupts the volume, and they are provably NON-NESTING, so a nonzero in-flight count at entry means a
// genuinely concurrent second mutator, never re-entrancy:
//   * `with_fat_lock` is taken by `set_fat_entry`, `alloc_cluster`'s and `claim_run`'s compare-and-claim, `with_fat_table_lock`
//     — and the claim body calls the lock-FREE `set_fat_entry_inner`, never `set_fat_entry` (that factoring
//     exists because the aarch64 lock is non-reentrant, so a nest would DEADLOCK there — the invariant is
//     enforced by aarch64, not merely assumed).
//   * `with_dir_lock` NESTS since FATREPLACE R14 (owner-keyed, see its doc): the tripwire counts at depth 0 only,
//     inside `dir_lock_body`, so a same-owner nest never counts. The FAT lock is never taken inside a dir body;
//     the one FAT -> DIR edge is the fixture's `nametie_cb` (single task).
//
// COST WHEN OFF: none. The whole family (statics, helper, and the tripwire-flavoured `with_*_lock`) is behind
// `feature = "witness"`; the knob-off definitions above are the same real locks without the count
// (passthroughs before R12/R14) — the DEFAULT-QUIET rule (boot/media builds leave `witness` off).
// COST WHEN ON: two relaxed atomics per sector RMW. It NEVER prints in a correct run, so it cannot perturb a
// battery verdict; the one line it can emit fires only when the roster has actually been violated.
// aarch64 is untouched by design — it holds REAL locks, and this is an x86-only invariant.
// ---------------------------------------------------------------------------------------------------------

/// Mutators currently inside a FAT-sector RMW (`with_fat_lock`). See the block above.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
static FAT_RMW_INFLIGHT: AtomicU32 = AtomicU32::new(0);
/// Mutators currently inside a directory-sector RMW (`with_dir_lock`).
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
static DIR_RMW_INFLIGHT: AtomicU32 = AtomicU32::new(0);
/// Sticky count of FAT-sector RMWs that began while another was already in flight.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
static FAT_RMW_OVERLAPS: AtomicU32 = AtomicU32::new(0);
/// Sticky count of directory-sector RMWs that began while another was already in flight.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
static DIR_RMW_OVERLAPS: AtomicU32 = AtomicU32::new(0);
/// One-shot latch so the tripwire reports at most ONE serial line per boot (a corrupting interleave tends to
/// repeat, and a spamming witness is a worse witness).
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
static RMW_TRIPPED: AtomicBool = AtomicBool::new(false);

/// Run one sector RMW with the roster tripwire around it: bump the in-flight count, and if it was ALREADY
/// nonzero, record the overlap (and report it once). Purely observational — `f` runs unchanged either way.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
#[inline]
fn x86_rmw_tripwire<R>(
    inflight: &AtomicU32,
    overlaps: &AtomicU32,
    what: &str,
    f: impl FnOnce() -> R,
) -> R {
    if inflight.fetch_add(1, Ordering::AcqRel) != 0 {
        overlaps.fetch_add(1, Ordering::Relaxed);
        if !RMW_TRIPPED.swap(true, Ordering::Relaxed) {
            serial_println!(
                ":: FATRACE: SECOND CONCURRENT x86 {} MUTATOR DETECTED — the caller-side single-writer roster (see fs/fat.rs `with_fat_lock`) has been violated; expect cross-linked chains ::",
                what
            );
        }
    }
    let r = f();
    inflight.fetch_sub(1, Ordering::AcqRel);
    r
}

/// Roster-tripwire tallies `(FAT-sector overlaps, directory-sector overlaps)` for the boot. Both `0` is the
/// expected reading — it is the evidence that the caller-side discipline held for every RMW that actually ran.
#[cfg(all(not(target_arch = "aarch64"), feature = "witness"))]
pub fn x86_rmw_overlaps() -> (u32, u32) {
    (
        FAT_RMW_OVERLAPS.load(Ordering::Relaxed),
        DIR_RMW_OVERLAPS.load(Ordering::Relaxed),
    )
}

/// USBFALL F2: one-shot latch for [`note_masked_usb_hold`].
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
static USBFALL_MASKED_USB_HOLD: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// USBFALL F2 witness: record the FIRST time a FAT/dir sector RMW takes the masked-IRQ mutation lock on a
/// [`BlockSource::Usb`] volume — the case the [`with_fat_lock`] LOCK SPAN paragraph calls out as bounded but
/// expensive (a `pump_until_bot_done` deadline of `hw_wait_budget()*3`, with `wfi` inside, held under
/// `PSTATE.I` masked). One line, once per boot, so the cost is OBSERVED at the bench rather than inferred;
/// the quantity still owed from metal is the actual stall on a FAILING BOT write, which QEMU cannot produce.
/// Behind the `witness` feature (UNAOS_WITNESS) — a default-quiet build compiles this away entirely and the
/// hold is byte-identical to pre-USBFALL.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
#[inline]
fn note_masked_usb_hold(source: BlockSource, site: &str) {
    // USBREG: every registry entry rides the same BOT transport and pays the same masked hold, so
    // the witness fires for all of them. A second card stalling under `PSTATE.I` while the first one
    // did not is exactly the observation this line exists to make.
    if !matches!(source, BlockSource::Usb | BlockSource::UsbN(_)) {
        return;
    }
    if !USBFALL_MASKED_USB_HOLD.swap(true, core::sync::atomic::Ordering::Relaxed) {
        serial_println!(
            ":: USBFALL: masked-IRQ FAT hold on the Usb source ({}) — span bounded by the BOT deadline, not by polled I/O ::",
            site
        );
    }
}

/// USBFALL F2: default-quiet / non-aarch64 build — the witness is compiled out.
#[cfg(not(all(target_arch = "aarch64", feature = "witness")))]
#[inline(always)]
fn note_masked_usb_hold(_source: BlockSource, _site: &str) {}

/// WEDGE-8 (F3): retry bounds for a `Busy` FAT/dir RMW — the masked closure found the storage
/// driver's controller loaned out and returned instantly (a masked context must never wait on a
/// driver lock; that wait IS the F3 deadlock). Each retry re-runs the WHOLE closure from outside
/// the `without_interrupts` span, with a `hlt()` between attempts so the scheduler can run the loan
/// holder to completion. Both bounds are needed: the attempt cap keeps the aarch64 masked path
/// (instant-`Busy` attempts, one timer tick apart) from spinning unbounded, and the wall-clock cap
/// keeps the x86 path (whose block layer already waits its own bounded budget per attempt) from
/// multiplying that budget by the attempt count. Exhaustion surfaces `FatError::Busy` → `-EAGAIN`:
/// the RMW never started, nothing was mutated, the caller may retry.
const RMW_BUSY_ATTEMPTS: u32 = 64;

/// USBFALL F2: [`with_fat_lock`], with the [`BlockSource`] the guarded RMW will run through made EXPLICIT.
/// Every `FatFs` call site uses this form so the span's per-source cost (see [`with_fat_lock`]'s LOCK SPAN
/// paragraph) is visible at the point the lock is taken, and so a newly added source cannot inherit the
/// "polled, therefore cheap" premise by accident.
///
/// WEDGE-8 (F3): the closure is now `Result`-typed and a `FatError::Busy` from inside it is RETRIED
/// here, OUTSIDE the masked span (see [`RMW_BUSY_ATTEMPTS`]). The invariant this establishes for
/// every span in `fs/`: no `without_interrupts` closure ever blocks on a driver lock — it fails
/// fast with `Busy` and the wait (a `hlt`, schedulable, unmasked) happens out here.
/// SDHC-4c: the FAT-MUTATION INSTRUMENT for the internal SD card.
///
/// [`with_fat_lock_src`] and [`with_dir_lock_src`] are the two wrappers EVERY FAT-table RMW
/// (`set_fat_entry`, the compare-and-claims) and EVERY directory RMW (since FATREPLACE R14 the thirteen
/// `with_dir_lock_src` bodies; the PEND paths and the swap read-back take `with_dir_lock` direct and are
/// not counted here) in this file passes through. Counting here therefore
/// counts the complete mutator surface with two call sites instead of eight, and — the property
/// that matters for the instrument-baseline law — it can print NON-ZERO: any future code that
/// mutates the card's FAT or directory is caught by construction, whether or not the write beneath
/// it is then refused.
///
/// Costs one integer comparison on every RMW on every source; the `Sdhc` variant does not exist
/// outside `x86_64 + sdhcblk`, so this compiles to nothing at all elsewhere.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
#[inline]
fn note_sdhc_mutation(source: BlockSource, site: &str) {
    if source == BlockSource::Sdhc {
        crate::fs::sdhc4c::note_fat_mutation(site);
    }
}

/// No `Sdhc` source exists in this build, so there is nothing to instrument. Byte-identical to
/// pre-4c on every other target.
#[cfg(not(all(target_arch = "x86_64", feature = "sdhcblk")))]
#[inline(always)]
fn note_sdhc_mutation(_source: BlockSource, _site: &str) {}

#[inline]
fn with_fat_lock_src<R>(
    source: BlockSource,
    site: &str,
    mut f: impl FnMut() -> Result<R, FatError>,
) -> Result<R, FatError> {
    note_masked_usb_hold(source, site);
    note_sdhc_mutation(source, site);
    let start = crate::arch::now_cycles();
    let budget = crate::arch::hw_wait_budget();
    let mut tries = 0u32; while tries < RMW_BUSY_ATTEMPTS { // BLKBUSY (SR10274): an eligible parker's step (`busy_park`, outside the lock) does not count toward the cap; its time cap is its scope's
        match with_fat_lock(&mut f) {
            Err(FatError::Busy) => {}
            other => return other,
        } match crate::drivers::block::busy_park(crate::drivers::block::PARK_SITE_RMW) { crate::drivers::block::ParkStep::Slept => continue, crate::drivers::block::ParkStep::Stop => return Err(FatError::Busy), crate::drivers::block::ParkStep::NotMine => tries += 1 }
        if crate::arch::now_cycles().wrapping_sub(start) >= budget {
            break;
        }
        crate::hlt(); // unmasked here — the mask ended with the closure; let the holder run
    }
    crate::drivers::block::park_note_inelig(crate::drivers::block::PARK_SITE_RMW); Err(FatError::Busy) // BLKBUSY (SR10274): an in-scope caller that could not park gave up: said
}

/// USBFALL F2: the [`with_dir_lock`] twin of [`with_fat_lock_src`] — same reasoning, directory
/// sectors; WEDGE-8 (F3): same `Busy` retry-outside-the-mask discipline.
#[inline]
fn with_dir_lock_src<R>(
    source: BlockSource,
    site: &str,
    mut f: impl FnMut() -> Result<R, FatError>,
) -> Result<R, FatError> {
    note_masked_usb_hold(source, site);
    note_sdhc_mutation(source, site);
    let start = crate::arch::now_cycles();
    let budget = crate::arch::hw_wait_budget();
    let mut tries = 0u32; while tries < RMW_BUSY_ATTEMPTS { // BLKBUSY (SR10274): an eligible parker's step (`busy_park`, outside the lock) does not count toward the cap; its time cap is its scope's
        match with_dir_lock(&mut f) {
            Err(FatError::Busy) => {}
            other => return other,
        } match crate::drivers::block::busy_park(crate::drivers::block::PARK_SITE_RMW) { crate::drivers::block::ParkStep::Slept => continue, crate::drivers::block::ParkStep::Stop => return Err(FatError::Busy), crate::drivers::block::ParkStep::NotMine => tries += 1 }
        if crate::arch::now_cycles().wrapping_sub(start) >= budget {
            break;
        }
        crate::hlt();
    }
    crate::drivers::block::park_note_inelig(crate::drivers::block::PARK_SITE_RMW); Err(FatError::Busy) // BLKBUSY (SR10274): an in-scope caller that could not park gave up: said
}

// ---------------------------------------------------------------------------------------------------------
// F2 M3 witness: a cross-core stress of the FAT_MUTATION serialization on an IN-RAM scratch counter — NOT the
// on-disk FAT, so it carries zero volume risk while exercising the EXACT lock that guards `set_fat_entry`. Two
// kernel tasks on distinct cores each drive `f2_witness_rmw(iters, locked)`. The step is a deliberately
// NON-ATOMIC read-modify-write (`Relaxed` load + `store`, NOT `fetch_add`), so if the two cores interleave the
// read->write windows an increment is LOST — unless `locked` routes the step through `with_fat_lock`, which
// serializes exactly as it does for the real `set_fat_entry` RMW. The scratch counter is the witness: after
// `2*iters` increments across two cores, a value below `2*iters` means updates were raced away. The launcher
// (`arch::syscall::f2_witness_launcher`) runs a LOCKED pass (must reach `2*iters` — serialization holds) and an
// UNLOCKED control (a nonzero loss proves the environment provoked real contention; a zero loss is reported
// honestly — RR-TCG did not interleave, so the race is metal-only). This stands in for `set_fat_entry`'s real
// on-disk RMW without scribbling the volume; the on-disk RMW under true metal parallelism rides the bench.
#[cfg(target_arch = "aarch64")]
static F2_WITNESS_COUNTER: AtomicU32 = AtomicU32::new(0);

/// F2 M3 witness — reset the scratch counter before a run. See the module note above.
#[cfg(target_arch = "aarch64")]
pub fn f2_witness_reset() {
    F2_WITNESS_COUNTER.store(0, Ordering::SeqCst);
}

/// F2 M3 witness — the scratch counter's current value (the increments that survived).
#[cfg(target_arch = "aarch64")]
pub fn f2_witness_value() -> u32 {
    F2_WITNESS_COUNTER.load(Ordering::SeqCst)
}

/// F2 M3 witness — drive `iters` non-atomic read-modify-writes of the scratch counter, optionally serialized
/// through the FAT_MUTATION lock (`locked`). NEVER touches the disk; safe to call concurrently from two cores.
#[cfg(target_arch = "aarch64")]
pub fn f2_witness_rmw(iters: u32, locked: bool) {
    for _ in 0..iters {
        if locked {
            with_fat_lock(f2_witness_step);
        } else {
            f2_witness_step();
        }
    }
}

/// One non-atomic read-modify-write of the scratch counter with a WIDE read->write window (a short spin), so a
/// round-robin-TCG quantum switch between the two cores is likely to land inside it. `#[inline(never)]` +
/// `Relaxed` load/store keep the load and store as two separate observable ops (the lost-update surface).
#[cfg(target_arch = "aarch64")]
#[inline(never)]
fn f2_witness_step() {
    let v = F2_WITNESS_COUNTER.load(Ordering::Relaxed);
    for _ in 0..48 {
        core::hint::spin_loop();
    }
    F2_WITNESS_COUNTER.store(v.wrapping_add(1), Ordering::Relaxed);
}

/// Try to interpret `sec` as a FAT boot sector (BPB) for a volume starting at absolute `part_lba`,
/// on a device of `dev_blocks` total blocks. Returns a fully-computed [`FatFs`] on success.
///
/// Rejects (as `NotFat`) anything that is not a plausible, self-consistent FAT volume: this is
/// also what distinguishes a superfloppy BPB from an MBR boot sector — an MBR's bootstrap bytes
/// won't pass the jump-instruction, sector-size, and geometry-consistency gates. FAT12 and
/// non-512-byte sectors are rejected as `Unsupported`.
///
/// PARTITION (GR9): `range` is the containing partition as the block layer describes it, when this
/// volume was found through a partition entry (`None` for a superfloppy, where the device is the
/// volume). Its declared length is a hard gate — see the `tot_sec` check below — and it is retained
/// in the mount so every later access is bound-checked against it. `part_slot` is carried only so
/// the mount witness can name which MBR slot the volume came from.
fn parse_bpb(
    sec: &[u8; SECTOR_SIZE],
    part_lba: u64,
    dev_blocks: u64,
    range: Option<crate::drivers::block::PartitionRange>,
    part_slot: u8,
    source: BlockSource,
) -> Result<FatFs, FatError> {
    // BS_JmpBoot (offset 0): a FAT VBR starts with EB xx 90 or E9 xx xx. Strong VBR discriminator.
    if !(sec[0] == 0xEB || sec[0] == 0xE9) {
        return Err(FatError::NotFat);
    }
    // Boot signature 0x55AA at offset 510.
    if sec[510] != 0x55 || sec[511] != 0xAA {
        return Err(FatError::NotFat);
    }

    let bytes_per_sec = u16le(sec, 11) as u32;
    if bytes_per_sec != SECTOR_SIZE as u32 {
        // We only support 512-byte logical sectors (== the block device's block size).
        return Err(FatError::NotFat);
    }
    let sec_per_clus = sec[13] as u32;
    if sec_per_clus == 0 || !sec_per_clus.is_power_of_two() || sec_per_clus > 128 {
        return Err(FatError::NotFat);
    }
    let reserved = u16le(sec, 14) as u32;
    if reserved == 0 {
        return Err(FatError::NotFat);
    }
    let num_fats = sec[16] as u32;
    if num_fats == 0 || num_fats > 2 {
        return Err(FatError::NotFat);
    }
    let root_ent_cnt = u16le(sec, 17) as u32;
    let tot_sec16 = u16le(sec, 19) as u32;
    let fat_sz16 = u16le(sec, 22) as u32;
    let tot_sec32 = u32le(sec, 32);
    let fat_sz32 = u32le(sec, 36);

    let fat_sz = if fat_sz16 != 0 { fat_sz16 } else { fat_sz32 };
    let tot_sec = if tot_sec16 != 0 { tot_sec16 } else { tot_sec32 };
    if fat_sz == 0 || tot_sec == 0 {
        return Err(FatError::NotFat);
    }

    // Fixed root-directory size (0 on FAT32, where root_ent_cnt == 0). All arithmetic in u32:
    // root_ent_cnt <= 65535, so root_ent_cnt*32 <= ~2M — no overflow.
    let root_dir_sectors = ((root_ent_cnt * 32) + (bytes_per_sec - 1)) / bytes_per_sec;

    // Region layout, relative to the volume start. num_fats*fat_sz <= 2 * ~16M for FAT32; fits u32
    // for any real volume, but use checked math so a corrupt/hostile BPB can't wrap to a small
    // value that then passes the consistency gate below.
    let fat_region = num_fats.checked_mul(fat_sz).ok_or(FatError::NotFat)?;
    let first_data_sector = reserved
        .checked_add(fat_region)
        .and_then(|v| v.checked_add(root_dir_sectors))
        .ok_or(FatError::NotFat)?;
    if first_data_sector >= tot_sec {
        return Err(FatError::NotFat);
    }
    let data_sec = tot_sec - first_data_sector;
    let count_of_clusters = data_sec / sec_per_clus;

    // FAT32SHAPE (SO49, A73): a FAT32-shaped BPB is FAT32 at ANY cluster count — see the tail block. Otherwise the type is the cluster count's SOLELY (Microsoft FAT spec), never the FS-type string. LINE-NEUTRAL: the arm is folded onto the `let`, no line added.
    let kind = if fat32_by_shape(fat_sz16, fat_sz32, root_ent_cnt) { FatKind::Fat32 } else if count_of_clusters < 4085 {
        return Err(FatError::Unsupported); // FAT12 — not implemented
    } else if count_of_clusters < 65525 {
        FatKind::Fat16
    } else {
        FatKind::Fat32
    };

    // Cap FAT32 at its architectural maximum: cluster numbers are 28-bit and >= 0x0FFFFFF6 are
    // reserved for EOC/bad, so a valid volume has at most 0x0FFFFFF4 data clusters. This rejects a
    // corrupt BPB claiming a cluster count near u32::MAX and keeps every chain hop count far below
    // u32::MAX, so the `hops` loop guards below can never wrap. (FAT16 is already < 65525.)
    if kind == FatKind::Fat32 && count_of_clusters > 0x0FFF_FFF4 {
        return Err(FatError::NotFat);
    }

    // The FAT must be large enough to hold an entry (2 bytes FAT16 / 4 FAT32) for every cluster —
    // the 2 reserved entries plus count_of_clusters. A BPB whose data region implies more clusters
    // than its FAT can address is corrupt; reject it so fat_entry() can never index past the FAT.
    let entry_bytes: u64 = if kind == FatKind::Fat32 { 4 } else { 2 };
    if (count_of_clusters as u64 + 2) * entry_bytes > fat_sz as u64 * bytes_per_sec as u64 {
        return Err(FatError::NotFat);
    }

    // Consistency vs the physical device: the whole volume must fit on the disk. This is the final
    // gate that makes an MBR boot sector (or random data) passing as a superfloppy essentially
    // impossible.
    if part_lba.saturating_add(tot_sec as u64) > dev_blocks {
        return Err(FatError::NotFat);
    }
    // The block layer addresses sectors with a 32-bit LBA (SCSI READ(10)), so the whole volume must
    // live within the 32-bit LBA space. This guarantees every derived LBA (FAT / data / cluster)
    // fits in u32, so no LBA computation (e.g. cluster_lba) can overflow u64.
    if part_lba.saturating_add(tot_sec as u64) > u32::MAX as u64 + 1 {
        return Err(FatError::NotFat);
    }

    // PARTITION (GR9): consistency vs the CONTAINING PARTITION. The gate above only proves the
    // volume fits the DISK — which is exactly what a FAT volume that overruns its partition and
    // runs on into the next one also satisfies. Nothing on the medium guarantees `tot_sec` agrees
    // with the partition entry that pointed here: they are two independent claims written by
    // (possibly) two different tools, and a mismatch is either a formatting bug or a deliberate
    // attempt to have partition 1's filesystem address partition 2's sectors. Refuse the mount
    // rather than clamp `tot_sec` down to the partition length: a volume whose own header disagrees
    // with its container is not a volume we understand, and silently shrinking it would leave a
    // filesystem whose FAT and cluster count describe sectors we then refuse to serve.
    if let Some(r) = range {
        if r.start_lba != part_lba || tot_sec as u64 > r.sector_count {
            return Err(FatError::NotFat);
        }
    }

    let root_cluster = if kind == FatKind::Fat32 {
        u32le(sec, 44) & 0x0FFF_FFFF
    } else {
        0
    };
    // A FAT32 root cluster must be a valid data cluster.
    if kind == FatKind::Fat32 && (root_cluster < 2 || root_cluster >= count_of_clusters + 2) {
        return Err(FatError::NotFat);
    }

    let fat_start = part_lba + reserved as u64;
    let root_dir_lba = part_lba + (reserved + fat_region) as u64; // FAT16 fixed region (unused on FAT32)
    let data_start = part_lba + first_data_sector as u64;

    // K1 M2.2: BS_VolID — the formatter's volume serial. Extended-BPB field: offset 0x27 on FAT12/16, 0x43 on
    // FAT32 (both well within the already-read boot sector). Read-only; used only as a UNAFS.ATR binding fingerprint.
    let vol_id = u32le(sec, if kind == FatKind::Fat32 { 0x43 } else { 0x27 });

    // PI-FS-5: BS_VolLab — the formatter's 11-byte volume label. Extended-BPB field: offset 0x2B on FAT12/16,
    // 0x47 on FAT32 (both within the already-read boot sector). Read-only, surfaced trimmed by `label()`.
    let mut vol_label = [0u8; 11];
    let lab_off = if kind == FatKind::Fat32 { 0x47 } else { 0x2B };
    vol_label.copy_from_slice(&sec[lab_off..lab_off + 11]);

    Ok(FatFs {
        kind,
        part_lba,
        bytes_per_sec,
        sec_per_clus,
        reserved,
        num_fats,
        fat_sz,
        fat_start,
        data_start,
        root_cluster,
        root_dir_lba,
        root_dir_sectors,
        count_of_clusters,
        vol_id,
        vol_label,
        source,
        // PARTITION (GR9): the volume's own extent. `tot_sec` — proven above to fit the disk, to fit
        // the 32-bit LBA space, and (when this came from a partition entry) to fit the partition.
        vol_sectors: tot_sec as u64, top: 0, ns_pub: false,
        part_slot,
        range,
    })
}

/// Mount the FAT volume on the registered block device. Tries, in order: a superfloppy (BPB at
/// LBA 0), a GPT (an `EFI PART` header at LBA 1 → partition entry → BPB), then a classic MBR at
/// LBA 0 whose first FAT-typed partition entry points at the BPB.
pub fn mount() -> Result<FatFs, FatError> {
    mount_source(BlockSource::Default)
}

/// APPLOAD: mount the volume a PROGRAM should be loaded from — the global block device if one is
/// registered, else (x86 + `sdhcblk`) the card in the machine's internal SD slot.
///
/// This is [`mount`] for the one class of caller that means "wherever I can find an executable",
/// rather than "the device the system is bound to". The distinction had no consequences while the
/// only readable medium was the boot stick; it acquired one the moment SDHC-4b gave the internal
/// reader a handle of its own, because a machine booted from that reader has a mounted, listed,
/// program-bearing volume and an EMPTY global slot at the same time.
///
/// Precedence and its compatibility argument live on [`crate::drivers::block::program_source`]; the
/// short form is that the global wins whenever it exists, so this is identical to [`mount`] on every
/// boot that already worked.
///
/// **The read path follows the handle, by construction.** The handle is mapped to the matching
/// [`BlockSource`] here and every subsequent read — the BPB probe, the partition scan, each directory
/// sector, each data cluster — routes through `read_sector` / `read_sectors`, which already dispatch
/// per source (`Sdhc` -> `read_block_sdhc` / `read_blocks_sdhc`, bypassing the backend selector).
/// No second read mechanism is introduced and none is needed.
pub fn mount_program_source() -> Result<FatFs, FatError> {
    let (_dev, handle) = crate::drivers::block::program_source().ok_or(FatError::NoDisk)?;
    mount_source(source_of(handle))
}

/// APPLOAD: the inverse of [`handle_of`] — which [`BlockSource`] reads a given registry handle.
///
/// Total by construction, so a handle added to the block layer without a source here is a compile
/// error rather than a silent mis-route. `Usb` is mapped for totality only:
/// [`crate::drivers::block::program_source`] never returns it (see the precedence note there).
fn source_of(handle: crate::drivers::block::BlockHandle) -> BlockSource {
    match handle {
        crate::drivers::block::BlockHandle::Global => BlockSource::Default,
        crate::drivers::block::BlockHandle::Usb => BlockSource::Usb,
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        crate::drivers::block::BlockHandle::Sdhc => BlockSource::Sdhc,
        // TEGRA-SDBLK: mapped for totality only, exactly as `Usb` is — `program_source` never
        // returns this handle (the Orin's program volume is the global slot; see the block layer's
        // TEGRA-SDBLK section on why the card is not a program-source rung).
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        crate::drivers::block::BlockHandle::SdMmc => BlockSource::SdMmc, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] crate::drivers::block::BlockHandle::Ahci { port } => BlockSource::Ahci(port), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] crate::drivers::block::BlockHandle::Nvme => BlockSource::Nvme,
    }
}

/// PIUSB-27: mount a FAT volume from a chosen block `source`. `Default` is the globally-registered device
/// (SD on the Pi); `Usb` reads the USB stick directly through the xHCI controller so it can be browsed
/// read-only even while the SD backend owns the global block device. Geometry comes from the matching
/// source (`info` / `usb_info`); the partition/BPB scan and every derived read route through `source`.
pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> {
    let dev = match source {
        BlockSource::Default => crate::drivers::block::info(),
        BlockSource::Usb => crate::drivers::block::usb_info(),
        // USBREG: the indexed registry entry. `usb_info()` is entry 0 by definition, so the two
        // arms read the same lookup through the same array and cannot drift apart.
        BlockSource::UsbN(n) => crate::drivers::block::usb_info_ix(n as usize),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::ahci_info_port(p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::nvme_info(),
    }
    .ok_or(FatError::NoDisk)?;
    if dev.block_size != SECTOR_SIZE as u32 {
        return Err(FatError::Unsupported);
    }
    let dev_blocks = dev.num_blocks;

    let mut sec = [0u8; SECTOR_SIZE];
    read_sector(source, 0, &mut sec)?;

    // PARTITION (GR9): the raw census, before any of the three interpretations below. It prints at
    // most once per handle per boot and returns the decoded table either way, so this call is both
    // the witness and the table the MBR branch uses — one decode, one printed opinion, no chance of
    // the log describing a table the mount did not use.
    let table = crate::drivers::block::mbr_census(handle_of(source), &sec, dev_blocks);

    // 1) Superfloppy: LBA 0 is itself the BPB.
    //
    //    Tried FIRST, and that ordering is load-bearing: a FAT superfloppy also carries 0x55AA at
    //    offset 510, and the bootstrap code occupying bytes 446..510 can decode as plausible-looking
    //    partition entries. Only the BPB gates (jump instruction, sector size, geometry consistency)
    //    tell the two apart, so they run before any partition-table reading is trusted. `None` for
    //    the partition length: there is no container — the device IS the volume, and the
    //    `part_lba + tot_sec <= dev_blocks` gate inside `parse_bpb` is its bound.
    if let Ok(fs) = parse_bpb(&sec, 0, dev_blocks, None, 0, source) {
        return Ok(fs);
    }

    // 2) GPT: an "EFI PART" header at LBA 1 (LBA 0 is a protective MBR). Checked BEFORE the MBR scan
    //    because a GPT disk's protective MBR entry (type 0xEE, start LBA 1) would otherwise be
    //    misread as a classic partition and send us to parse a BPB at the GPT header sector.
    // BUSYKERNEL (SR10235): a candidate that could not be READ is remembered; when nothing mounts, that read error is
    // the answer (Busy first), never "no FAT volume" — a busy probe read as absent sent the stores to an empty start.
    // BUSYLEFT (SR10242): an unreadable GPT table or candidate is the ANSWER at once — never a fall-through to the MBR
    // scan or to the next partition (the wrong FAT could become the store the system writes).
    match scan_gpt(dev_blocks, source) {
        Ok(fs) => return Ok(fs),
        Err(FatError::NotFat) => {}
        Err(e) => {
            serial_println!("[fat] probe handle={:?} gpt unreadable ({:?}) -> refused, the MBR scan not tried", handle_of(source), e); // BUSYLEFT (SR10242): said
            return Err(e);
        }
    }

    // 3) MBR-partitioned — the UnaOS layout of record: partition 1 = ESP (FAT), partition 2 = UnaFS.
    //    Walk the ACCEPTED entries in slot order, so partition 1 is what a FAT mount binds when it is
    //    a FAT volume, and each candidate is parsed under ITS OWN partition length. That length is
    //    the difference between this and mounting off the raw device: a BPB claiming more sectors
    //    than its partition holds is refused here rather than becoming a volume that can address its
    //    neighbour. `decode_mbr` has already dropped empty, extended, zero-length, out-of-range,
    //    overlapping and GPT-protective slots, so anything reaching this loop is a disjoint,
    //    in-bounds extent on this medium.
    if let Some(t) = table {
        for p in t.iter() {
            let mut pbs = [0u8; SECTOR_SIZE];
            if let Err(e) = read_sector(source, p.start_lba, &mut pbs) {
                serial_println!("[fat] probe handle={:?} mbr slot={} lba={} unreadable ({:?}) -> refused, never the next partition", handle_of(source), p.slot, p.start_lba, e); // BUSYLEFT (SR10242): an unreadable candidate stops the walk (slot order decides which FAT is the volume)
                return Err(e);
            }
            let range = crate::drivers::block::PartitionRange::new(handle_of(source), &p);
            if let Ok(fs) = parse_bpb(&pbs, p.start_lba, dev_blocks, Some(range), p.slot, source) {
                mount_witness(&fs);
                return Ok(fs);
            }
        }
    }

    Err(FatError::NotFat)
}

/// PARTITION (GR9): which block-layer registry handle a FAT [`BlockSource`] reads through. The two
/// enums are deliberately separate types (one names a FAT read path, the other a registry slot);
/// this is the single place they are related, so the census can never be attributed to the wrong
/// device.
///
/// BOOTROOT (orin 22): made `pub` — `fs::bootdisk` has to ask the same question when it decides what
/// `/` is (the FAT volume it matched the kernel on rides a handle, and whether the native UnaFS mount
/// rides THAT handle is what separates a native root from a FAT one). It is still the single place
/// the two enums are related.
pub fn handle_of(source: BlockSource) -> crate::drivers::block::BlockHandle {
    match source {
        BlockSource::Default => crate::drivers::block::BlockHandle::Global,
        // USBREG: every USB registry entry answers to the USB HANDLE. The index is carried by the
        // source, not by the handle — see `BlockSource::UsbN` for what that costs and why.
        BlockSource::Usb | BlockSource::UsbN(_) => crate::drivers::block::BlockHandle::Usb,
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::BlockHandle::Sdhc,
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::BlockHandle::SdMmc, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::BlockHandle::Ahci { port: p }, #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::BlockHandle::Nvme,
    }
}

/// PARTITION (GR9): announce a FAT volume mounted from an MBR slot, once per slot per boot.
///
/// INSTRUMENT NOTE (healthy-but-idle): the latch below reads 0 before the first partition-hosted FAT
/// mount and then holds whichever slot bits have been announced. It gates printing only — the mount
/// itself is unconditional — so a missing line means "already announced this boot", never "did not
/// mount". On the layout of record exactly one line appears, naming slot 1.
fn mount_witness(fs: &FatFs) {
    static ANNOUNCED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
    if fs.part_slot == 0 || fs.part_slot > 4 {
        return;
    }
    let bit = 1u8 << (fs.part_slot - 1);
    if ANNOUNCED.fetch_or(bit, Ordering::Relaxed) & bit != 0 {
        return;
    }
    let (start, end) = fs.extent();
    serial_println!(
        ":: PART: fat mounted from MBR slot {} — extent LBA {}..{} ({} sectors), {} ::",
        fs.part_slot, start, end, fs.vol_sectors, fs.describe()
    );
}

/// The candidate volume-start LBAs named by a classic MBR partition table in `sec` (LBA 0). Empty if
/// `sec` carries no 0x55AA signature. Empty (0x00) and extended-partition containers (0x05 CHS /
/// 0x0F LBA) are skipped, as are starts at 0 or past the end of the device.
///
/// Extracted from `mount_source` so the INSTALL-SELF serial enumerator
/// ([`volume_serials`]) walks the exact same candidate set the mount path does — one table walk, so
/// the guard can never see a partition the mount would not, or miss one it would.
///
/// PARTITION (GR9): this walk stays DELIBERATELY BROADER than
/// [`crate::drivers::block::decode_mbr`], which the mount path now uses. `decode_mbr` additionally
/// drops entries whose extent overruns the device or overlaps an accepted neighbour; those drops are
/// right for "which volume do I mount" and WRONG for "which volumes might this disk be", because the
/// only failure mode that matters to the boot-device guard is missing a serial — that would offer
/// the boot disk as an erase target. Enumerating a SUPERSET of the mount's candidates keeps the
/// error in the safe direction (more refusals, never fewer), which is the property `volume_serials`'
/// doc comment above states. It is therefore not a drift between two parsers: it is the same rule
/// set minus the two rules that only make sense when choosing a volume to trust.
fn mbr_volume_starts(sec: &[u8; SECTOR_SIZE], dev_blocks: u64) -> alloc::vec::Vec<u64> {
    let mut out = alloc::vec::Vec::new();
    if sec[510] != 0x55 || sec[511] != 0xAA {
        return out;
    }
    for i in 0..4 {
        let e = 446 + i * 16;
        let ptype = sec[e + 4];
        let start = u32le(sec, e + 8);
        if ptype == 0x00 || ptype == 0x05 || ptype == 0x0F || start == 0 {
            continue;
        }
        if start as u64 >= dev_blocks {
            continue;
        }
        out.push(start as u64);
    }
    out
}

/// INSTALL-SELF: every FAT volume serial (`BS_VolID`) discoverable on `source`, in the same
/// superfloppy → GPT → MBR order [`mount_source`] scans, with duplicates collapsed.
///
/// [`mount_source`] is first-match-wins: it returns the FIRST volume that parses and stops. That is
/// the right rule for "mount the boot media", and the WRONG rule for "is this disk the one we booted
/// from" — a device whose second partition is the ESP we booted would go unrecognized and be offered
/// as an erase target. So the guard enumerates ALL of them. The direction of the difference is the
/// safe one: a superset of serials can only ever cause MORE candidates to be refused, never fewer.
///
/// Read-only, bounded (≤ 1 superfloppy + ≤ 128 GPT entries + ≤ 4 MBR entries), and every parse goes
/// through the same [`parse_bpb`] gates the mount path trusts. Errors degrade to "fewer serials
/// found", never to a panic; the caller treats an empty result as "no FAT here, cannot be the boot
/// device".
pub fn volume_serials(source: BlockSource) -> Result<alloc::vec::Vec<u32>, FatError> { // BUSYKERNEL (SR10235): any read error in the walk is `Err` — an unreadable disk is never "no FAT here"
    let mut out: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
    let dev = match source {
        BlockSource::Default => crate::drivers::block::info(),
        BlockSource::Usb => crate::drivers::block::usb_info(),
        // USBREG: the indexed registry entry. `usb_info()` is entry 0 by definition, so the two
        // arms read the same lookup through the same array and cannot drift apart.
        BlockSource::UsbN(n) => crate::drivers::block::usb_info_ix(n as usize),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::ahci_info_port(p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::nvme_info(),
    };
    let Some(dev) = dev else { return Ok(out) };
    if dev.block_size != SECTOR_SIZE as u32 {
        return Ok(out);
    }
    let dev_blocks = dev.num_blocks;

    let mut sec = [0u8; SECTOR_SIZE];
    read_sector(source, 0, &mut sec)?;

    // 1) Superfloppy: LBA 0 is itself the BPB.
    //
    // PARTITION (GR9): every parse here passes `None` for the containing-partition length ON PURPOSE.
    // This function does not mount anything — it only reads `BS_VolID` — and applying the partition
    // gate would drop a volume whose BPB overruns its entry, i.e. would make the boot-device guard
    // recognize FEWER disks as "the disk we booted from". The gate's job is to keep an untrustworthy
    // volume from being MOUNTED; the guard's job is to recognize as many volumes as possible so it
    // can refuse them as install targets. Same reasoning as the broader MBR walk below.
    if let Ok(fs) = parse_bpb(&sec, 0, dev_blocks, None, 0, source) {
        push_unique(&mut out, fs.vol_id);
    }

    // 2) + 3) Every partition start either table names.
    let mut starts: alloc::vec::Vec<u64> =
        gpt_volume_spans(dev_blocks, source)?.into_iter().map(|(s, _)| s).collect();
    starts.extend_from_slice(&mbr_volume_starts(&sec, dev_blocks));
    for start in starts {
        let mut pbs = [0u8; SECTOR_SIZE];
        read_sector(source, start, &mut pbs)?;
        if let Ok(fs) = parse_bpb(&pbs, start, dev_blocks, None, 0, source) {
            push_unique(&mut out, fs.vol_id);
        }
    }
    Ok(out)
}

/// BOOTROOT (orin 22): does a DEVICE exist behind this [`BlockSource`] at all?
///
/// The distinction this answers is the one a root witness has to make and [`mount_source`] cannot:
/// "no disk here" and "a disk with no FAT volume on it" are different facts about a machine, and a
/// boot that mounts nothing is owed the one that is true. `mount_source(src).is_err()` collapses
/// them; this does not. Same registry lookups [`volume_serials`] uses, in the same order, so the two
/// can never disagree about which slot a source names.
pub fn source_present(source: BlockSource) -> bool {
    let dev = match source {
        BlockSource::Default => crate::drivers::block::info(),
        BlockSource::Usb => crate::drivers::block::usb_info(),
        // USBREG: the indexed registry entry. `usb_info()` is entry 0 by definition, so the two
        // arms read the same lookup through the same array and cannot drift apart.
        BlockSource::UsbN(n) => crate::drivers::block::usb_info_ix(n as usize),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::ahci_info_port(p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::nvme_info(),
    };
    dev.is_some()
}

/// BOOTROOT (orin 22): which compiled-in [`BlockSource`] carries the FAT volume whose `BS_VolID` is
/// `serial` — the loader's answer to "where did I come from", resolved against the disks this kernel
/// can actually reach.
///
/// ⚠ **This is a SEAM, not the root rule, and the distinction is the whole point of the arc.**
/// `shell::vfs_mount_table` does NOT call it. Peter's direction (2026-09-08) is that the kernel is
/// told nothing about its provenance — "WTF does it matter what method I choose to boot? You are
/// assuming too much" — so `crate::fs::bootdisk` picks the root by CONTENT: it compares this running
/// kernel's own `.text` window against candidate files on every enumerated volume, and a serial the
/// firmware handed over never enters that decision. What DOES need this lookup is the pair of
/// consumers that must not touch the medium they booted from: INSTALL-SELF (do not offer it as an
/// erase target) and FRGUARD (do not substitute writes onto it). Both used to reach the datum through
/// x86-shaped code; rmbp 16 asked for one arch-neutral lookup, and this is it.
///
/// `serial == 0` is the disarmed sentinel `drivers::block::set_boot_volume_serial` publishes when the
/// loader could not identify its medium (and on every board with no loader at all), so it never
/// matches: the answer is `None`, which is the honest "the loader named nothing" rather than a guess.
///
/// Bounded exactly as [`volume_serials`] is, because it IS `volume_serials` — one call per compiled-in
/// source, in `BlockSource` declaration order, first source carrying the serial wins. Two disks
/// bearing one serial is a formatter collision, not a boot question, and a caller that must not guess
/// between them should be asking `bootdisk` instead.
pub fn locate_boot_volume(serial: u32) -> Option<BlockSource> {
    if serial == 0 {
        return None;
    }
    // USBREG: the LIVE source list, not the compiled-in one — a second card in a reader is a volume
    // this lookup must be able to name, and `ALL_SOURCES` cannot enumerate it (the registry index is
    // a runtime fact). `live_sources` is `ALL_SOURCES` with the USB rung expanded over the registry,
    // so on a one-disk machine it yields the identical list in the identical order.
    for src in live_sources() {
        if volume_serials(src).is_ok_and(|v| v.contains(&serial)) {
            return Some(src);
        }
    }
    None
}

/// BOOTROOT (orin 22): every [`BlockSource`] THIS BUILD compiled, in declaration order.
///
/// One list, because two walkers over "all the disks" that can disagree is the defect this arc is
/// removing in another spelling. `locate_boot_volume` above and `crate::fs::bootdisk::locate` both
/// iterate it, so a board whose driver set grows gains the disk in both places or in neither. The
/// cfg pattern is `BlockSource`'s own (`fs/fat.rs:599`), copied deliberately rather than abstracted:
/// the enum is the declaration site, and a variant that exists only under a feature must appear here
/// under the same feature or the array will not compile — which is exactly the check we want.
pub const ALL_SOURCES: &[BlockSource] = &[
    BlockSource::Default,
    BlockSource::Usb,
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    BlockSource::Sdhc,
    #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
    BlockSource::SdMmc,
];

/// USBREG: `BlockSource::name`'s `usb<n>` table covers indices 0..3, so the registry may not be
/// wider than that without the table growing with it. A const assertion rather than a comment
/// because the two live in different files and a drifted pair renders a real disk as `usb?`.
const _: () = assert!(
    crate::drivers::block::MAX_USB_DISKS <= 4,
    "BlockSource::name covers usb indices 0..3 — widen its table with MAX_USB_DISKS"
);

/// USBREG (SO33): every source that is LIVE right now — [`ALL_SOURCES`] with the USB rung expanded
/// over the block registry's occupied entries.
///
/// `ALL_SOURCES` answers "which sources did this BUILD compile", which is a compile-time question and
/// is still the right one for the posture census and for any walk over source KINDS. It cannot answer
/// "which disks does this machine have", because the number of USB disks is a runtime fact about what
/// is plugged in — and that is the question `fs::bootdisk`'s walk and [`locate_boot_volume`] are
/// actually asking. Both now ask it here, so a board that grows a disk gains it in both places or in
/// neither, which is the invariant `ALL_SOURCES`' own doc comment states.
///
/// Order is `ALL_SOURCES`' order with the extra USB entries immediately after `Usb`, ascending by
/// index. That matters: `fs::bootdisk` picks root by first-found among the disks carrying this
/// kernel, so the enumeration order is part of the answer, and putting the extra cards straight after
/// the primary keeps a one-disk machine's list byte-for-byte what it was.
///
/// Index 0 is spelled [`BlockSource::Usb`], never `UsbN(0)` — one spelling per disk, so a `==`
/// between two sources naming the same disk can never read false.
pub fn live_sources() -> alloc::vec::Vec<BlockSource> {
    let mut out: alloc::vec::Vec<BlockSource> = alloc::vec::Vec::new();
    for src in ALL_SOURCES {
        out.push(*src);
        if matches!(src, BlockSource::Usb) {
            for ix in 1..crate::drivers::block::MAX_USB_DISKS {
                if crate::drivers::block::usb_disk_present(ix) {
                    out.push(BlockSource::UsbN(ix as u8));
                }
            }
        }
    } push_ahci_sources(&mut out); push_nvme_sources(&mut out); // AHCIBOOT: the SATA registry expanded onto the END of the list — never interleaved, so a machine with no SATA disk (every Pi, every default x86 leg) walks byte-for-byte the list it walked before, and the first-found root rule keeps binding whatever the USB rungs already bound.
    out
}

/// USBREG: which USB registry entry does this source name? `None` for a source that is not a USB
/// registry entry at all.
///
/// `Default` is the interesting arm and it is the reason this function exists rather than a
/// `matches!`. On x86 and on tegra the primary USB disk claims the GLOBAL slot as well as its own, so
/// `Default` and `Usb` are two names for one card — which is what `fs::bootdisk`'s `aliased=usb->global`
/// records. But the global is claimed by registry index 0 and ONLY by index 0 (see
/// `drivers::block::publish_usb_geometry_lun`), so `Default` names entry 0 when it holds a USB disk
/// and names nothing when it holds the Pi's microSD or nothing at all. `fs::bootdisk::admit` uses that
/// to refuse to alias two DIFFERENT cards of one reader onto each other — two entries of the registry
/// are two devices by the enumerator's own bookkeeping, whatever their content says.
pub fn source_unit(source: BlockSource) -> Option<u8> {
    match source {
        BlockSource::Usb => Some(0),
        BlockSource::UsbN(n) => Some(n),
        BlockSource::Default => {
            let glob = crate::drivers::block::info()?;
            let primary = crate::drivers::block::usb_info_ix(0)?;
            if same_device(&glob, &primary) { Some(0) } else { None }
        }
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => None,
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => None, #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(_) => None, #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => None, // AHCIBOOT: not a USB registry entry, so it aliases nothing.
    }
}

/// SEATDISKS (LEDGER SR10460): can the disk behind `source` be taken out? THE one test: a disk the USB registry holds, under any
/// of its names. A SATA disk, the NVMe disk and the card in the machine's own slot are the machine's.
pub fn removable(source: BlockSource) -> bool {
    source_unit(source).is_some() || (source == BlockSource::Default && crate::drivers::block::info().is_some_and(|d| d.slot_id != 0))
}

/// The name the disk behind `source` gives itself.
pub fn source_product(source: BlockSource) -> Option<alloc::string::String> {
    let d = source_device(source)?;
    core::str::from_utf8(&d.product).ok().map(|p| alloc::string::String::from(p.trim_matches(['\0', ' '])))
}

/// Append `v` only if absent. The serial list is at most a handful of entries, so a linear scan is
/// both the simplest and the fastest thing here.
fn push_unique(out: &mut alloc::vec::Vec<u32>, v: u32) {
    if !out.contains(&v) {
        out.push(v);
    }
}

/// How often a mount gave a volume although a partition of that disk could not be read and the loader's was not found: the root
/// survey then does not know that this disk has no root.
static PASSED_OVER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub fn passed_over() -> u32 {
    PASSED_OVER.load(core::sync::atomic::Ordering::Acquire)
}

/// The FAT volume of a GPT disk: the one the loader came from (BESIDEROOT, SR10861: beside macOS the first is the Mac's own EFI
/// partition), else the first. NotFat if there is no GPT or no FAT partition. Read-only; at most 128 partitions are asked.
fn scan_gpt(dev_blocks: u64, source: BlockSource) -> Result<FatFs, FatError> {
    let spans = gpt_volume_spans(dev_blocks, source)?;
    let boot = Some(crate::drivers::block::boot_volume_serial()).filter(|&s| crate::fs::mountcache::serial_counts(s));
    let read = |(first_lba, sectors): (u64, u64)| {
        let mut pbs = [0u8; SECTOR_SIZE];
        if let Err(e) = read_sector(source, first_lba, &mut pbs) {
            // BUSYLEFT (SR10242): `read_sector` knows two errors. Busy is asked again (`choose_volume` gives it to the caller); Io is
            // passed over while the loader's volume is sought, and the answer when it came first and that is not found.
            static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
            if e != FatError::Busy && (boot.is_none() || !SAID.swap(true, core::sync::atomic::Ordering::Relaxed)) {
                serial_println!("[fat] probe handle={:?} gpt lba={} unreadable ({:?}) -> {}", handle_of(source), first_lba, e, if boot.is_none() { "refused, never the next partition" } else { "passed over while the loader's volume is sought (said once)" });
            }
            return Err(e);
        }
        // PARTITION (GR9): bounded by the GPT entry's own extent, exactly as the MBR branch is
        // bounded by the primary entry's — a GPT partition is no more entitled to overrun into its
        // neighbour than an MBR one. `part_slot` stays 0: GPT entries are not MBR primary slots and
        // conflating the two numbers in a witness line would be a lie.
        let range = crate::drivers::block::PartitionRange {
            handle: handle_of(source),
            start_lba: first_lba,
            sector_count: sectors,
        };
        Ok(parse_bpb(&pbs, first_lba, dev_blocks, Some(range), 0, source).ok().map(|fs| (fs.vol_id, fs)))
    };
    let amber_core::Choice { at, volume: fs, passed } = amber_core::choose_volume(&spans, boot, read, |e| *e == FatError::Busy)?.ok_or(FatError::NotFat)?;
    if passed {
        PASSED_OVER.fetch_add(1, core::sync::atomic::Ordering::Release);
    }
    static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if boot == Some(fs.vol_id) && !SAID.swap(true, core::sync::atomic::Ordering::Relaxed) {
        // Once: a partition copied on the same disk has the same serial, and the loader names nothing else.
        let twin = amber_core::choose_volume(&spans[at + 1..], boot, |s| Ok::<_, FatError>(read(s).ok().flatten()), |_| false);
        let twin = twin.ok().flatten().filter(|t| t.volume.vol_id == fs.vol_id).map_or(0, |t| t.volume.part_lba);
        serial_println!("[fat] handle={:?} gpt lba={} serial=0x{:08x} is the volume the loader came from; the same serial again at lba={} (0 = nowhere)", handle_of(source), fs.part_lba, fs.vol_id, twin);
    }
    Ok(fs)
}

/// The candidate volume spans `(first_lba, sector_count)` named by a GUID Partition Table on
/// `source`, in entry order. Empty if there is no `EFI PART` header at LBA 1 or its geometry fields
/// are implausible.
///
/// Extracted from [`scan_gpt`] so the INSTALL-SELF serial enumerator ([`volume_serials`]) walks the
/// exact same entry set the mount path does. Bounded at 128 entries regardless of a corrupt count,
/// and only entry sizes that divide a 512-byte sector (128 / 256) are handled so no entry straddles a
/// read. A read failure mid-array stops the walk (as it always did); an implausible entry is skipped.
///
/// PARTITION (GR9): the entry's `last_lba` is now read alongside `first_lba` so the mount path can
/// bound the volume by its partition. Both are on-disk claims: an entry whose `last < first`, or
/// whose extent runs past the device, is SKIPPED rather than clamped — the same rule the MBR decoder
/// applies, for the same reason.
fn gpt_volume_spans(dev_blocks: u64, source: BlockSource) -> Result<alloc::vec::Vec<(u64, u64)>, FatError> { // BUSYKERNEL (SR10235): a read failure in the table is `Err`, never "no GPT"
    let mut out = alloc::vec::Vec::new();
    if dev_blocks < 3 {
        return Ok(out);
    }
    let mut read_err: Option<FatError> = None;
    // AHCIROOT (rmbp-ledger B332): THE reader is amber_core's (`gpt::read_table_with`) — header CRC and
    // bounds, array CRC, every in-use entry inside the usable range — the same function the installer,
    // the AHCI census and the host tools ask. A table that does not validate yields NO spans; before
    // this the walk trusted an unchecked header and bounded a corrupt count at 128 by hand. Sectors are
    // read one at a time through this file's own `read_sector`, so the source routing is unchanged.
    let table = amber_core::gpt::read_table_with(dev_blocks, |lba, buf: &mut [u8]| {
        let mut s = [0u8; SECTOR_SIZE];
        for (i, chunk) in buf.chunks_mut(SECTOR_SIZE).enumerate() {
            if let Err(e) = read_sector(source, lba + i as u64, &mut s) {
                read_err = Some(e);
                return false;
            }
            chunk.copy_from_slice(&s[..chunk.len()]);
        }
        true
    });
    if let Some(e) = read_err {
        return Err(e);
    }
    let table = match table { Err(amber_core::GptError::NoMemory) => return Err(FatError::NoMemory), Err(_) => return Ok(out), Ok(t) => t };
    for (_slot, e) in table.entries.iter().take(128) {
        // PARTITION (GR9): `last_lba` is INCLUSIVE in the UEFI entry format, so the length is
        // `last - first + 1`. A reversed pair or an extent past the medium drops the entry, never a clamp.
        let (first_lba, last_lba) = (e.first_lba, e.last_lba);
        if first_lba == 0 || last_lba < first_lba {
            continue;
        }
        let sectors = last_lba - first_lba + 1;
        match first_lba.checked_add(sectors) {
            Some(end) if end <= dev_blocks => out.push((first_lba, sectors)),
            _ => continue,
        }
    }
    // (AHCIROOT: line-count-neutral rewrite — fat.rs is a line-sensitive file; this padding keeps every
    //  line below this function where it was.)
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    Ok(out)
}

impl FatFs {
    pub fn kind(&self) -> FatKind {
        self.kind
    }

    /// One-line human summary of the parsed geometry (for `mount` / boot log).
    pub fn describe(&self) -> String {
        let head = alloc::format!(
            "FAT{} vol@LBA{} volsec={} bps={} spc={} nfat={} fatsz={}sec reserved={} fat@LBA{} data@LBA{} clusters={}",
            match self.kind {
                FatKind::Fat16 => 16,
                FatKind::Fat32 => 32,
            },
            self.part_lba,
            self.vol_sectors,
            self.bytes_per_sec,
            self.sec_per_clus,
            self.num_fats,
            self.fat_sz,
            self.reserved,
            self.fat_start,
            self.data_start,
            self.count_of_clusters,
        );
        match self.kind {
            FatKind::Fat32 => alloc::format!("{head} rootclus={}", self.root_cluster),
            FatKind::Fat16 => {
                alloc::format!("{head} rootdir@LBA{} ({}sec)", self.root_dir_lba, self.root_dir_sectors)
            }
        }
    }

    // --- PARTITION (GR9): the volume-extent gate every sector access passes through ---

    /// One past the last sector of this volume, absolute. Cannot overflow: `parse_bpb` already
    /// proved `part_lba + tot_sec <= u32::MAX + 1`.
    fn vol_end(&self) -> u64 {
        self.part_lba.saturating_add(self.vol_sectors)
    }

    /// Refuse an absolute span that is not entirely inside this volume.
    ///
    /// The FAT geometry checks in [`parse_bpb`] already make every DERIVED address (FAT sector,
    /// root-dir sector, cluster sector) fall inside `tot_sec` by construction. This gate is the
    /// second, independent layer: it does not reason about geometry at all, it just compares the
    /// address that is actually about to be handed to the block layer against the volume's own
    /// bounds. That is the layer that still holds if a future geometry derivation is wrong, if an
    /// on-disk field is corrupt, or if a caller hands in an LBA it computed itself — which is
    /// exactly the class of bug that writes into the neighbouring partition. Cheap: two compares per
    /// sector op, against a path that costs a USB round trip.
    fn in_extent(&self, lba: u64, sectors: u64) -> Result<(), FatError> {
        let end = lba.checked_add(sectors).ok_or(FatError::OutOfVolume)?;
        if sectors == 0 || lba < self.part_lba || end > self.vol_end() {
            return Err(FatError::OutOfVolume);
        }
        // The partition's own bound, as the block layer states it — a separate claim from a separate
        // on-disk structure. `contains_absolute` re-derives nothing from this file's fields.
        if let Some(r) = self.range {
            if !r.contains_absolute(lba, sectors) {
                return Err(FatError::OutOfVolume);
            }
        }
        Ok(())
    }

    /// Extent-checked [`read_sector`].
    fn rd_sector(&self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), FatError> {
        self.in_extent(lba, 1)?;
        pend_flush_if_covers(lba, 1); // SDHCMULTI2 M2: a read of the sector holding a deferred dirent sees it
        read_sector(self.source, lba, buf)
    }

    /// Extent-checked [`write_sector`]. The write side matters most: a read that escapes the volume
    /// returns wrong bytes, a write that escapes it destroys a neighbour.
    fn wr_sector(&self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), FatError> {
        self.in_extent(lba, 1)?;
        write_sector(self.source, lba, buf)
    }

    /// Extent-checked [`read_sectors`] — the whole run is checked, not just its first sector.
    fn rd_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), FatError> {
        if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
            return Err(FatError::Io);
        }
        self.in_extent(lba, (buf.len() / SECTOR_SIZE) as u64)?;
        pend_flush_if_covers(lba, (buf.len() / SECTOR_SIZE) as u64); // SDHCMULTI2 M2
        read_sectors(self.source, lba, buf)
    }

    /// Extent-checked [`write_sectors`].
    /// Write a run of file data, one device operation at a time. A busy disk is waited for AT the refused piece (`busy_park`, when
    /// the caller may sleep), so what is written stays written; a caller that may not wait gets `Busy`, never `Io`, and writes the
    /// same bytes again.
    fn wr_waiting(&self, lba: u64, buf: &[u8]) -> Result<(), FatError> {
        let step = crate::drivers::block::MAX_BLOCKS_PER_OP * SECTOR_SIZE;
        for (i, piece) in buf.chunks(step).enumerate() {
            let at = lba + (i * crate::drivers::block::MAX_BLOCKS_PER_OP) as u64;
            let mut waits = 0u32;
            loop {
                match self.wr_sectors(at, piece) {
                    Err(FatError::Busy) => {}
                    r => {
                        if waits > 0 && i > 0 {
                            serial_println!("[fat] data: the disk was busy at piece={} lba={} waits={} ok={}", i, at, waits, r.is_ok());
                        }
                        r?;
                        break;
                    }
                }
                match crate::drivers::block::busy_park(crate::drivers::block::PARK_SITE_RMW) {
                    crate::drivers::block::ParkStep::Slept => waits += 1,
                    _ => return Err(FatError::Busy),
                }
            }
        }
        Ok(())
    }

    /// A FAT copy other than the first one written met a busy disk: said, the caller asks again.
    fn busy_copy(&self, what: &str, f: u64, sec: u64) {
        if f + 1 < self.num_fats as u64 {
            serial_println!("[fat] {}: the disk was busy at copy={} of the FAT with {} written: sector={} asked again", what, f, self.num_fats as u64 - 1 - f, sec);
        }
    }

    fn wr_sectors(&self, lba: u64, buf: &[u8]) -> Result<(), FatError> {
        if buf.is_empty() || buf.len() % SECTOR_SIZE != 0 {
            return Err(FatError::Io);
        }
        self.in_extent(lba, (buf.len() / SECTOR_SIZE) as u64)?;
        write_sectors(self.source, lba, buf)
    }

    /// PARTITION (GR9): this volume's extent as absolute LBAs `[start, end)` — for witnesses and
    /// for a caller that wants to assert two mounted volumes do not overlap.
    pub fn extent(&self) -> (u64, u64) {
        (self.part_lba, self.vol_end())
    }

    /// PARTITION (GR9): the MBR primary slot this volume came from (1..=4), or 0 if it did not come
    /// from an MBR entry.
    pub fn partition_slot(&self) -> u8 {
        self.part_slot
    }

    // --- cluster / FAT-chain helpers ---

    fn valid_cluster(&self, c: u32) -> bool {
        c >= 2 && c < self.count_of_clusters + 2
    }

    /// Absolute LBA of the first sector of a data cluster (`cluster` >= 2).
    fn cluster_lba(&self, cluster: u32) -> u64 {
        self.data_start + (cluster as u64 - 2) * self.sec_per_clus as u64
    }

    fn is_eoc(&self, e: u32) -> bool {
        match self.kind {
            FatKind::Fat16 => e >= 0xFFF8,
            FatKind::Fat32 => e >= 0x0FFF_FFF8,
        }
    }

    fn is_bad(&self, e: u32) -> bool {
        match self.kind {
            FatKind::Fat16 => e == 0xFFF7,
            FatKind::Fat32 => e == 0x0FFF_FFF7,
        }
    }

    // CHAINGROW: the private single-copy accessor `fat_entry(c)` (a thin `fat_entry_copy(c, 0)`) used
    // to live here. MULTIBLK moved the span walkers onto `collect_chain`, leaving `chain_clusters` as
    // its last caller; CHAINGROW gave `chain_clusters` the same one-sector FAT cache, which reads the
    // copy-0 sector directly (`fat_start + sec`) and inlines the identical decode. Nothing calls it any
    // more, so it is gone rather than left behind as dead code. The multi-copy `fat_entry_copy` below
    // is untouched and is still the accessor for every per-copy comparison.

    /// U10: read the FAT entry for `cluster` from a SPECIFIC FAT copy (`fat` in `0..num_fats`). A 2- or
    /// 4-byte entry never straddles a 512-byte sector boundary (2 and 4 both divide 512), so one sector read
    /// suffices. The multi-copy accessor: copy 0 is the read path (walked inline, with a sector cache, by
    /// `chain_clusters` and `collect_chain`); the launcher compares copies
    /// to prove every FAT mutation mirrored to all of them. `parse_bpb` already gates the FAT size against the
    /// cluster count, but re-check `sec < fat_sz` so a stray out-of-range cluster can never read a sector
    /// outside the FAT (defense in depth on untrusted media).
    pub fn fat_entry_copy(&self, cluster: u32, fat: u32) -> Result<u32, FatError> {
        if fat >= self.num_fats {
            return Err(FatError::BadChain);
        }
        let offset = match self.kind {
            FatKind::Fat16 => cluster as u64 * 2,
            FatKind::Fat32 => cluster as u64 * 4,
        };
        let sec = offset / SECTOR_SIZE as u64;
        if sec >= self.fat_sz as u64 {
            return Err(FatError::BadChain);
        }
        let within = (offset % SECTOR_SIZE as u64) as usize;
        let mut buf = [0u8; SECTOR_SIZE];
        self.rd_sector(self.fat_start + fat as u64 * self.fat_sz as u64 + sec, &mut buf)?;
        Ok(match self.kind {
            FatKind::Fat16 => u16le(&buf, within) as u32,
            FatKind::Fat32 => u32le(&buf, within) & 0x0FFF_FFFF,
        })
    }

    /// Number of FAT copies (`num_fats`, usually 2 on FAT32). Public for the launcher's FAT-copy-agreement check.
    pub fn num_fats(&self) -> u32 {
        self.num_fats
    }

    /// K1 M2.2: the volume FINGERPRINT — `(BS_VolID, count_of_clusters)`. Read-only; the aarch64 UNAFS.ATR ACL
    /// store binds to it so a FOREIGN volume or a REFORMAT (a DIFFERENT serial or cluster count) is rejected and
    /// its owner rows never attach to this volume's directory slots. (A full byte-for-byte clone preserves both
    /// fields and is NOT rejected — that is offline tampering, explicitly out of scope.) Two identity fields
    /// chosen for stability under non-destructive edits: the serial is fixed at format time, the cluster count by
    /// the geometry.
    pub fn volume_fingerprint(&self) -> (u32, u32) {
        (self.vol_id, self.count_of_clusters)
    }

    /// Bytes per cluster (`sec_per_clus * bytes_per_sec`). Public for the U10 GROW launcher's chain-length
    /// check: a grow allocates `new_size.div_ceil(cluster_size)` clusters, which differs across the image
    /// layouts (512-B clusters on FAT32 superfloppy/MBR vs 2048-B on the FAT16 fixed-root image), so the
    /// launcher computes the expected chain length rather than assuming a fixed 2.
    pub fn cluster_size(&self) -> u32 {
        self.sec_per_clus * self.bytes_per_sec
    }

    /// PI-FS-5: the volume's formatted usable capacity in bytes (`count_of_clusters * cluster_size`) — the
    /// data-region size a `fdisk -l` line reports for the FAT volume. Not the raw device size (which the block
    /// geometry gives): this is what the filesystem actually addresses.
    pub fn volume_bytes(&self) -> u64 {
        self.count_of_clusters as u64 * self.cluster_size() as u64
    }

    /// PI-FS-5: the trimmed `BS_VolLab` volume label (ASCII, space-padded on disk). Returns an empty string when
    /// the field is blank or the conventional `NO NAME` placeholder, so `fdisk -l` can show a `-` instead.
    pub fn label(&self) -> String {
        let raw = core::str::from_utf8(&self.vol_label).unwrap_or("").trim_end_matches([' ', '\0']);
        if raw.is_empty() || raw == "NO NAME" {
            String::new()
        } else {
            String::from(raw)
        }
    }

    /// FATVERB: the registry handle this volume reads through, spelled exactly as
    /// [`crate::drivers::block::SourceCensus`] spells it. Forwards to [`BlockSource::name`].
    pub fn source_name(&self) -> &'static str {
        self.source.name()
    }

    /// FATVERB: may an ORDINARY FILE MUTATION reach this volume? Forwards to
    /// [`BlockSource::write_veto`], which is the single definition — see it for the argument.
    pub fn write_veto(&self) -> Option<&'static str> {
        crate::fs::bootfat::veto_source(self.source).or_else(|| self.source.write_veto()) // BOOTFATSEAM (B453, R99): the question every raw writer already asks answers the sacred boot FAT first
    }

    /// The end-of-chain marker to write into a terminal cluster's FAT entry (`>= 0xFFF8` / `>= 0x0FFFFFF8`
    /// both read as EOC; write the canonical all-ones form).
    fn eoc_value(&self) -> u32 {
        match self.kind {
            FatKind::Fat16 => 0xFFFF,
            FatKind::Fat32 => 0x0FFF_FFFF,
        }
    }

    /// U10: write the FAT entry for `cluster` to `next` (a cluster number, or 0 for free / EOC for terminal) in
    /// EVERY FAT copy (`num_fats`). A one-FAT write is a corrupt volume, so this ALWAYS mirrors to all copies —
    /// the whole point of the primitive. Read-modify-write per copy so neighbouring entries in the sector are
    /// preserved; on FAT32 the reserved high 4 bits of the 32-bit slot are preserved per the Microsoft FAT spec.
    fn set_fat_entry(&self, cluster: u32, next: u32) -> Result<(), FatError> {
        // F2: serialize the WHOLE all-copies RMW under `FAT_MUTATION`. A concurrent writer mutating a
        // different entry in this same sector (or the other FAT copy) can no longer read-before-our-write and
        // then clobber our update. The lock spans ONLY the bounded `num_fats` read-modify-write — never a
        // free-search or a data-cluster loop. USBFALL F2: what that span COSTS depends on `self.source`, and
        // the claim is stated per-source on `with_fat_lock`'s LOCK SPAN paragraph (`Default` = bounded polled
        // sector transfers; `Usb` = the BOT deadline with `wfi` under masked IRQs). Read it there rather than
        // assuming "polled" here. On x86 `with_fat_lock` is real since FATREPLACE R12 (preempt-off, unmasked).
        { self.fsinfo_unknown(); with_fat_lock_src(self.source, "set_fat_entry", || self.set_fat_entry_inner(cluster, next)) }
    }

    /// F3: the lock-FREE body of [`FatFs::set_fat_entry`] — the all-copies FAT-sector RMW with NO
    /// `FAT_MUTATION` acquisition. The caller MUST already hold `FAT_MUTATION` (both arches since FATREPLACE R12;
    /// a failed copy write rolls the written copies back, R14). Factored out so `alloc_cluster`'s compare-and-claim can
    /// re-check + claim a candidate entry inside ONE lock hold without re-entering the (non-reentrant) lock.
    fn set_fat_entry_inner(&self, cluster: u32, next: u32) -> Result<(), FatError> {
        let offset = match self.kind {
            FatKind::Fat16 => cluster as u64 * 2,
            FatKind::Fat32 => cluster as u64 * 4,
        };
        let sec = offset / SECTOR_SIZE as u64;
        if sec >= self.fat_sz as u64 {
            return Err(FatError::BadChain); // never index past the FAT region
        }
        let within = (offset % SECTOR_SIZE as u64) as usize;
        let mut secs: alloc::vec::Vec<[u8; SECTOR_SIZE]> = alloc::vec::Vec::new(); let mut olds: alloc::vec::Vec<u32> = alloc::vec::Vec::new(); for f in 0..self.num_fats as u64 { let mut b = [0u8; SECTOR_SIZE]; self.rd_sector(self.fat_start + f * self.fat_sz as u64 + sec, &mut b)?; olds.push(if self.kind == FatKind::Fat16 { u16le(&b, within) as u32 } else { u32le(&b, within) }); secs.push(b); } // R14 (B) each copy's word before, for the rollback; R15 (review 3): EVERY copy is read before ANY is written, so a read failure leaves all copies as they were
        // Copy 0 last, as `free_in_sector`: it is the one that is read. A disk that is busy half way has changed nothing a reader
        // sees; the caller is asked again from the start and writes the same.
        for f in (0..self.num_fats as u64).rev() {
            let lba = self.fat_start + f * self.fat_sz as u64 + sec;
            let mut buf = secs[f as usize];
            match self.kind {
                FatKind::Fat16 => {
                    let v = (next & 0xFFFF) as u16;
                    buf[within..within + 2].copy_from_slice(&v.to_le_bytes());
                }
                FatKind::Fat32 => {
                    let existing = u32le(&buf, within);
                    let v = (existing & 0xF000_0000) | (next & 0x0FFF_FFFF);
                    buf[within..within + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            if let Err(e) = self.wr_sector(lba, &buf) { if e == FatError::Busy { self.busy_copy("entry", f, sec); return Err(e); } return Err(self.fat_word_rollback(sec, within, &olds, e)); } // R14 (B): a failed copy (it may have landed) and every copy get their old word back
            FAT_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // SDHCMULTI2
        }
        Ok(())
    }

    /// U10: zero-fill every sector of a data cluster. Called BEFORE a freshly allocated cluster joins a chain,
    /// so no stale bytes from a previously-freed file can leak into a grown/created region (an information-
    /// disclosure invariant).
    ///
    /// MULTIBLK: a cluster's sectors are consecutive on disk BY DEFINITION, and every one of them is
    /// written in full, so this is the purest case for a counted transfer — the whole cluster goes
    /// out as one run (chunked only by the block layer's `MAX_BLOCKS_PER_OP`). It used to be
    /// `sec_per_clus` separate WRITE(10)s, which on the 32 KiB clusters real sticks are formatted
    /// with is 64 USB round trips per allocated cluster; §12.1 counted ~192 of them in a single
    /// flight-recorder reservation. The zeroing is otherwise unchanged, and so is its ORDER relative
    /// to the claim in `alloc_cluster` — the information-disclosure invariant is untouched.
    fn zero_cluster(&self, cluster: u32) -> Result<(), FatError> {
        if !self.valid_cluster(cluster) {
            return Err(FatError::BadChain);
        }
        let step = core::cmp::min(
            self.sec_per_clus as usize,
            crate::drivers::block::MAX_BLOCKS_PER_OP,
        );
        let zeros = alloc::vec![0u8; step * SECTOR_SIZE];
        let mut done = 0u64;
        while done < self.sec_per_clus as u64 {
            let n = core::cmp::min(step as u64, self.sec_per_clus as u64 - done);
            self.wr_waiting(self.cluster_lba(cluster) + done, &zeros[..n as usize * SECTOR_SIZE])?;
            done += n;
        }
        Ok(())
    }

    /// U10: allocate one data cluster — a bounded first-fit free search over `[2, count_of_clusters + 2)`,
    /// then claim it (EOC in all FAT copies) and zero-fill it, returning its number READY TO LINK (a terminated
    /// 1-cluster orphan until the caller links it onto a chain). NEVER returns a reserved/bad/out-of-range
    /// cluster — only one whose FAT entry reads `0` (free) INSIDE the claim's lock hold. `-ENOSPC` (`NoSpace`)
    /// when the volume is full.
    ///
    /// F3-M1 (compare-and-claim — closes the F2 cluster-aliasing leg): the free SEARCH stays unlocked (cheap,
    /// read-only), but the CLAIM re-reads the candidate's entry under `FAT_MUTATION` and sets EOC only if it is
    /// STILL free — so two cores whose unlocked searches both saw cluster `c` free can never both claim it (the
    /// loser sees the winner's EOC and keeps scanning; a bounded retry, each cluster visited once). ORDER
    /// REORDERED vs U10: the claim now PRECEDES the zero-fill — zero-filling before the claim would let the
    /// loser's zero pass scribble a cluster the winner already claimed, linked, and wrote. The disclosure
    /// invariant is intact: the cluster is zero-filled before the CALLER links it into any chain (it is
    /// EOC-reserved but UNLINKED during the fill, so no reader path can walk onto its stale bytes). Error path:
    /// a zero-fill failure AFTER the claim orphans `c` (EOC, unlinked — a benign lost cluster, chkdsk-
    /// reclaimable), never an aliased or stale-visible one.
    ///
    /// MULTIBLK (2026-07-29) — THE ROTATING START, and why it is the biggest single amplifier here.
    /// The search used to restart at cluster 2 on EVERY call. Allocating a run of N clusters is then
    /// quadratic in the FAT sectors it reads: the flight recorder's 66048-byte reservation on a
    /// 512-byte-cluster volume allocates 129 clusters, and if the free region starts around cluster
    /// 2530 each of those 129 searches re-reads the ~20 FAT sectors in front of it — ~2580 sector
    /// reads, which measured as the LARGEST source of BOT transactions in the QEMU FAT battery,
    /// larger than every data transfer put together. Starting the scan where the last successful
    /// claim left off makes the same reservation cost ~2 FAT sector reads, because a FAT32 sector
    /// holds 128 entries and consecutive allocations stay inside it.
    ///
    /// CORRECTNESS IS UNCHANGED, and deliberately so — this alters the ORDER of the search, nothing
    /// else. Every cluster in `[2, count + 2)` is still visited at most once per call (the scan wraps
    /// exactly once, back to cluster 2), so "the volume is full" still means the volume is full and
    /// `NoSpace` cannot be returned early. The claim is still the F3-M1 compare-and-claim under
    /// `FAT_MUTATION`, so two cores cannot alias a cluster no matter where their searches began; a
    /// stale or nonsensical hint (e.g. carried over from a different volume) is validated back into
    /// range and costs at most one extra wrap, never a bad allocation. The zero-fill-after-claim
    /// order, and with it the information-disclosure invariant, is untouched.
    fn alloc_cluster(&self) -> Result<u32, FatError> { self.alloc_cluster_z(true) } fn alloc_cluster_z(&self, zero: bool) -> Result<u32, FatError> { // SDHCMULTI M3: `zero=false` only from write_grow, for a cluster its own data fully overwrites
        let entry_bytes: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let last = self.count_of_clusters + 2; // exclusive: valid data clusters are 2 ..= count+1
        if last <= 2 {
            return Err(FatError::NoSpace);
        }
        let mut buf = [0u8; SECTOR_SIZE];
        let mut loaded = u64::MAX;
        // Where to begin. A hint outside this volume's cluster range is meaningless, not dangerous —
        // clamp it back to the classic start and carry on.
        let hint = ALLOC_HINT.load(core::sync::atomic::Ordering::Relaxed);
        let mut c = if hint < 2 || hint >= last { 2 } else { hint };
        let span = last - 2; // clusters that exist; the scan visits each at most once
        let mut visited = 0u32;
        while visited < span {
            visited += 1;
            let offset = c as u64 * entry_bytes;
            let sec = offset / SECTOR_SIZE as u64;
            if sec >= self.fat_sz as u64 {
                break; // past the FAT region (defensive — parse_bpb already gates this)
            }
            if sec != loaded {
                self.rd_sector(self.fat_start + sec, &mut buf)?;
                loaded = sec;
            }
            let within = (offset % SECTOR_SIZE as u64) as usize;
            let e = match self.kind {
                FatKind::Fat16 => u16le(&buf, within) as u32,
                FatKind::Fat32 => u32le(&buf, within) & 0x0FFF_FFFF,
            };
            if e == 0 {
                // Candidate. COMPARE-AND-CLAIM under FAT_MUTATION: re-read the entry inside the lock and
                // claim (EOC) only if still free — a racing allocator that claimed it first loses us nothing
                // but this re-check. The whole hold is one sector read + the bounded all-copies RMW (the
                // `with_fat_lock` span rule). On x86 the lock is real since FATREPLACE R12; the roster on
                // `with_fat_lock` still governs what a writer's located facts may assume.
                self.fsinfo_unknown(); let claimed = with_fat_lock_src(self.source, "alloc_cluster", || -> Result<bool, FatError> {
                    let mut cbuf = [0u8; SECTOR_SIZE];
                    self.rd_sector(self.fat_start + sec, &mut cbuf)?;
                    let cur = match self.kind {
                        FatKind::Fat16 => u16le(&cbuf, within) as u32,
                        FatKind::Fat32 => u32le(&cbuf, within) & 0x0FFF_FFFF,
                    };
                    if cur != 0 {
                        return Ok(false); // lost the race — a concurrent claim took it
                    }
                    self.set_fat_entry_inner(c, self.eoc_value())?;
                    Ok(true)
                })?;
                if claimed {
                    // MULTIBLK: publish the hint BEFORE the zero-fill, so a zero-fill failure (which
                    // orphans `c`) still moves the next search past it rather than re-finding a
                    // cluster that is now EOC-marked and will simply be skipped.
                    let next = if c + 1 >= last { 2 } else { c + 1 };
                    ALLOC_HINT.store(next, core::sync::atomic::Ordering::Relaxed);
                    // Zero AFTER the claim (see the doc comment): EOC-reserved but unlinked, so no reader can
                    // see stale bytes; a failure here orphans `c` (benign lost cluster) rather than aliasing.
                    if zero { self.zero_cluster(c)?; } // SDHCMULTI M3: skipped only when the caller overwrites the WHOLE cluster before publishing the size
                    return Ok(c);
                }
                loaded = u64::MAX; // our search buffer is stale (a concurrent writer mutated this sector)
            }
            // MULTIBLK: advance, wrapping ONCE back to cluster 2 — `visited`/`span` is what bounds
            // the loop now, so wrapping cannot spin. The sector cache is dropped on a wrap because
            // the scan jumps to a different part of the FAT.
            c += 1;
            if c >= last {
                c = 2;
                loaded = u64::MAX;
            }
        }
        Err(FatError::NoSpace)
    }

    /// U10: every cluster in a file's chain, in order (empty for a 0-length / 0-cluster file). Bounded exactly
    /// as the read walkers (loop guard vs `count_of_clusters`). Public for the launcher's post-grow check and
    /// used by `write_grow` to find the chain tail.
    ///
    /// CHAINGROW: this walk CACHES the FAT sector across hops, exactly as its sibling
    /// [`FatFs::collect_chain`] has since MULTIBLK. It is the same one-sector buffer, the same
    /// invalidate-on-sector-change rule and the same per-CALL lifetime, so it adds no coherence
    /// claim this file did not already make (a chain walk was never atomic against a concurrent FAT
    /// mutation before, either). Nothing else moves: the visit order, every guard, the guard ORDER,
    /// the returned `Vec` and every `FatError` are byte-for-byte what the uncached walk produced.
    ///
    /// Why it was worth doing. `write_grow` calls this ONCE per call to find the chain tail — which
    /// is correct and is not the cost. The cost is that its streaming callers call `write_grow` once
    /// per fixed window (`selfup_tegra.rs` `CHUNK` and `shell.rs` `CP_WINDOW`, both 32 KiB), so a
    /// file of `n` windows pays `Σ` chain length ≈ `n²/2` hops, and every hop was an uncached
    /// 512-byte `fat_entry` read with no block cache under it. On the Orin's measured geometry
    /// (`spc=32`, 16 KiB clusters) staging `SRC.TGZ` (11 523 546 B) cost **123 552** single-sector
    /// FAT reads — 94% of every block transaction the stage issued — against **1 146** with this
    /// cache, because a FAT32 sector holds 128 entries and a formatter-laid chain is contiguous.
    /// The quadratic TERM is the caller's and is untouched here; this removes ~128x of its constant.
    /// (Witness for the cost: `docs/dev/OS/10_INSTALL/orin-selfupdate.md` §3 — the 300 s POR
    /// watchdog fired mid-`SRC.TGZ`, and the harvested `UPD4.TMP` is 4 423 680 B = exactly 135
    /// whole 32 KiB windows.)
    pub fn chain_clusters(&self, first_cluster: u32) -> Result<alloc::vec::Vec<u32>, FatError> {
        let mut out = alloc::vec::Vec::new();
        if first_cluster == 0 {
            return Ok(out); // a 0-length file owns no clusters
        }
        if !self.valid_cluster(first_cluster) {
            return Err(FatError::BadChain);
        }
        let entry_bytes: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let mut buf = [0u8; SECTOR_SIZE];
        let mut loaded = u64::MAX; // which FAT sector `buf` holds (u64::MAX = none) — as collect_chain
        let mut c = first_cluster;
        let mut hops = 0u32;
        loop {
            if !self.valid_cluster(c) {
                return Err(FatError::BadChain);
            }
            out.push(c);
            // Was `self.fat_entry(c)?`, i.e. `fat_entry_copy(c, 0)`. Same LBA (`fat_start + sec`,
            // copy 0), same out-of-region guard in the same place, same decode — the ONLY change is
            // that a hop landing in the sector already in hand does not re-read it.
            let offset = c as u64 * entry_bytes;
            let sec = offset / SECTOR_SIZE as u64;
            if sec >= self.fat_sz as u64 {
                return Err(FatError::BadChain); // `fat_entry_copy`'s defense-in-depth bound, preserved
            }
            if sec != loaded {
                self.rd_sector(self.fat_start + sec, &mut buf)?;
                loaded = sec;
            }
            let within = (offset % SECTOR_SIZE as u64) as usize;
            let next = match self.kind {
                FatKind::Fat16 => u16le(&buf, within) as u32,
                FatKind::Fat32 => u32le(&buf, within) & 0x0FFF_FFFF,
            };
            if self.is_eoc(next) {
                break;
            }
            if self.is_bad(next) || next < 2 {
                return Err(FatError::BadChain);
            }
            c = next;
            hops += 1;
            if hops > self.count_of_clusters {
                return Err(FatError::BadChain); // longer than the volume has clusters -> loop
            }
        }
        Ok(out)
    }

    /// FIXTURESAFE (LEDGER SR10275): this volume with directory 0 (the "root" of every by-name call here) standing for the
    /// folder whose first cluster is `dir`. The boot battery's mounts are made this way (`fs::battery`), so its fixed names
    /// are names in its own folder. `dir` 0 is the volume's own root, which every other mount is.
    pub fn rooted_in(mut self, dir: u32) -> FatFs {
        self.top = dir;
        self
    }

    /// The first cluster [`FatFs::rooted_in`] set; 0 for the volume's own root (what a `..` into it stores).
    pub fn top(&self) -> u32 {
        self.top
    }

    /// List the root directory. FAT32 follows the root cluster chain; FAT16 reads its fixed region.
    pub fn read_root(&self) -> Result<alloc::vec::Vec<DirEntry>, FatError> {
        if self.top != 0 {
            return self.read_dir_chain(self.top);
        }
        match self.kind {
            FatKind::Fat32 => self.read_dir_chain(self.root_cluster),
            FatKind::Fat16 => self.read_fixed_root16(),
        }
    }

    /// JD4: list ANY directory by its first cluster — `0` means the root (the value a subdirectory's
    /// `..` entry stores when its parent is the root, and the FAT16 fixed root's convention), else the
    /// cluster chain is walked exactly as a FAT32 root (`read_dir_chain`). The purely additive public
    /// face of the existing read walkers; takes NO lock because it is read-only (F3's namespace-lock
    /// arc may revisit read-side locking).
    pub fn read_dir(&self, first_cluster: u32) -> Result<alloc::vec::Vec<DirEntry>, FatError> {
        if first_cluster == 0 {
            self.read_root()
        } else {
            self.read_dir_chain(first_cluster)
        }
    }

    /// MULTIBLK: feed a directory's sectors to `visit` in disk order, reading them in CONTIGUOUS RUNS
    /// instead of one sector per USB round trip. `start_cluster` is `None` for the FAT16 fixed root
    /// (one contiguous run of `root_dir_sectors`, no chain at all) and `Some(c)` for a cluster-chain
    /// directory (the FAT32 root or any subdirectory). `visit(lba, sector)` returns true to STOP —
    /// which is how the "0x00 end-of-directory" terminator, a name match and a free-slot hit all
    /// terminate the walk without this function knowing what any of them mean.
    ///
    /// This replaces six near-identical hand-rolled walks (read/locate/free-slot × fixed-root/chain),
    /// each of which was one `read_sector` per directory sector PLUS one `fat_entry` sector read per
    /// cluster hop — i.e. two USB transactions per 512 bytes of directory on a 512-byte-cluster
    /// volume. `collect_chain` caches the FAT sector, so the hops now cost ~1 read for the whole
    /// chain, and the sectors themselves come back in runs.
    ///
    /// ### Why the chunk size GROWS instead of being fixed at the maximum
    /// A directory scan very often stops in its first sector — `locate_in_dir_chain` finding a name,
    /// `free_slot_in_dir_chain` finding the terminator. Reading `MAX_BLOCKS_PER_OP` sectors up front
    /// would make the common case fetch 64 sectors to look at one. Starting at one sector and
    /// doubling gives the early exit its old cost exactly, and a full scan a logarithmic number of
    /// transfers instead of a linear one — the right shape for both, with no caller having to choose.
    ///
    /// Guards are `collect_chain`'s, unchanged from the walks this replaces: a bad/free/out-of-range
    /// cluster is `BadChain`, a chain longer than the volume has clusters is `BadChain`, and an EOC
    /// simply ends the walk (the caller then reports `NotFound` / `NoSpace` / the entries it got).
    ///
    /// ONE deliberate divergence, on corrupt media only: because the chain is collected before the
    /// first sector is scanned, a directory whose 0x00 terminator sits early but whose FAT chain is
    /// damaged LATER now reports `BadChain`, where the old lazy walk would have stopped at the
    /// terminator and never seen the damage. That is the stricter direction — the volume really is
    /// corrupt — and it cannot arise on a well-formed one, where a chain is walked to its EOC.
    fn walk_dir_sectors(
        &self,
        start_cluster: Option<u32>,
        mut visit: impl FnMut(u64, &[u8; SECTOR_SIZE]) -> bool,
    ) -> Result<(), FatError> {
        // 1. The runs, as (first LBA, sector count). Consecutive clusters are consecutive LBAs, so a
        //    contiguously-allocated directory collapses to a single run.
        let runs: alloc::vec::Vec<(u64, u64)> = match start_cluster {
            None => alloc::vec![(self.root_dir_lba, self.root_dir_sectors as u64)],
            Some(start) => {
                let clusters = self.collect_chain(start, self.count_of_clusters as usize + 1)?;
                let spc = self.sec_per_clus as u64;
                let mut runs = alloc::vec::Vec::new();
                let mut i = 0usize;
                while i < clusters.len() {
                    let base = self.cluster_lba(clusters[i]);
                    let mut n = spc;
                    while i + 1 < clusters.len() && clusters[i + 1] == clusters[i] + 1 {
                        n += spc;
                        i += 1;
                    }
                    runs.push((base, n));
                    i += 1;
                }
                runs
            }
        };

        // 2. Walk them, growing the transfer size as the scan proves it is going to be a long one.
        //    The cap is DELIBERATELY below `MAX_BLOCKS_PER_OP`: this buffer is allocated per scan and
        //    directory scans are frequent (every path resolution runs one), so 8 KiB is the right
        //    trade — it already covers 256 directory slots per transfer, which is more than any
        //    directory this filesystem creates, and it keeps the per-scan allocation small.
        let cap = core::cmp::min(crate::drivers::block::MAX_BLOCKS_PER_OP, 16);
        let mut chunk = 1usize;
        let mut buf = alloc::vec![0u8; cap * SECTOR_SIZE];
        for (base, count) in runs {
            let mut done = 0u64;
            while done < count {
                let n = core::cmp::min(chunk as u64, count - done) as usize;
                self.rd_sectors(base + done, &mut buf[..n * SECTOR_SIZE])?;
                for k in 0..n {
                    let sec: &[u8; SECTOR_SIZE] = buf[k * SECTOR_SIZE..(k + 1) * SECTOR_SIZE]
                        .try_into()
                        .map_err(|_| FatError::Io)?;
                    if visit(base + done + k as u64, sec) {
                        return Ok(());
                    }
                }
                done += n as u64;
                chunk = core::cmp::min(chunk * 2, cap);
            }
        }
        Ok(())
    }

    /// MEMROOM (SBRKCEIL D1): [`read_dir`](Self::read_dir)'s walk, one entry at a time (`first_cluster` 0 = the root);
    /// `visit` returns true to stop. The same slot classifier and long-name assembly, no `Vec<DirEntry>`.
    pub fn visit_dir(&self, first_cluster: u32, mut visit: impl FnMut(&DirEntry) -> bool) -> Result<(), FatError> {
        let start = match (first_cluster, self.kind) {
            (0, FatKind::Fat16) => None,
            (0, FatKind::Fat32) => Some(self.root_cluster),
            (c, _) => Some(c),
        };
        let mut lfn = LfnBuf::new();
        self.walk_dir_sectors(start, |_lba, sec| {
            for i in 0..(SECTOR_SIZE / 32) {
                match classify_dir_slot_lfn(&sec[i * 32..i * 32 + 32], &mut lfn) {
                    DirSlot::End => return true,
                    DirSlot::Skip => continue,
                    DirSlot::Entry(de) => {
                        if visit(&de) {
                            return true;
                        }
                    }
                }
            }
            false
        })
    }

    /// FAT16 fixed root directory: a contiguous run of sectors, no cluster chain.
    fn read_fixed_root16(&self) -> Result<alloc::vec::Vec<DirEntry>, FatError> {
        let mut out = alloc::vec::Vec::new();
        let mut lfn = LfnBuf::new();
        self.walk_dir_sectors(None, |_lba, sec| scan_dir_sector(sec, &mut out, &mut lfn))?;
        Ok(out)
    }

    /// Walk a directory stored as a cluster chain (the FAT32 root, or any subdirectory), collecting
    /// its entries. Stops at the 0x00 terminator or end-of-chain; guards against bad/free clusters
    /// and a chain longer than the whole volume (loop protection) — all now inside `walk_dir_sectors`
    /// / `collect_chain`, so this and its five siblings cannot drift apart on them.
    fn read_dir_chain(&self, start: u32) -> Result<alloc::vec::Vec<DirEntry>, FatError> {
        let mut out = alloc::vec::Vec::new();
        let mut lfn = LfnBuf::new();
        self.walk_dir_sectors(Some(start), |_lba, sec| scan_dir_sector(sec, &mut out, &mut lfn))?;
        Ok(out)
    }

    /// Find a top-level entry by 8.3 name (case-insensitive).
    pub fn find_in_root(&self, name: &str) -> Result<DirEntry, FatError> {
        for de in self.read_root()? {
            if de.eq_name(name) {
                return Ok(de);
            }
        }
        Err(FatError::NotFound)
    }

    /// LAYOUT (orin 18): find a PROGRAM by name — an entry of the volume's [`APPS_DIR`] directory
    /// (case-insensitive on both components). This is the FAT-direct twin of the namespace's
    /// `/apps` mount (`shell::EXEC_ROOT`): the loaders and witnesses that bind a `FatFs` themselves
    /// rather than the mount table (the EL0 slot loader, the U2/M6g flat loader, the desktop's
    /// app launcher, the WINX/PULSE end-to-end witnesses) ask THIS, so the one definition of
    /// "where programs live on the medium" is `APPS_DIR` and nothing else. A volume with no
    /// `APPS/` directory answers `NotFound`, the same answer a missing program gives — there is
    /// no fallback to the root, because a program the layout does not know is not a program.
    pub fn find_app(&self, name: &str) -> Result<DirEntry, FatError> {
        let dir = self.find_in_root(APPS_DIR)?;
        if !dir.is_dir {
            return Err(FatError::NotFound);
        }
        for de in self.read_dir(dir.first_cluster())? {
            if de.eq_name(name) {
                return Ok(de);
            }
        }
        Err(FatError::NotFound)
    }

    /// Read up to `max_bytes` of a file into `out` by following its cluster chain. Stops at
    /// `de.size`, `max_bytes`, or end-of-chain (whichever comes first). Guards against bad/free
    /// clusters and chain loops. Rejects a directory. A file whose chain ends before `de.size` (a
    /// malformed volume) yields a short read rather than an error — `out.len()` tells the caller.
    ///
    /// FATREAD-1: `out` is REPLACED, never appended to — on return `out` holds exactly the bytes
    /// read and nothing else, so `out.len()` is the read length for ANY caller. The body copies with
    /// `extend_from_slice`, which means a caller that hands in a NON-EMPTY buffer used to get its old
    /// contents with the file appended after them. Every caller that pre-sized its buffer from the
    /// directory (`vec![0u8; de.size]` — a natural reading of "read the file into this") therefore got
    /// a result of exactly `2 * de.size`, silently, with the file's real bytes sitting behind a run of
    /// zeros. That is the doubling that blocked `bg /apps/STAT.ELF` and `bg /apps/VUG.ELF` on x86: the
    /// directory said 8472 / 12568 and the loader was handed 16944 / 25136 — past the 16 KiB user
    /// window, so both were rejected as oversize. It read as time-dependent (early boot fine, later
    /// broken) only because the doubling is invisible until `2 * size` crosses a caller's cap: U2's
    /// 72-byte HELLO.BIN doubles to 144 and still fits, an 8472-byte ELF does not. Clearing here is
    /// the fix at the definition rather than at each call site, because the contract — not the
    /// callers — was what was ambiguous. It is a no-op for every caller that already passed an empty
    /// `Vec` (which is all of them on aarch64), so this is byte-inert on that arch.
    pub fn read_file(
        &self,
        de: &DirEntry,
        out: &mut alloc::vec::Vec<u8>,
        max_bytes: usize,
    ) -> Result<(), FatError> {
        out.clear(); // FATREAD-1: "into `out`" means REPLACE — see the doc note above.
        if de.is_dir {
            return Err(FatError::IsDirectory);
        }
        let mut remaining = core::cmp::min(de.size as usize, max_bytes);
        if remaining == 0 {
            return Ok(()); // empty file (or nothing requested) — no clusters to read
        }
        if !self.valid_cluster(de.first_cluster) {
            return Err(FatError::BadChain);
        }
        // MULTIBLK: collect the chain, then read it in contiguous runs. This is the path
        // `load_program_into_slot` uses for every user program on the volume, so it is exactly the
        // path the boot-time `FS: 8472 STAT.ELF` / `FS: 12568 VUG.ELF` reads run down: 17 and 25
        // sectors respectively, previously 17 and 25 separate READ(10)s plus one FAT sector read per
        // cluster hop. Guards unchanged and now single-sourced in `collect_chain`: bad/free cluster
        // and chain loop are `BadChain`, an early EOC returns the short read.
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        let need = (remaining + clus_bytes - 1) / clus_bytes;
        let clusters = self.collect_chain(de.first_cluster, need)?;
        remaining = core::cmp::min(remaining, clusters.len().saturating_mul(clus_bytes));
        out.try_reserve_exact(remaining).map_err(|_| FatError::NoMemory)?; // PIXELSIZE (SR10624): as `read_at`
        self.read_span(&clusters, 0, remaining, out)?;
        Ok(())
    }

    /// Read up to `max` bytes of a file into `out`, starting at byte offset `start` within the file,
    /// given the file's first cluster and byte size (the two fields U6b's `SYS_OPEN` records so a later
    /// `SYS_READ` need not re-scan the directory). Sequential-only: it walks the chain from the first
    /// cluster, skipping whole clusters/sectors up to `start`, then copies `min(max, size - start)`
    /// bytes. Read-only — never writes the FAT, directory, or data. Stops at `size`, `start + max`, or
    /// end-of-chain; guards against bad/free clusters and chain loops exactly as `read_file`.
    ///
    /// This is the offset-aware twin of `read_file`. ⚠ MULTIBLK (2026-07-29) SUPERSEDES the note that
    /// stood here — it said the two "share no code by design, not by divergence", because `read_file`
    /// was being held byte-identical for its M6g/U4 `load_program_into_slot` caller. They now share
    /// `collect_chain` + `read_span`, which is the stronger form of the same guarantee: the twins
    /// cannot diverge on bounds, on the short-read rule or on the FATREAD-1 replace contract, because
    /// there is only one implementation of each. `read_at(fc, size, 0, out, max)` still delivers
    /// exactly the bytes `read_file` would for a non-directory entry.
    ///
    /// FATREAD-1: `out` is REPLACED, never appended to — the same contract `read_file` now states,
    /// for the same reason, so the twins cannot diverge on it. Every current caller already hands in
    /// an empty `Vec`, so the clear is byte-inert on both arches; it exists so the next caller that
    /// reasonably pre-sizes its buffer does not silently get a double-length result.
    pub fn read_at(
        &self,
        first_cluster: u32,
        size: u32,
        start: u32,
        out: &mut alloc::vec::Vec<u8>,
        max: usize,
    ) -> Result<(), FatError> {
        out.clear(); // FATREAD-1: "into `out`" means REPLACE — see the doc note above.
        if start >= size {
            return Ok(()); // at or past EOF — nothing to read (a legal 0-byte result)
        }
        // Total bytes to deliver: from `start` to the earlier of EOF and `start + max`. `start < size`
        // above, so `end > start` and `want >= 1` here.
        let end = core::cmp::min(size as usize, (start as usize).saturating_add(max));
        let mut want = end - start as usize;
        if want == 0 {
            return Ok(()); // caller requested 0 bytes
        }
        if !self.valid_cluster(first_cluster) {
            return Err(FatError::BadChain);
        }
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        // MULTIBLK: collect the chain up to the cluster the LAST wanted byte falls in, then read
        // spans over it. `skip` is no longer a running subtraction — `read_span` addresses the file
        // by byte offset directly, and clusters entirely before `start` are simply never visited
        // (the old loop's "skip it without touching the disk" is now "never index it"). Every guard
        // is preserved inside `collect_chain`: bad/free cluster and chain loop are `BadChain`, an
        // early EOC yields a short read.
        let need = (end + clus_bytes - 1) / clus_bytes;
        let clusters = self.collect_chain(first_cluster, need)?;
        let covered = clusters.len().saturating_mul(clus_bytes);
        if covered <= start as usize {
            return Ok(()); // the chain ends before `start` — a legal short (empty) read
        }
        want = core::cmp::min(want, covered - start as usize);
        // PIXELSIZE (SR10624): room for all of it, once, or an error the caller can say. Growing run by run took twice the
        // file, and a heap without that much stopped the machine.
        out.try_reserve_exact(want).map_err(|_| FatError::NoMemory)?;
        self.read_span(&clusters, start as usize, want, out)?;
        Ok(())
    }

    /// U9: overwrite up to `data.len()` bytes of a file **in place**, starting at byte offset `start` within
    /// the file, given the file's first cluster and byte `size` (the two fields `SYS_OPEN` records). The write
    /// half of `read_at` and its exact structural twin: it walks the cluster chain from the first cluster,
    /// skipping whole clusters/sectors up to `start`, then read-modify-writes each touched sector (read it,
    /// overwrite the `[start..)` slice, write it back). Returns the number of bytes written.
    ///
    /// STRICTLY BOUNDED — this is what makes it safe to call on a real volume:
    ///   * **Never grows a file**: the write is clamped to `min(size, start + data.len())`, so it never writes
    ///     past the file's current EOF. A `start >= size` write is a clean 0-byte no-op (never grows).
    ///   * **Never allocates/frees clusters**: it only visits clusters ALREADY in the chain; no FAT entry is
    ///     ever written (`fat_entry` is read-only here, exactly as in `read_at`).
    ///   * **Never mutates a directory**: the on-disk `size` and the directory entry are untouched — a caller
    ///     that re-`mount`s and `find_in_root`s the file sees the same size and chain head afterwards.
    /// Guards against bad/free clusters and chain loops exactly as `read_at`. A chain that ends before `size`
    /// (a malformed volume) yields a SHORT write (the returned count) rather than writing outside the chain.
    /// MULTIBLK: walk the cluster chain from `first`, collecting up to `max_clusters` clusters in
    /// order, and CACHE the FAT sector across hops.
    ///
    /// Two things it buys over the lazy `fat_entry`-per-hop walk it replaces in the span callers:
    ///   * the chain arrives as a slice, which is what makes contiguity detectable at all — you
    ///     cannot coalesce a run you are discovering one element at a time; and
    ///   * a FAT32 sector holds 128 entries and a FAT16 sector 256, so a file laid down contiguously
    ///     by any formatter costs ONE FAT read for its whole chain instead of one per cluster. On the
    ///     QEMU fixture volumes (512-byte clusters) that alone dominates: a 12568-byte VUG.ELF is 25
    ///     clusters, i.e. 25 FAT sector reads before this and 1 after.
    ///
    /// Bounds are the read walkers' bounds, unchanged: a free/bad/out-of-range cluster is
    /// `BadChain`, a chain longer than the volume has clusters is `BadChain` (loop guard), and an
    /// EOC before `max_clusters` simply ends the walk — the caller sees a SHORT chain and short-reads
    /// or short-writes against it, exactly as the lazy walkers did.
    ///
    /// The cache is per-CALL and never outlives the walk, so it introduces no new coherence claim: a
    /// chain walk was never atomic with respect to a concurrent FAT mutation before this either.
    fn collect_chain(&self, first: u32, max_clusters: usize) -> Result<alloc::vec::Vec<u32>, FatError> {
        let mut out = alloc::vec::Vec::new();
        if max_clusters == 0 {
            return Ok(out);
        }
        if !self.valid_cluster(first) {
            return Err(FatError::BadChain);
        }
        let entry_bytes: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let mut buf = [0u8; SECTOR_SIZE];
        let mut loaded = u64::MAX; // which FAT sector `buf` currently holds (u64::MAX = none)
        let mut cluster = first;
        let mut hops = 0u32;
        loop {
            out.try_reserve(1).map_err(|_| FatError::NoMemory)?; // PIXELSIZE (SR10624)
            out.push(cluster);
            if out.len() >= max_clusters {
                return Ok(out);
            }
            let offset = cluster as u64 * entry_bytes;
            let sec = offset / SECTOR_SIZE as u64;
            if sec >= self.fat_sz as u64 {
                return Err(FatError::BadChain); // outside the FAT region — same guard as fat_entry_copy
            }
            if sec != loaded {
                self.rd_sector(self.fat_start + sec, &mut buf)?;
                loaded = sec;
            }
            let within = (offset % SECTOR_SIZE as u64) as usize;
            let next = match self.kind {
                FatKind::Fat16 => u16le(&buf, within) as u32,
                FatKind::Fat32 => u32le(&buf, within) & 0x0FFF_FFFF,
            };
            if self.is_eoc(next) {
                return Ok(out); // chain ended early — the caller short-reads/short-writes
            }
            if self.is_bad(next) || next < 2 || !self.valid_cluster(next) {
                return Err(FatError::BadChain);
            }
            cluster = next;
            hops += 1;
            if hops > self.count_of_clusters {
                return Err(FatError::BadChain); // longer than the volume has clusters -> a loop
            }
        }
    }

    /// MULTIBLK: how many sectors, starting at `clusters[ci]` sector `s0`, are CONSECUTIVE on disk.
    ///
    /// Within one cluster the answer is trivially "the rest of the cluster". Across clusters it holds
    /// only while the chain is physically contiguous, i.e. `clusters[i + 1] == clusters[i] + 1` —
    /// which for FAT is exactly the condition `cluster_lba(c + 1) == cluster_lba(c) + sec_per_clus`,
    /// since cluster LBAs are a linear function of the cluster number. Files a formatter has just
    /// laid down are usually one long contiguous run, so this is the common case, not the lucky one;
    /// a fragmented file simply gets several runs and still beats one transfer per sector.
    fn contiguous_sectors(&self, clusters: &[u32], ci: usize, s0: u64) -> u64 {
        let spc = self.sec_per_clus as u64;
        let mut n = spc - s0;
        let mut i = ci;
        while i + 1 < clusters.len() && clusters[i + 1] == clusters[i] + 1 {
            n += spc;
            i += 1;
        }
        n
    }

    /// MULTIBLK: write `data` into the byte range `[pos, pos + data.len())` of a file whose chain is
    /// `clusters` (element `i` covering file bytes `[i * clus_bytes, (i + 1) * clus_bytes)`).
    /// Returns the number of bytes written; a `pos` past what `clusters` covers is a short write.
    ///
    /// This is the shape that replaces the per-sector read-modify-write loop, and it splits the span
    /// into at most three pieces per contiguous run:
    ///   * a HEAD partial sector (only when `pos` is not sector-aligned) — one sector RMW, because
    ///     the bytes before `pos` inside that sector must survive;
    ///   * a BODY of whole sectors — issued as ONE counted `write_sectors` with NO preceding read at
    ///     all, since `data` covers every byte of it. This is where both wins land;
    ///   * a TAIL partial sector (only when fewer than 512 bytes remain) — one sector RMW, for the
    ///     mirror-image reason to the head.
    /// A partial sector still costs a read; that is not an oversight, it is the only way to preserve
    /// the untouched bytes, and it is why the two RMWs are kept and only the interior is optimised.
    fn write_span(&self, clusters: &[u32], start: usize, data: &[u8]) -> Result<usize, FatError> {
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        let mut done = 0usize;
        let mut pos = start;
        let mut buf = [0u8; SECTOR_SIZE];
        while done < data.len() {
            let ci = pos / clus_bytes;
            let Some(&cluster) = clusters.get(ci) else {
                break; // the chain does not reach this far — a short write, never a write off-chain
            };
            if !self.valid_cluster(cluster) {
                return Err(FatError::BadChain);
            }
            let in_clus = pos % clus_bytes;
            let s0 = (in_clus / SECTOR_SIZE) as u64;
            let in_sec = in_clus % SECTOR_SIZE;
            let lba = self.cluster_lba(cluster) + s0;
            let remaining = data.len() - done;

            if in_sec != 0 {
                // HEAD: partial sector — read, patch, write back. Exactly the old loop body.
                let take = core::cmp::min(remaining, SECTOR_SIZE - in_sec);
                self.rd_sector(lba, &mut buf)?;
                buf[in_sec..in_sec + take].copy_from_slice(&data[done..done + take]);
                self.wr_waiting(lba, &buf)?;
                done += take;
                pos += take;
                continue;
            }

            let full = (remaining / SECTOR_SIZE) as u64;
            if full == 0 {
                // TAIL: fewer than a whole sector left — read, patch, write back.
                self.rd_sector(lba, &mut buf)?;
                buf[..remaining].copy_from_slice(&data[done..]);
                self.wr_waiting(lba, &buf)?;
                done += remaining;
                pos += remaining;
                continue;
            }

            // BODY: the longest run that is contiguous on disk, still covered by `data`, and still
            // inside the chain we were given. No read — `data` supplies every byte.
            let run = core::cmp::min(full, self.contiguous_sectors(clusters, ci, s0));
            let bytes = run as usize * SECTOR_SIZE;
            note_run_blocks(run as u32); // SDHCMULTI2 M3 witness: the longest contiguous request
            self.wr_waiting(lba, &data[done..done + bytes])?;
            done += bytes;
            pos += bytes;
        }
        Ok(done)
    }

    /// MULTIBLK: the read twin of [`FatFs::write_span`] — append `len` bytes from byte offset `start`
    /// of the file whose chain is `clusters` onto `out`. Returns the number of bytes delivered (short
    /// if the chain ends first). Reads coalesce over the same contiguous runs; there is no
    /// read-modify-write asymmetry here, so the only split is "partial sector" vs "whole-sector run".
    fn read_span(
        &self,
        clusters: &[u32],
        start: usize,
        len: usize,
        out: &mut alloc::vec::Vec<u8>,
    ) -> Result<usize, FatError> {
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        let mut done = 0usize;
        let mut pos = start;
        let mut buf = [0u8; SECTOR_SIZE];
        while done < len {
            let ci = pos / clus_bytes;
            let Some(&cluster) = clusters.get(ci) else {
                break; // chain ended before `len` — return the short read, as the walkers always did
            };
            if !self.valid_cluster(cluster) {
                return Err(FatError::BadChain);
            }
            let in_clus = pos % clus_bytes;
            let s0 = (in_clus / SECTOR_SIZE) as u64;
            let in_sec = in_clus % SECTOR_SIZE;
            let lba = self.cluster_lba(cluster) + s0;
            let remaining = len - done;

            if in_sec != 0 || remaining < SECTOR_SIZE {
                // A partial sector at either end: one sector read, copy out the covered slice.
                let take = core::cmp::min(remaining, SECTOR_SIZE - in_sec);
                self.rd_sector(lba, &mut buf)?;
                out.extend_from_slice(&buf[in_sec..in_sec + take]);
                done += take;
                pos += take;
                continue;
            }

            let full = (remaining / SECTOR_SIZE) as u64;
            let run = core::cmp::min(full, self.contiguous_sectors(clusters, ci, s0));
            let bytes = run as usize * SECTOR_SIZE;
            // Extend `out` in place and read the whole run straight into it — one transfer.
            let at = out.len();
            out.resize(at + bytes, 0);
            self.rd_sectors(lba, &mut out[at..at + bytes])?;
            done += bytes;
            pos += bytes;
        }
        Ok(done)
    }

    pub fn write_at(
        &self,
        first_cluster: u32,
        size: u32,
        start: u32,
        data: &[u8],
    ) -> Result<usize, FatError> {
        if start >= size {
            return Ok(0); // at or past EOF — nothing to overwrite (never grows the file)
        }
        // Total bytes to write: from `start` to the earlier of EOF and `start + data.len()`. `start < size`
        // above, so `end > start` whenever `data` is non-empty.
        let end = core::cmp::min(size as usize, (start as usize).saturating_add(data.len()));
        let mut want = end - start as usize; // bytes still to write; decremented as sectors are written
        let total = want;
        if want == 0 {
            return Ok(0); // empty source slice
        }
        if !self.valid_cluster(first_cluster) {
            return Err(FatError::BadChain);
        }
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;

        // MULTIBLK: the lazy per-cluster `fat_entry` walk that used to live here has been replaced by
        // "collect the chain, then write spans over it". EVERY bound this function documents is
        // preserved, and each is now enforced in exactly one place:
        //   * never grows        — `end` is still clamped to `size` above, and `write_span` refuses to
        //                          step past the clusters it was handed;
        //   * never allocates    — `collect_chain` only READS the FAT; nothing here writes it;
        //   * never touches dirs — unchanged, there is no directory access in this function;
        //   * bad/free cluster, chain loop -> `BadChain` — `collect_chain` carries the identical
        //     guards (`is_bad`, `< 2`, `valid_cluster`, hop count vs `count_of_clusters`);
        //   * a chain that ends before `size` yields a SHORT write — `collect_chain` returns the short
        //     chain and `write_span` stops at its end, returning what it managed.
        let need = (end + clus_bytes - 1) / clus_bytes; // clusters the write's END byte reaches into
        let clusters = self.collect_chain(first_cluster, need)?;
        // Clamp to what the collected chain actually covers, so a truncated chain short-writes rather
        // than the caller being told bytes landed that never did.
        let covered = clusters.len().saturating_mul(clus_bytes);
        if covered <= start as usize {
            return Ok(0);
        }
        want = core::cmp::min(want, covered - start as usize);
        let wrote = self.write_span(&clusters, start as usize, &data[..want])?;
        debug_assert!(wrote <= total);
        Ok(wrote)
    }

    /// U10: like [`FatFs::find_in_root`] but also returns the on-disk LOCATION of the matched 8.3 entry — the
    /// absolute LBA of its directory sector and the byte offset of its 32-byte slot within that sector. That
    /// location is what [`FatFs::write_dir_entry_fields`] read-modify-writes to publish a grown `size` / a new
    /// `first_cluster`. Read-only; `NotFound` if the entry is absent.
    pub fn find_located(&self, name: &str) -> Result<(DirEntry, u64, usize), FatError> {
        if self.top != 0 {
            return self.locate_in_dir_chain(self.top, name);
        }
        match self.kind {
            FatKind::Fat32 => self.locate_in_dir_chain(self.root_cluster, name),
            FatKind::Fat16 => self.locate_in_fixed_root16(name),
        }
    }

    /// FAT16 fixed root directory: a contiguous run of sectors, no cluster chain. Returns the matched entry
    /// with its (LBA, slot-offset). Stops at the 0x00 end marker exactly as `read_fixed_root16`.
    fn locate_in_fixed_root16(&self, name: &str) -> Result<(DirEntry, u64, usize), FatError> {
        self.locate_in_dir_sectors(None, name)
    }

    /// A directory stored as a cluster chain (the FAT32 root, or any subdirectory): the located twin of
    /// `read_dir_chain`. Same bounded walk + bad/free-cluster + loop guards.
    fn locate_in_dir_chain(&self, start: u32, name: &str) -> Result<(DirEntry, u64, usize), FatError> {
        self.locate_in_dir_sectors(Some(start), name)
    }

    /// MULTIBLK: the one implementation behind [`FatFs::locate_in_fixed_root16`] and
    /// [`FatFs::locate_in_dir_chain`] — they differed only in how they enumerated sectors, which is
    /// now [`FatFs::walk_dir_sectors`]'s job. Semantics are preserved exactly: the first 0x00 slot
    /// ends the directory and yields `NotFound` even if later sectors still hold data (that is what
    /// "end of directory" means on FAT), a 0xE5/LFN slot is skipped, and the first short-name match
    /// wins with its (LBA, slot-offset).
    fn locate_in_dir_sectors(
        &self,
        start_cluster: Option<u32>,
        name: &str,
    ) -> Result<(DirEntry, u64, usize), FatError> {
        let mut found: Option<(DirEntry, u64, usize)> = None;
        // FATLFN: the accumulator the read walker has always had, threaded across sectors here too. Before
        // it, this loop called the bare `classify_dir_slot` and therefore matched SHORT names only.
        let mut lfn = LfnBuf::new();
        self.walk_dir_sectors(start_cluster, |lba, sec| {
            for i in 0..(SECTOR_SIZE / 32) {
                match classify_dir_slot_lfn(&sec[i * 32..i * 32 + 32], &mut lfn) {
                    DirSlot::End => return true, // end of directory — stop, `found` stays None
                    DirSlot::Skip => continue,
                    DirSlot::Entry(de) => {
                        if de.eq_name(name) {
                            // The (LBA, offset) is the SHORT entry's, as every caller of this fn assumes:
                            // `write_dir_entry_fields`, `mark_dir_deleted` and `rename_entry` address the
                            // 32-byte short slot, never the component run that precedes it.
                            found = Some((de, lba, i * 32));
                            return true;
                        }
                    }
                }
            }
            false
        })?;
        found.ok_or(FatError::NotFound)
    }

    /// U10: publish a directory entry's `first_cluster` (bytes 20-21 hi, 26-27 lo) and `size` (bytes 28-31) at
    /// its on-disk location, read-modify-write so the rest of the 32-byte entry (name / attr / timestamps) is
    /// preserved. This is the LAST write of a grow or create — the directory `size` is the reader's source of
    /// truth, so bumping it only after the data + FAT are durable keeps a crash mid-grow consistent (the file
    /// never claims unwritten clusters).
    #[allow(dead_code)] fn write_dir_entry_fields( // R14: no caller left (create_dir and move_entry use `write_dir_entry_fields_if`)
        &self,
        lba: u64,
        off: usize,
        first_cluster: u32,
        size: u32,
    ) -> Result<(), FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io); // a slot never straddles a sector; a bad offset is a caller bug
        }
        // F3-M2: the whole sector RMW under DIR_MUTATION — a concurrent RMW of a NEIGHBOURING slot in this
        // same sector can no longer read-before-our-write and clobber this publish (or vice versa).
        with_dir_lock_src(self.source, "write_dir_entry_fields", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            let hi = (first_cluster >> 16) as u16;
            let lo = (first_cluster & 0xFFFF) as u16;
            buf[off + 20..off + 22].copy_from_slice(&hi.to_le_bytes());
            buf[off + 26..off + 28].copy_from_slice(&lo.to_le_bytes());
            buf[off + 28..off + 32].copy_from_slice(&size.to_le_bytes());
            self.wr_sector(lba, &buf)?;
            Ok(())
        })
    }

    /// JD17: the mtime-stamping sibling of [`FatFs::write_dir_entry_fields`] — the same single-sector
    /// RMW publish of `first_cluster` + `size`, additionally refreshing the last-write time/date words
    /// (@0x16/@0x18) from the kernel wall clock IN THE SAME sector write (no extra I/O, no second
    /// crash window). While the clock is UNSET the existing on-disk words are left untouched — a
    /// host-stamped file rewritten by a clockless kernel keeps its old stamp rather than being zeroed
    /// (strictly less destructive than fabricating or erasing). Used by `write_grow`'s step-4 publish
    /// — the CONTENT-mutation path; `rename_entry`/`move_entry`/`create_dir`'s publish keep the plain
    /// sibling (a rename/move preserves mtime, and a fresh dir entry was already stamped at create).
    fn write_dir_entry_fields_mtime(
        &self,
        lba: u64,
        off: usize,
        first_cluster: u32,
        size: u32,
    ) -> Result<(), FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io); // a slot never straddles a sector; a bad offset is a caller bug
        }
        with_dir_lock_src(self.source, "write_dir_entry_fields_mtime", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            let hi = (first_cluster >> 16) as u16;
            let lo = (first_cluster & 0xFFFF) as u16;
            buf[off + 20..off + 22].copy_from_slice(&hi.to_le_bytes());
            buf[off + 26..off + 28].copy_from_slice(&lo.to_le_bytes());
            buf[off + 28..off + 32].copy_from_slice(&size.to_le_bytes());
            let (mt, md) = crate::clock::fat_stamp();
            if (mt, md) != (0, 0) {
                buf[off + 22..off + 24].copy_from_slice(&mt.to_le_bytes());
                buf[off + 24..off + 26].copy_from_slice(&md.to_le_bytes());
            }
            self.wr_sector(lba, &buf)?;
            Ok(())
        })
    }

    /// U10: WRITE with GROWTH — overwrite `data` at byte offset `start`, EXTENDING the file (allocating,
    /// zero-filling, and chaining new clusters, then bumping the directory `size`) when the write runs past the
    /// current EOF. The growth twin of `write_at`; the caller uses `write_at` for the pure in-place case (a
    /// write wholly within the current bytes) and this only when `start + data.len()` exceeds `size`. `start`
    /// must be `<= size` (the seek gate enforces it — there are no sparse holes). Returns
    /// `(bytes_written, new_size, new_first_cluster)`: the caller republishes size + chain-head into its
    /// descriptor, and this file's on-disk directory entry (`dir_lba`, `dir_off`) is already updated here.
    ///
    /// SAFE ORDER (crash-consistency + no information disclosure):
    ///   1. walk the existing chain (bounded) to find its tail;
    ///   2. for each new cluster needed: `alloc_cluster` (free-search + ZERO-FILL + EOC), then link the tail to
    ///      it — so a newly allocated cluster is always zero-filled BEFORE it joins the chain;
    ///   3. read-modify-write the `data` into the (now-existing) clusters;
    ///   4. LAST, publish the new `size` (+ `first_cluster` if the file had none) to the directory entry.
    /// A crash before step 4 leaves the OLD (smaller) size on disk — never a size that claims unwritten
    /// clusters. Every FAT mutation (`alloc_cluster`, the tail link) writes ALL FAT copies via `set_fat_entry`.
    pub fn write_grow(
        &self,
        first_cluster: u32,
        size: u32,
        dir_lba: u64,
        dir_off: usize,
        start: u32,
        data: &[u8],
    ) -> Result<(usize, u32, u32), FatError> {
        if data.is_empty() {
            return Ok((0, size, first_cluster));
        }
        // No sparse holes: the caller's seek keeps `start <= size`. Reject a hole defensively.
        if start > size {
            return Err(FatError::BadChain);
        }
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        let end = (start as usize).checked_add(data.len()).ok_or(FatError::BadChain)?;
        if end > u32::MAX as usize {
            return Err(FatError::NoSpace); // a FAT file size is a 32-bit field — cannot exceed it
        }
        let new_size = core::cmp::max(size, end as u32);

        // 1. The existing chain, in order. Empty for a 0-length / 0-cluster file.
        let mut chain = self.chain_clusters(first_cluster)?;

        // 2. Clusters the file must span to hold `end` bytes (`end >= 1`), then append as needed. Each append
        //    allocates+zeroes+terminates a cluster, then links the current tail onto it (all FAT copies).
        let needed = (end + clus_bytes - 1) / clus_bytes; // ceil
        let mut new_first = first_cluster;
        while chain.len() < needed {
            // SDHCMULTI2 M1: claim the WHOLE run of fully-covered clusters in one pass (one FAT multi-block
            // RMW per copy, the tail link folded into the same write); a partially covered cluster still
            // takes the zero-then-link order, one at a time.
            let cs0 = chain.len() * clus_bytes;
            let fc = if (start as usize) <= cs0 && end >= cs0 { (end - cs0) / clus_bytes } else { 0 };
            let link_now = fc > 0;
            let want = if link_now { core::cmp::min(core::cmp::min(fc, needed - chain.len()), 128) } else { 1 };
            let run = self.claim_run(want, chain.last().copied(), link_now)?;
            for (i, &n) in run.iter().enumerate() {
                let cs = (chain.len() + i) * clus_bytes;
                let covered = (start as usize) <= cs && end >= cs + clus_bytes;
                WRITE_RUN_CLUSTERS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                if covered { WRITE_RUN_ZERO_SKIPPED.fetch_add(1, core::sync::atomic::Ordering::Relaxed); }
                else if !link_now { if let Err(e) = self.zero_cluster(n) { self.give_back(&run); return Err(e); } } // zero BEFORE the link below (disclosure invariant)
            }
            if !link_now { if let Some(&tail) = chain.last() { if let Err(e) = self.set_fat_entry(tail, run[0]) { if e == FatError::Busy { self.give_back(&run); } return Err(e); } } }
            if chain.is_empty() { new_first = run[0]; }
            chain.extend_from_slice(&run);
        }

        // 3. RMW the data across the chain. `start <= size <= end`, and the chain now covers [0, needed*clus),
        //    so every byte in [start, end) maps to an existing cluster. A partial sector preserves its other
        //    bytes; a freshly allocated cluster's untouched bytes stay zero (from step 2's zero-fill).
        //    MULTIBLK: this was a per-sector read-modify-write loop, and §12.1 counted it as 129
        //    READ(10) + 129 WRITE(10) for a single 66048-byte flight-recorder reservation. `write_span`
        //    keeps the RMW for the head and tail partial sectors — those bytes outside the write MUST
        //    be preserved — and issues the whole-sector interior as counted, contiguous, READ-FREE
        //    writes. Step 2 has just guaranteed the chain covers `[0, needed * clus_bytes)`, so
        //    `write_span` can never run off its end here; it returns a short count only if handed a
        //    short chain, which is why the total is checked below rather than assumed.
        let written = self.write_span(&chain, start as usize, data)?;
        if written != data.len() {
            // The chain we just ensured covers the range did not, in fact, cover it. That is a
            // corrupt-volume / lost-race condition, not a legal short write for a GROWING write:
            // reporting fewer bytes while step 4 below publishes `new_size` would claim a size the
            // data does not back. Fail instead, leaving the OLD size on disk (the safe order).
            return Err(FatError::BadChain);
        }

        // 4. LAST: publish size (+ chain head if it changed) to the directory — data + FAT already
        //    durable. JD17: the _mtime sibling also refreshes the last-write stamp in this same RMW.
        replace::publish_dirent_if(self, first_cluster, dir_lba, dir_off, new_first, new_size)?; // SDHCMULTI2 M2. FATREPLACE (SR10253): the publish names the new size/chain ONLY if the slot still names `first_cluster` (the chain this writer started from), else `Stale` and nothing published
        write_run_note(data.len() / SECTOR_SIZE); // SDHCMULTI M3
        Ok((written, new_size, new_first))
    }

    /// U10: CREATE a new 8.3 entry in the ROOT directory — a 0-length file (`first_cluster = 0`, `size = 0`)
    /// with attribute `attr` (a plain file is `0x20`). Finds a free directory slot (a `0x00` end-of-directory or
    /// a `0xE5` deleted slot) and writes the 8.3 name + zeroed metadata there; the first `write_grow` of the
    /// 0-cluster file allocates its first cluster and sets `first_cluster`. Returns the parsed entry with its
    /// on-disk (LBA, slot-offset). `Unsupported` if the name is not a representable short name; `NoSpace` if no
    /// slot can be had — which since FATGROW means the VOLUME is full (or the spec entry cap is reached) on
    /// FAT32, whose root is a growable chain, and still means the ROOT is full on FAT16, whose fixed root
    /// cannot grow. The caller must have confirmed the name is absent (this does not de-duplicate); a 0-length
    /// entry never aliases another file's data (it owns no clusters).
    ///
    /// FATGROW amends one claim this doc used to make: "allocates NO clusters and touches NO FAT". In the
    /// common case that is still exactly true — one directory-sector RMW. But on the FAT32 root's LAST slot,
    /// `find_free_root_slot` now appends a cluster, so the call MAY allocate one cluster and write the FAT
    /// (all copies) before the slot write. Every such mutation rides the existing `FAT_MUTATION` primitives,
    /// and `grow_dir_chain` documents why each of its failure points is benign.
    pub fn create_in_root(&self, name: &str, attr: u8) -> Result<(DirEntry, u64, usize), FatError> {
        let Some(raw) = format_83(name) else { return self.create_lfn_in_dir(0, name, attr, None); }; // FATLFN: an 8.3-clean name takes the body below BYTE-FOR-BYTE; anything else is a VFAT long name and routes to the run writer at the file tail. This line is the only change to this fn.
        // FATREPLACE R14: the slot write is ONE helper for both creates (`create_slot_write`, file tail), which re-checks
        // under DIR that the scanned slot is still free; a slot taken between the scan and the write answers Stale, nothing
        // written, and the scan runs again (up to 4 times, then Busy). A rescan may grow the directory first (an empty
        // cluster claimed, zeroed and linked: harmless; no entry is written).
        let mut tries = 0;
        loop {
            let (lba, off) = self.find_free_root_slot()?;
            match self.create_slot_write(lba, off, &raw, attr, "create_in_root") {
                Err(FatError::Stale) if tries < 3 => tries += 1,
                Err(FatError::Stale) => return Err(FatError::Busy),
                other => return other,
            }
        }
        // WHY THE COMPARE (review of 9e7d5a87b, D1): the scan above runs outside the directory lock, so another writer
        // can take the scanned slot before the write. Before R14 the write landed over it blind: on x86, where DIR was a
        // passthrough, that erased a swap's or create's published entry (a Created name gone, its chain orphaned). A
        // real lock alone does not stop it: the scan's result is a located fact, and only a re-check under the lock
        // tells whether it still holds. The same rule now stands on every directory write in this file: it re-reads,
        // under DIR, the bytes it is about to overwrite and answers Stale when they moved (the table in the FATREPLACE
        // R14 design; LEDGER SR10253). Stale here is not an error to the caller: the loop rescans. A directory that is
        // filling as fast as this loop scans gets Busy after four rounds, with no entry written.
        // `create_in_dir` below is the same loop over its own scan; the JD6 'verbatim twin' blocks are now this one
        // helper, so a change to the slot write cannot reach one create and miss the other.
        // (S1, the go-red mutation for this rule, removes the check from the helper and turns `tests replace`'s
        // `stalewriters` case (a) red.)
        // The helper also carries the witness mark case (c) keys on.
    }

    // =============================================================================================
    // JD6 (seat-granted narrow additive exception, round 6 2026-07-11) — DIR-AWARE write entry points.
    //
    // Two ADDITIVE public wrappers that generalize the root-only `find_located` / `create_in_root`
    // twins to an arbitrary directory identified by its first data cluster (`first_cluster == 0` ⇒
    // the volume root, dispatching straight back to the root twin). They add NO new traversal or
    // mutation logic: they reuse the already-general PRIVATE chain-walkers the FAT32-root path
    // itself exercises (`locate_in_dir_chain`, `free_slot_in_dir_chain`). Every mutation rides
    // `DIR_MUTATION`/`FAT_MUTATION` exactly as the root twins do. Consumed by the aarch64 panel
    // shell's subdir write path (shell.rs); no x86 caller passes a non-zero cluster today.
    // (fat.rs mutation is the pi4-K1 lane — this block is a seat-approved exception, zero edits to
    //  existing fns, placed adjacent to its root twins for review.)
    // =============================================================================================

    /// JD6: locate `name` in the directory whose data begins at `first_cluster` (`0` ⇒ the volume
    /// root). The dir-aware twin of [`FatFs::find_located`]; for a subdirectory it is the existing
    /// private `locate_in_dir_chain` — a read-only bounded directory walk (no lock).
    pub fn locate_in_dir(
        &self,
        first_cluster: u32,
        name: &str,
    ) -> Result<(DirEntry, u64, usize), FatError> {
        if first_cluster == 0 {
            self.find_located(name)
        } else {
            self.locate_in_dir_chain(first_cluster, name)
        }
    }

    /// JD6: create a fresh 0-length entry `name` in the directory at `first_cluster` (`0` ⇒ the
    /// volume root ⇒ [`FatFs::create_in_root`]). The dir-aware twin of `create_in_root`: the free
    /// slot comes from the existing private `free_slot_in_dir_chain`, and the slot WRITE below is a
    /// VERBATIM copy of `create_in_root`'s `with_dir_lock` RMW.
    /// ⚠ TWIN — keep the `with_dir_lock` body in sync with `create_in_root` (the seat review diffs
    /// the two). The caller must have confirmed the name is absent (this does not de-duplicate).
    ///
    /// FATGROW: a FULL subdirectory is no longer an `NoSpace` dead end — `free_slot_in_dir_chain`
    /// appends a zeroed cluster and returns its first slot, so `NoSpace` from here now means the
    /// VOLUME is full (or the directory hit the FAT spec's 65 536-entry cap). This also amends the
    /// old "allocates NO clusters and touches NO FAT" claim: usually still one directory-sector RMW,
    /// but on the parent's LAST slot the call allocates one cluster and writes the FAT (all copies)
    /// first. See `grow_dir_chain` for the ordering and why each failure point is benign.
    pub fn create_in_dir(
        &self,
        first_cluster: u32,
        name: &str,
        attr: u8,
    ) -> Result<(DirEntry, u64, usize), FatError> {
        if first_cluster == 0 {
            return self.create_in_root(name, attr);
        }
        let Some(raw) = format_83(name) else { return self.create_lfn_in_dir(first_cluster, name, attr, None); }; // FATLFN: the 8.3 body below is unchanged; a long name routes to the run writer. ⚠ this line is the ONE place this twin differs from `create_in_root`'s, and it differs only in the directory it names.
        // FATREPLACE R14: the slot write is ONE helper for both creates (`create_slot_write`, file tail), which re-checks
        // under DIR that the scanned slot is still free; a slot taken between the scan and the write answers Stale, nothing
        // written, and the scan runs again (up to 4 times, then Busy). A rescan may grow the directory first (an empty
        // cluster claimed, zeroed and linked: harmless; no entry is written).
        let mut tries = 0;
        loop {
            let (lba, off) = self.free_slot_in_dir_chain(first_cluster)?;
            match self.create_slot_write(lba, off, &raw, attr, "create_in_dir") {
                Err(FatError::Stale) if tries < 3 => tries += 1,
                Err(FatError::Stale) => return Err(FatError::Busy),
                other => return other,
            }
        }
        // The same compare-and-rescan as `create_in_root` (see the paragraph there): one helper, one rule. The scan is
        // this directory's chain walk; a full chain answers NoSpace from the scan, a taken slot answers Stale from the
        // helper and the loop scans again.
        //
        //
        //
        //
        //
        //
        //
        //
        //
        //
    }

    // =============================================================================================
    // FATDIRS (pi4-lane, round 8 — seat-granted additive exception, sibling of JD6's block above):
    // directory CREATE / REMOVE. Two new public methods + one private helper, placed adjacent to the
    // JD6 dir-aware twins, with ZERO edits to any existing fn. They COMPOSE the reviewed primitives —
    // `alloc_cluster` (compare-and-claim under FAT_MUTATION), `create_in_dir`/`locate_in_dir` (the JD6
    // twins), `write_dir_entry_fields`/`read_dir`/`delete_located` — each of which already rides
    // `FAT_MUTATION`/`DIR_MUTATION`. Consumed by the aarch64 panel's `mkdir`/`rmdir` (JD7) AFTER this
    // arc merges: call, never edit.
    //
    // LOCKING (invariant 5 — SOUND WITHOUT the syscall-layer NAMESPACE lock, because kernel shell callers
    // reach fat.rs directly): every SECTOR mutation is SMP-atomic via the existing per-RMW locks, and
    // `DIR_MUTATION` is never widened past its documented single-sector-RMW span (holding it across a
    // directory SCAN or across `free_chain`'s block I/O would break the IRQ-masked-non-preemptible span
    // rule its doc-comment fixes). The COMPOSITE scan->mutate sequences are therefore NOT held under one
    // lock. That leaves exactly ONE honest-scope residual, ledgered in SECURITY.md like F3's
    // two-cores-mid-syscall interleave: `remove_dir`'s emptiness-scan -> `delete_located` is not atomic
    // against a concurrent `create_in_dir` INTO the same target directory (a file linked between the
    // scan and the free is orphaned in a freed chain). EXCLUDED_BY_SEQUENCING today — the only FS
    // mutators are the single-threaded kernel panel shell, user syscalls (serialized by the syscall
    // NAMESPACE lock), and the await-verdict-sequenced reaper; none races another FS mutator. The fix
    // when concurrent kernel mutators appear is a fat.rs namespace lock spanning both sequences — a future
    // seam change that would have to touch `create_in_dir`, so it is out of this additive grant.
    // =============================================================================================

    /// FATDIRS: write the two mandatory entries into a freshly allocated directory cluster — `.` (self,
    /// `first_cluster = self_cluster`) and `..` (parent, `first_cluster = parent_first_cluster`; `0` when
    /// the parent is the volume root, per the FAT convention the read walkers already honour). Both are
    /// DIR-attr (`0x10`), size 0. The cluster is a zero-filled UNLINKED orphan (`alloc_cluster` just
    /// claimed + zeroed it), so the bytes after `..` stay `0x00` — a correct end-of-directory terminator
    /// — and NO lock is needed: no other core can reach the cluster until `create_dir` publishes it into
    /// the parent (the same reason `alloc_cluster`'s zero-fill writes unlocked).
    fn init_subdir_cluster(&self, self_cluster: u32, parent_first_cluster: u32) -> Result<(), FatError> {
        let mut buf = [0u8; SECTOR_SIZE];
        // "." = 0x2E + ten spaces (name bytes 0..11); attr 0x10; first_cluster = self.
        buf[0] = b'.';
        for b in &mut buf[1..11] {
            *b = b' ';
        }
        buf[11] = 0x10; // ATTR_DIRECTORY
        buf[20..22].copy_from_slice(&((self_cluster >> 16) as u16).to_le_bytes());
        buf[26..28].copy_from_slice(&((self_cluster & 0xFFFF) as u16).to_le_bytes());
        // ".." = two 0x2E + nine spaces (name bytes 32..43); attr 0x10; first_cluster = parent (0 = root).
        buf[32] = b'.';
        buf[33] = b'.';
        for b in &mut buf[34..43] {
            *b = b' ';
        }
        buf[43] = 0x10;
        buf[52..54].copy_from_slice(&((parent_first_cluster >> 16) as u16).to_le_bytes());
        buf[58..60].copy_from_slice(&((parent_first_cluster & 0xFFFF) as u16).to_le_bytes());
        // CLOCK-3: stamp the last-write time/date words (@0x16/@0x18) of BOTH `.` and `..` from the
        // unified kernel clock, the same path every other fat.rs writer uses — a fresh subdir now carries
        // a real mtime instead of the all-zero (dashed) placeholder. `(0, 0)` while the clock is unset,
        // so the unset-boot on-disk bytes are byte-identical to the pre-CLOCK-3 zeroed field.
        let (mt, md) = crate::clock::fat_stamp();
        buf[22..24].copy_from_slice(&mt.to_le_bytes()); //  "."  time @0x16
        buf[24..26].copy_from_slice(&md.to_le_bytes()); //  "."  date @0x18
        buf[54..56].copy_from_slice(&mt.to_le_bytes()); //  ".." time @0x16 (entry base 32 + 22)
        buf[56..58].copy_from_slice(&md.to_le_bytes()); //  ".." date @0x18 (entry base 32 + 24)
        // size@28..32 and @60..64 stay 0 (directories report size 0); the rest of the cluster is already
        // zero (alloc_cluster), so this one sector fully initializes the directory.
        self.wr_sector(self.cluster_lba(self_cluster), &buf)
    }

    /// FATDIRS: create a subdirectory `name` in the directory at `parent_first_cluster` (`0` ⇒ the volume
    /// root). Allocates ONE cluster for the child, initializes it with the mandatory `.`/`..` entries,
    /// then links a fresh DIR-attr (`0x10`) entry in the parent and publishes the child cluster into it.
    /// Returns the PARENT's new directory entry with its on-disk (LBA, slot-offset) — the shape
    /// `create_in_dir` returns, so a caller (JD7) can hang a K-lineage ACL row on the entry.
    ///
    /// CRASH ORDERING (invariant 2 — init the child BEFORE linking the parent): the child cluster is
    /// fully allocated + `.`/`..`-initialized before the parent entry is written, and the parent link is
    /// itself two writes — `create_in_dir` writes a 0-cluster DIR entry, then `write_dir_entry_fields`
    /// publishes the child cluster (the last write). A crash/power-loss fails SAFE at every step:
    ///   * before/during the child init  -> an orphaned (leaked) cluster, chkdsk-reclaimable;
    ///   * after `create_in_dir`, before the publish -> a DIR entry with `first_cluster == 0` (the
    ///     JD6-ledgered FstClus==0 corner — a `cd` into it would list the root via `read_dir(0)`) plus
    ///     the child cluster leaked. Malformed but NEVER a live entry pointing at a cluster that later
    ///     gets freed/aliased — the safe-failure invariant holds.
    ///
    /// Mirrors `create_in_dir`'s de-dup contract: the CALLER confirms `name` is absent first (as
    /// shell.rs's `fs_touch` does for files) — this does not de-duplicate. Errors: `Unsupported` (name
    /// not a representable 8.3 short name), `NoSpace` (no free cluster on the VOLUME — FATGROW: a parent
    /// that is merely out of slots now grows instead of refusing, so this needs TWO free clusters where the
    /// parent is also full: one for the child, one for the parent's new directory cluster),
    /// `Io`/`BadChain`/`NoDisk` from the primitives.
    pub fn create_dir(
        &self,
        parent_first_cluster: u32,
        name: &str,
    ) -> Result<(DirEntry, u64, usize), FatError> {
        // Validate the name BEFORE any allocation, so a bad name leaks no cluster.
        if format_83(name).is_none() && lfn_units(name).is_none() { return Err(FatError::Unsupported); } // FATLFN: a name is now creatable if it is 8.3-clean OR a legal VFAT long name; step 3's `create_in_dir` picks the path. Still BEFORE `alloc_cluster`, so the leak argument is unchanged.
        // 1. Allocate + zero-fill the child cluster (compare-and-claim under FAT_MUTATION; EOC-terminated,
        //    UNLINKED — unreachable by any reader until step 3/4 publish it).
        let child = self.alloc_cluster()?;
        // 2. Initialize `.`/`..` in the child. MUST complete before the parent link (crash order). On
        //    failure, release the just-claimed cluster so nothing leaks.
        if let Err(e) = self.init_subdir_cluster(child, if parent_first_cluster == 0 { self.top } else { parent_first_cluster }) {
            let _ = self.set_fat_entry(child, 0);
            return Err(e);
        }
        // 3. Link the parent: a fresh 0-cluster DIR entry (create_in_dir's slot scan + DIR_MUTATION RMW).
        let (_, lba, off) = match self.create_in_dir(parent_first_cluster, name, 0x10) {
            Ok(t) => t,
            Err(e) => {
                let _ = self.set_fat_entry(child, 0); // release the child (nothing points at it yet)
                return Err(e);
            }
        };
        // 4. Publish the child cluster into the parent entry (DIR_MUTATION RMW); size stays 0. LAST write.
        //    A failure here leaves the fail-safe `first_cluster == 0` corner documented above.
        self.write_dir_entry_fields_if(lba, off, None, 0, child, 0)?; // R14: only if the slot is still the live, 0-cluster entry just created (else Stale)
        // Re-read the finished entry so the returned DirEntry is byte-for-byte what a reader sees.
        match self.locate_in_dir(parent_first_cluster, name) {
            Ok(t) => Ok(t),
            Err(_) => Err(FatError::Io), // unreachable: we just created + published it
        }
    }

    /// FATDIRS: remove the EMPTY subdirectory `name` from the directory at `parent_first_cluster` (`0` ⇒
    /// the volume root). Locates the entry, refuses a non-directory target and a `first_cluster == 0`
    /// target (a root-like / malformed 0-cluster dir — the volume root is never nameable and must never
    /// be freed), verifies the directory holds ONLY `.` and `..` (the `read_dir` walk), then deletes it
    /// exactly as a file (`delete_located` = mark the parent entry `0xE5`, THEN free the chain). Returns
    /// the freed clusters (the `delete_located` shape).
    ///
    /// Errors (existing `FatError` variants — the ENOTDIR/ENOTEMPTY fidelity gap is ledgered for JD7):
    ///   * `NotFound`    -> `name` is absent in the parent (caller: -ENOENT);
    ///   * `Unsupported` -> the target is NOT a directory, or is a `first_cluster == 0` root-like entry
    ///                      (caller: -ENOTDIR / -EBUSY-or-EINVAL for root-refusal);
    ///   * `IsDirectory` -> the directory is NOT empty (holds an entry beyond `.`/`..`) (caller: today
    ///                      -EISDIR; -ENOTEMPTY once `FatError` grows a variant, which touches the
    ///                      jetson-lane shell.rs errno map — a future seam change, not this arc);
    ///   * `Io`/`BadChain`/`NoDisk` propagate from the primitives.
    ///
    /// CRASH ORDERING: `delete_located` marks the parent entry `0xE5` FIRST, then frees the chain — a
    /// crash leaves the directory GONE with its cluster still marked used (a benign leaked cluster),
    /// never a live entry pointing at a freed/aliased cluster.
    ///
    /// CONCURRENCY (invariant 3): the emptiness-scan -> `delete_located` is NOT atomic against a
    /// concurrent `create_in_dir` into THIS target (check-then-delete TOCTOU). Honest-scope,
    /// EXCLUDED_BY_SEQUENCING today (no concurrent kernel FS mutators; user sequences ride the syscall
    /// NAMESPACE lock) — ledgered in SECURITY.md alongside F3's residual; see the FATDIRS block comment.
    pub fn remove_dir(
        &self,
        parent_first_cluster: u32,
        name: &str,
    ) -> Result<alloc::vec::Vec<u32>, FatError> {
        let (de, lba, off) = self.locate_in_dir(parent_first_cluster, name)?;
        if !de.is_dir {
            return Err(FatError::Unsupported); // not a directory (caller: -ENOTDIR)
        }
        let child = de.first_cluster();
        if child == 0 {
            // A 0-cluster dir entry (the JD6 FstClus==0 corner) or a root-like target: refuse. read_dir(0)
            // lists the ROOT and "cluster 0" is not freeable — the root is never removed.
            return Err(FatError::Unsupported); // (caller: -EBUSY/-EINVAL for root-refusal)
        }
        // Emptiness: the child must hold ONLY `.` and `..`. Any third real entry -> refuse.
        for e in self.read_dir(child)? {
            let n = e.name();
            if n != "." && n != ".." {
                return Err(FatError::IsDirectory); // not empty (caller: -ENOTEMPTY)
            }
        }
        // Delete exactly as a file: 0xE5 the parent entry FIRST, then free the child's chain.
        self.delete_located(lba, off, child)
    }

    // =============================================================================================
    // FATMOVE (pi4-lane, round 9 — seat-granted additive exception, sibling of the FATDIRS block
    // above): directory-entry RENAME + cross-directory MOVE. Two new public methods + one private
    // single-sector helper, placed adjacent to FATDIRS, with ZERO edits to any existing fn. They
    // COMPOSE the reviewed primitives — `locate_in_dir`/`create_in_dir` (JD6 twins),
    // `write_dir_entry_fields`/`mark_dir_deleted` (each already riding `DIR_MUTATION`) — plus one new
    // single-sector helper (`write_dir_entry_name`, which rewrites JUST the 11-byte 8.3 name field in
    // place). Consumed by a future jetson `mv` arc (JD10) AFTER this arc merges: call, never edit.
    //
    // THE GENUINELY-NEW PRIMITIVE is MOVE's "unlink the source entry WITHOUT freeing the chain": a
    // move relinks a file's directory entry into a new parent over the SAME `first_cluster`/`size`,
    // so the data clusters move BY REFERENCE (no alloc, no copy, no free). It is `mark_dir_deleted`
    // (0xE5 the source name) but NOT `free_chain` — the chain stays live under the destination name.
    //
    // CRASH ORDERING (invariant 2 — NEVER lose the chain): MOVE publishes the DESTINATION entry FIRST
    // (`create_in_dir` writes a 0-cluster entry, then `write_dir_entry_fields` publishes the shared
    // chain head + size), and only THEN marks the source entry `0xE5`. A crash/power-loss between the
    // two leaves two directory entries on the SAME chain. That is NOT benign: a delete, truncate or
    // overwrite through EITHER name frees or changes the chain the other still names (a plain `rm` of
    // one loses the other's data). R15 (MOVEWIN): when both entries share one sector the two are ONE
    // write, so no cut lands between them; across sectors the window stays open (QUEUE MOVEWIN, design
    // docs/dev/evidence/wave36-local/fatreplace/move-window.md). The reverse order (`0xE5` the source
    // first) could ORPHAN the chain — forbidden.
    //
    // DIRECTORIES (invariant 3): `rename_entry` renames a directory IN PLACE — only the parent's entry
    // name field changes; the directory's own `.` (self) and its children's `..` (parent) links point
    // at `first_cluster` values a rename does NOT touch, so they stay correct. MOVE of a directory
    // ACROSS parents is REFUSED (`IsDirectory`): it would require rewriting the moved directory's `..`
    // entry to the new parent, which is out of this additive arc's scope.
    //
    // LOCKING (invariants 4/5 — SOUND WITHOUT the syscall-layer NAMESPACE lock, the FATDIRS bar):
    // every SECTOR mutation rides the existing per-RMW `DIR_MUTATION` span, and `DIR_MUTATION` is
    // NEVER widened to span both of MOVE's two dir-sector RMWs at once (its documented contract is
    // single-sector; cross-sector atomicity of the two writes is EXCLUDED_BY_SEQUENCING for kernel
    // callers). The composite locate->mutate sequences are therefore NOT held under one lock; the
    // residual is the SAME class FATDIRS ledgered (no concurrent kernel FS mutators today; user rides the
    // syscall NAMESPACE lock) — see SECURITY.md's FATMOVE entry.
    //
    // U6/ACL (invariant 5): `fat.rs` is ACL-blind by layering — the `OWNED_FILES` ACL keys by
    // `(dir_lba, dir_off)` up in aarch64 `syscall.rs`. A rename/move CHANGES that key, so a future
    // user rename/move path MUST re-key or refuse an OWNED file (ledgered in SECURITY.md + the JD10
    // brief). This arc builds NO user-mode plumbing; the kernel panel runs as ASID 0 (the PUBLIC principal),
    // so a panel-driven rename/move touches no ACL row.
    //
    // ERRNO FIDELITY: the seam reuses existing `FatError` variants (adding one would break the
    // exhaustive `fat_errno` match in the jetson-lane `shell.rs` — the FATDIRS precedent). The
    // dest-EXISTS refusal reuses `Unsupported` (shared with a bad 8.3 name); the CALLER confirms the
    // destination is absent first (as `fs_touch` does for create) and surfaces `-EEXIST` locally, so
    // the seam's `Unsupported`-on-exists is a defensive backstop that never writes a duplicate. The
    // dir-target refusal uses `IsDirectory` (the `-EISDIR`-equivalent the JD10 baton names). This
    // mirrors how JD7's `rmdir` maps `IsDirectory`->`-ENOTEMPTY` locally per call site.
    // =============================================================================================

    /// FATMOVE: rewrite JUST the 11-byte 8.3 name field (bytes 0..11 of the 32-byte slot) of the
    /// directory entry at (`lba`, `off`), preserving attr/cluster/size/timestamps. A SINGLE
    /// directory-sector read-modify-write under `DIR_MUTATION` — exactly the documented single-sector
    /// span (the twin of `mark_dir_deleted`, which RMWs byte 0 of a slot). The caller supplies the
    /// already-validated `format_83` raw name, so the rewritten slot re-parses to the same textual
    /// name a reader's `classify_dir_slot` produces.
    fn write_dir_entry_name(&self, lba: u64, off: usize, raw: &[u8; 11], expect: &[u8; 11]) -> Result<(), FatError> { // R14: `expect` = the 11 bytes the caller located
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io); // a slot never straddles a sector; a bad offset is a caller bug
        }
        with_dir_lock_src(self.source, "write_dir_entry_name", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?; if !replace::slot_entry_is(&buf, off, Some(expect), None) { return Err(FatError::Stale); } // R14: the slot moved since the locate: nothing written
            let trail = lfn_retire_in_sector(&mut buf, off, Some(raw)); // LFN2 (B182): the new 11-byte field AND a tombstone on every slot of the OLD VFAT run in this sector, one write — the checksum those slots carry is taken from the field BEFORE it changes. An entry with no run: exactly the old field write.
            self.wr_sector(lba, &buf)?;
            Ok(trail)
        }).map(|trail| self.lfn_retire_prior(lba, trail)) // LFN2: then the old run's slots in earlier sectors — AFTER the entry answers to its new name, so a cut leaves an orphan run, never the entry under its alias. Best effort; `rename_entry` re-reads the result.
    }

    /// FATMOVE: rename the entry `old_leaf` to `new_leaf` IN PLACE within the directory at
    /// `parent_first_cluster` (`0` ⇒ the volume root) — rewrite the 8.3 name in the existing directory
    /// entry; `first_cluster`, `size`, and `attr` are unchanged (a SINGLE dir-sector RMW). Works on
    /// BOTH files and directories: an in-place rename leaves `first_cluster` untouched, so a renamed
    /// directory's own `.` and its children's `..` links stay correct (only a MOVE across parents
    /// would disturb `..` — see `move_entry`). Returns the entry at its (unchanged) location, now
    /// bearing `new_leaf` — the `create_in_dir` shape (so a JD10 caller can re-key an ACL row).
    ///
    /// Errors (existing `FatError` variants — see the FATMOVE block's errno-fidelity note):
    ///   * `Unsupported` -> `new_leaf` is neither an 8.3 name nor a legal VFAT long name (LFN2, B182);
    ///   * `NotFound`    -> `old_leaf` is absent in the parent (caller: -ENOENT);
    ///   * `Unsupported` -> `new_leaf` ALREADY EXISTS at a DIFFERENT slot (the dest-exists backstop —
    ///                      the caller confirms absence first and surfaces -EEXIST locally; this seam
    ///                      also refuses defensively so it NEVER writes a duplicate name);
    ///   * `Io`/`BadChain`/`NoDisk` propagate from the primitives.
    /// A rename to the SAME canonical 8.3 name (e.g. `foo.txt` -> `FOO.TXT`, which resolve to the same
    /// on-disk slot) is a no-op success. LFN2: the old entry's VFAT run goes with its old name, see §LFN2.
    pub fn rename_entry_at(
        &self,
        parent_first_cluster: u32,
        old_leaf: &str,
        new_leaf: &str, at: &mut dyn FnMut(u64, usize, u64, usize) -> bool, // MOVEWIN R2 (M10): passed to a RELOCATING long-name rename only (`rename_lfn_in_dir`); an in-place rename keeps its slot and never calls it
    ) -> Result<(DirEntry, u64, usize), FatError> {
        // Validate the new name up front so a bad name mutates nothing.
        let Some(raw) = format_83(new_leaf) else { return self.rename_lfn_in_dir(parent_first_cluster, old_leaf, new_leaf, at); }; // LFN2 (B182): an 8.3 NEW name takes the body below (whose field write now also retires the old VFAT run); anything else is a long name and routes to §LFN2 at the file tail, which refuses what `lfn_units` refuses — exactly FATLFN's create dispatch.
        // Locate the source (NotFound if absent).
        let (_de, lba, off) = self.locate_in_dir(parent_first_cluster, old_leaf)?; let expect = { let mut sb = [0u8; SECTOR_SIZE]; self.rd_sector(lba, &mut sb)?; let mut e = [0u8; 11]; e.copy_from_slice(&sb[off..off + 11]); e }; // R14: the located 11 bytes, re-checked under DIR by the write
        // Dest-exists check (locate-first, the create discipline). A hit at the SAME slot means the
        // new canonical name == the old one -> a no-op rename (return the entry as-is); a hit at a
        // DIFFERENT slot -> refuse (would duplicate the name).
        match self.locate_in_dir(parent_first_cluster, new_leaf) {
            Ok((_, nlba, noff)) => {
                if nlba == lba && noff == off && _de.lname_len == 0 {
                    return self.locate_in_dir(parent_first_cluster, new_leaf); // already this name
                }
                if nlba != lba || noff != off { return Err(FatError::Unsupported); } // dest exists (caller: -EEXIST via its pre-check). LFN2: the SAME slot with a long name is a rename to its own 8.3 alias — fall through, and the field write retires the run.
            }
            Err(FatError::NotFound) => {}
            Err(e) => return Err(e),
        }
        // Single dir-sector RMW: rewrite the name field in place.
        self.write_dir_entry_name(lba, off, &raw, &expect)?;
        // Re-read the finished entry so the returned DirEntry is byte-for-byte what a reader sees.
        match self.locate_in_dir(parent_first_cluster, new_leaf) {
            Ok(t) => if t.0.name().eq_ignore_ascii_case(new_leaf) { Ok(t) } else { Err(FatError::Io) }, // LFN2: read back under the NEW name — a leftover of the old run whose checksum happened to match the new field would re-attach the OLD long name, and that is reported, never returned as success.
            Err(_) => Err(FatError::Io), // unreachable: we just wrote it
        }
    }

    /// FATMOVE: move the FILE entry `leaf` from the directory at `src_parent` to the directory at
    /// `dst_parent` (each `0` ⇒ the volume root), naming it `new_leaf` there. The file's data moves
    /// BY REFERENCE: the destination entry is written over the SAME `first_cluster`/`size`, then the
    /// source entry is marked deleted WITHOUT freeing the chain — no cluster is allocated, copied, or
    /// freed. Returns the NEW entry with its (LBA, slot-offset) — the `create_in_dir` shape.
    ///
    /// CRASH ORDERING (invariant 2 — NEVER lose the chain): the destination entry is fully published
    /// (`create_in_dir` -> `write_dir_entry_fields`, the shared chain head + size) BEFORE the source
    /// entry is `0xE5`'d. A crash between the two leaves a benign DUPLICATE (two names, one chain); the
    /// reverse order could orphan the chain. See the FATMOVE block comment for the full analysis.
    ///
    /// DIRECTORIES: refused (`IsDirectory`) — moving a directory across parents needs its `..` entry
    /// rewritten to the new parent, out of this additive arc's scope. (Rename a directory IN PLACE
    /// with `rename_entry`, which does not disturb `..`.)
    ///
    /// Errors (existing `FatError` variants — see the FATMOVE block's errno-fidelity note):
    ///   * `Unsupported` -> `new_leaf` is not a representable 8.3 name;
    ///   * `NotFound`    -> `leaf` absent in `src_parent` (caller: -ENOENT);
    ///   * `IsDirectory` -> `leaf` is a directory (caller: -EISDIR — cross-parent dir move unsupported);
    ///   * `Unsupported` -> `new_leaf` already exists in `dst_parent` (the dest-exists backstop — the
    ///                      caller confirms absence first and surfaces -EEXIST locally);
    ///   * `NoSpace`     -> `dst_parent` has no free slot; `Io`/`BadChain`/`NoDisk` from the primitives.
    pub fn move_entry_at(
        &self,
        src_parent: u32,
        leaf: &str,
        dst_parent: u32,
        new_leaf: &str, at: &mut dyn FnMut(u64, usize, u64, usize) -> bool, // MOVEWIN R2 (M10): called once after W1 with (src_lba, src_off, dst_lba, dst_off), before W2; `false` withdraws the stub and answers Io (see `move_entry` at the file tail)
    ) -> Result<(DirEntry, u64, usize), FatError> {
        // Validate the new name up front so a bad name mutates nothing (create_in_dir re-validates).
        if format_83(new_leaf).is_none() {
            return Err(FatError::Unsupported);
        }
        // Locate the source (NotFound if absent).
        let (src_de, src_lba, src_off) = self.locate_in_dir(src_parent, leaf)?;
        if src_de.is_dir {
            return Err(FatError::IsDirectory); // cross-parent directory move is out of scope (`..` rewrite)
        }
        // The chain head (`0` for a legitimately EMPTY 0-length file — a valid, movable case: an empty
        // file simply carries no clusters, so the "move the chain by reference" is a no-op relink and
        // there is no chain to lose).
        let head = src_de.first_cluster();
        // Dest-exists check (locate-first). Across different parents no self-collision is possible;
        // within the SAME parent a hit means `new_leaf` canon == `leaf` canon (a same-name move —
        // the caller routes those to `rename_entry`). Any hit -> refuse; NotFound -> proceed.
        match self.locate_in_dir(dst_parent, new_leaf) {
            Ok(_) => return Err(FatError::Unsupported), // dest exists (caller: -EEXIST via its pre-check)
            Err(FatError::NotFound) => {}
            Err(e) => return Err(e),
        }
        // Preserve the source's exact attribute byte (read-only/hidden/system/archive) — a faithful
        // move. A plain read of the source slot; the mutations below take their own DIR_MUTATION locks.
        let (attr, src_name) = {
            let mut sbuf = [0u8; SECTOR_SIZE];
            self.rd_sector(src_lba, &mut sbuf)?; let mut n = [0u8; 11]; n.copy_from_slice(&sbuf[src_off..src_off + 11]); // R14: the located 11 bytes too
            (sbuf[src_off + 11], n)
        };
        // 1. Publish the DESTINATION entry FIRST (crash order). `create_in_dir` writes a fresh
        //    0-cluster entry (its own DIR_MUTATION slot RMW); a full `dst_parent` is an honest NoSpace.
        #[cfg(target_arch = "aarch64")]
        let owned = self.owned_mark(src_lba, src_off)?;
        let (_, dlba, doff) = self.create_in_dir(dst_parent, new_leaf, attr)?;
        // SR10299: the owned mark goes on the still EMPTY entry, so no cut leaves an owned file's contents under an unmarked name
        // (the publish below copies the byte with the rest). Refused: the new entry goes again and nothing has moved.
        #[cfg(target_arch = "aarch64")]
        if owned {
            if let Err(e) = self.mark_owned(dlba, doff, true) {
                let _ = self.mark_dir_deleted_if(dlba, doff, format_83(new_leaf).as_ref(), 0);
                return Err(e);
            }
        }
        if !at(src_lba, src_off, dlba, doff) { let _ = self.mark_dir_deleted_if(dlba, doff, format_83(new_leaf).as_ref(), 0); return Err(FatError::Io); } // MOVEWIN R2 (M10): the caller's step between W1 and W2 (the aarch64 owner row's move); refused = the stub withdrawn, nothing named
        // 2+3 (R14) in ONE re-entrant DIR hold: re-read the SOURCE (live, its located name, `head`, its size — a swap that
        //    published in between is never copied into a second name), publish head+size into the destination (a transient
        //    duplicate), then mark the source `0xE5` WITHOUT freeing the chain. On a mismatch the fresh destination is marked
        //    `0xE5` (R15 MOVEWIN: when both entries are in one sector, the publish and the retire are ONE write).
        //    R16: a changed source answers Stale (only when the stub's withdraw lands: nothing of the move is left); every other error after step 1 answers Io and leaves ONE live name, or HalfMoved (SR10299) (R16 review item 2): a hold that never wrote, or a failed same-sector write, withdraws the stub; a failed source retire re-reads the source (still live on `head`: withdraw the destination; gone: the file has moved). No FAT write and no slot scan in the hold. A Busy re-runs the hold only before its first write.
        let dname = format_83(new_leaf).unwrap_or([0u8; 11]); let sz = src_de.size; let r = with_dir_lock_src(self.source, "move_entry", || -> Result<u8, FatError> { let mut b = [0u8; SECTOR_SIZE]; self.rd_sector(src_lba, &mut b)?; if !replace::slot_entry_is(&b, src_off, Some(&src_name), Some(head)) || u32le(&b, src_off + 28) != sz { return Ok(1); } if dlba == src_lba { if !replace::slot_entry_is(&b, doff, Some(&dname), Some(0)) { return Ok(2); } let mut f = [0u8; 21]; f.copy_from_slice(&b[src_off + 11..src_off + 32]); b[doff + 11..doff + 32].copy_from_slice(&f); let t = lfn_retire_in_sector(&mut b, src_off, None); if self.wr_sector(src_lba, &b).is_err() { return Ok(3); } self.lfn_retire_prior(src_lba, t); return Ok(0); } if self.write_dir_entry_copy_if(dlba, doff, Some(&dname), 0, &b[src_off + 11..src_off + 32]).is_err() { return Ok(4); } if self.mark_dir_deleted_if(src_lba, src_off, Some(&src_name), head).is_err() { return Ok(5); } Ok(0) }); // R15 (MOVEWIN): both entries in ONE sector -> ONE write (the replace rule's one-sector commit). R16: the hold reports WHAT it reached; the unwinding runs after it, below
        let src_live = || { let mut b = [0u8; SECTOR_SIZE]; self.rd_sector(src_lba, &mut b).ok().map(|_| replace::slot_entry_is(&b, src_off, Some(&src_name), Some(head))) }; let stub_out = || self.mark_dir_deleted_if(dlba, doff, Some(&dname), 0); match r { Ok(0) => {} Ok(1) => return match stub_out() { Ok(()) => Err(FatError::Stale), Err(_) => Err(FatError::Io) }, Ok(2) => return Err(FatError::Io), Ok(4) => { return Err(if stub_out().or_else(|_| self.mark_dir_deleted_if(dlba, doff, Some(&dname), head)).is_ok() { FatError::Io } else { FatError::HalfMoved }); } Ok(5) => { let left = match src_live() { Some(true) if self.mark_dir_deleted_if(dlba, doff, Some(&dname), head).is_ok() => return Err(FatError::Io), Some(true) => "both", Some(false) => "new", None => "unknown" }; serial_println!("[fat] move: removing the old entry of {} failed, left={}", new_leaf, left); if left != "new" { return Err(FatError::HalfMoved); } } _ => { let _ = stub_out(); return Err(FatError::Io); } } // R16: 1 source changed (Stale once the stub is withdrawn); 2 the stub slot is no longer ours; 3 / Err the hold's write failed or it never wrote: withdraw the stub (a landed same-sector write left the source retired and the stub naming `head`, which the 0-compare leaves alone); 4 the destination fields write failed; 5 the source retire failed. SR10299: a 4 or 5 that cannot be taken back, or a source that cannot be read again, answers HalfMoved (both names may hold the chain); a 5 whose source is gone has moved
        // Re-read the finished destination entry so the returned DirEntry is what a reader sees.
        match self.locate_in_dir(dst_parent, new_leaf) {
            Ok(t) => Ok(t),
            Err(_) => Err(FatError::Io), // unreachable: we just published it
        }
    }

    /// U10: the on-disk location of the first FREE root-directory slot (a `0x00` end marker or a `0xE5` deleted
    /// slot). Writing into the first `0x00` slot preserves the terminator (the slots after it stay `0x00`), and a
    /// `0xE5` slot is mid-directory, so either choice keeps the directory correctly terminated.
    ///
    /// FATGROW: the two variants answer a FULL root DIFFERENTLY, and that asymmetry is the on-disk format's,
    /// not this driver's. A **FAT32** root is an ordinary cluster chain rooted at `BPB_RootClus`, so it grows
    /// like any other directory (`free_slot_in_dir_chain`). A **FAT16** root is a fixed-size region sized at
    /// FORMAT time by `BPB_RootEntCnt` and living BEFORE the data region, with no FAT entry of its own and
    /// nowhere to grow into — it answers `NoSpace` forever, and no driver can do otherwise.
    fn find_free_root_slot(&self) -> Result<(u64, usize), FatError> {
        if self.top != 0 {
            return self.free_slot_in_dir_chain(self.top);
        }
        match self.kind {
            FatKind::Fat32 => self.free_slot_in_dir_chain(self.root_cluster),
            FatKind::Fat16 => self.free_slot_in_fixed_root16(),
        }
    }

    /// The FAT16 fixed root. `NoSpace` on exhaustion — permanently, by the format's construction (see
    /// `find_free_root_slot`). FAT16 SUBdirectories are ordinary cluster chains and DO grow; only the root
    /// is capped, at the `BPB_RootEntCnt` the formatter chose.
    fn free_slot_in_fixed_root16(&self) -> Result<(u64, usize), FatError> {
        self.free_slot_in_dir_sectors(None)
    }

    /// MULTIBLK: the one implementation behind [`FatFs::free_slot_in_fixed_root16`] and
    /// [`FatFs::free_slot_in_dir_chain`]. Unchanged rule: the first slot whose first byte is 0x00
    /// (end marker) or 0xE5 (deleted) wins. Writing into the first 0x00 slot still preserves the
    /// terminator, because every slot after it is also 0x00.
    fn free_slot_in_dir_sectors(&self, start_cluster: Option<u32>) -> Result<(u64, usize), FatError> {
        let mut found: Option<(u64, usize)> = None;
        self.walk_dir_sectors(start_cluster, |lba, sec| {
            for i in 0..(SECTOR_SIZE / 32) {
                let b0 = sec[i * 32];
                if b0 == 0x00 || b0 == 0xE5 {
                    found = Some((lba, i * 32));
                    return true;
                }
            }
            false
        })?;
        found.ok_or(FatError::NoSpace)
    }

    /// FATGROW: the FAT specification's hard cap on a directory — no directory may hold more than 65 536
    /// 32-byte entries (2 MiB of slots). Growth stops HERE rather than at "the volume is full", so a
    /// runaway create loop cannot inflate one directory past what other FAT implementations will read back.
    const MAX_DIR_SLOTS: u64 = 65_536;

    /// A directory stored as a cluster chain — the FAT32 root, or ANY subdirectory on either variant.
    ///
    /// FATGROW: the chain's own slots first; when every one of them is taken, append a cluster
    /// (`grow_dir_chain`) and hand back its first — zeroed, therefore free — slot. `NoSpace` out of here now
    /// means what it should always have meant: the VOLUME has no free cluster, or the directory has reached
    /// the FAT spec's entry cap. It no longer means merely "this directory's current clusters are full",
    /// which is a condition an ordinary card reaches after a few dozen creates.
    ///
    /// Only `NoSpace` triggers growth. An `Io`/`BadChain`/`NoDisk` from the scan is a real fault and
    /// propagates untouched — a failed READ of a directory must never be answered by WRITING to it.
    fn free_slot_in_dir_chain(&self, start: u32) -> Result<(u64, usize), FatError> {
        match self.free_slot_in_dir_sectors(Some(start)) {
            Err(FatError::NoSpace) => self.grow_dir_chain(start),
            other => other,
        }
    }

    /// FATGROW: append one freshly zeroed cluster to the directory chain starting at `start`, and return the
    /// (LBA, offset) of its FIRST 32-byte slot — free BY CONSTRUCTION, because the whole cluster is `0x00`.
    ///
    /// This is the missing half of directory allocation. Before it, a directory whose every slot held a live
    /// entry answered `NoSpace` forever, and on a real card that is reachable rather than theoretical: a
    /// 4096-byte cluster is 128 slots, and a VFAT long name spends `1 + ceil(chars / 13)` of them, so a
    /// directory of ordinarily-named files exhausts its first cluster after ~40 creates, not ~128.
    ///
    /// It does NOT introduce a second allocator. It is exactly `write_grow`'s step 2 for a chain one cluster
    /// longer: `alloc_cluster` (bounded first-fit free search, F3-M1 compare-and-claim of EOC in ALL
    /// `num_fats` copies, then ZERO-FILL) followed by one `set_fat_entry` linking the old tail onto it
    /// (again ALL copies). No new FAT-mutation primitive, no new lock, no new on-disk field.
    ///
    /// **Why every failure here is benign, and why that is easier than it is for a file.** A directory has no
    /// size field — the chain is the truth and a `0x00` slot is the terminator — so there is nothing to
    /// publish afterwards and nothing that can claim bytes it does not have:
    ///   * `alloc_cluster` fails (volume FULL) -> `NoSpace` with NOTHING mutated. The chain is byte-for-byte
    ///     what it was; the caller's create fails exactly as it did before this arc. There is no window in
    ///     which the chain is half-linked, because the link is a single FAT entry written after the claim.
    ///   * the tail link fails -> the new cluster stays an EOC-terminated UNLINKED orphan: one leaked
    ///     cluster (chkdsk-reclaimable, the same benign class `alloc_cluster` and `delete_located` already
    ///     ledger), never a truncated chain and never a directory that reads differently than before.
    ///   * the CALLER's subsequent slot write fails -> the directory simply owns one more all-zero cluster,
    ///     which is a legal, correctly terminated, entirely ordinary FAT directory with free slots in it.
    ///
    /// **Zeroing, and the classic corruption it avoids.** The zero-fill happens INSIDE `alloc_cluster`,
    /// i.e. strictly BEFORE the link exists, so no reader can ever walk from the old tail into stale bytes.
    /// An unzeroed directory cluster is read back as garbage entries — a freed file's data interpreted as
    /// names, attributes and cluster numbers — which is the textbook way to corrupt a FAT volume. The
    /// ordering that prevents it is `alloc_cluster`'s existing claim -> zero -> return, not a new rule here.
    ///
    /// **The `0x00` terminator vs the `0xE5` tombstone.** `free_slot_in_dir_sectors` reports exhaustion only
    /// when NO slot in the entire chain is `0x00` or `0xE5` — which means the old tail cluster is packed with
    /// live entries and carries no end marker at all. That is a legal FAT directory: a reader ends it by
    /// running out of chain, not by finding a terminator. Appending an all-`0x00` cluster puts the terminator
    /// back at the new cluster's slot 0, and writing one entry into that slot leaves slots 1.. still `0x00`.
    /// So the directory is correctly terminated before the growth, after the growth, and after the create —
    /// and the previous cluster's tail needs no fixup, because a full cluster never held a terminator to
    /// damage. (A `0xE5` slot would have been claimed by the scan and no growth would have happened at all.)
    ///
    /// **Tail validation.** The link overwrites only an entry that reads EOC. If the walked chain's last
    /// cluster does not — a walk truncated at `collect_chain`'s bound, or a chain mutated under us — we
    /// refuse with `BadChain` rather than splice the new cluster over a live link, which would orphan every
    /// cluster beyond it and, worse, hand those clusters back to `alloc_cluster` while a directory still
    /// referenced them.
    ///
    /// **FSInfo** is deliberately untouched, exactly as `alloc_cluster` leaves it: this driver does not
    /// maintain FAT32's `FSI_Free_Count`/`FSI_Nxt_Free` at all (`ALLOC_HINT` is the in-memory stand-in, and
    /// its doc-comment records why the sector is not written). Growth therefore adds no on-disk field that
    /// could drift stale — it inherits an existing, ledgered position rather than opening a new gap.
    ///
    /// **Concurrency** is the FATDIRS residual class, unchanged: each FAT mutation is individually atomic
    /// under `FAT_MUTATION`, but scan -> grow is not one hold. Two racing growers can each append a cluster,
    /// which leaks one (benign) and never aliases, since `alloc_cluster`'s compare-and-claim cannot hand the
    /// same cluster to both. EXCLUDED_BY_SEQUENCING today for the same reason FATDIRS ledgers.
    fn grow_dir_chain(&self, start: u32) -> Result<(u64, usize), FatError> {
        // The chain as it stands, bounded exactly as the read walkers bound it.
        let chain = self.collect_chain(start, self.count_of_clusters as usize + 1)?;
        let tail = *chain.last().ok_or(FatError::BadChain)?;
        // The spec cap, checked BEFORE anything is claimed so a capped directory leaks no cluster.
        let slots_per_clus = self.sec_per_clus as u64 * SECTOR_SIZE as u64 / 32;
        if (chain.len() as u64 + 1).saturating_mul(slots_per_clus) > Self::MAX_DIR_SLOTS {
            return Err(FatError::NoSpace);
        }
        // Never link onto anything that is not the real end of the chain (see TAIL VALIDATION above).
        if !self.is_eoc(self.fat_entry_copy(tail, 0)?) { // FOLD-REPAIR (pi 6, trunk f49ea1e7): trunk removed the private `fat_entry(c)` helper; its own note at :2376 records the equivalent as `fat_entry_copy(c, 0)`. Same LBA, same semantics — a dangling reference the conflict markers never showed, and the FOURTH instance of this fold trap on this board (CB_ROWS/CB_WASTE, dw_full, pidesk).
        // (line-neutral fold onto the existing `if`)
            return Err(FatError::BadChain);
        }
        // Claim + zero-fill, all FAT copies. A failure here leaves the volume exactly as it was.
        let fresh = self.alloc_cluster()?;
        // Publish: the old tail now points at `fresh`, in all FAT copies. `fresh` is already zeroed.
        self.set_fat_entry(tail, fresh)?;
        Ok((self.cluster_lba(fresh), 0))
    }

    /// U11-M2: mark a directory entry deleted (first byte -> `0xE5`) via RMW, preserving the rest of the sector.
    /// Factored out of `delete_located` so the cross-process unlink-defers-free path can make the NAME disappear
    /// immediately (a subsequent re-open is `-ENOENT`) while the cluster chain stays allocated until the last
    /// open handle closes. `dir_off` must address a whole 32-byte slot within the sector. This is the crash-
    /// safety-critical FIRST step of any delete: after it the file is gone from the directory, but its clusters
    /// are still marked used — a crash here loses clusters (benign, chkdsk-reclaimable), never aliases live data.
    pub fn mark_dir_deleted(&self, dir_lba: u64, dir_off: usize) -> Result<(), FatError> {
        crate::fs::openobj::fat_slot_gone(self.source, dir_lba, dir_off); if dir_off + 32 > SECTOR_SIZE { // PATHAUTH3 R2.5 (SR10269): a pinned entry deleted by any path is gone to its holders
            return Err(FatError::Io);
        }
        // F3-M2: the sector RMW under DIR_MUTATION — a racing size-publish RMW of a sibling slot in this
        // sector can no longer resurrect the `0xE5` (lost-delete), nor this delete clobber its publish.
        with_dir_lock_src(self.source, "mark_dir_deleted", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(dir_lba, &mut buf)?;
            let trail = lfn_retire_in_sector(&mut buf, dir_off, None); // LFN2 (B182): the short entry's `0xE5` AND every slot of its VFAT run in THIS sector, in ONE write — see §LFN2 at the file tail. A slot that is not a live short entry gets exactly the old single-byte `0xE5` and nothing else.
            self.wr_sector(dir_lba, &buf)?;
            Ok(trail)
        }).map(|trail| self.lfn_retire_prior(dir_lba, trail)) // LFN2: then the run's slots in EARLIER directory sectors, nearest first — AFTER the short entry is gone, so a cut leaves an orphan run and never a live entry with a half-tombstoned name. Best effort by design (§LFN2): the delete has happened, and failing here would make `delete_located` skip `free_chain` and leak the chain.
    }

    /// U11-M2: free every cluster in a file's chain (each FAT entry -> `0`, in ALL FAT copies), returning the
    /// freed clusters. Factored out of `delete_located` so the deferred (cross-process) path can free the chain
    /// at the LAST close, separately in time from marking the name deleted. Collects the chain BEFORE freeing
    /// anything, so a bad chain aborts with nothing freed; freeing low-to-high keeps first-fit reuse
    /// deterministic. The caller MUST have already made the directory entry unreachable (`mark_dir_deleted`) —
    /// freeing a chain a live entry still points at would alias. A 0-length file (`first_cluster == 0`) owns no
    /// clusters, so this is a no-op returning the empty chain. Answers the clusters freed: all, or fewer when a Linux program
    /// that is being ended asked (F70, SR10529); the rest stay marked used and named by nothing, as after a cut, and the disk is left
    /// marked not clean.
    pub fn free_chain(&self, first_cluster: u32) -> Result<alloc::vec::Vec<u32>, FatError> {
        crate::fs::openobj::fat_chain_gone(self.source, first_cluster); let mut chain = self.chain_clusters(first_cluster)?; // PATHAUTH3 R2.5 (SR10269)
        let per = (SECTOR_SIZE / if self.kind == FatKind::Fat32 { 4 } else { 2 }) as u32;
        let mut done = 0usize;
        while done < chain.len() {
            // F77 (SR10532): only where the clean mark can tell that space is lost; anywhere else the free is finished.
            if done > 0 && crate::fs::diskwait::over(self.source) && crate::fs::removable::not_clean(self.source) {
                serial_println!("[fat] free stopped with its program: clusters={} of={}", done, chain.len());
                break;
            }
            let n = chain[done..].iter().take_while(|&&c| c / per == chain[done] / per).count();
            self.free_in_sector(&chain[done..done + n])?;
            done += n;
        }
        chain.truncate(done);
        Ok(chain)
    }

    /// The FAT entries of `list`, all in one FAT sector, become 0 in every copy with one read and one write each
    /// (FREECHAINBATCH). As `set_fat_entry`: every copy is read before any is written, and a failed write puts back what was there.
    fn free_in_sector(&self, list: &[u32]) -> Result<(), FatError> {
        let wide = self.kind == FatKind::Fat32;
        let at = |c: u32| c as u64 * if wide { 4 } else { 2 };
        let sec = at(list[0]) / SECTOR_SIZE as u64;
        if sec >= self.fat_sz as u64 {
            return Err(FatError::BadChain);
        }
        self.fsinfo_unknown();
        with_fat_lock_src(self.source, "free_in_sector", || {
            let mut was: alloc::vec::Vec<[u8; SECTOR_SIZE]> = alloc::vec::Vec::new();
            for f in 0..self.num_fats as u64 {
                let mut b = [0u8; SECTOR_SIZE];
                self.rd_sector(self.fat_start + f * self.fat_sz as u64 + sec, &mut b)?;
                was.push(b);
            }
            // Copy 0 last: it is the one that says which clusters are free. Until it is written nobody takes them, so a disk that is
            // busy half way is asked again from the start (`with_fat_lock_src`), and that writes the same.
            for f in (0..was.len()).rev() {
                let mut b = was[f];
                for &c in list {
                    let w = (at(c) % SECTOR_SIZE as u64) as usize;
                    if wide {
                        let keep = u32le(&b, w) & 0xF000_0000;
                        b[w..w + 4].copy_from_slice(&keep.to_le_bytes());
                    } else {
                        b[w..w + 2].fill(0);
                    }
                }
                if let Err(e) = self.wr_sector(self.fat_start + f as u64 * self.fat_sz as u64 + sec, &b) {
                    if e == FatError::Busy {
                        if f + 1 < was.len() {
                            serial_println!("[fat] free: the disk was busy at copy={} of the FAT with {} written: sector={} asked again", f, was.len() - 1 - f, sec);
                        }
                        return Err(e);
                    }
                    let mut back = true;
                    for (g, old) in was.iter().enumerate().skip(f) {
                        back &= self.wr_sector(self.fat_start + g as u64 * self.fat_sz as u64 + sec, old).is_ok();
                    }
                    return Err(if back { e } else { FatError::Io });
                }
                FAT_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // SDHCMULTI2
            }
            Ok(())
        })
    }

    /// U10: DELETE a file whose directory entry is at (`dir_lba`, `dir_off`) and whose chain head is
    /// `first_cluster` — the IMMEDIATE (single-syscall) delete. Order is crash-safety-critical: mark the
    /// directory entry deleted (`0xE5`) FIRST, THEN free the cluster chain (every entry -> `0`, ALL FAT copies).
    /// A crash after the `0xE5` mark but before the chain is fully freed leaves the file GONE with some clusters
    /// still marked used (lost clusters — benign, reclaimable by chkdsk); it can NEVER leave a live directory
    /// entry pointing at freed (and possibly re-allocated) clusters, which would alias another file's data.
    /// Returns the freed clusters (for the launcher's re-allocatability check). A 0-length file
    /// (`first_cluster == 0`) frees nothing. U11-M2: this is now exactly `mark_dir_deleted` + `free_chain`; the
    /// cross-process defer path (`sys_unlink`) calls those two halves at DIFFERENT times (mark at unlink, free at
    /// the last close). Pre-validates the chain up front so the immediate path keeps its U10 "a bad chain aborts
    /// with nothing changed" contract byte-for-byte (the write order — dir `0xE5`, then free — is unchanged).
    pub fn delete_located(
        &self,
        dir_lba: u64,
        dir_off: usize,
        first_cluster: u32,
    ) -> Result<alloc::vec::Vec<u32>, FatError> {
        // R14: the slot is compared FIRST (a live entry naming `first_cluster`, else Stale, nothing changed — a caller whose
        // facts went stale must never mark a swap's new entry deleted nor free a chain twice), THEN the chain is validated
        // (a bad chain still aborts with nothing changed: the U10 contract), then the mark compares again under DIR.
        self.slot_check(dir_lba, dir_off, None, first_cluster)?; let _ = self.chain_clusters(first_cluster)?;
        self.mark_dir_deleted_if(dir_lba, dir_off, None, first_cluster)?; self.free_chain(first_cluster)
    }

    /// NATIVEFILE: the clusters of this volume, how many of them are free, and the bytes of one. The whole FAT is read, without the
    /// volume's lock: what others take or free meanwhile may be counted either way.
    pub fn clusters_free(&self) -> Result<(u32, u32, u32), FatError> {
        const RUN: usize = 64;
        let entry = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let (last, per) = (self.count_of_clusters as u64 + 2, (SECTOR_SIZE / entry) as u64);
        let mut buf = alloc::vec::Vec::new();
        buf.try_reserve_exact(RUN * SECTOR_SIZE).map_err(|_| FatError::NoSpace)?;
        buf.resize(RUN * SECTOR_SIZE, 0u8);
        let (sectors, mut at, mut free) = (last.div_ceil(per).min(self.fat_sz as u64), 0u64, 0u32);
        while at < sectors {
            let n = (sectors - at).min(RUN as u64) as usize;
            self.rd_sectors(self.fat_start + at, &mut buf[..n * SECTOR_SIZE])?;
            for (i, e) in buf[..n * SECTOR_SIZE].chunks_exact(entry).enumerate() {
                let c = at * per + i as u64;
                let v = if entry == 4 { u32le(e, 0) & 0x0FFF_FFFF } else { u16le(e, 0) as u32 };
                free += (c >= 2 && c < last && v == 0) as u32;
            }
            at += n as u64;
        }
        Ok((self.count_of_clusters, free, self.sec_per_clus * SECTOR_SIZE as u32))
    }

    /// U10: the number of the first FREE data cluster (a bounded read-only first-fit scan), or `NoSpace` if the
    /// volume is full. Does NOT allocate — the peek twin of `alloc_cluster`'s search, for the launcher's
    /// re-allocatability proof (the cluster a just-deleted file used is free again == the first-free is unchanged).
    pub fn first_free_cluster(&self) -> Result<u32, FatError> {
        let entry_bytes: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let last = self.count_of_clusters + 2;
        let mut buf = [0u8; SECTOR_SIZE];
        let mut loaded = u64::MAX;
        let mut c = 2u32;
        while c < last {
            let offset = c as u64 * entry_bytes;
            let sec = offset / SECTOR_SIZE as u64;
            if sec >= self.fat_sz as u64 {
                break;
            }
            if sec != loaded {
                self.rd_sector(self.fat_start + sec, &mut buf)?;
                loaded = sec;
            }
            let within = (offset % SECTOR_SIZE as u64) as usize;
            let e = match self.kind {
                FatKind::Fat16 => u16le(&buf, within) as u32,
                FatKind::Fat32 => u32le(&buf, within) & 0x0FFF_FFFF,
            };
            if e == 0 {
                return Ok(c);
            }
            c += 1;
        }
        Err(FatError::NoSpace)
    }
}

/// One-shot boot probe: the first time a block device is present, mount the FAT volume and log its
/// geometry to serial (captured on QEMU; visible on a serial-less metal boot only in bootlog /
/// usbdebug builds — the interactive `mount`/`ls`/`cat` commands are the metal evidence). Safe to
/// call every main-loop iteration: it no-ops until storage is up, then runs exactly once.
pub fn probe_once() {
    static PROBED: AtomicBool = AtomicBool::new(false);
    if PROBED.load(Ordering::Relaxed) {
        return;
    }
    if crate::drivers::block::info().is_none() {
        return; // storage not brought up yet
    }
    PROBED.store(true, Ordering::Relaxed); #[cfg(all(feature = "witness", feature = "login"))] { let _ = crate::fs::bootdisk::survey(); } /* SR10482: is this disk the system's? Asked before the first fixture writes */ #[cfg(feature = "witness")] crate::tests::register("fatlfn", fatlfn_witness_once); #[cfg(feature = "witness")] crate::tests::register("replace", replace::fixture::run); #[cfg(feature = "witness")] crate::tests::register("blkbusy", replace::blkbusy_fixture::run); #[cfg(feature = "witness")] replace::volume_up(); /* BLKBUSY (SR10274): `tests blkbusy`, after `replace` */ /* FATREPLACE (SR10253): `tests replace` on the pass with a live FAT volume (run here under tests-at-boot) */ // FATLFN: the long-name create fixture rides this one-shot — the only pass in this file that has what it needs (a live block device, a task stack, no driver lock held) and the one the x86 DEFAULT lane reaches. BEFORE the listing below, not after, so its scratch directory is created and torn down before `read_root` counts anything and the printed census is byte-for-byte what it was. ⚠ cfg FOLDED ONTO THE STATEMENT: `probe_once` is compiled into every build while the fixture is `witness`-gated.

    match mount() {
        Ok(fs) => {
            serial_println!("FS: FAT mounted: {}", fs.describe());
            // BPACE: the boot volume is readable. `d=` from `stor-ready` is the BPB + FAT read cost
            // — the first real filesystem I/O of the boot, and the gate every fixture waits on.
            // Inside `probe_once`'s one-shot, so it can only ever record once.
            #[cfg(target_arch = "x86_64")] if fs.write_veto().is_none() && !crate::fs::removable::owns(fs.source) && fs.is_clean() != Ok(true) { crate::arch::sched::spawn_stack("fat-resolve", resolve_boot_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, 36 * 1024); } // NATIVEFILE
            crate::bootpace::record("fat-mount"); #[cfg(target_arch = "x86_64")] crate::tests::memroom_vol_late(); // MEMROOM leg g2: the FAT half the battery ran too early for (nothing unless it skipped)
            match fs.read_root() {
                Ok(entries) => {
                    serial_println!("FS: root directory ({} entries):", entries.len());
                    for de in &entries {
                        if de.is_dir {
                            serial_println!("FS:   <DIR>              {}", de.name());
                        } else {
                            serial_println!("FS:   {:>12}       {}", de.size, de.name());
                        }
                    }
                    // Demonstrate cat: dump the first small file found (headless evidence).
                    if let Some(de) = entries.iter().find(|d| !d.is_dir && d.size > 0 && d.size <= 512) {
                        let mut data = alloc::vec::Vec::new();
                        if fs.read_file(de, &mut data, 512).is_ok() {
                            serial_println!("FS: cat {} ({} bytes):", de.name(), de.size);
                            let text: String = data
                                .iter()
                                .filter_map(|&b| match b {
                                    b'\n' => Some('\n'),
                                    b'\r' => None,
                                    0x20..=0x7e => Some(b as char),
                                    _ => Some('.'),
                                })
                                .collect();
                            for line in text.split('\n') {
                                serial_println!("FS:  | {}", line);
                            }
                        }
                    }
                }
                Err(e) => serial_println!("FS: root directory read error ({:?})", e),
            }
        }
        Err(e) => serial_println!("FS: no FAT filesystem ({:?})", e),
    }
}

/// SDHC-4b: one-shot boot probe for the INTERNAL SD card — the witness that says whether the block
/// backend added by this arc actually reaches a filesystem.
///
/// Mirrors [`probe_once`] exactly (a `PROBED` latch, a registry check that no-ops until the device is
/// there, then one mount and one report), and it runs from the x86 main loop for the same reason
/// PIUSB-27's mount does: it must fire with no driver lock held, and `sdhc::bring_up` holds the card
/// lock through its own witnesses.
///
/// **This is a READER and nothing else.** It mounts, prints, lists the root, and drops the `FatFs`.
/// It creates no file, reserves nothing, and writes no sector — see `BlockSource::Sdhc` and
/// `flight_recorder.rs` §SINGLE FAT WRITER for why that is load-bearing rather than merely modest.
///
/// It is able to say NO in three distinguishable ways, which is the point of printing all of them:
/// * no line at all → `register_sdhc` did not publish a device. BOOT-STORAGE (GR26): this bullet
///   used to read "i.e. no card was identified", and that inference was WRONG — GR26 Boot D
///   identified a 60 GiB card, verified three ADMA-vs-PIO windows against it and parsed its MBR,
///   and still printed no line here, because the image carried no `sdhcblk` and the call site was
///   compiled out. Do not read the silence: read `:: SDHCREG: … ::`, which `sdhc::bring_up` now
///   emits from both cfg arms and which names `handle=built register=ok/REFUSED` vs
///   `handle=UNBUILT` directly;
/// * `no FAT volume … (NotFat)` → the card is readable but carries no BPB this reader accepts. The
///   `:: PART: mbr-raw handle=sdhc …` census that `mount_source` emits just above is the raw evidence;
/// * `no FAT volume … (Io)` → the registry has the card but a read of LBA 0 failed, which contradicts
///   the bring-up read witnesses and is a real finding about the driver, not about the medium.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
pub fn sdhc_probe_once() {
    static PROBED: AtomicBool = AtomicBool::new(false);
    if PROBED.load(Ordering::Relaxed) {
        return;
    }
    let Some(dev) = crate::drivers::block::sdhc_info() else {
        return; // no card registered under the Sdhc handle (yet, or at all this boot)
    };
    PROBED.store(true, Ordering::Relaxed);

    let size_mib = dev.num_blocks.saturating_mul(dev.block_size as u64) / (1024 * 1024);
    match mount_source(BlockSource::Sdhc) {
        Ok(fs) => {
            // SDHCRW (rmbp-ledger B166, R59, 2026-09-22): the verdict word is now ASKED, not
            // asserted. "READ-ONLY" was a constant in this string because under SDHC-4b it was a
            // property of the image; R59 makes it a property of the posture, and a mount line that
            // says READ-ONLY over a volume a file verb can write is a lie on the wire of exactly the
            // kind this subsystem's one-definition rule exists to stop. It asks the SAME function
            // both readers forward to, so it cannot disagree with them.
            serial_println!(
                ":: SDHCBLK: FAT mounted {} on the internal SD card ({} MiB): {} ::",
                if fs.write_veto().is_some() { "READ-ONLY" } else { "READ-WRITE" },
                size_mib, fs.describe()
            );
            match fs.read_root() {
                Ok(entries) => {
                    serial_println!(
                        ":: SDHCBLK: sdhc root directory ({} entries) ::",
                        entries.len()
                    );
                    for de in &entries {
                        if de.is_dir {
                            serial_println!(":: SDHCBLK:   <DIR>              {} ::", de.name());
                        } else {
                            serial_println!(":: SDHCBLK:   {:>12}       {} ::", de.size, de.name());
                        }
                    }
                }
                Err(e) => serial_println!(
                    ":: SDHCBLK: sdhc root directory read error ({:?}) ::", e
                ),
            }
            // SDHC-4c: the reserve pass runs HERE, on the mount this function already has, for two
            // reasons. (1) Exclusivity: `sdhc_probe_once` is called from the x86 main loop ahead of
            // `flight_recorder::service()` and every `U*_probe_once` on the same pass, so no other
            // FAT writer of any volume can be running — the same program-order argument
            // `flight_recorder.rs` §SINGLE FAT WRITER makes for roster row 1, inherited verbatim.
            // (2) Cost: a second `mount_source` would re-read the MBR and BPB for nothing.
            // It is still a one-shot: `PROBED` above latched before the mount.
            if crate::fs::sdhc4c::claim_reserve_pass() {
                if let Some((first, sectors)) = fs.sdhc4c_reserve() {
                    fs.sdhc4c_write_verify(first, sectors);
                }
                // The tally closes the pass on EVERY outcome, so "armed and wrote", "refused" and
                // "the pass never ran" are three distinguishable states in a capture rather than
                // two states and a silence.
                crate::fs::sdhc4c::tally();
            }
        }
        Err(e) => {
            serial_println!(
                ":: SDHCBLK: no FAT volume on the internal SD card ({} MiB, {:?}) ::", size_mib, e
            );
            // SDHC-4c: no volume means no reservation to adopt. Say so — a silent skip here would
            // be indistinguishable from a pass that ran and found nothing.
            //
            // WITNESS HONESTY: the three ways a mount fails are three different findings about
            // three different layers, and one shared reason ("no FAT volume") made them read as the
            // same one. They are separated here so a capture never has to be re-flown to learn
            // which layer said no. The FOURTH state — the internal reader has no medium at all —
            // never reaches this arm: `sdhc_probe_once` returns above without latching `PROBED`
            // when `sdhc_info()` is `None`, so an empty slot prints NO `SDHCBLK:`/`SDHC4C:` line of
            // any kind and the reserve pass does not run. Absence of the whole block is that
            // state's signature, and the `[sdhc]` bring-up lines say why the card was never
            // registered.
            if crate::fs::sdhc4c::claim_reserve_pass() {
                crate::fs::sdhc4c::disarm(
                    crate::fs::sdhc4c::RESERVE_NAME,
                    match e {
                        // The handle was published when the probe latched and is gone now — a
                        // medium/registry disappearance, NOT a filesystem verdict.
                        FatError::NoDisk => {
                            "the internal SD backend has NO registered medium — the card handle \
                             vanished between the probe and the mount; nothing was searched"
                        }
                        // A read of LBA 0 failed. This says nothing about what the card contains.
                        FatError::Io => {
                            "reading LBA 0 of the internal SD card FAILED — this is a driver/medium \
                             read failure, NOT evidence about the card's contents"
                        }
                        // The card read fine and simply is not a filesystem this reader mounts.
                        _ => {
                            "a medium IS present and readable on the internal SD card, but it \
                             carries no FAT volume this reader accepts (see the PART mbr-raw census \
                             above) — no root directory was searched"
                        }
                    },
                );
                crate::fs::sdhc4c::tally();
            }
        }
    }
}

// ===================== SDHC-4c — the reserve-once flight-recorder writer =====================
//
// The FIRST persistent write UnaOS makes. Read `fs/sdhc4c.rs` first: it owns the permit, the
// writable sector set, and the argument for why that set is closed. This section owns the pass that
// derives the set and then exercises it, in four steps that are deliberately in this order:
//
//   RESERVE -> ARM (+ self-test) -> WRITE -> READ BACK
//
// ADOPT-ONLY is the whole safety idea. The kernel does not create, grow, delete, rename or truncate
// the reserved file, on this volume or any other: it LOCATES a file the host staged, proves the
// chain it already has is one contiguous run wholly inside the data region, and publishes that run
// as the writable set. Every one of `create_in_root`, `write_grow`, `delete_located` and
// `alloc_cluster` remains unreachable with `source == Sdhc`, so the card acquires a writer that is
// not a FAT mutator — the same class the flight recorder became on the boot volume, minus the
// bootstrap window the recorder still has to reason about (`flight_recorder.rs` §SINGLE FAT
// WRITER, cases B and C). There is no bootstrap window here because there is no bootstrap.
//
// Every failure lands on `sdhc4c::disarm`, which is permanent for the boot and leaves the card in
// exactly the SDHC-4b state: mounted, readable, and unwritable. The worst outcome this pass has is
// "refused, nothing written".

/// SDHC-4c: how many bytes the verify pass writes and reads back — one whole sector, at offset 0 of
/// the reserved file. A whole aligned sector is chosen so `write_span` needs no read-modify-write
/// and the card sees exactly one CMD24, which makes `cmd24=1` a falsifiable prediction rather than
/// an approximation.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
const SDHC4C_RECORD_BYTES: usize = SECTOR_SIZE;

#[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
impl FatFs {
    /// SDHC-4c: ONE bounded line saying which volume the reserve pass searched and what its root
    /// walk actually saw. Printed only on the not-found / lookup-failed path, so a healthy boot pays
    /// nothing and a refusal is self-explanatory in the capture without a second boot.
    ///
    /// Three facts the bare `NotFound` could not carry, each of which has cost a boot:
    ///   * **volume identity** — kind, extent, label and `BS_VolID`. The internal SDHCI slot and the
    ///     medium this kernel booted from are separate block handles; a refusal that does not name
    ///     the volume cannot distinguish "the host staged nothing" from "the host staged onto the
    ///     other device".
    ///   * **read failure vs genuine absence** — the walk's `Result` is reported verbatim. A
    ///     truncated or failed sector read stops a walk early and is NOT evidence of absence.
    ///   * **where the walk stopped** — the 0x00 end-of-directory slot index, or `none` if the walk
    ///     ran off the end of the chain. A terminator at slot 0 means an empty (or unreadable-as-
    ///     directory) root, which reads very differently from a terminator after 200 entries.
    ///
    /// Bounded by construction: at most `WITNESS_NAMES` short names are rendered, counters are
    /// `u32`, and the whole thing is one line issued at most once per boot (the reserve pass is a
    /// one-shot). It re-walks the root rather than instrumenting `locate_in_dir_sectors`, so the
    /// hot lookup path every path resolution runs stays exactly as it was.
    fn sdhc4c_root_witness(&self, name: &str) {
        /// How many short names the line carries. Eight is what fits alongside the identity fields
        /// without wrapping the FTDI ring's useful width, and is enough to recognise a staging set.
        const WITNESS_NAMES: u32 = 8;

        let start = match self.kind {
            FatKind::Fat32 => Some(self.root_cluster),
            FatKind::Fat16 => None,
        };
        let mut sectors = 0u32;
        let mut slots = 0u32;
        let mut entries = 0u32;
        let mut shown = 0u32;
        let mut term: Option<u32> = None;
        let mut names = String::new();

        let walk = self.walk_dir_sectors(start, |_lba, sec| {
            sectors += 1;
            for i in 0..(SECTOR_SIZE / 32) {
                match classify_dir_slot(&sec[i * 32..i * 32 + 32]) {
                    DirSlot::End => {
                        term = Some(slots);
                        return true;
                    }
                    DirSlot::Skip => slots += 1,
                    DirSlot::Entry(de) => {
                        slots += 1;
                        entries += 1;
                        if shown < WITNESS_NAMES {
                            if shown > 0 {
                                names.push(' ');
                            }
                            names.push_str(de.short_name());
                            shown += 1;
                        }
                    }
                }
            }
            false
        });

        let label = self.label();
        serial_println!(
            ":: SDHC4C-ROOT: NAME={} not matched on vol=FAT{}@LBA{} volsec={} label={} \
             serial=0x{:08x} | walk: read={} sectors={} slots={} entries={} terminator={} | \
             first{}: {} ::",
            name,
            match self.kind {
                FatKind::Fat16 => 16,
                FatKind::Fat32 => 32,
            },
            self.part_lba,
            self.vol_sectors,
            if label.is_empty() { "-" } else { label.as_str() },
            self.vol_id,
            match walk {
                Ok(()) => String::from("OK"),
                // A failed walk means the counters below are a PREFIX, not a census — say so in the
                // same field that carries the error, so the two can never be read apart.
                Err(e) => alloc::format!("FAILED({:?})-counts-are-a-PREFIX", e),
            },
            sectors,
            slots,
            entries,
            match term {
                Some(at) => alloc::format!("slot#{}", at),
                None => String::from("none(ran-off-the-end)"),
            },
            shown,
            if names.is_empty() { "(none)" } else { names.as_str() },
        );
    }

    /// SDHC-4c step 1+2: ADOPT the host-staged reservation and publish its LBA extent, or refuse.
    ///
    /// Returns the `(first_cluster, sectors)` of the armed extent on success. Every `return` before
    /// the `arm` call has already named its reason on the wire through `disarm`.
    fn sdhc4c_reserve(&self) -> Option<(u32, u64)> {
        use crate::fs::sdhc4c as permit;
        const NAME: &str = crate::fs::sdhc4c::RESERVE_NAME;

        // The pass is only ever driven for the card, but state that as a check rather than as a
        // comment: a future caller that hands it the boot volume must be refused, not trusted.
        if self.source != BlockSource::Sdhc {
            permit::disarm(NAME, "internal error: reserve pass invoked on a non-Sdhc volume");
            return None;
        }
        let _ = crate::fs::bootdisk::locate(); // the root pass is the main loop's next step; asked here, the card's part in it is known
        if crate::fs::sysdisk::left_out(self.source) {
            permit::disarm(NAME, "this card is not the system's disk, so the kernel's own record is not written to it (SR10495)");
            return None;
        }

        // --- locate. ADOPT-ONLY: absent is a refusal, never a create. ---
        let de = match self.find_located(NAME) {
            Ok((de, _lba, _slot)) => de,
            Err(FatError::NotFound) => {
                // SDHC4C-ROOT: "not found" alone cannot say WHICH volume was searched, and on this
                // machine that is the whole question — the internal SDHCI slot and the boot medium
                // are two different devices, and the host stages onto one of them. Name the volume
                // and what the walk saw before refusing. Boot AR (2026-08-08) refused here while
                // the staged file sat on the boot volume: the Sdhc handle held a 29 MiB FAT16 card
                // (11 entries, no UNALOG.BIN) and the 59.5 GB FAT32 card was mounted on `Default`.
                self.sdhc4c_root_witness(NAME);
                permit::disarm(
                    NAME,
                    "absent from the root directory of the volume mounted on the internal SD card \
                     (identified on the SDHC4C-ROOT line above) — the HOST stages this file; the \
                     kernel never creates it, because a create is a directory mutation",
                );
                return None;
            }
            Err(e) => {
                serial_println!(
                    ":: SDHC4C: reserve NAME={} lookup failed ({:?}) ::", NAME, e
                );
                self.sdhc4c_root_witness(NAME);
                permit::disarm(
                    NAME,
                    "root-directory lookup FAILED — this is a read/geometry failure, NOT evidence \
                     that the file is absent (SDHC4C-ROOT above says where the walk stopped)",
                );
                return None;
            }
        };
        if de.is_dir {
            permit::disarm(NAME, "the name is a DIRECTORY on this card, not a file");
            return None;
        }
        if de.size < crate::fs::sdhc4c::RESERVE_BYTES {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} size={} < required {} ::",
                NAME, de.size, crate::fs::sdhc4c::RESERVE_BYTES
            );
            permit::disarm(
                NAME,
                "the staged file is SHORTER than the reservation; adopting it would mean growing \
                 it later, and a grow is a FAT mutation",
            );
            return None;
        }
        let first = de.first_cluster;
        if !self.valid_cluster(first) {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} first_cluster={} is not a valid data cluster (2..{}) ::",
                NAME, first, self.count_of_clusters + 2
            );
            permit::disarm(NAME, "the staged file has no valid cluster chain head");
            return None;
        }

        // FIXTURESAFE (SR10275): the record goes over the start of the file and nothing puts the old bytes back, so the
        // permit is armed only for a file this system made. A read that failed is never taken for one.
        let mut held = alloc::vec::Vec::new();
        let read = self.read_at(first, de.size, 0, &mut held, permit::RESERVE_BYTES as usize);
        if read.is_err() || !permit::is_ours(de.size, &held) {
            serial_println!(
                ":: SDHC4C: /{} on the SD card is not a log this system made ({}) — nothing is written to it ::",
                NAME,
                if read.is_err() { "it could not be read" } else { "no record of ours at its start, and not an unused reservation" }
            );
            permit::disarm(NAME, "the file is not one this system made");
            return None;
        }

        // --- walk the chain the file ALREADY has. `collect_chain` only READS the FAT. ---
        // The extent covers exactly the clusters `RESERVE_BYTES` needs, NOT the whole file: it is
        // the tightest closed set, and it agrees with the `size` the writer below passes to
        // `write_at`, so the two independent bounds (LBA extent, byte clamp) describe the same
        // region rather than one being slack against the other.
        let clus_bytes = self.sec_per_clus as usize * SECTOR_SIZE;
        let need = (crate::fs::sdhc4c::RESERVE_BYTES as usize).div_ceil(clus_bytes);
        let clusters = match self.collect_chain(first, need) {
            Ok(c) => c,
            Err(e) => {
                serial_println!(":: SDHC4C: reserve NAME={} chain walk failed ({:?}) ::", NAME, e);
                permit::disarm(NAME, "the staged file's cluster chain is malformed");
                return None;
            }
        };
        if clusters.len() < need {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} chain covers {} clusters, needs {} ::",
                NAME, clusters.len(), need
            );
            permit::disarm(NAME, "the cluster chain ends before the reservation does");
            return None;
        }
        // CONTIGUITY. Not an optimisation: a single run is what lets the writable set be ONE
        // interval, and one interval is what makes the bound a single comparison that a reader can
        // check by eye. A fragmented file is refused rather than described by a list of ranges.
        let mut runs = 1usize;
        for i in 1..clusters.len() {
            if clusters[i] != clusters[i - 1] + 1 {
                runs += 1;
            }
        }
        if runs != 1 {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} cluster={} size={} runs={} contiguous=0 ::",
                NAME, first, de.size, runs
            );
            permit::disarm(
                NAME,
                "the staged file is FRAGMENTED; the permit describes exactly one LBA interval",
            );
            return None;
        }

        // --- prove the interval before publishing it. Four independent bounds. ---
        let nsec = need as u64 * self.sec_per_clus as u64;
        let a = self.cluster_lba(clusters[0]);
        let b = a + nsec;

        // (1) THE load-bearing one: the extent starts at or after the first data sector. On FAT the
        // boot sector, the reserved sectors, both FAT copies and the FAT16 fixed root directory all
        // live BELOW `data_start`, so this single inequality puts every one of them permanently out
        // of reach of a permitted write — whatever the chain walk returned, and whether or not the
        // BPB is honest about anything else.
        if a < self.data_start {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} lba={} is BELOW data_start={} ::",
                NAME, a, self.data_start
            );
            permit::disarm(NAME, "the derived extent reaches metadata sectors");
            return None;
        }
        // (2) and it ends at or before the last addressable data sector.
        let data_end = self.data_start + self.count_of_clusters as u64 * self.sec_per_clus as u64;
        if b > data_end {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} end={} is PAST the data region end={} ::",
                NAME, b, data_end
            );
            permit::disarm(NAME, "the derived extent runs past the data region");
            return None;
        }
        // (3) the volume's and the partition's own extents — two separate on-disk claims, checked
        // by the same `in_extent` every read of this volume is checked against.
        if let Err(e) = self.in_extent(a, nsec) {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} extent=[{}..{}) rejected by in_extent ({:?}) ::",
                NAME, a, b, e
            );
            permit::disarm(NAME, "the derived extent leaves the volume or the partition");
            return None;
        }
        // (4) the device's own capacity, asked of the block layer rather than derived from the BPB.
        let dev_blocks = crate::drivers::block::sdhc_info()
            .map(|d| d.num_blocks)
            .unwrap_or(0);
        if b > dev_blocks {
            crate::bootlog_println!(
                ":: SDHC4C: reserve NAME={} end={} is PAST the card's num_blocks={} ::",
                NAME, b, dev_blocks
            );
            permit::disarm(NAME, "the derived extent runs past the end of the card");
            return None;
        }

        if !permit::arm(
            NAME,
            first,
            de.size,
            runs,
            a,
            b,
            crate::drivers::block::boot_volume_serial(),
            self.vol_id,
        ) {
            return None;
        }
        // The bound, tested through the bound's own predicate, before anything is written.
        permit::selftest_bounds();
        if !permit::armed() {
            return None; // the self-test disarmed it; it printed why
        }
        Some((first, nsec))
    }

    /// SDHC-4c step 3+4: write one record in place at offset 0 of the reserved extent and READ IT
    /// BACK, checksumming both. An echo that cannot fail proves nothing, so the verdict is a
    /// comparison of two FNV-1a hashes over bytes that made a round trip through the card.
    #[cfg(feature = "sdw")]
    fn sdhc4c_write_verify(&self, first: u32, _sectors: u64) {
        use crate::fs::sdhc4c as permit;
        let (a, b) = permit::extent();

        // The record. Fixed length, one whole sector, ASCII, newline-terminated so a host `head -c
        // 512` on the file is readable without tooling. `cy=` is the raw cycle counter — the only
        // clock this pass can be sure of — so two boots produce different bytes and a stale-file
        // read cannot be mistaken for a fresh write.
        // It starts with `sdhc4c::RECORD_HEAD`: the next boot knows the file as ours by it.
        let body = alloc::format!(
            ":: SDHC4C-REC: unaos first-persistent-write cy={} cluster={} lba=[{}..{}) vol=0x{:08x} ::\n",
            crate::arch::now_cycles(),
            first,
            a,
            b,
            self.vol_id
        );
        let mut rec = alloc::vec![b' '; SDHC4C_RECORD_BYTES];
        let n = core::cmp::min(body.len(), SDHC4C_RECORD_BYTES);
        rec[..n].copy_from_slice(&body.as_bytes()[..n]);
        rec[SDHC4C_RECORD_BYTES - 1] = b'\n';
        let want = permit::fnv1a(&rec);

        // `size` is RESERVE_BYTES, not the file's on-disk size: `write_at` clamps to it, so the
        // writer's byte bound and the permit's LBA bound describe the same region.
        let wrote = match self.write_at(first, crate::fs::sdhc4c::RESERVE_BYTES, 0, &rec) {
            Ok(w) => w,
            Err(e) => {
                serial_println!(
                    ":: SDHC4C: in-place write FAILED ({:?}) lba=[{}..{}) — nothing is claimed to \
                     have landed ::",
                    e, a, b
                );
                return;
            }
        };
        if wrote != rec.len() {
            crate::bootlog_println!(
                ":: SDHC4C: in-place write SHORT wrote={} of {} lba=[{}..{}) ::",
                wrote, rec.len(), a, b
            );
            return;
        }

        // READ BACK from the medium. Same extent, same offset, through the ordinary read path.
        let mut back = alloc::vec::Vec::new();
        if let Err(e) = self.read_at(
            first,
            crate::fs::sdhc4c::RESERVE_BYTES,
            0,
            &mut back,
            SDHC4C_RECORD_BYTES,
        ) {
            serial_println!(
                ":: SDHC4C: read-back FAILED ({:?}) — the write is UNVERIFIED lba=[{}..{}) ::",
                e, a, b
            );
            return;
        }
        let got = permit::fnv1a(&back);
        if back.len() == rec.len() && got == want && back[..] == rec[..] {
            crate::bootlog_println!(
                ":: SDHC4C: in-place write ok bytes={} lba=[{}..{}) readback=MATCH fnv=0x{:08x} ::",
                wrote, a, b, got
            );
        } else {
            serial_println!(
                ":: SDHC4C: !! read-back MISMATCH bytes={} got={} fnv-want=0x{:08x} \
                 fnv-got=0x{:08x} lba=[{}..{}) — the card did NOT return what was written ::",
                wrote, back.len(), want, got, a, b
            );
        }
    }

    /// SDHC-4c: without `sdw` this image contains no CMD24 ladder at all (SDHC-4a's property, and
    /// the default x86 polarity), so the honest report is that the permit armed and the write leg is
    /// absent — not silence, and not a fabricated success.
    #[cfg(not(feature = "sdw"))]
    fn sdhc4c_write_verify(&self, _first: u32, _sectors: u64) {
        let (a, b) = crate::fs::sdhc4c::extent();
        crate::bootlog_println!(
            ":: SDHC4C: in-place write SKIPPED lba=[{}..{}) — this build carries no `sdw` feature, \
             so it contains no CMD24 ladder for the internal SD card; the permit is armed and the \
             extent is published, but nothing can write to it (UNAOS_SDW=1 arms the write leg) ::",
            a, b
        );
    }
}

/// PIUSB-27: map a [`FatError`] to a short human reason for the mount witness line.
///
/// VFSX86: was `#[cfg(target_arch = "aarch64")]`. The gate recorded its first CALLER (the Pi's
/// USB mount witness), not a property of this function — the body is a total `match` over a
/// plain enum with no register, MMIO, block-layer or arch dependency of any kind. `fs::vfs`'s
/// `fat_err` needs it to name a backend failure on BOTH arches, so it is now arch-neutral.
/// aarch64 is byte-inert, and that is MEASURED, not argued (rmbp 5, 2026-08-22, at orin 3's
/// request in review — this repo's standing law is that byte-identity is measured, because a
/// build script's mere presence once moved every artifact). The counterfactual holds all 70
/// commits of the arc constant and toggles only the gates: re-add `#[cfg(target_arch =
/// "aarch64")]` to this function and to `fs::vfs`'s six un-gated items, rebuild, compare.
/// `./arroyo kernel8` -> `target/pi_baremetal/kernel8.img` is `sha256
/// 5c29fae5785669b6d89f63ba7c543fe1a1f0aec850c7c11464902da452d0f31f` (1341928 bytes) BOTH WAYS;
/// `cmp` reports no difference.
///
/// READ THE RIGHT ARTIFACT IF YOU REPEAT THIS. The outer `UnaOS-pi4-baremetal.img` sha DOES
/// differ between the two runs, and it is not evidence of anything: that image embeds `SRC.TGZ`,
/// a tarball of the working tree, so editing the source to build the counterfactual necessarily
/// changes it. `kernel8.img` is the kernel; the 64 MiB image is the kernel plus a copy of its own
/// source. Comparing the wrong one turns a clean negative result into a false positive.
pub fn fat_reason(e: FatError) -> &'static str {
    match e {
        FatError::NoDisk => "no USB block device",
        FatError::Unsupported => "unsupported sector geometry",
        FatError::Io => "block I/O error",
        FatError::NotFat => "no FAT partition/BPB found",
        FatError::BadChain => "corrupt FAT chain",
        FatError::NotFound => "entry not found",
        FatError::IsDirectory => "is a directory", FatError::Busy => "busy", FatError::NoMemory => "no memory to hold it", // AETHERFONT (SR10231): the retryable refusal named, never "mount failed"; attrsys::errno_of maps it to -EAGAIN (LINE-NEUTRAL fold)
        FatError::Stale => "the entry names another chain (replaced); nothing published", _ => "mount failed", // FATREPLACE (SR10253): Stale its own words
    }
}

/// PIUSB-27: mount the USB stick's FAT volume and emit the storage-ready witness. Called from
/// the xHCI storage bring-up event (`service_storage`) so it fires ONCE per bring-up and again on every
/// hot-plug re-enumeration. The mount reads through [`BlockSource::Usb`] (the xHCI direct path), so it works
/// even when the microSD owns the global block device. USBFALL F3: that source is WRITABLE since USB-WRITE —
/// this particular witness only reads, but nothing about `Usb` makes it read-only. On success it prints the
/// geometry (FAT type / size / cluster size) and the first-level entry list; on failure an honest reason.
/// The live `GET /fs/usb` HTTP route re-mounts per request — this line is the boot/hot-plug evidence.
/// PIUSB-27: main-loop hook — when the xHCI bring-up has raised the USB storage-ready edge, mount the
/// stick's FAT volume and emit the witness (USBFALL F3: the mount is writable since USB-WRITE; only this
/// witness path is read-only in practice, because it merely reads geometry and the root listing). Runs with the xHCI controller lock RELEASED (the
/// mount re-locks it briefly through `read_block_usb`), exactly like `probe_once`; the edge re-arms on
/// every hot-plug re-enumeration, so a re-inserted stick is re-mounted and re-witnessed. Safe to call
/// every main-loop iteration — it no-ops until the edge is raised, then fires once per raise.
#[cfg(target_arch = "aarch64")]
pub fn piusb27_service() {
    if crate::drivers::block::take_usb_ready() {
        piusb27_mount_witness();
    }
}

/// PIUSB-27: mount the USB stick's FAT volume and emit the storage-ready witness — the
/// geometry (FAT type / size / cluster size) and the first-level entry list on success, an honest reason
/// on failure. The live `GET /fs/usb` HTTP route re-mounts per request; this line is the boot/hot-plug
/// evidence. The mount reads through [`BlockSource::Usb`] (the xHCI direct path), so it works even when the
/// microSD owns the global block device. USBFALL F3: this witness READS only — the `Usb` source itself has
/// been writable since USB-WRITE.
#[cfg(target_arch = "aarch64")]
pub fn piusb27_mount_witness() {
    match mount_source(BlockSource::Usb) {
        Ok(fs) => {
            let kind = match fs.kind() {
                FatKind::Fat16 => 16,
                FatKind::Fat32 => 32,
            };
            let (bs, nb) = match crate::drivers::block::usb_info() {
                Some(d) => (d.block_size as u64, d.num_blocks),
                None => (SECTOR_SIZE as u64, 0),
            };
            let size_mib = nb.saturating_mul(bs) / (1024 * 1024);
            serial_println!(
                ":: usb27: mounted FAT{} {} MiB cluster-size={}B as /fs/usb ::",
                kind, size_mib, fs.cluster_size()
            );
            match fs.read_root() {
                Ok(entries) => {
                    let mut list = String::new();
                    for de in &entries {
                        if list.len() > 240 {
                            list.push_str(" …");
                            break;
                        }
                        if !list.is_empty() {
                            list.push_str(", ");
                        }
                        if de.is_dir {
                            list.push_str(de.name());
                            list.push('/');
                        } else {
                            list.push_str(de.name());
                        }
                    }
                    serial_println!(
                        ":: usb27: /fs/usb root: {} entries [{}] ::",
                        entries.len(), list
                    );
                    // PI-FS-3: descend the tree to prove arbitrary-depth subdirectory traversal (root →
                    // subdir → nested…). Bounded depth guards a malformed self-referential volume.
                    piusb27_walk_subtree(&fs, &entries, "/fs/usb", 0);
                }
                Err(e) => serial_println!(":: usb27: root read error ({}) ::", fat_reason(e)),
            }
            // PI-FS-5: prove the SHELL's `ls /usb` collector sees the same mount (the `:: ls1: /usb... ::`
            // witness), so the shell and the `/fs/usb` HTTP route never disagree on the namespace.
            crate::shell::pi_usb_ls_witness();
        }
        Err(e) => serial_println!(":: usb27: no FAT volume ({}) ::", fat_reason(e)),
    }
}

/// PI-FS-3: recursively list every subdirectory of `entries` (already-listed contents of the directory
/// at `prefix`), emitting one witness line per subdirectory with its full path and entry list — the
/// proof that traversal reaches arbitrary depth (FAT16 fixed root / FAT32 root chain / subdir cluster
/// chains all resolve through `read_dir`). Skips the `.`/`..` self/parent links so the walk terminates,
/// and caps depth at 8 as a belt-and-braces guard against a malformed self-referential volume (on top of
/// `read_dir_chain`'s own chain-loop guard). aarch64-only, mirroring the witness it extends.
#[cfg(target_arch = "aarch64")]
fn piusb27_walk_subtree(fs: &FatFs, entries: &[DirEntry], prefix: &str, depth: u32) {
    if depth >= 8 {
        return;
    }
    for de in entries {
        if !de.is_dir {
            continue;
        }
        let nm = de.name();
        if nm == "." || nm == ".." {
            continue; // self/parent links — do not recurse
        }
        let path = alloc::format!("{}/{}", prefix, nm);
        match fs.read_dir(de.first_cluster()) {
            Ok(sub) => {
                let mut list = String::new();
                for e in &sub {
                    if list.len() > 200 {
                        list.push_str(" …");
                        break;
                    }
                    if !list.is_empty() {
                        list.push_str(", ");
                    }
                    list.push_str(e.name());
                    if e.is_dir {
                        list.push('/');
                    }
                }
                serial_println!(
                    ":: usb27: {} ({} entries) [{}] ::",
                    path, sub.len(), list
                );
                piusb27_walk_subtree(fs, &sub, &path, depth + 1);
            }
            Err(e) => serial_println!(":: usb27: {} read error ({}) ::", path, fat_reason(e)),
        }
    }
}

// =================================================================================================
// FATGROW witness (pi4 lane, 2026-08-22) — THE TEST THAT WOULD HAVE CAUGHT THE MISSING HALF.
//
// The defect this arc fixes was not a crash and not a corruption: it was an honest `NoSpace` that
// nobody could see, because no gate ever filled a directory. `write_grow` (files) has been covered
// since U10 by the planted `GROW.BIN` fixture; directories had the symmetric primitive missing and
// the symmetric fixture missing, which is exactly how a gap survives four batons.
//
// This witness closes both halves at once. It is deliberately SELF-CONTAINED — it plants nothing at
// build time, needs no staged file, and cleans up after itself — so it runs anywhere a writable FAT
// volume is mounted, on QEMU raspi4b and on the bench card alike.
//
// WHY IT IS AN *UNCOUNTED* WITNESS (`… PASS ::`, no `->` arrow). `pi4-regression.spec`'s
// `COUNT 26 :: (…): .*-> PASS ::` counts arrow-form verdicts, and its maintenance rule is that a new
// counted fixture must raise the floor in the same commit — which would mean editing a spec outside
// this arc's lane and moving the 117/117 the gate is quoted at. The arrow is therefore omitted, the
// FATDIRS / FATMOVE / CLOCK3-fat convention. The failure spelling is chosen with the same care and
// the opposite intent: `FAIL ::` is one of `mbench.py`'s DEFAULT_FORBIDS, so a regression here reds
// the gate with NO spec entry at all. (FATDIRS spells its failure `FAIL [w=0x..]`, which escapes the
// default forbids and is why it needs an explicit `FORBID` line; this one does not.)
// =================================================================================================

/// FATGROW: the 8.3 name of the scratch directory this witness builds and then removes. Distinct
/// from every staged fixture name (`HELLO`/`SCRATCH`/`GROW`/`K2*`/`MIDDEN`/`*.ELF`) and from
/// FATDIRS' `FDSUB` / FATMOVE's `FM?.BIN`, so the two can never collide in the same root.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
const FATGROW_DIR: &str = "FGROWDIR";

/// FATGROW: an upper bound on slots-per-cluster this witness is willing to fill. A 512-byte cluster
/// (what `mkfs.fat` gives the Pi image, and what `GROW.BIN`'s one-cluster assumption already relies
/// on) is 16 slots, so the boundary is 15 creates away. A 32 KiB-cluster card would be 1024, and
/// spending a thousand round trips to prove the same thing is not worth a gate's seconds — above
/// this bound the witness says SKIPPED and why, rather than running long or lying.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
const FATGROW_MAX_SLOTS: usize = 256;

#[cfg(all(target_arch = "aarch64", feature = "witness"))]
fn fatgrow_name(i: usize) -> String {
    alloc::format!("FG{:03}.BIN", i)
}

/// FATGROW: remove the scratch directory and everything in it, if it is there. Best-effort by
/// design — it runs BEFORE the test (to clear a previous boot's crash residue on a persistent card)
/// and AFTER it (as the real teardown, whose success is part of the verdict).
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
fn fatgrow_teardown(fs: &FatFs) -> Result<(), FatError> {
    let (de, _, _) = match fs.locate_in_dir(0, FATGROW_DIR) {
        Ok(t) => t,
        Err(_) => return Ok(()), // not there — nothing to undo
    };
    let dir = de.first_cluster();
    if dir != 0 {
        // Delete every child. `read_dir` includes `.` and `..`; those are the directory's own
        // structure and are freed with it, never unlinked individually.
        for e in fs.read_dir(dir)? {
            let n = e.name();
            if n == "." || n == ".." {
                continue;
            }
            let name = String::from(n);
            if let Ok((_, l, o)) = fs.locate_in_dir(dir, &name) {
                let _ = fs.delete_located(l, o, e.first_cluster());
            }
        }
    }
    fs.remove_dir(0, FATGROW_DIR)?;
    Ok(())
}

/// FATGROW: fill a directory until its last 32-byte slot is taken, then create ONE more entry —
/// the create that, before this arc, was a permanent `-ENOSPC`. Returns the detail string for the
/// witness line.
///
/// What each step is actually proving, in order:
///  1. **the boundary is where we think it is** — the fill creates must NOT grow the chain. If the
///     chain grew early the test would be measuring nothing, so `mid == 1` is asserted, not assumed;
///  2. **the chain grew by exactly one cluster** — not zero (the defect), not two (a double-append);
///  3. **the new entry landed in slot 0 of the new cluster** — the LBA is checked against
///     `cluster_lba(fresh)`, so "it grew" and "the create used the growth" are one claim, not two;
///  4. **the new cluster was ZEROED before it joined the chain** — the rest of its first sector is
///     read back and required to be all `0x00`. This is the classic FAT corruption: an unzeroed
///     directory cluster is read back as garbage entries built out of a freed file's data. It is
///     checked directly rather than inferred, because inferring it is how it gets missed;
///  5. **BOTH FAT copies carry the link** — `fat_entry_copy` per copy, for the tail's forward
///     pointer AND the new cluster's EOC. A one-FAT write is a corrupt volume that reads fine until
///     something consults the mirror;
///  6. **it is on the DISK, not in a cache** — the census re-mounts and re-walks. Every created name
///     must be present exactly once, plus `.` and `..`, and NOTHING else. A garbage entry from an
///     unzeroed cluster, a lost entry from a botched terminator, or a `0x00` written over a live
///     slot would all surface here as a count mismatch;
///  7. **the grown chain frees cleanly** — teardown removes the directory and both its clusters, so
///     the witness leaves the volume exactly as it found it and a leak cannot accumulate per boot.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
fn fatgrow_run(fs: FatFs) -> Result<String, FatError> {
    let slots = (fs.cluster_size() as usize) / 32;
    if slots < 4 || slots > FATGROW_MAX_SLOTS {
        return Err(FatError::Unsupported); // reported as SKIPPED by the caller, with the bound
    }
    // FIXTURESAFE (SR10275): no teardown here. `fatgrow_witness_once` found /FGROWDIR absent on this very mount; that
    // check is the only guard, because `create_dir` does not look for an existing name (it would add a second entry).

    // A fresh subdirectory: one cluster, `.` and `..` in slots 0 and 1.
    let (de, _, _) = fs.create_dir(0, FATGROW_DIR)?;
    let dir = de.first_cluster();
    if dir == 0 {
        return Err(FatError::BadChain);
    }
    let before = fs.chain_clusters(dir)?.len();

    // (1) Fill the remaining slots EXACTLY. `create_in_dir` writes a single 8.3 slot per call.
    let fill = slots - 2;
    for i in 0..fill {
        fs.create_in_dir(dir, &fatgrow_name(i), 0x20)?;
    }
    let mid = fs.chain_clusters(dir)?.len();

    // (2) THE BOUNDARY CREATE — the one this arc exists for.
    let (_, blba, boff) = fs.create_in_dir(dir, &fatgrow_name(fill), 0x20)?;
    let chain = fs.chain_clusters(dir)?;
    if before != 1 || mid != 1 || chain.len() != 2 {
        return Err(FatError::BadChain);
    }
    let (tail, fresh) = (chain[0], chain[1]);

    // (3) The entry landed in slot 0 of the cluster that was just appended.
    if boff != 0 || blba != fs.cluster_lba(fresh) {
        return Err(FatError::BadChain);
    }

    // (4) The new cluster was zeroed before it joined the chain: everything after the one entry we
    //     just wrote into slot 0 must still be 0x00 — including slot 1, the end-of-directory marker.
    let mut sec = [0u8; SECTOR_SIZE];
    fs.rd_sector(blba, &mut sec)?;
    if sec[32..].iter().any(|&b| b != 0) {
        return Err(FatError::BadChain);
    }

    // (5) Both FAT copies: the tail points at `fresh`, and `fresh` is EOC. In BOTH.
    for f in 0..fs.num_fats() {
        if fs.fat_entry_copy(tail, f)? != fresh || !fs.is_eoc(fs.fat_entry_copy(fresh, f)?) {
            return Err(FatError::BadChain);
        }
    }

    // (6) The durability + census pass, on a FRESH mount so nothing in memory can answer for disk.
    let fs2 = crate::fs::battery::mount()?;
    let (de2, _, _) = fs2.locate_in_dir(0, FATGROW_DIR)?;
    let dir2 = de2.first_cluster();
    let entries = fs2.read_dir(dir2)?;
    let mut dots = 0usize;
    let mut found = alloc::vec![false; fill + 1];
    let mut alien = 0usize;
    for e in &entries {
        let n = e.name();
        if n == "." || n == ".." {
            dots += 1;
            continue;
        }
        match (0..=fill).find(|&i| n == fatgrow_name(i).as_str()) {
            Some(i) if !found[i] => found[i] = true,
            _ => alien += 1, // a duplicate, or an entry nobody created (garbage from a stale cluster)
        }
    }
    let missing = found.iter().filter(|&&f| !f).count();
    if dots != 2 || alien != 0 || missing != 0 || entries.len() != fill + 3 {
        return Err(FatError::BadChain);
    }
    // The boundary entry specifically must be findable by name through the ordinary lookup path.
    fs2.locate_in_dir(dir2, &fatgrow_name(fill))?;

    // (7) Teardown, and it must actually work: the grown chain frees like any other.
    fatgrow_teardown(&fs2)?;
    if fs2.locate_in_dir(0, FATGROW_DIR).is_ok() {
        return Err(FatError::BadChain);
    }

    Ok(alloc::format!(
        "cluster={}B slots/clus={} filled={} boundary={} chain {}->{} (tail={} fresh={}) \
         new-cluster-zeroed=yes fats={} agree entries={} re-mounted=yes freed=yes",
        fs.cluster_size(),
        slots,
        fill,
        fatgrow_name(fill),
        before,
        chain.len(),
        tail,
        fresh,
        fs.num_fats(),
        entries.len(),
    ))
}

/// FATGROW: the one-shot witness. Runs once per boot from the storage-ready pass, mutates only its
/// own scratch directory, and leaves the volume byte-equivalent to how it found it.
///
/// Three distinguishable outcomes, on purpose:
///   * `… PASS ::` — the boundary create succeeded and all seven checks in `fatgrow_run` held;
///   * `… SKIPPED — <reason> ::` — no volume, or a geometry outside `FATGROW_MAX_SLOTS`. Never a
///     silent return: a gate that cannot tell "did not run" from "passed" is the failure mode
///     `sdhc_probe_once`'s doc-comment already argues at length;
///   * `… FAIL ::` — a real regression. Spelled to hit `mbench.py`'s DEFAULT_FORBIDS directly.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
pub fn fatgrow_witness_once() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if crate::drivers::block::info().is_none() {
        return; // storage not up yet — the caller retries on the next pass
    }
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // FIXTURESAFE (SR10275): /FGROWDIR is this run's own or the witness SKIPs; a folder of that name already there (the
    // person's, or a stopped run's) is left as it is. Before, it was emptied and removed first.
    // A check that failed is not "absent": it SKIPs too, and a mount that failed runs nothing.
    let vol = crate::fs::battery::mount();
    if vol.as_ref().is_ok_and(|fs| crate::fs::fixture::taken_fat(fs, 0, FATGROW_DIR)) {
        serial_println!(":: FATGROW: -> SKIP reason=folder-exists path=/{} (yours, or left by a stopped run: remove it to run this test) ::", FATGROW_DIR);
        return;
    }
    match vol.and_then(fatgrow_run) {
        Ok(detail) => serial_println!(
            ":: FATGROW: directory chain grew on slot exhaustion — {} PASS ::",
            detail
        ),
        Err(FatError::NoDisk) | Err(FatError::NotFat) => {
            serial_println!(":: FATGROW: SKIPPED — no FAT volume on the boot block device ::")
        }
        Err(FatError::Unsupported) => serial_println!(
            ":: FATGROW: SKIPPED — cluster geometry outside the witness bound ({} slots/cluster max) ::",
            FATGROW_MAX_SLOTS
        ),
        // The two failure flavours are worth telling apart at a glance, and `fat_reason` cannot:
        // it has no `NoSpace` arm and would render the interesting one as "mount failed".
        //   * `NoSpace`  -> the boundary create was REFUSED. That is the original defect back:
        //                   `free_slot_in_dir_chain` stopped growing the chain.
        //   * `BadChain` -> the create succeeded but one of `fatgrow_run`'s seven checks did not
        //                   hold — the chain, the zeroing, the FAT mirror or the census is wrong,
        //                   which is worse than a refusal and must not be confused with one.
        Err(e) => serial_println!(
            ":: FATGROW: directory chain growth on slot exhaustion ({:?}) FAIL ::",
            e
        ),
    }
}

// =========================================================================================
// VFSROUTE (orin 17) — the mounted volume's own block source, appended at the FILE TAIL.
//
// A separate `impl FatFs` block rather than a method beside `source_name`, for the reason the rest
// of this tree gives for tail appends: `fat.rs` is compiled into the knob-off `kernel8.img` and
// `panic::Location` embeds source line numbers, so a method inserted mid-file moves every panic
// site below it. A tail append moves nothing.
//
// WHY IT IS NEEDED. `mount_program_source()` resolves the block handle THE SHELL'S FILE VERBS MUST
// USE (FATVERB's law: a verb and the exec probe bind the same handle), but it hands back a mounted
// `FatFs` and keeps which handle it chose to itself. The shell's `vfs_mount_table()` has to rebuild
// that same volume as a `crate::fs::vfs::FatBackend`, which is parametrized by `BlockSource` — so it
// needs to ASK the mount which source it came from rather than re-deriving the precedence rule at a
// second call site, which is exactly how `read_only` and the shell's write gate drifted apart
// before `BlockSource::write_veto` became the one definition.
// =========================================================================================

impl FatFs {
    /// VFSROUTE: the block source this volume is mounted through. The typed twin of
    /// [`FatFs::source_name`], for a caller that must REBUILD the same mount through another
    /// surface instead of merely printing which one it is.
    pub fn source(&self) -> BlockSource {
        self.source
    }
}

// =========================================================================================
// HOMESOIL (orin 22) — the DEVICE's block count, appended at the FILE TAIL.
//
// Same tail-append reason the two blocks above give: `fat.rs` is compiled into the knob-off
// `kernel8.img` and `panic::Location` embeds source line numbers, so anything inserted mid-file
// moves every panic site below it. A tail append moves nothing.
//
// WHY IT IS NEEDED. Peter's home-soil rule counts matches per DISK, and on the tegra build one disk
// wears two `BlockSource` names: `drivers::block::publish_usb_geometry`'s
// `#[cfg(not(all(target_arch = "aarch64", feature = "baremetal")))]` variant stores the SAME
// `BlockDeviceInfo` into BOTH `BLOCK_DEVICE` (read as `Default`) and USB registry entry 0 (read as
// `Usb`). Without a device-level key the walk would visit that one card twice, count it as two
// disks, and mount it a second time as "home soil" beside itself.
//
// WHY NOT `crate::drivers::block::BlockDeviceId` (its declaration site is the `pub struct
// BlockDeviceId` in `drivers/block.rs`): its FIRST FIELD IS `handle`, and the handle is exactly
// what differs between the two names for the one card — two `BlockDeviceId`s for one device is the
// alias, not a key for it. `crate::fs::bootdisk` therefore keys on `(num_blocks, BS_VolID)`: the
// geometry this function returns, plus the mounted volume's own serial from
// [`FatFs::volume_fingerprint`]. Both are read from the MEDIUM rather than from the registry slot,
// so aliased handles agree by construction.
// =========================================================================================

/// HOMESOIL (orin 22): how many blocks the DEVICE behind this source reports, or `None` when no
/// device is registered on that handle.
///
/// The same registry lookups [`source_present`] and [`volume_serials`] use, in the same order — one
/// vocabulary for "which slot is this source", so a dedupe key and a presence census can never
/// disagree about which device a source names.
pub fn source_blocks(source: BlockSource) -> Option<u64> {
    let dev = match source {
        BlockSource::Default => crate::drivers::block::info(),
        BlockSource::Usb => crate::drivers::block::usb_info(),
        // USBREG: the indexed registry entry. `usb_info()` is entry 0 by definition, so the two
        // arms read the same lookup through the same array and cannot drift apart.
        BlockSource::UsbN(n) => crate::drivers::block::usb_info_ix(n as usize),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::ahci_info_port(p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::nvme_info(),
    };
    dev.map(|d| d.num_blocks)
}

// =========================================================================================
// HOMESOIL (orin 22) — the volume LABEL, as BYTES.
//
// `FatFs::label()` above is the `fdisk`-facing spelling: trimmed, `NO NAME` folded to empty, a
// `String`. A MOUNT POINT cannot be built from it, for two reasons that are not style:
//
//  * it has already thrown away WHICH bytes were there, so `/volumes/<name>` could not report that
//    it had altered any of them; and
//  * it is a `String`, i.e. a length derived from the medium's content. The mount-point builder must
//    never take a length from a card. Both functions below hand back a FIXED `[u8; 11]` — the field
//    is 11 bytes by the FAT specification, the buffer is 11 bytes by the type, and the copy is a
//    `copy_from_slice` over an exactly-11-byte slice, so a truncated, over-long or unterminated
//    field on a hostile card cannot make the copy write past the buffer. There is no length to
//    trust, so there is nothing to get wrong.
//
// WHICH FIELD. A FAT volume can carry the label in two places and formatters disagree about which
// one they update: `BS_VolLab` in the extended BPB (offset 0x2B on FAT12/16, 0x47 on FAT32) and a
// root-directory entry with `ATTR_VOLUME_ID` (0x08) set. `mkfs.fat -n`, `mlabel`, Windows' format
// and macOS all write the ROOT-DIRECTORY entry and most also mirror it into the BPB, while a
// RENAME typically updates only the directory entry. So the directory entry is preferred and the
// BPB is the fallback — see [`FatFs::label_raw`].
// =========================================================================================

impl FatFs {
    /// HOMESOIL: the extended BPB's `BS_VolLab`, exactly as it sits on the medium — 11 bytes, no
    /// trimming, no interpretation. Already a fixed-size field in [`FatFs`] (`vol_label`), read once
    /// at mount from the boot sector.
    pub fn label_raw_bpb(&self) -> [u8; 11] {
        self.vol_label
    }

    /// HOMESOIL: the FIRST root-directory entry carrying `ATTR_VOLUME_ID` (0x08) and NOT the
    /// long-file-name marker (0x0F, which has 0x08 set and is not a label), or `None` when the root
    /// directory has no such entry — the ordinary case on a volume that was never named.
    ///
    /// Walks the root's own sectors through [`FatFs::walk_dir_sectors`], the same reader every other
    /// directory walk uses, and stops at the 0x00 end-of-directory terminator exactly as
    /// [`classify_dir_slot`] does. The label entry is one of the slots that function classifies as
    /// `Skip`, which is why it cannot be found through the entry walkers and needs its own scan.
    ///
    /// A read error yields `None`, and the BPB fallback then applies: a volume whose root directory
    /// cannot be read is not a volume whose label is knowable, and refusing to mount home soil over
    /// an unreadable NAME would be the wrong trade — the name is a convenience, the mount is not.
    pub fn label_raw_rootdir(&self) -> Option<[u8; 11]> {
        let start = match self.kind {
            FatKind::Fat32 => Some(self.root_cluster),
            FatKind::Fat16 => None,
        };
        let mut found: Option<[u8; 11]> = None;
        let r = self.walk_dir_sectors(start, |_lba, sec| {
            let mut i = 0usize;
            while i + 32 <= SECTOR_SIZE {
                let e = &sec[i..i + 32];
                if e[0] == 0x00 {
                    return true; // end of directory — this volume has no label entry
                }
                let attr = e[11];
                if e[0] != 0xE5 && attr & 0x0F != 0x0F && attr & 0x08 != 0 {
                    let mut b = [0u8; 11];
                    // EXACTLY 11 bytes, out of a slice that is exactly 11 bytes long. No length is
                    // read from the medium anywhere on this path.
                    b.copy_from_slice(&e[0..11]);
                    found = Some(b);
                    return true;
                }
                i += 32;
            }
            false
        });
        if r.is_err() {
            return None;
        }
        found
    }

    /// HOMESOIL: the volume's label BYTES — the root-directory `ATTR_VOLUME_ID` entry when the
    /// volume has one, else the BPB's `BS_VolLab`. See the block comment above for why the directory
    /// entry wins.
    ///
    /// ALWAYS 11 bytes. An unnamed volume is not an ABSENCE here: it comes back as 11 spaces, or as
    /// the conventional `NO NAME    ` placeholder — both KNOWN values, which is what lets the caller
    /// say `Untitled` rather than invent something.
    pub fn label_raw(&self) -> [u8; 11] {
        match self.label_raw_rootdir() {
            Some(b) => b,
            None => self.label_raw_bpb(),
        }
    }
}

// =========================================================================================
// CLONEALIAS (orin 24, rmbp-ledger B98) — ONE same-device predicate. Two callers, never a copy.
//
// Tail-appended for the reason the two blocks above give: `fat.rs` is compiled into the knob-off
// `kernel8.img`, `panic::Location` embeds source line numbers, and anything inserted mid-file moves
// every panic site below it.
//
// THE DEFECT THIS CLOSES. `fs::bootdisk::admit` deduped disks on `DiskId = (num_blocks, BS_VolID)`
// — pure CONTENT. Both fields are read from the MEDIUM, which is what makes two handles onto ONE
// card agree; it is also what makes two CLONES agree. A card imaged byte-for-byte from another
// carries the same `BS_VolID` and the same size, so a content key merges two real devices into one,
// hides the second from `/volumes`, and prints a witness claiming — falsely — that one device wore
// two names.
//
// WHERE IDENTITY ACTUALLY LIVES: the ENUMERATOR, never the bytes. `drivers::block` publishes a
// `BlockDeviceInfo` per handle, and two of its fields are registry facts rather than medium facts:
// `slot_id` (the xHCI slot the device enumerated on — a replug lands on a NEW slot, and two live
// devices never share one) and `num_blocks`. Those are the same two fields
// `drivers::block::lookup` resolves an INSTALL-SEL identity by, minus `handle` — and `handle` is
// precisely what differs between the two names for one card, which is why
// `drivers::block::BlockDeviceId` cannot serve as the key.
//
// THE SLOT-0 GUARD IS NOT AN EDGE CASE, IT IS THE PI. `register_sd`, `register_sdhc` and
// `register_tegra_sd` all stamp `slot_id: 0`, the xHCI "no slot" sentinel: a card that never
// enumerated on a bus has no enumerator identity at all. Two zero-slot sources are therefore never
// PROVEN to be one device, and this predicate says so by refusing first, before any comparison.
// =========================================================================================

use crate::drivers::block::BlockDeviceInfo;

/// CLONEALIAS: the block REGISTRY's own record for the device behind this source, or `None` when no
/// device is registered on that handle.
///
/// The same lookups, in the same order, that [`source_present`], [`source_blocks`] and
/// [`volume_serials`] use — one vocabulary for "which slot is this source", so a dedupe, a presence
/// census and an identity check can never disagree about which device a source names.
pub fn source_device(source: BlockSource) -> Option<BlockDeviceInfo> {
    match source {
        BlockSource::Default => crate::drivers::block::info(),
        BlockSource::Usb => crate::drivers::block::usb_info(),
        // USBREG: the indexed registry entry. `usb_info()` is entry 0 by definition, so the two
        // arms read the same lookup through the same array and cannot drift apart.
        BlockSource::UsbN(n) => crate::drivers::block::usb_info_ix(n as usize),
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => crate::drivers::block::sdhc_info(),
        #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
        BlockSource::SdMmc => crate::drivers::block::tegra_sd_info(), #[cfg(all(target_arch = "x86_64", feature = "ahci"))] BlockSource::Ahci(p) => crate::drivers::block::ahci_info_port(p), #[cfg(all(target_arch = "x86_64", feature = "nvme"))] BlockSource::Nvme => crate::drivers::block::nvme_info(),
    }
}

/// CLONEALIAS: do these two registry records name the SAME PHYSICAL DEVICE, published twice?
///
/// `true` only when the enumerator PROVES it: a LIVE slot (non-zero — see the block comment above
/// for why zero is a refusal rather than a match), the SAME slot on both sides, and the same
/// `num_blocks` to close the residual slot-id-reuse window (a freed slot handed to some other,
/// differently sized device will not match).
///
/// It is deliberately a proof of SAMENESS and never a proof of difference: `false` means "not
/// proven the same", which is the safe direction for both callers. `fs::bootdisk::admit` mounts
/// BOTH sources on `false` and says `aliased=ambiguous` on the wire rather than silently dropping
/// a disk; `video::prtscr::usb_backed` declines to call a mount hot-unpluggable on `false` rather
/// than refusing a capture.
///
/// Named cases:
///  * **Pi** — the microSD holds the global handle with the `slot_id: 0` sentinel while a USB stick
///    holds the USB handle. The `slot_id != 0` clause fails FIRST, so the answer is `false`
///    explicitly, by the guard, not incidentally by a slot mismatch that a future sentinel change
///    could invert (pi 7's caveat on `prtscr.rs`, now a guard). With NO microSD registered, the
///    stick is published into BOTH handles with its own LIVE non-zero slot, and live-slot equality
///    dedupes it correctly.
///  * **x86** — `publish_usb_geometry` claims the global handle as well as the dedicated one, so
///    one card is reachable under two names with the same live slot and the same size: `true`,
///    unchanged from the comparison this replaced.
pub fn same_device(a: &BlockDeviceInfo, b: &BlockDeviceInfo) -> bool {
    a.slot_id != 0 && a.slot_id == b.slot_id && a.num_blocks == b.num_blocks
}

// =========================================================================================
// AHCIBOOT (rmbp-ledger B89, second rung) — the SATA disks as a FAT BlockSource.
//
// APPENDED AT THE FILE TAIL, and every change above is a LINE-NEUTRAL fold onto an existing line,
// for the reason LAWS §5 states: `panic::Location` embeds source line numbers, so a line inserted
// mid-file moves every panic site below it in the knob-OFF image. Nothing here moves anything.
//
// `BlockSource::Ahci(p)` carries the HBA PORT — the same number `drivers::block::BlockHandle::Ahci`
// carries — so `handle_of` / `source_of` is a lossless bijection. That is the ONE structural
// difference from `UsbN(n)`, whose number is a registry index the handle cannot carry, and it is why
// a SATA volume's `PartitionRange` and its `mbr_census` line name the right disk rather than the
// right handle-with-the-index-dropped.
//
// Read-only is not stated here. It is the block layer's answer, forwarded: `write_block_ahci`
// refuses in every cfg, and `drivers/ahci.rs` compiles exactly two ATA opcodes — IDENTIFY DEVICE
// (0xEC) and READ DMA EXT (0x25). There is no write ladder for this source to descend.

/// AHCIBOOT: `ahci0` … `ahci31` — the HBA port, which is the only thing that separates two SATA
/// disks by a name a person can read. A `&'static str` table rather than a formatted string because
/// this function's contract is `&'static str` and an allocation in a witness path is a boot hazard;
/// the table is indexed by the SAME number the source carries and covers every port `drivers::ahci`
/// can enumerate (`MAX_PORTS` = 32). An out-of-range port renders as `ahci?` instead of panicking —
/// a witness must never be the thing that stops a boot. Spelled exactly as `mbr_census` spells the
/// handle's family (`ahci`), for the one-vocabulary reason the `sdhc` arm gives.
#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
fn ahci_source_name(p: u8) -> &'static str {
    const NAMES: [&str; 32] = [
        "ahci0", "ahci1", "ahci2", "ahci3", "ahci4", "ahci5", "ahci6", "ahci7",
        "ahci8", "ahci9", "ahci10", "ahci11", "ahci12", "ahci13", "ahci14", "ahci15",
        "ahci16", "ahci17", "ahci18", "ahci19", "ahci20", "ahci21", "ahci22", "ahci23",
        "ahci24", "ahci25", "ahci26", "ahci27", "ahci28", "ahci29", "ahci30", "ahci31",
    ];
    NAMES.get(p as usize).copied().unwrap_or("ahci?")
}

/// AHCIBOOT: the SATA disk's standing write refusal, as [`BlockSource::write_veto`] reports it.
#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
const AHCI_VETO: &str = "the volume rides an internal SATA disk, which is mounted READ-ONLY \u{2014} \
                         the block layer refuses every write to it and this image compiles no ATA \
                         write opcode at all (AHCI / AHCIBOOT)";

/// AHCIBOOT: append every LIVE SATA disk to a [`live_sources`] list, in registry-index order.
///
/// Appended at the END, never interleaved, for USBREG's reason one controller over: a machine with
/// no SATA disk — every Pi, every Jetson, every x86 leg with the knob off — gets a list that is
/// byte-for-byte the list it got before this arc, so no capture and no doc that reads the walk's
/// order has to change. And because `fs::bootdisk` picks root by FIRST-FOUND among the disks
/// carrying this kernel, appending is also what guarantees a SATA volume cannot take `/` away from
/// the medium the machine actually booted: the USB/global rungs are still asked first. A SATA disk
/// becomes root only when nothing earlier in the list carries this kernel at all — which is exactly
/// the "installed on and booting from the internal disk" case B89 is aiming at.
///
/// A no-op on every build without the handle, so the call site above compiles to nothing there.
#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
fn push_ahci_sources(out: &mut alloc::vec::Vec<BlockSource>) {
    for ix in 0..crate::drivers::block::MAX_AHCI_DISKS {
        if let Some(port) = crate::drivers::block::ahci_port_at(ix) {
            out.push(BlockSource::Ahci(port));
        }
    }
}

/// No SATA handle in this image, so there is nothing to append. Byte-identical to pre-AHCIBOOT.
#[cfg(not(all(target_arch = "x86_64", feature = "ahci")))]
#[inline(always)]
fn push_ahci_sources(_out: &mut alloc::vec::Vec<BlockSource>) {}

// =========================================================================================
// FAT32SHAPE (SO49, orin-ledger A73) — a FAT32 volume is FAT32 by the SHAPE of its BPB, and the
// cluster count only separates FAT12 from FAT16 underneath that.
//
// Tail-appended for the reason every block above it is: `fat.rs` is compiled into the knob-off
// `kernel8.img`, `panic::Location` embeds source line numbers, and anything inserted mid-file moves
// every panic site below it. The ONE mid-file edit this closes with is line-neutral by construction
// — a condition folded onto the existing `let kind = if …` line, nothing added, nothing removed.
//
// THE DEFECT THIS CLOSES, measured on the Orin bench (`capture/line-acm0/orin.log`, the boot whose
// mount line is `[vfs] volume mounted /volumes/________ source=global rw=yes
// label_raw=0002000000010006000000 ::`). MBR slot 1 of the boot card, partition type 0x0c (FAT32
// LBA), was mounted as FAT16:
//
//   :: PART: fat mounted from MBR slot 1 — extent LBA 2048..262112 (260064 sectors), FAT16
//      vol@LBA2048 volsec=260064 bps=512 spc=8 nfat=2 fatsz=256sec reserved=32 fat@LBA2080
//      data@LBA2592 clusters=32440 rootdir@LBA2592 (0sec) ::
//
// Read that line against the FAT specification and it refutes its own verdict twice. `reserved=32`
// is the FAT32 reserved-region size (FAT16 uses 1), and `rootdir@… (0sec)` means `BPB_RootEntCnt`
// is ZERO — **a FAT16 volume always has a fixed root directory and therefore a non-zero entry
// count**, and its `BPB_FATSz16` is always non-zero too. This volume has neither. It is a small
// FAT32 volume: 32440 clusters, under the 65525 the Microsoft spec's cluster-count rule uses as the
// FAT16/FAT32 boundary, so the rule — applied literally and alone — called it FAT16.
//
// EVERY FAT32-vs-FAT16 branch downstream then read the wrong field of the same sector:
//   * `BS_VolLab` at 0x2B instead of 0x47. The 11 bytes at 0x2B of a FAT32 boot sector are the high
//     byte of `BPB_FSVer`, then `BPB_RootClus` (2), `BPB_FSInfo` (1), `BPB_BkBootSec` (6), then two
//     bytes of `BPB_Reserved` — little-endian, that is exactly
//     `00 02 00 00 00 01 00 06 00 00 00`, which is the `label_raw=` on the wire, byte for byte.
//     The garbled label was never a label; it was four other BPB fields.
//   * `BS_VolID` at 0x27 instead of 0x43 — the UNAFS.ATR binding fingerprint.
//   * `root_cluster` forced to 0 and the root directory placed at the FAT16 fixed region, which on
//     this volume is zero sectors long, so the root directory could not be walked at all — which is
//     why `label_raw_rootdir()` found no `ATTR_VOLUME_ID` entry and fell back to the BPB.
//   * FAT entries read 2 bytes wide instead of 4, and the EOC/bad-cluster masks taken at 16 bits.
//
// THE RULE. `BPB_FATSz16 == 0` (so the FAT size had to come from `BPB_FATSz32`) together with
// `BPB_RootEntCnt == 0` (so there is no fixed root directory) is the structural signature of a
// FAT32 BPB, and no conforming FAT12 or FAT16 volume can present it. It is what Linux's `fs/fat`
// keys on, and it is decidable from three fields that are already parsed above. The cluster count
// keeps its whole job everywhere else: under a BPB that is NOT FAT32-shaped it still separates
// FAT12 (refused) from FAT16, exactly as before.
//
// WHAT CANNOT REGRESS, and why it is a property rather than a hope: the new arm fires ONLY where
// `fat_sz16 == 0 && root_ent_cnt == 0`. A FAT16 volume has both non-zero by definition, so it
// cannot reach the arm; a FAT32 volume with >= 65525 clusters — every ordinary one, including every
// x86 and Pi bench stick and every QEMU image — was already classified `Fat32` by the cluster count
// and is classified `Fat32` by the shape, the same answer down a shorter road. The only volumes
// whose classification MOVES are the ones that were provably being read through the wrong offsets.
//
// Asserted live, on this predicate, in `fs::bootdisk::homesoil_selftest` leg 8 — with the bench's
// own BPB numbers as the case that must pass and a real FAT16 BPB as the control that must not.
// =========================================================================================

/// FAT32SHAPE (SO49): is this BPB structurally a FAT32 BPB?
///
/// `BPB_FATSz16 == 0` forces the FAT size to come from `BPB_FATSz32`, and `BPB_RootEntCnt == 0`
/// says there is no fixed root directory. Both are true of every FAT32 volume and neither can be
/// true of a conforming FAT12 or FAT16 one, whose FAT size and root-entry count are both non-zero
/// by definition. `fat_sz32 != 0` is asked as well so a wholly zeroed BPB — which satisfies the
/// other two vacuously — is not admitted here; `mount_at` refuses it a few lines later anyway, and
/// a predicate that answers "FAT32" about a sector of zeros would be wrong even so.
///
/// The ONE site that decides FAT type calls this, and so does the fixture that proves it. There is
/// no second copy of the rule to drift.
pub fn fat32_by_shape(fat_sz16: u32, fat_sz32: u32, root_ent_cnt: u32) -> bool {
    fat_sz16 == 0 && fat_sz32 != 0 && root_ent_cnt == 0
}

// =========================================================================================
// §FATLFN (2026-09-22, R60) — THE VFAT LONG-NAME **WRITE** PATH: the exact inverse of PI-FS-3's
// read half, and nothing else.
//
// WHY IT EXISTS. Peter, R60: a screenshot lands on the Desktop like a Mac's. SCRSHOT-DESKTOP moved
// the folder and stopped at the NAME — `Screenshot 2026-09-22 at 17.31.02.png` is thirty-six
// characters with two spaces and three dots, and every one of those separators is illegal in an 8.3
// short name, so `format_83` refused it and the capture was called `MMDDHHMM.PNG`. That was not a
// naming preference; it was a missing driver feature, stated as one at the old `APPS_DIR` comment
// and in `docs/dev/OS/08_VIDEO/screenshot.md` §13. §13 is the specification this block implements.
//
// THE READ HALF IS THE SPEC, AND IT IS NOT TOUCHED. `LfnBuf` (:373) accumulates the 0x0F-attribute
// component slots that physically PRECEDE a short entry, requires them contiguous and descending
// N..1 with one shared checksum, and validates that checksum against the short entry's 11 name
// bytes (`lfn_checksum`, :357). Everything below is written so that `LfnBuf` — unchanged, byte for
// byte — accepts it. That is the whole correctness argument: the writer is not a second reading of
// the Microsoft spec, it is the pre-image of the reader this tree already ships and already flies.
//
// THE FOUR PIECES §13 NAMES, in the order they run:
//   1. **The units.** `lfn_units` encodes the name UTF-16LE and REFUSES rather than silently mutating
//      (see its doc — a driver that strips a trailing dot creates a file the caller cannot find).
//   2. **The alias.** `lfn_short_alias` mints the `NAME~n` short field, and the `~n` is chosen by
//      LOOKUP against the directory — never by guess, never by counting entries.
//   3. **The run.** `free_run_in_dir` finds n+1 CONTIGUOUS free slots across sector and cluster
//      boundaries; `free_run_or_grow` appends clusters when no such run exists. The FAT16 fixed root
//      cannot grow and says so — see `free_run_or_grow`'s doc, that `NoSpace` is the format's.
//   4. **The order.** `write_lfn_run` writes the component slots BEFORE the short entry, grouped per
//      sector, with the short entry's sector LAST. A cut mid-write therefore leaves ORPHAN COMPONENT
//      SLOTS — which every VFAT reader, including this file's own, discards on the checksum — and
//      never a short entry whose name slots are half-written. Proven, not asserted: `torn_after`
//      stops the writer after k slots and the fixture re-reads the directory.
//
// WHAT IS NOT HERE, STATED SO IT IS NOT MISTAKEN FOR DONE:
//   * **DELETE did not reclaim the component slots** — CLOSED by §LFN2 (B182, file tail):
//     `mark_dir_deleted` now tombstones the run with the short entry, the short entry's sector first.
//     Before it the run stayed live: SAFE — an orphan run is discarded by `LfnBuf` the moment the next
//     short entry's checksum disagrees, and a fresh run's `LAST_LONG_ENTRY` slot calls `reset()` —
//     but it WASTED slots until the directory was rewritten. It was ledgered (rmbp-ledger B173) rather
//     than done here because it is a change to the delete path, which was not FATLFN's.
//   * **RENAME did not rewrite the run** — CLOSED by §LFN2 (B182): `rename_entry` rewrote the 11-byte
//     short field, which changes the checksum the preceding run was stamped with, so the long name
//     silently fell away. It now writes a new run (or retires the old one for an 8.3 name).
// =========================================================================================

/// FATLFN: the VFAT component-slot attribute (`ATTR_LONG_NAME` = READ_ONLY|HIDDEN|SYSTEM|VOLUME_ID).
const LFN_ATTR: u8 = 0x0F;
/// FATLFN: `LAST_LONG_ENTRY` — or'd into the ordinal of the component written FIRST (the highest one).
const LFN_LAST: u8 = 0x40;
/// FATLFN: UTF-16 code units per component slot — 5 at offset 1, 6 at offset 14, 2 at offset 28.
const LFN_UNITS_PER_SLOT: usize = 13;
/// FATLFN: the VFAT cap. 255 units is 20 slots (`LfnBuf::units` is sized `20 * 13` and `push`
/// poisons the run on an ordinal above 20), so this driver cannot write a name its reader refuses.
const LFN_MAX_SLOTS: usize = 20;

/// FATLFN: the three disjoint spans a component slot stores its 13 UTF-16 units in. The SAME table
/// `LfnBuf::push` reads them back through — one definition would be better still, but `push` is the
/// read half and this arc does not touch it, so the table is duplicated with this note instead of
/// the read path being edited. A divergence here is caught immediately: the fixture's readback
/// decodes through `push`, so a wrong offset produces a wrong name, not a silent pass.
const LFN_SLOT_OFFS: [usize; LFN_UNITS_PER_SLOT] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// FATLFN: encode `name` as the UTF-16 code units a VFAT component run carries, or `None` when it is
/// not a legal long name.
///
/// **It refuses; it does not repair.** Windows strips leading/trailing spaces and trailing dots when
/// it mints a long name. This driver will not: a create that silently stores a name other than the
/// one it was handed produces a file the caller cannot find again, and every caller in this tree
/// (`prtscr`'s no-overwrite ladder above all) asks `locate_in_dir` for the name it is about to
/// create and takes `NotFound` as permission. So `"a.txt "` is `Unsupported`, loudly, at the create.
///
/// The refused set, and why each: the six characters a long name may not contain per the FAT spec
/// (`" * / : < > ? \ |`) plus control bytes; a name that is empty, all dots, or longer than the
/// 255-unit cap; a leading or trailing space; a trailing dot. `+ , ; = [ ]` are LEGAL in a long name
/// (they are illegal only in the 8.3 SHORT field, which is why `to_upper_83` rejects them and the
/// alias minter maps them to `_`), and that asymmetry is the whole reason the alias exists.
fn lfn_units(name: &str) -> Option<alloc::vec::Vec<u16>> {
    if name.is_empty() || name.starts_with(' ') || name.ends_with(' ') || name.ends_with('.') {
        return None;
    }
    if name.chars().all(|c| c == '.') {
        return None;
    }
    for c in name.chars() {
        if (c as u32) < 0x20 || matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|') {
            return None;
        }
    }
    let units: alloc::vec::Vec<u16> = name.encode_utf16().collect();
    if units.is_empty() || units.len() > LFN_MAX_SLOTS * LFN_UNITS_PER_SLOT {
        return None;
    }
    Some(units)
}

/// FATLFN: how many component slots a run of `units` code units needs — `ceil(len / 13)`.
///
/// A name whose length is an exact multiple of 13 gets NO `0x0000` terminator, because there is no
/// unit left to put one in, and that is correct rather than a corner: `LfnBuf::decode_into` stops at
/// `max_ord * 13` when it finds no NUL, which is exactly the length. Anything shorter gets the NUL
/// and then `0xFFFF` padding, which is what `decode_into`'s "trailing 0xFFFF sits beyond it" means.
fn lfn_slot_count(units: &[u16]) -> usize {
    (units.len() + LFN_UNITS_PER_SLOT - 1) / LFN_UNITS_PER_SLOT
}

/// FATLFN: classify ONE 32-byte directory slot **with the long-name accumulator threaded through it**
/// — the single per-slot rule `scan_dir_sector` (the read walker) and `locate_in_dir_sectors` (the
/// write-side locator) both run.
///
/// It is a pure MOVE of what `scan_dir_sector` already did, made callable so the locator stops being
/// a second, long-name-blind implementation of the same walk. The sequence is PI-FS-3's and is
/// unchanged: `0x00` ends the directory; `0xE5` (deleted — including a deleted component) resets any
/// run; an `attr & 0x0F == 0x0F` slot is a component and feeds `push`; a volume label resets; and a
/// real short entry CONSUMES the run via `attach`, which validates the checksum against these same
/// 11 name bytes and otherwise leaves the entry on its 8.3 name.
fn classify_dir_slot_lfn(e: &[u8], lfn: &mut LfnBuf) -> DirSlot {
    match e[0] {
        0x00 => return DirSlot::End,
        0xE5 => {
            lfn.reset();
            return DirSlot::Skip;
        }
        _ => {}
    }
    let attr = e[11];
    if attr & 0x0F == 0x0F {
        lfn.push(e);
        return DirSlot::Skip;
    }
    if attr & 0x08 != 0 {
        lfn.reset(); // volume label — not a name, breaks a run
        return DirSlot::Skip;
    }
    match classify_dir_slot(e) {
        DirSlot::Entry(mut de) => {
            let mut short11 = [0u8; 11];
            short11.copy_from_slice(&e[0..11]);
            lfn.attach(&short11, &mut de);
            DirSlot::Entry(de)
        }
        other => {
            lfn.reset();
            other
        }
    }
}

impl FatFs {
    /// FATLFN: how the directory named by `first_cluster` is enumerated — `None` is the FAT16 fixed
    /// root (a flat sector run that cannot grow), `Some(c)` a cluster chain. The same mapping
    /// `find_free_root_slot` and `find_located` make, in one place, so the run allocator and the
    /// locator cannot disagree about which region a create is landing in.
    fn dir_start(&self, first_cluster: u32) -> Option<u32> {
        match (first_cluster, self.kind) {
            (0, _) if self.top != 0 => Some(self.top),
            (0, FatKind::Fat32) => Some(self.root_cluster),
            (0, FatKind::Fat16) => None,
            (c, _) => Some(c),
        }
    }

    /// FATLFN piece 2 — **the short-name ALIAS**, and the `~n` is MEASURED, never guessed.
    ///
    /// The basis, per the Microsoft spec's lossy conversion: upper-case; spaces and embedded dots
    /// dropped; any byte `to_upper_83` refuses (and any non-ASCII) replaced by `_`; the extension
    /// taken from the LAST dot and truncated to 3; the base truncated to `8 - (1 + digits(n))` to
    /// leave room for `~n`. An empty basis becomes `_`, so a name made entirely of illegal bytes
    /// still gets a well-formed alias rather than an empty name field.
    ///
    /// **The tail is chosen by LOOKUP.** Each candidate is put to `locate_in_dir`, and only a
    /// `NotFound` takes it. Counting entries, or trusting `~1` because the directory "looks empty",
    /// is how two files end up sharing a short field — and a short field is what the checksum in
    /// every component slot is computed over, so a collision does not merely duplicate a name, it
    /// makes one file's long-name run validate against the other's short entry. Bounded at 999:
    /// beyond that the numeric tail costs more base characters than the spec's hint-and-hash scheme
    /// would, and a directory with a thousand same-basis names is a `NoSpace` this driver is content
    /// to return rather than grow a second algorithm for.
    ///
    /// Returns the alias as TEXT (the spelling `locate_in_dir` and `eq_name` speak) and as the
    /// 11-byte on-disk field, derived from the text by `format_83` so the two cannot drift.
    fn lfn_short_alias(&self, first_cluster: u32, long: &str) -> Result<(String, [u8; 11]), FatError> {
        // The extension: after the LAST dot, if that dot is not the first character.
        let ext_src = match long.rfind('.') {
            Some(i) if i > 0 => &long[i + 1..],
            _ => "",
        };
        let base_src = match long.rfind('.') {
            Some(i) if i > 0 => &long[..i],
            _ => long,
        };
        let mut ext = String::new();
        for b in ext_src.bytes() {
            if ext.len() == 3 {
                break;
            }
            if b == b' ' || b == b'.' {
                continue;
            }
            ext.push(to_upper_83(b).unwrap_or(b'_') as char);
        }
        let mut basis = String::new();
        for b in base_src.bytes() {
            if basis.len() == 8 {
                break;
            }
            if b == b' ' || b == b'.' {
                continue; // spaces and embedded dots are DROPPED, not mapped — the spec's rule
            }
            basis.push(to_upper_83(b).unwrap_or(b'_') as char);
        }
        if basis.is_empty() {
            basis.push('_');
        }
        for n in 1u32..=999 {
            let tail = alloc::format!("~{}", n);
            let keep = 8 - tail.len();
            let head: String = basis.chars().take(keep).collect();
            let cand = if ext.is_empty() {
                alloc::format!("{}{}", head, tail)
            } else {
                alloc::format!("{}{}.{}", head, tail, ext)
            };
            // `format_83` is the ONE formatter; if it refuses our own candidate the basis logic above
            // is wrong and we must not write a field the reader will read back as something else.
            let raw = format_83(&cand).ok_or(FatError::Unsupported)?;
            match self.locate_in_dir(first_cluster, &cand) {
                Err(FatError::NotFound) => return Ok((cand, raw)),
                Ok(_) => continue,
                Err(e) => return Err(e), // a real I/O fault: never answered by picking another name
            }
        }
        Err(FatError::NoSpace)
    }

    /// FATLFN piece 3 — the first CONTIGUOUS run of `need` free 32-byte slots in this directory.
    ///
    /// Free is what `free_slot_in_dir_sectors` already means by it: a slot whose first byte is `0x00`
    /// (the end-of-directory terminator, and every slot after it) or `0xE5` (a tombstone). The run
    /// may cross sector AND cluster boundaries, because `walk_dir_sectors` enumerates the chain IN
    /// DIRECTORY ORDER — consecutive in that walk is exactly what "contiguous" means to a reader,
    /// and a 255-character name needs 21 slots where a 512-byte sector holds 16, so a run that could
    /// not cross a boundary would be unable to write the names this arc exists for.
    ///
    /// Any live slot RESETS the run: a component run with a live entry in the middle of it is not a
    /// run, and writing one would make `LfnBuf` poison the sequence (non-descending ordinal) and the
    /// name vanish. `NoSpace` when the directory holds no such run — `free_run_or_grow` is the half
    /// that then appends clusters.
    fn free_run_in_dir(
        &self,
        start: Option<u32>,
        need: usize,
    ) -> Result<alloc::vec::Vec<(u64, usize)>, FatError> {
        let mut run: alloc::vec::Vec<(u64, usize)> = alloc::vec::Vec::new();
        self.walk_dir_sectors(start, |lba, sec| {
            for i in 0..(SECTOR_SIZE / 32) {
                let b0 = sec[i * 32];
                if b0 == 0x00 || b0 == 0xE5 {
                    run.push((lba, i * 32));
                    if run.len() == need {
                        return true;
                    }
                } else {
                    run.clear();
                }
            }
            false
        })?;
        if run.len() == need {
            Ok(run)
        } else {
            Err(FatError::NoSpace)
        }
    }

    /// FATLFN piece 3, the growing half — `free_run_in_dir`, and when there is no such run, APPEND
    /// clusters until there is.
    ///
    /// **The FAT16 fixed root refuses, and the refusal is the FORMAT's, not this driver's.** A FAT16
    /// root is a fixed region sized at format time by `BPB_RootEntCnt`, sitting before the data area
    /// with no FAT entry of its own and nowhere to grow into — exactly what `find_free_root_slot`'s
    /// doc already says about the single-slot case. So `start == None` returns `NoSpace` immediately
    /// rather than calling `grow_dir_chain` on a region that has no chain. A FAT32 root IS a cluster
    /// chain (`BPB_RootClus`) and grows like any other directory; a subdirectory on EITHER variant is
    /// a chain and grows. This is the same asymmetry FATGROW documented, reached by the same code.
    ///
    /// Growth is bounded and RE-SCANS rather than assuming: `grow_dir_chain` hands back a freshly
    /// zeroed cluster whose slots are free by construction, but the run may legitimately start in the
    /// trailing free slots of the OLD tail and continue into the new cluster, so the scan is the thing
    /// that decides where the run is. One growth cannot always suffice — a 21-slot run needs two
    /// clusters on a 512-byte-cluster volume — hence the `need / slots_per_clus + 2` bound, which is
    /// the smallest number that can always succeed and never loops on a volume that is simply full
    /// (`grow_dir_chain` returns `NoSpace`, and that propagates out of here untouched).
    fn free_run_or_grow(
        &self,
        start: Option<u32>,
        need: usize,
    ) -> Result<alloc::vec::Vec<(u64, usize)>, FatError> {
        match self.free_run_in_dir(start, need) {
            Err(FatError::NoSpace) => {}
            other => return other,
        }
        let Some(chain) = start else {
            return Err(FatError::NoSpace); // FAT16 fixed root — see the doc above
        };
        let slots_per_clus = self.sec_per_clus as usize * SECTOR_SIZE / 32;
        let grows = need / slots_per_clus.max(1) + 2;
        for _ in 0..grows {
            self.grow_dir_chain(chain)?;
            match self.free_run_in_dir(start, need) {
                Err(FatError::NoSpace) => continue,
                other => return other,
            }
        }
        Err(FatError::NoSpace)
    }

    /// FATLFN pieces 1 and 4 — materialize the run and write it **in the crash-safe order**.
    ///
    /// The payload first, all of it, in memory: `slots` component slots in the order they go on disk
    /// (ordinal `n` FIRST, with `LAST_LONG_ENTRY` set, descending to ordinal 1), then the short entry.
    /// Component slot `p` carries ordinal `n - p`, so its 13 units start at `(ord - 1) * 13` — the
    /// same arithmetic `LfnBuf::push` uses to put them back.
    ///
    /// **THE ORDER, which is the whole crash argument.** The run is written SECTOR BY SECTOR in
    /// directory order, so the sector holding the short entry — always the last slot of the run — is
    /// written LAST. Three states are therefore possible at any instant:
    ///   * nothing written — the directory is exactly as it was, the slots are still `0x00`/`0xE5`;
    ///   * some component sectors written, the short entry's not — the directory holds an ORPHAN RUN.
    ///     `LfnBuf` accumulates it and then discards it, because the next short entry's checksum
    ///     cannot match (and if the run sits before the `0x00` terminator, as it does when the create
    ///     was appending, the walk ends before any short entry is reached at all). A reader sees the
    ///     directory it saw before; the cost is wasted slots, which `free_run_in_dir` reclaims the
    ///     moment they are `0x00`, or a rewrite reclaims when they are not;
    ///   * everything written — the entry exists, complete, with its name.
    /// What CANNOT happen is a short entry with a half-written run, which is the state that would
    /// mislabel a file: the short entry is the last thing written, and one sector write is atomic at
    /// the medium. Note the component slots and the short entry may share ONE sector (four slots in a
    /// 16-slot sector is the ordinary screenshot case) — then there is a single write and the
    /// intermediate state does not exist at all, which is strictly stronger.
    ///
    /// `torn_after` is the FIXTURE's cut. `Some(k)` writes exactly the first `k` component slots and
    /// stops, returning `Io` — the simulated boot cut, driven through THIS writer rather than a
    /// second copy of it, so what the fixture proves is what production does. `None` in every real
    /// caller; the parameter is named at all three create sites so nobody adds a fourth that forgets.
    #[allow(clippy::too_many_arguments)]
    fn write_lfn_run(
        &self,
        run: &[(u64, usize)],
        units: &[u16],
        slots: usize,
        raw: &[u8; 11],
        attr: u8,
        cksum: u8,
        torn_after: Option<usize>, tmpl: Option<&[u8; 32]>, retire: Option<(u64, usize)>, // R15 (MOVEWIN): `retire` = a relocating rename's OLD short entry, retired in the SAME write as the new short entry when both share that sector. LFN2: `Some` = a RENAME's old short entry, carried whole (attr is passed separately; cluster, size, NTRes and every timestamp are KEPT) under the new name
    ) -> Result<(), FatError> {
        let mut payload: alloc::vec::Vec<[u8; 32]> = alloc::vec::Vec::with_capacity(run.len());
        for p in 0..slots {
            let ord = slots - p; // on-disk order is REVERSE: the highest ordinal is written first
            let mut e = [0u8; 32];
            e[0] = ord as u8 | if p == 0 { LFN_LAST } else { 0 };
            e[11] = LFN_ATTR;
            e[12] = 0; // LDIR_Type — 0 means "a name component", the only value the spec defines
            e[13] = cksum;
            // LDIR_FstClusLO @26 stays 0: a component slot names no cluster, and a non-zero value
            // here is how a legacy scandisk decides the directory is damaged.
            let base = (ord - 1) * LFN_UNITS_PER_SLOT;
            for (k, &o) in LFN_SLOT_OFFS.iter().enumerate() {
                let u = match base + k {
                    i if i < units.len() => units[i],
                    i if i == units.len() => 0x0000, // the NUL terminator, when there is room for it
                    _ => 0xFFFF,                     // pad — what `decode_into` steps over
                };
                e[o..o + 2].copy_from_slice(&u.to_le_bytes());
            }
            payload.push(e);
        }
        // The short entry, byte-for-byte what `create_in_root`'s own slot write produces: the 11-byte
        // field, the attribute with the volume-label bit cleared, JD17's last-write stamp, zeros
        // elsewhere (first cluster hi@20 lo@26 = 0, size@28 = 0).
        let mut s = tmpl.copied().unwrap_or([0u8; 32]); // LFN2: a create starts from zeros exactly as before; a rename from the entry it renames
        s[0..11].copy_from_slice(raw);
        s[11] = attr & !0x08;
        let (mt, md) = if tmpl.is_some() { (u16le(&s, 22), u16le(&s, 24)) } else { crate::clock::fat_stamp() }; // LFN2: a rename preserves the last-write stamp (JD17's rule for rename/move)
        s[22..24].copy_from_slice(&mt.to_le_bytes());
        s[24..26].copy_from_slice(&md.to_le_bytes());
        payload.push(s);

        let upto = match torn_after {
            Some(k) => core::cmp::min(k, slots),
            None => run.len(),
        };
        let mut i = 0usize;
        while i < upto {
            let lba = run[i].0;
            let mut j = i;
            while j < upto && run[j].0 == lba {
                j += 1;
            }
            // F3-M2: one sector RMW per sector under DIR_MUTATION, exactly as the 8.3 twins do — the
            // free-run SCAN stayed outside the lock, per the `with_dir_lock` span rule.
            with_dir_lock_src(self.source, "create_lfn_in_dir", || {
                let mut buf = [0u8; SECTOR_SIZE];
                self.rd_sector(lba, &mut buf)?; if tmpl.is_none() && (i..j).any(|k| buf[run[k].1] != 0x00 && buf[run[k].1] != 0xE5) { return Err(FatError::Stale); } // R14: a create's scanned slots must still be free (a rename's hold checks its own); a Stale in a later sector leaves orphan components in an earlier one, as a cut does
                for k in i..j {
                    let off = run[k].1;
                    buf[off..off + 32].copy_from_slice(&payload[k]);
                } let tr = match retire { Some((rl, ro)) if rl == lba && j == run.len() && upto == run.len() => lfn_retire_in_sector(&mut buf, ro, None), _ => None }; // R15 (MOVEWIN): the old short entry 0xE5 in the new short entry's write
                self.wr_sector(lba, &buf).map(|_| tr)
            }).map(|t| if let Some(t) = t { self.lfn_retire_prior(lba, Some(t)) })?;
            i = j;
        }
        if upto < run.len() {
            return Err(FatError::Io); // the fixture's simulated cut — orphan slots, no short entry
        }
        Ok(())
    }

    /// FATLFN — **create `name` in the directory at `first_cluster` (`0` = the volume root) as a VFAT
    /// long name**: the component run, the `~n` alias, and the short entry, in that order.
    ///
    /// Reached from `create_in_root` and `create_in_dir` when `format_83` refuses the name, so an
    /// 8.3-clean name never comes here and those two bodies are byte-for-byte what they were. The
    /// caller must have confirmed the name is absent — this does not de-duplicate, exactly as its
    /// twins do not (the alias minter's lookups are about the SHORT field, not about `name`).
    ///
    /// The returned `(DirEntry, LBA, offset)` is the SHORT entry's slot, so every existing consumer —
    /// `create_dir`'s `write_dir_entry_fields` publish, `delete_located`, `write_grow` — addresses the
    /// same 32 bytes it always did. It comes from `locate_in_dir`, not from re-parsing the buffer,
    /// deliberately: that is a READ-AFTER-WRITE through the ordinary lookup path, so a create that
    /// wrote a run the reader will not accept fails HERE, at the create, instead of succeeding and
    /// producing a file nobody can open.
    ///
    /// Errors: `Unsupported` (not a legal long name — see `lfn_units`), `NoSpace` (no run and the
    /// directory cannot grow: a full volume, the FAT spec's 65 536-slot cap, a FAT16 fixed root, or
    /// 999 alias collisions), `Io`/`BadChain`/`NoDisk` from the primitives.
    pub fn create_lfn_in_dir(
        &self,
        first_cluster: u32,
        name: &str,
        attr: u8,
        torn_after: Option<usize>,
    ) -> Result<(DirEntry, u64, usize), FatError> {
        let units = lfn_units(name).ok_or(FatError::Unsupported)?;
        let slots = lfn_slot_count(&units);
        if slots == 0 || slots > LFN_MAX_SLOTS {
            return Err(FatError::Unsupported);
        }
        let start = self.dir_start(first_cluster);
        // The alias BEFORE the run: its lookups walk the directory, and a walk is cheaper and safer
        // before any slot has been claimed than after.
        let (_alias, raw) = self.lfn_short_alias(first_cluster, name)?;
        let cksum = lfn_checksum(&raw);
        let mut tries = 0; let run = loop { let run = self.free_run_or_grow(start, slots + 1)?; // R14: a run taken since the scan answers Stale: rescan (4 rounds, then Busy)
        match self.write_lfn_run(&run, &units, slots, &raw, attr, cksum, torn_after, None, None) { Err(FatError::Stale) if tries < 3 => tries += 1, Err(FatError::Stale) => return Err(FatError::Busy), Err(e) => return Err(e), Ok(()) => break run } };
        let (lba, off) = run[run.len() - 1];
        match self.locate_in_dir(first_cluster, name) {
            Ok((de, l, o)) if l == lba && o == off => Ok((de, l, o)),
            // Found, but not where we put it: another create raced us into this directory. Report
            // rather than paper over it — the caller's `(lba, off)` would address a stranger's entry.
            Ok(_) => Err(FatError::Io),
            Err(e) => Err(e),
        }
    }

    /// FATLFN: the alias a long-named entry was given, as an 8.3-only reader sees it — the 11 on-disk
    /// name bytes at `(lba, off)`, rendered through `classify_dir_slot` so the text is exactly the
    /// spelling that reader would print. Used by the fixture to score `alias=`; cheap enough that no
    /// caller needs to remember what `create_lfn_in_dir` minted.
    pub fn short_name_at(&self, lba: u64, off: usize) -> Result<String, FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        let mut buf = [0u8; SECTOR_SIZE];
        self.rd_sector(lba, &mut buf)?;
        match classify_dir_slot(&buf[off..off + 32]) {
            DirSlot::Entry(de) => Ok(String::from(de.short_name())),
            _ => Err(FatError::NotFound),
        }
    }
}

// ─────────── §FATLFN — THE FIXTURE, and what each of its legs can actually convict ───────────
//
// It runs from `probe_once`, which is the ONE pass in this file that has a live block device, a task
// stack and no driver lock held, and is the pass the x86 DEFAULT lane reaches (`FS: FAT mounted` is
// on every default capture). It creates ONE scratch subdirectory of the volume root, does all its
// work inside it, and removes it — so the root census `probe_once` prints two statements later is
// byte-for-byte what it was before this arc.
//
// THE NAME IT WRITES IS PETER'S, NOT A SYNTHETIC ONE. `Screenshot 2026-09-22 at 17.31.02.png` —
// thirty-six characters, two spaces, three dots — is the exact string R60 asked for and the exact
// string `format_83` refuses. It is produced by `prtscr::mac_name` on a FIXED synthetic moment
// rather than typed here, because the QEMU lane has no wall clock (`clock::now()` is `None` for the
// whole boot, so the capture path's own `name_from=` reads `clock-unset`) and a formatter nothing
// exercises is a formatter nobody has checked. Scoring it here is how the clock arm gets proved on a
// lane that cannot reach it.

/// FATLFN fixture: the scratch subdirectory. An 8.3 name on purpose — the directory the long names
/// live IN is not what is under test, and an 8.3 name keeps the teardown's `remove_dir` on the path
/// FATDIRS already proves.
#[cfg(feature = "witness")]
const FATLFN_DIR: &str = "LFNTEST";
/// FATLFN fixture: what `prtscr::mac_name` must produce for the synthetic moment below. Typed out
/// so a formatter change has to come here and be read, not merely compile.
#[cfg(feature = "witness")]
const FATLFN_NAME: &str = "Screenshot 2026-09-22 at 17.31.02.png";
/// FATLFN fixture: the alias that name must be given in an EMPTY directory — spaces and dots
/// dropped, upper-cased, truncated to six, `~1`, extension from the last dot. Typed out for the same
/// reason: the alias is what an 8.3-only reader sees, so it is a promise to other implementations.
#[cfg(feature = "witness")]
const FATLFN_ALIAS: &str = "SCREEN~1.PNG";
/// FATLFN fixture: the torn-write case. 34 characters -> 3 component slots, cut after 2.
#[cfg(feature = "witness")]
const FATLFN_TORN: &str = "Torn write leaves orphan slots.txt";
#[cfg(feature = "witness")]
const FATLFN_TORN_K: usize = 2;

/// FATLFN fixture: every 32-byte slot of a directory, with where it lives. The scratch directory is
/// one or two clusters, so this is bounded by construction; it exists because the checksum and
/// orphan legs are claims about the RAW SLOTS preceding a short entry, which no read API exposes.
#[cfg(feature = "witness")]
fn fatlfn_slots(fs: &FatFs, dir: u32) -> Result<alloc::vec::Vec<(u64, usize, [u8; 32])>, FatError> {
    let mut out: alloc::vec::Vec<(u64, usize, [u8; 32])> = alloc::vec::Vec::new();
    fs.walk_dir_sectors(Some(dir), |lba, sec| {
        for i in 0..(SECTOR_SIZE / 32) {
            let mut e = [0u8; 32];
            e.copy_from_slice(&sec[i * 32..i * 32 + 32]);
            out.push((lba, i * 32, e));
        }
        false
    })?;
    Ok(out)
}

/// The text of FAT-LFN's marker in [`FATLFN_DIR`] (`fs::fixture::MARK`, written first): what lets the next boot of the same
/// card take the folder back (FATLFNSECONDBOOT, LEDGER SR10275).
#[cfg(feature = "witness")]
const FATLFN_TAG: &str = "FAT long-name test";

/// FATLFN fixture: empty and remove the folder, only when it carries the marker. True when it is gone.
#[cfg(feature = "witness")]
fn fatlfn_close(fs: &FatFs) -> bool {
    crate::fs::fixture::marked_close(fs, FATLFN_DIR, FATLFN_TAG, &mut |_, _| true)
}

/// FATLFN fixture: create Peter's name, read it back, read its alias back, verify the run on the
/// medium, then cut a write in half and prove the reader ignores what is left.
///
/// The legs, and what each one convicts that the others cannot:
///  1. **the formatter** — `prtscr::mac_name` on a fixed moment must be `FATLFN_NAME`. Convicts a
///     name-shape change (a colon for a dot, a missing zero-pad) on a lane with no clock;
///  2. **the create** — the name `format_83` refuses is created, and `create_in_dir` routed it here
///     without any caller knowing. Convicts the dispatch;
///  3. **the alias** — the short field is `SCREEN~1.PNG`. Convicts a basis or `~n` change, and it is
///     read back off the MEDIUM through `classify_dir_slot`, i.e. as an 8.3-only reader sees it;
///  4. **the run on disk** — the 3 slots physically preceding the short entry are attribute `0x0F`,
///     carry ordinals 3,2,1 in that order with `LAST_LONG_ENTRY` on the first, and every one of them
///     carries `lfn_checksum` of the short field. Convicts a reversed order, a missing 0x40, a
///     wrong checksum — each of which the decode leg alone could ALSO catch, but only as "the name
///     came back wrong", which does not say which of the four it was;
///  5. **read-after-write on a FRESH mount** — the long name resolves through the ordinary
///     `locate_in_dir`, with nothing in memory left to answer for the disk. Convicts a create that
///     wrote a run its own reader will not accept;
///  6. **the alias resolves too, to the SAME slot** — both spellings reach one entry, which is what
///     `eq_name` promises and what stops a second create from duplicating the file;
///  7. **the torn write** — cut after 2 of 3 slots, the create returns `Io`, NO entry appears (the
///     directory census is unchanged and the name is `NotFound`), and the orphan slots ARE on the
///     medium with attribute `0x0F`. The last clause is what makes leg 7 a test: without it, a
///     writer that wrote nothing at all would pass;
///  8. **teardown** — the directory and its cluster come back, so a boot leaves the volume as it
///     found it and nothing accumulates per boot;
///  9. **the artifact** — ONE long-named file re-created and deliberately LEFT, because the decisive
///     evidence for this arc is a REAL VFAT driver reading our bytes, not our reader agreeing with
///     our writer, and leg 8 has just erased everything a host could look at. Self-clearing: the
///     builder rebuilds the QEMU medium every run, and on a card the next boot takes it back by its marker.
#[cfg(feature = "witness")]
fn fatlfn_run(fs: &FatFs) -> Result<String, FatError> {
    // FIXTURESAFE (SR10275): no teardown here; `fatlfn_witness_once` left the name free or SKIPped.

    // (1) THE FORMATTER, on a fixed synthetic moment — the lane has no clock to supply a real one.
    let t = crate::clock::WallTime { year: 2026, month: 9, day: 22, hour: 17, min: 31, sec: 2 };
    let name = crate::video::prtscr::mac_name(&t);
    if name != FATLFN_NAME {
        return Err(FatError::Unsupported);
    }
    let units = lfn_units(&name).ok_or(FatError::Unsupported)?;
    let slots = lfn_slot_count(&units);

    let dir = crate::fs::fixture::marked_make(fs, FATLFN_DIR, FATLFN_TAG)?;

    // (2) THE CREATE, through the ordinary 8.3 entry point — the dispatch is part of the claim.
    let (de, lba, off) = fs.create_in_dir(dir, &name, 0x20)?;
    if de.name() != name {
        return Err(FatError::BadChain);
    }

    // (3) THE ALIAS, off the medium, as an 8.3-only reader renders it.
    let alias = fs.short_name_at(lba, off)?;
    if alias != FATLFN_ALIAS {
        return Err(FatError::BadChain);
    }

    // (4) THE RUN ON DISK: the `slots` slots physically preceding the short entry.
    let all = fatlfn_slots(fs, dir)?;
    let at = all
        .iter()
        .position(|&(l, o, _)| l == lba && o == off)
        .ok_or(FatError::BadChain)?;
    if at < slots {
        return Err(FatError::BadChain); // the run cannot precede the directory's first slot
    }
    let raw = format_83(&alias).ok_or(FatError::BadChain)?;
    let want = lfn_checksum(&raw);
    for p in 0..slots {
        let (_, _, e) = all[at - slots + p];
        let ord = slots - p; // on-disk order: ordinal n first, descending to 1
        // ⚠ the parentheses are load-bearing: in Rust `|` binds LOOSER than `!=`, so without them
        // this reads `(e[0] != ord as u8) | <u8>` — a type error at best and a silent wrong test at
        // worst in a language that allowed it.
        if e[11] != LFN_ATTR || e[13] != want || e[0] != (ord as u8 | if p == 0 { LFN_LAST } else { 0 })
        {
            return Err(FatError::BadChain);
        }
    }

    // (5)+(6) A FRESH MOUNT answers for the disk: both spellings, one entry, the same slot.
    let fs2 = mount()?;
    let (d2, l2, o2) = fs2.locate_in_dir(dir, &name)?;
    if d2.name() != name || l2 != lba || o2 != off {
        return Err(FatError::BadChain);
    }
    let (d3, l3, o3) = fs2.locate_in_dir(dir, &alias)?;
    if l3 != lba || o3 != off || d3.name() != name {
        return Err(FatError::BadChain);
    }

    // (7) THE TORN WRITE: cut after `FATLFN_TORN_K` of the torn name's slots.
    let before = fs2.read_dir(dir)?.len();
    match fs2.create_lfn_in_dir(dir, FATLFN_TORN, 0x20, Some(FATLFN_TORN_K)) {
        Err(FatError::Io) => {}
        _ => return Err(FatError::BadChain), // the cut must be reported, never silently completed
    }
    let fs3 = mount()?;
    if fs3.read_dir(dir)?.len() != before {
        return Err(FatError::BadChain); // an entry appeared from a half-written run
    }
    if !matches!(fs3.locate_in_dir(dir, FATLFN_TORN), Err(FatError::NotFound)) {
        return Err(FatError::BadChain);
    }
    // …and the orphan slots really are on the medium, or leg 7 proves nothing: a writer that wrote
    // NOTHING AT ALL would satisfy every clause above. Counted BY POSITION, not by checksum — the
    // good entry's own run is `all[at - slots .. at]`, so every OTHER live component slot in this
    // directory is residue of the cut. (A checksum inequality would have been a 1-in-256 flake.)
    let orphans = fatlfn_slots(&fs3, dir)?
        .iter()
        .filter(|&&(l, o, e)| {
            e[0] != 0x00
                && e[0] != 0xE5
                && e[11] == LFN_ATTR
                && !all[at - slots..at].iter().any(|&(gl, go, _)| gl == l && go == o)
        })
        .count();
    if orphans != FATLFN_TORN_K {
        return Err(FatError::BadChain);
    }

    // (8) TEARDOWN — the directory, its entry, its cluster and the orphan run all go.
    if !fatlfn_close(&fs3) || crate::fs::fixture::taken_fat(&fs3, 0, FATLFN_DIR) {
        return Err(FatError::BadChain);
    }

    // (9) THE HOST-READABLE ARTIFACT, and it is deliberate residue rather than a leak.
    //
    // Leg 8 just proved the volume comes back exactly as it was found — which is the property this
    // fixture must have, and which also means that after the run the IMAGE HOLDS NO LONG NAME for
    // anyone to check independently. The decisive evidence for this arc is not our own reader
    // agreeing with our own writer; it is a REAL VFAT DRIVER reading our bytes. So one long-named
    // file is re-created and LEFT, and the wire says so by name: `mdir -i builder/usb-boot.img@@1048576
    // ::/LFNTEST` on the host then lists `SCREEN~1 PNG … Screenshot 2026-09-22 at 17.31.02.png`.
    //
    // It cannot accumulate. On the QEMU lane the builder rebuilds `usb-boot.img` from scratch every
    // run; on a persistent card the NEXT boot takes it back by its marker and lays it afresh (FATLFNSECONDBOOT;
    // a /LFNTEST without the marker is the person's: SKIP). It is announced on its own line rather than folded into the
    // verdict so the pinned witness keeps the exact shape the spec matches.
    let fs4 = mount()?;
    let adir = crate::fs::fixture::marked_make(&fs4, FATLFN_DIR, FATLFN_TAG)?;
    fs4.create_in_dir(adir, &name, 0x20)?;
    serial_println!(
        ":: FAT-LFN: artifact left on the medium for the HOST-SIDE read-back: /{}/{} (8.3 alias {}) \
         — a real VFAT driver must list both spellings; it stays on this volume until the next boot that runs FAT-LFN takes the folder back by its marker (OWNER.TAG) ::",
        FATLFN_DIR, name, alias
    );

    Ok(alloc::format!(
        "created={} slots={} alias={} readback=ok alias_readback=ok checksum=ok torn_k={} orphans_ignored=ok",
        name, slots, alias, FATLFN_TORN_K
    ))
}

/// FATLFN: the one-shot witness. Runs once per boot from `probe_once`, mutates only its own scratch
/// directory, and leaves the volume as it found it.
///
/// Three distinguishable outcomes, on purpose — the reason `fatgrow_witness_once`'s doc gives, which
/// is that a gate unable to tell "did not run" from "passed" is not a gate:
///   * `… -> PASS ::` — all eight legs held;
///   * `… SKIPPED — <reason> ::` — no FAT volume, or the volume is mounted read-only (the rMBP's own
///     boot medium is, by FRGUARD/AHCI policy, so this is the ordinary metal answer, not a failure);
///   * `… FAIL ::` — a regression, spelled to hit `mbench.py`'s DEFAULT_FORBIDS and `arroyo`'s fault
///     scan directly.
#[cfg(feature = "witness")]
pub fn fatlfn_witness_once() {
    // INSTALLDEMOARM (SR10303): registered by `probe_once` (which holds the storage check), so an image without
    // `tests-at-boot` writes nothing here at boot; it wrote its scratch folder on every `witness` boot. `tests fatlfn`.
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        serial_println!(":: FAT-LFN: -> SKIP reason=once-per-boot ::");
        return;
    }
    let fs = match mount() {
        Ok(fs) => fs,
        Err(_) => {
            serial_println!(":: FAT-LFN: SKIPPED — no FAT volume on the boot block device ::");
            return;
        }
    };
    if let Some(why) = fs.write_veto() {
        if why == crate::fs::bootfat::SACRED_VETO { crate::fs::bootfat::note_lfn_skip(); serial_println!(":: FAT-LFN: SKIPPED reason=r99-sacred — the boot FAT is read-only for every principal (R99); nothing tests at boot (R80) ::"); } else { serial_println!(":: FAT-LFN: SKIPPED — the volume refuses file mutations ({}) ::", why); } // BOOTFATSEAM (B453)
        return;
    }
    // FIXTURESAFE (SR10275): leg 9 leaves /LFNTEST for a host to read, so the second boot of a card finds it. A folder that
    // carries this test's marker (a zero-length one too) is removed, so the run starts from none; any other /LFNTEST, an
    // empty one included, or a check that failed, SKIPs (LFN2 works in the same folder, and is not run either).
    if crate::fs::fixture::taken_fat(&fs, 0, FATLFN_DIR) && !fatlfn_close(&fs) && !crate::fs::fixture::take_vacant(&fs, FATLFN_DIR) {
        serial_println!(":: FAT-LFN: -> SKIP reason=folder-exists path=/{} (no OWNER.TAG of this test in it, or it would not go) {} ::", FATLFN_DIR, crate::fs::fixture::LEFTOVER);
        return;
    }
    match fatlfn_run(&fs) {
        Ok(detail) => serial_println!(":: FAT-LFN: {} -> PASS ::", detail),
        // `Unsupported` out of `fatlfn_run` is leg 1 — the FORMATTER, not the filesystem — and it is
        // worth saying so, because the two failures send a reader to different files.
        Err(FatError::Unsupported) => serial_println!(
            ":: FAT-LFN: the clock-stamped name is not `{}` — prtscr::mac_name changed shape FAIL ::",
            FATLFN_NAME
        ),
        Err(e) => serial_println!(":: FAT-LFN: VFAT long-name create ({:?}) FAIL ::", e),
    }
    lfn2_witness(); // LFN2 (B182): the delete and rename legs, on the directory leg 9 just left — see the §LFN2 fixture at the file tail
}

// =========================================================================================
// §LFN2 (2026-09-23, rmbp-ledger B182 — B173's two owed halves) — a long-named entry's component
// run LEAVES WITH IT: DELETE tombstones the run, RENAME rewrites it.
//
// WHY. FATLFN (B173) gave the create path VFAT long names and left two paths that only knew the
// 32-byte short slot. `mark_dir_deleted` wrote `0xE5` into byte 0 of the short entry and left the
// component run standing — safe, because `LfnBuf` discards a run whose short entry is gone, but every
// deleted long name kept `ceil(len / 13)` slots live until the directory was rewritten. And
// `rename_entry` rewrote the 11-byte short field, which is exactly what every component slot's
// checksum is computed over, so the long name fell away silently and the file read back under its
// new 8.3 name; a long NEW name was refused outright (`format_83`).
//
// THE WALK IS THE READER'S RULE, RUN BACKWARDS. The run that belongs to a short entry is the one
// `LfnBuf` would attach to it: the slots IMMEDIATELY preceding it, attribute `0x0F`, ONE checksum
// equal to `lfn_checksum` of the short field, ordinals 1, 2, 3 … going back, ending at the slot that
// carries `LAST_LONG_ENTRY`. `lfn_trail_in_sector` takes a slot only when `LfnBuf::push` would have
// taken it as THIS run's component, so the walk cannot reach into a neighbour's run (a neighbour's
// run is separated by the neighbour's own short entry, and carries the neighbour's checksum). The
// checksum is read from the short field BEFORE that field is changed, which is the only moment it
// still names the run.
//
// THE ORDER — the mirror of FATLFN's "slots first, short entry last" for create, and for the same
// reason: the reader must never see a LIVE short entry with a half-written (here: half-tombstoned)
// run, because that entry would be listed under its 8.3 alias — a name the user never gave it.
//   * DELETE: the short entry's sector FIRST — the `0xE5` on the short entry and every run slot in
//     that same sector, in ONE write — then the run's slots in EARLIER sectors, nearest first. After
//     the first write the entry is gone; whatever of the run is still standing is followed by a
//     `0xE5` (`LfnBuf::reset`) and is an orphan the reader discards: wasted slots, the pre-LFN2 state,
//     never a mislabel. The reverse order would expose the alias on a cut.
//     It lives in `mark_dir_deleted`, not in `delete_located`, because that is the one primitive
//     every unlink path shares: `delete_located` (and `remove_dir` through it), the aarch64
//     `sys_unlink`'s deferred free (mark now, free at the last close), and `move_entry`'s retirement
//     of its source entry. No caller changed; each now takes the run with the entry.
//   * RENAME to an 8.3 name: identical, with the new 11-byte field written where the delete writes
//     `0xE5` (`write_dir_entry_name`). After the first write the entry answers to its NEW name; the
//     rest is orphan residue. No new run is written: an 8.3 name has no long form.
//   * RENAME to a long name (`rename_lfn_in_dir`): IN PLACE only when that is ONE sector write — the
//     new run fits in the old run's last slots and those, with the short entry, share a sector — so
//     the old name and the new one are the only two states a reader can see. Otherwise a new
//     contiguous n+1 run is written COMPLETE at a fresh position (FATLFN's own create order, growing
//     the directory through FATGROW's chain exactly as a create does) and only THEN is the old entry
//     retired through `mark_dir_deleted` (the DELETE order above). A cut between the two leaves the
//     file under BOTH full names over one chain — FATMOVE's documented benign duplicate — never under
//     an alias. A multi-sector rewrite IN PLACE is refused as a strategy, even when the slot count is
//     unchanged: whichever sector went first, a cut would leave the short entry and its run stamped
//     with different checksums, and the file listed under its alias.
//
// A run may cross sector AND cluster boundaries (FATLFN's allocator crosses both, and a 255-unit
// name is 21 slots). Going BACKWARDS across a cluster boundary needs the cluster whose FAT entry
// points at this one, which the FAT does not index; `fat_predecessor` tries `c - 1` first (one FAT
// sector — the contiguously grown directory) and otherwise scans FAT copy 0. It is reached only when
// a run straddles a cluster start, and it never decides WHAT is tombstoned — the checksum-and-ordinal
// trail does — so a cross-linked FAT cannot redirect it into a stranger's slots.
// =========================================================================================

/// LFN2: the trail a walk-back follows — `ck`, the checksum the run was stamped with (the ORIGINAL
/// short field's), and `next`, the ordinal the next slot back must carry.
#[derive(Clone, Copy)]
struct LfnTrail {
    ck: u8,
    next: u8,
}

/// LFN2: walk BACK from slot index `upto` (exclusive) of one directory sector, pushing onto `hits` the
/// index of every slot that is the next component of the run `t` describes. Returns `Some(trail)` when
/// the walk reached the TOP of the sector still inside the run (it continues in the previous directory
/// sector), `None` when the run ended here: at its `LAST_LONG_ENTRY` slot, at the 20-slot cap, or at the
/// first slot that is NOT this run's next component (free, deleted, a short entry, another checksum, an
/// ordinal out of sequence). Read-only; the caller decides what to write.
fn lfn_trail_in_sector(
    sec: &[u8; SECTOR_SIZE],
    upto: usize,
    mut t: LfnTrail,
    hits: &mut alloc::vec::Vec<usize>,
) -> Option<LfnTrail> {
    let mut i = upto;
    while i > 0 {
        i -= 1;
        let e = &sec[i * 32..i * 32 + 32];
        if e[0] == 0x00 || e[0] == 0xE5 || e[11] & 0x0F != 0x0F || e[13] != t.ck || (e[0] & 0x1F) != t.next {
            return None;
        }
        hits.push(i);
        if e[0] & LFN_LAST != 0 || t.next as usize >= LFN_MAX_SLOTS {
            return None;
        }
        t.next += 1;
    }
    Some(t)
}

/// LFN2: retire the short entry at `off` in this sector buffer — `new_name` `None` writes `0xE5` (the
/// delete), `Some(raw)` writes the new 11-byte field (the 8.3 rename) — AND tombstone every slot of its
/// run that lies in the same sector, so that part is ONE write with the short entry. Returns the trail
/// when the run continues into the previous directory sector.
///
/// Only a LIVE SHORT ENTRY has a run to follow. For any other slot (already `0xE5`, the `0x00`
/// terminator, a component, a volume label) the field write is exactly what it was before LFN2 and
/// nothing else is touched, so a caller that hands this a slot the old code handled is served
/// byte-for-byte as before — and so is an 8.3 entry with no run in front of it, which is every entry
/// this driver created before FATLFN.
fn lfn_retire_in_sector(
    buf: &mut [u8; SECTOR_SIZE],
    off: usize,
    new_name: Option<&[u8; 11]>,
) -> Option<LfnTrail> {
    let b0 = buf[off];
    let attr = buf[off + 11];
    let live_short = b0 != 0x00 && b0 != 0xE5 && attr & 0x0F != 0x0F && attr & 0x08 == 0;
    let mut short11 = [0u8; 11];
    short11.copy_from_slice(&buf[off..off + 11]); // BEFORE the field changes: the only moment it names the run
    match new_name {
        Some(raw) => buf[off..off + 11].copy_from_slice(raw),
        None => buf[off] = 0xE5,
    }
    if !live_short {
        return None;
    }
    let mut hits = alloc::vec::Vec::new();
    let more = lfn_trail_in_sector(buf, off / 32, LfnTrail { ck: lfn_checksum(&short11), next: 1 }, &mut hits);
    for i in hits {
        buf[i * 32] = 0xE5;
    }
    more
}

impl FatFs {
    /// LFN2: the directory sector that precedes `lba` in the directory's own order, or `None` when `lba`
    /// is the directory's first sector. The FAT16 fixed root is one flat run; inside a cluster it is
    /// `lba - 1`; at a cluster's first sector it is the LAST sector of the cluster whose FAT entry points
    /// here (`fat_predecessor`), and a cluster nothing points at is the directory's first.
    fn prev_dir_sector(&self, lba: u64) -> Result<Option<u64>, FatError> {
        if self.kind == FatKind::Fat16
            && lba >= self.root_dir_lba
            && lba < self.root_dir_lba + self.root_dir_sectors as u64
        {
            return Ok(if lba > self.root_dir_lba { Some(lba - 1) } else { None });
        }
        if lba < self.data_start {
            return Err(FatError::OutOfVolume);
        }
        let spc = self.sec_per_clus as u64;
        let rel = lba - self.data_start;
        if rel % spc != 0 {
            return Ok(Some(lba - 1));
        }
        let c = u32::try_from(rel / spc).map_err(|_| FatError::OutOfVolume)? + 2; // never `as`: a truncated index could pass `valid_cluster` (lba32, SR15)
        if !self.valid_cluster(c) {
            return Err(FatError::BadChain);
        }
        Ok(self.fat_predecessor(c)?.map(|p| self.cluster_lba(p) + spc - 1))
    }

    /// LFN2: the cluster whose FAT-copy-0 entry is `c`, or `None`. `c - 1` first — one FAT sector, and the
    /// answer for any directory that grew into the next free cluster — then a bounded scan of copy 0 in
    /// counted runs (`rd_sectors`). Only reached when a run straddles a cluster START, so its cost is
    /// paid by that case alone; a 62 MiB FAT32 volume's copy is ~1000 sectors.
    fn fat_predecessor(&self, c: u32) -> Result<Option<u32>, FatError> {
        if self.valid_cluster(c - 1) && self.fat_entry_copy(c - 1, 0)? == c {
            return Ok(Some(c - 1));
        }
        let entry_bytes: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let per_sec = SECTOR_SIZE as u64 / entry_bytes;
        let last = self.count_of_clusters as u64 + 1; // the highest valid cluster number
        let secs = core::cmp::min(self.fat_sz as u64, (last + 1) * entry_bytes / SECTOR_SIZE as u64 + 1);
        let chunk = core::cmp::min(crate::drivers::block::MAX_BLOCKS_PER_OP, 16) as u64;
        let mut buf = alloc::vec![0u8; chunk as usize * SECTOR_SIZE];
        let mut sec = 0u64;
        while sec < secs {
            let n = core::cmp::min(chunk, secs - sec);
            self.rd_sectors(self.fat_start + sec, &mut buf[..n as usize * SECTOR_SIZE])?;
            for k in 0..n * per_sec {
                let cl = sec * per_sec + k;
                if cl < 2 || cl > last {
                    continue;
                }
                let at = (k * entry_bytes) as usize;
                let v = match self.kind {
                    FatKind::Fat16 => u16le(&buf, at) as u32,
                    FatKind::Fat32 => u32le(&buf, at) & 0x0FFF_FFFF,
                };
                if v == c {
                    return Ok(Some(cl as u32));
                }
            }
            sec += n;
        }
        Ok(None)
    }

    /// LFN2: continue a retirement into the directory sectors BEFORE `lba`, nearest first — one sector RMW
    /// under `DIR_MUTATION` per sector that holds any of the run, exactly the span `mark_dir_deleted`
    /// uses — until the run's `LAST_LONG_ENTRY` slot. At most two further sectors (20 slots, 16 per
    /// sector).
    ///
    /// **Best effort, on purpose.** It runs AFTER the short entry's sector is written, so the operation
    /// the caller asked for has already happened: the entry is gone, and every run slot still standing
    /// is followed by a `0xE5` — an orphan `LfnBuf` discards. A failure here therefore costs wasted
    /// slots and nothing else, and reporting it as the operation's failure would be false — worse, it
    /// would make `delete_located` skip `free_chain` and leak the whole chain.
    fn lfn_retire_prior(&self, lba: u64, trail: Option<LfnTrail>) {
        let Some(mut t) = trail else { return };
        let mut cur = lba;
        for _ in 0..LFN_MAX_SLOTS {
            let prev = match self.prev_dir_sector(cur) {
                Ok(Some(p)) => p,
                _ => return, // the directory's first sector, or a FAT fault: the residue is an orphan
            };
            let step = with_dir_lock_src(self.source, "lfn_retire_prior", || {
                let mut buf = [0u8; SECTOR_SIZE];
                self.rd_sector(prev, &mut buf)?;
                let mut hits = alloc::vec::Vec::new();
                let more = lfn_trail_in_sector(&buf, SECTOR_SIZE / 32, t, &mut hits);
                if !hits.is_empty() {
                    for &i in &hits {
                        buf[i * 32] = 0xE5;
                    }
                    self.wr_sector(prev, &buf)?;
                }
                Ok(more)
            });
            match step {
                Ok(Some(nt)) => {
                    t = nt;
                    cur = prev;
                }
                _ => return,
            }
        }
    }
}

/// LFN2: is `name` an 8.3 short name this driver writes without a VFAT run? The `format_83` test,
/// made public for the one caller that must keep a rename in its slot: the aarch64 bus `mv`, whose
/// owner rows are keyed by the entry's (LBA, offset) and whose contract is "an in-place rename keeps
/// the SAME directory slot". A long-name rename may move the entry (`rename_lfn_in_dir`), so that
/// caller refuses a long destination up front — exactly the `-EINVAL` it answered before LFN2.
pub fn is_short_name(name: &str) -> bool {
    format_83(name).is_some()
}

impl FatFs {
    /// LFN2: the run `LfnBuf` would attach to the short entry at (`lba`, `off`), read-only — its
    /// component slots' positions in DIRECTORY order (ordinal n first), and whether the walk reached the
    /// run's `LAST_LONG_ENTRY` slot (`false`: no run, or a fragment the reader does not attach). The same
    /// trail `lfn_retire_in_sector` / `lfn_retire_prior` follow, without writing.
    fn lfn_run_before(&self, lba: u64, off: usize) -> Result<(alloc::vec::Vec<(u64, usize)>, bool), FatError> {
        let mut sec = [0u8; SECTOR_SIZE];
        self.rd_sector(lba, &mut sec)?;
        let (b0, attr) = (sec[off], sec[off + 11]);
        if b0 == 0x00 || b0 == 0xE5 || attr & 0x0F == 0x0F || attr & 0x08 != 0 {
            return Ok((alloc::vec::Vec::new(), false));
        }
        let mut short11 = [0u8; 11];
        short11.copy_from_slice(&sec[off..off + 11]);
        let mut t = LfnTrail { ck: lfn_checksum(&short11), next: 1 };
        let mut found: alloc::vec::Vec<(u64, usize)> = alloc::vec::Vec::new();
        let (mut cur, mut upto) = (lba, off / 32);
        loop {
            let mut hits = alloc::vec::Vec::new();
            let more = lfn_trail_in_sector(&sec, upto, t, &mut hits);
            for &i in &hits {
                found.push((cur, i * 32));
            }
            let Some(nt) = more else { break };
            let Some(prev) = self.prev_dir_sector(cur)? else { break };
            self.rd_sector(prev, &mut sec)?;
            t = nt;
            cur = prev;
            upto = SECTOR_SIZE / 32;
        }
        // The farthest slot found is in `sec` (the last sector read): it heads the run iff it is LAST.
        let complete = found.last().map_or(false, |&(_, o)| sec[o] & LFN_LAST != 0);
        found.reverse(); // discovered nearest-first; directory order is the reverse
        Ok((found, complete))
    }

    /// LFN2: tombstone the given component slots, one `DIR_MUTATION` sector RMW per sector, in the order
    /// given. Used for the leading slots of an old run that an in-place rename's SHORTER new run did not
    /// reuse — by then the new run is live and headed by its own `LAST_LONG_ENTRY` slot, so these are
    /// already an orphan prefix `LfnBuf` resets past; best effort for `lfn_retire_prior`'s reason.
    fn lfn_tombstone_slots(&self, slots: &[(u64, usize)]) {
        let mut i = 0usize;
        while i < slots.len() {
            let lba = slots[i].0;
            let mut j = i;
            while j < slots.len() && slots[j].0 == lba {
                j += 1;
            }
            let _ = with_dir_lock_src(self.source, "lfn_tombstone_slots", || {
                let mut buf = [0u8; SECTOR_SIZE];
                self.rd_sector(lba, &mut buf)?;
                for k in i..j {
                    buf[slots[k].1] = 0xE5;
                }
                self.wr_sector(lba, &buf)
            });
            i = j;
        }
    }

    /// LFN2 — RENAME `old_leaf` to the VFAT long name `new_leaf` within the directory at
    /// `first_cluster` (`0` = the volume root). Reached from `rename_entry` when `format_83` refuses
    /// the new name, so an 8.3 rename never comes here.
    ///
    ///   1. **Refuse, never repair.** `lfn_units` is the create path's rule: a name with a trailing dot
    ///      or an edge space, an illegal character, or more than 255 units is `Unsupported` and NOTHING
    ///      is written — storing a different name than the one asked for would make a file the caller
    ///      cannot find again.
    ///   2. **Dest-exists**, the locate-first discipline `rename_entry` already has. A hit at a
    ///      DIFFERENT slot refuses (`Unsupported`). A hit at the SAME slot whose display name is already
    ///      exactly `new_leaf` is a no-op; the same slot under another spelling (a case change, or the
    ///      entry's own alias) is rewritten.
    ///   3. **The new short field** is minted by `lfn_short_alias` — by lookup, so it collides with
    ///      nothing, and its checksum is new.
    ///   4. **In place, or a fresh run** — see the §LFN2 header. In place is one sector write of the
    ///      new run and the short entry (the short entry keeps its slot, so anything keyed by its
    ///      location stays valid), then any unused leading slots of the old run are tombstoned. A fresh
    ///      run is FATLFN's allocator (`free_run_or_grow`, which grows the directory through
    ///      `grow_dir_chain`) and FATLFN's writer, carrying the OLD short entry whole under the new name
    ///      (attribute, first cluster, size and every timestamp kept); then the old entry is retired by
    ///      `mark_dir_deleted`, its short entry first.
    ///   5. **Read back** through the ordinary lookup: the new name must resolve, to the slot this wrote,
    ///      with exactly this spelling — or the rename reports `Io` rather than success.
    ///
    /// ⚠ A FRESH RUN MOVES THE ENTRY: the returned (LBA, offset) is not the one the caller located.
    /// That is the `move_entry` shape and carries `move_entry`'s caveats — a caller that keys state by
    /// the entry's location must re-key it or keep to 8.3 names (`is_short_name`); the aarch64 bus `mv`
    /// does the latter.
    fn rename_lfn_in_dir(
        &self,
        first_cluster: u32,
        old_leaf: &str,
        new_leaf: &str, at: &mut dyn FnMut(u64, usize, u64, usize) -> bool, // MOVEWIN R2 (M10): a relocating rename calls it once with (old slot, new short slot) after the run is chosen and before R1; `false` = Io, nothing written
    ) -> Result<(DirEntry, u64, usize), FatError> {
        let units = lfn_units(new_leaf).ok_or(FatError::Unsupported)?;
        let slots = lfn_slot_count(&units);
        if slots == 0 || slots > LFN_MAX_SLOTS {
            return Err(FatError::Unsupported);
        }
        let (de, lba, off) = self.locate_in_dir(first_cluster, old_leaf)?;
        match self.locate_in_dir(first_cluster, new_leaf) {
            Ok((_, nl, no)) if nl == lba && no == off => {
                if de.name() == new_leaf {
                    return Ok((de, lba, off)); // already exactly this name: nothing to write
                }
            }
            Ok(_) => return Err(FatError::Unsupported), // dest exists (caller: -EEXIST via its pre-check)
            Err(FatError::NotFound) => {}
            Err(e) => return Err(e),
        }
        let (old_run, complete) = self.lfn_run_before(lba, off)?;
        let (_alias, raw) = self.lfn_short_alias(first_cluster, new_leaf)?;
        let cksum = lfn_checksum(&raw);
        let mut sec = [0u8; SECTOR_SIZE];
        self.rd_sector(lba, &mut sec)?;
        let mut tmpl = [0u8; 32];
        tmpl.copy_from_slice(&sec[off..off + 32]);
        let attr = tmpl[11];
        let keep = old_run.len().saturating_sub(slots);
        let in_place = complete && old_run.len() >= slots && old_run[keep..].iter().all(|&(l, _)| l == lba);
        let run: alloc::vec::Vec<(u64, usize)> = if in_place {
            let mut r = old_run[keep..].to_vec();
            r.push((lba, off));
            r
        } else {
            self.free_run_or_grow(self.dir_start(first_cluster), slots + 1)?
        }; if !in_place { let (nl, no) = run[run.len() - 1]; if !at(lba, off, nl, no) { return Err(FatError::Io); } } // MOVEWIN R2 (M10): the caller's step before R1 (the new run and short entry) when the entry relocates
        // R14: ONE re-entrant DIR hold from the re-read of the short entry to the last write: the entry must still be the 32
        // bytes located above (else Stale, nothing written), a relocating run's target slots must still read free; no FAT
        // write and no slot scan inside. R16 (review item 3): Busy / Stale only BEFORE the first write; once write_lfn_run was tried every error answers Io, and when the old short entry still reads as located the new short entry is withdrawn (one live name).
        let r = with_dir_lock_src(self.source, "rename_lfn_in_dir", || -> Result<u8, FatError> { let mut b = [0u8; SECTOR_SIZE]; self.rd_sector(lba, &mut b)?; if b[off..off + 32] != tmpl[..] { return Err(FatError::Stale); }
            if !in_place { for &(l, o) in run.iter() { self.rd_sector(l, &mut b)?; if b[o] != 0x00 && b[o] != 0xE5 { return Err(FatError::Stale); } } } let fold = !in_place && run[run.len() - 1].0 == lba; if self.write_lfn_run(&run, &units, slots, &raw, attr, cksum, None, Some(&tmpl), if fold { Some((lba, off)) } else { None }).is_err() { return Ok(1); } // R15 (MOVEWIN): one sector -> the new name and the old one's retire are ONE write
            if in_place { self.lfn_tombstone_slots(&old_run[..keep]); Ok(0) } else if fold { Ok(0) } else { let mut n = [0u8; 11]; n.copy_from_slice(&tmpl[0..11]); Ok(if self.mark_dir_deleted_if(lba, off, Some(&n), de.first_cluster()).is_err() { 2 } else { 0 }) } })?; if r != 0 { if !in_place { let mut b = [0u8; SECTOR_SIZE]; let (nl, no) = run[run.len() - 1]; if self.rd_sector(lba, &mut b).is_ok() && b[off..off + 32] == tmpl[..] { let _ = self.mark_dir_deleted_if(nl, no, Some(&raw), de.first_cluster()); } } return Err(FatError::Io); } // R16: 1 the run write failed, 2 the old entry's retire failed
        let (nlba, noff) = run[run.len() - 1];
        match self.locate_in_dir(first_cluster, new_leaf) {
            Ok((nde, l, o)) if l == nlba && o == noff && nde.name() == new_leaf => Ok((nde, l, o)),
            Ok(_) => Err(FatError::Io), // not where we wrote it, or under another spelling
            Err(e) => Err(e),
        }
    }
}

// ─────────── §LFN2 — THE FIXTURE: delete and rename, on the medium FATLFN's leg 9 leaves ───────────
//
// It runs from `fatlfn_witness_once`, straight after the `:: FAT-LFN:` verdict, so it inherits that
// witness's one-shot latch, its mount and its write-veto check (a read-only volume prints FAT-LFN's
// SKIPPED and never reaches here). It works in `/LFNTEST`, the directory FATLFN's leg 9 re-creates and
// LEAVES for the host read-back, and it too leaves its end state there for the same reason: the
// decisive evidence is a real VFAT driver (GNU mtools) listing the NEW long name and not the old one,
// and a count of orphan slots that does not use the walk-back under test. On a persistent card the
// next boot's FATLFN takes the whole directory back by its marker.
//
// THE LAYOUT IS CHOSEN, because a run that never crosses a boundary would never exercise the walk
// back into the previous sector. In the fresh directory `.` and `..` hold slots 0-1, the marker
// OWNER.TAG 2 and leg 9's screenshot entry 3-6; this fixture then creates MV_FROM (4 slots, 7-10) and
// IP_FROM (3 slots, 11-13), so the 6-slot DEL run lands at 14-19 and STRADDLES the sector boundary at 16 — on the
// default image's 512-byte clusters that is also a CLUSTER boundary, reached by `fat_predecessor`.
// Deleting it frees those six slots, and the relocating rename that follows is sized to take exactly
// them back, so the wire also shows the reclaimed slots being reused.

/// LFN2 fixture: 59 characters, 5 component slots — the DELETE leg's name, sized to straddle 16.
#[cfg(feature = "witness")]
const LFN2_DEL: &str = "Deleted - this run crosses a sector boundary on purpose.txt";
/// LFN2 fixture: 30 characters (3 slots) renamed to 54 (5 slots) — a DIFFERENT slot count, so a fresh
/// run: the entry MOVES, and its chain must come with it.
#[cfg(feature = "witness")]
const LFN2_MV_FROM: &str = "Rename me - long to longer.txt";
#[cfg(feature = "witness")]
const LFN2_MV_TO: &str = "Renamed - a longer long name that needs more slots.txt";
/// LFN2 fixture: 14 characters to 15, 2 slots each, all in one sector — the IN-PLACE case.
#[cfg(feature = "witness")]
const LFN2_IP_FROM: &str = "In place A.txt";
#[cfg(feature = "witness")]
const LFN2_IP_TO: &str = "In place Bb.txt";
/// LFN2 fixture: the long -> 8.3 case — no long form, so the old run is retired and none written.
#[cfg(feature = "witness")]
const LFN2_83: &str = "SHORT.TXT";
/// LFN2 fixture: a name `lfn_units` refuses (a trailing space) — the rename must mutate NOTHING.
#[cfg(feature = "witness")]
const LFN2_BAD: &str = "Trailing space is refused ";
/// LFN2 fixture: bytes written into MV_FROM before it moves — more than one 512-byte cluster, so
/// "the chain came with it" is a multi-cluster claim, read back byte for byte.
#[cfg(feature = "witness")]
const LFN2_BYTES: usize = 700;

/// LFN2 fixture: live component slots in `dir` that no entry's long name accounts for — every live
/// `0x0F` slot, minus `lfn_slot_count` of every long name `read_dir` attaches. Independent of the
/// walk-back under test: it counts forward, through the reader.
#[cfg(feature = "witness")]
fn lfn2_orphans(fs: &FatFs, dir: u32) -> Result<usize, FatError> {
    let live = fatlfn_slots(fs, dir)?
        .iter()
        .filter(|&&(_, _, e)| e[0] != 0x00 && e[0] != 0xE5 && e[11] == LFN_ATTR)
        .count();
    let mut owned = 0usize;
    for de in fs.read_dir(dir)? {
        if de.lname_len > 0 {
            owned += lfn_units(de.name()).map(|u| lfn_slot_count(&u)).ok_or(FatError::BadChain)?;
        }
    }
    live.checked_sub(owned).ok_or(FatError::BadChain)
}

/// LFN2 fixture: the positions of the run AND short entry of the long-named entry at (`lba`, `off`) —
/// the `slots` slots physically preceding it plus itself, read off the raw directory listing (the
/// FATLFN leg-4 method), NOT through `lfn_run_before`, so a wrong walk cannot vouch for itself.
#[cfg(feature = "witness")]
fn lfn2_positions(fs: &FatFs, dir: u32, lba: u64, off: usize, slots: usize) -> Result<alloc::vec::Vec<(u64, usize)>, FatError> {
    let all = fatlfn_slots(fs, dir)?;
    let at = all.iter().position(|&(l, o, _)| l == lba && o == off).ok_or(FatError::BadChain)?;
    if at < slots {
        return Err(FatError::BadChain);
    }
    Ok(all[at - slots..=at].iter().map(|&(l, o, _)| (l, o)).collect())
}

/// LFN2 fixture: how many of `pos` read `0xE5` on the medium now.
#[cfg(feature = "witness")]
fn lfn2_tombstoned(fs: &FatFs, dir: u32, pos: &[(u64, usize)]) -> Result<usize, FatError> {
    let all = fatlfn_slots(fs, dir)?;
    Ok(pos.iter().filter(|&&(l, o)| all.iter().any(|&(al, ao, e)| al == l && ao == o && e[0] == 0xE5)).count())
}

#[cfg(feature = "witness")]
fn lfn2_slots_of(name: &str) -> Result<usize, FatError> {
    Ok(lfn_slot_count(&lfn_units(name).ok_or(FatError::Unsupported)?))
}

/// LFN2 fixture, the DELETE leg: create the 5-slot name so its run straddles a sector (and, on this
/// image, a cluster) boundary, delete it through the ordinary `delete_located`, and on a FRESH mount
/// prove (a) the long name AND its alias are gone, (b) all six slots — five components and the short
/// entry — read `0xE5`, (c) the directory holds zero orphan component slots. (b) is the claim; (c) is
/// what a skipped tombstone shows up as, counted by a method that does not share the code under test.
#[cfg(feature = "witness")]
fn lfn2_del(fs: &FatFs, dir: u32) -> Result<(bool, String), FatError> {
    let slots = lfn2_slots_of(LFN2_DEL)?;
    let (de, lba, off) = fs.create_in_dir(dir, LFN2_DEL, 0x20)?;
    if de.name() != LFN2_DEL {
        return Err(FatError::BadChain);
    }
    let alias = fs.short_name_at(lba, off)?;
    let pos = lfn2_positions(fs, dir, lba, off, slots)?;
    let mut sectors: alloc::vec::Vec<u64> = pos.iter().map(|&(l, _)| l).collect();
    sectors.dedup();
    let spc = fs.sec_per_clus as u64;
    let mut clusters: alloc::vec::Vec<u64> = sectors.iter().map(|&l| (l - fs.data_start) / spc).collect();
    clusters.dedup();
    let pred = if clusters.len() > 1 {
        let c = u32::try_from((lba - fs.data_start) / spc).map_err(|_| FatError::OutOfVolume)? + 2; // lba32 (SR15): a cluster index, refused rather than truncated
        if fs.fat_entry_copy(c - 1, 0)? == c { "adjacent" } else { "scan" }
    } else {
        "none"
    };
    fs.delete_located(lba, off, de.first_cluster())?;
    let fs2 = mount()?;
    let gone = matches!(fs2.locate_in_dir(dir, LFN2_DEL), Err(FatError::NotFound));
    let alias_gone = matches!(fs2.locate_in_dir(dir, &alias), Err(FatError::NotFound));
    let tomb = lfn2_tombstoned(&fs2, dir, &pos)?;
    let orphans = lfn2_orphans(&fs2, dir)?;
    let ok = gone && alias_gone && tomb == slots + 1 && orphans == 0;
    Ok((
        ok,
        alloc::format!(
            "deleted={} alias={} slots={} sectors={} clusters={} pred={} tombstoned={}/{} readback={} alias_gone={} orphans={}",
            LFN2_DEL, alias, slots, sectors.len(), clusters.len(), pred, tomb, slots + 1,
            if gone { "gone" } else { "STILL-FOUND" }, if alias_gone { "ok" } else { "STILL-FOUND" }, orphans
        ),
    ))
}

/// LFN2 fixture, the RENAME leg. Four cases, each read back on a FRESH mount:
///  A. long -> longer (3 -> 5 slots): a FRESH run. The entry MOVES (it lands in the slots the delete
///     leg just freed), answers to the new name and not the old, keeps its chain and size (700 bytes
///     read back byte for byte), and all 4 of the old run's slots read `0xE5`;
///  B. long -> long, same slot count, one sector: IN PLACE — the entry keeps its (LBA, offset);
///  C. long -> 8.3: in place, NO long name afterwards, and both old component slots read `0xE5`;
///  D. a name `lfn_units` refuses: `Unsupported`, and not one byte of the directory changed.
/// Then zero orphan slots in the directory.
#[cfg(feature = "witness")]
fn lfn2_mv(fs: &FatFs, dir: u32, want: &[u8]) -> Result<(bool, String), FatError> {
    // A — long -> longer.
    let (fde, flba, foff) = fs.locate_in_dir(dir, LFN2_MV_FROM)?;
    let a_pos = lfn2_positions(fs, dir, flba, foff, lfn2_slots_of(LFN2_MV_FROM)?)?;
    let (_, nlba, noff) = fs.rename_entry(dir, LFN2_MV_FROM, LFN2_MV_TO)?;
    let fs2 = mount()?;
    let moved = (nlba, noff) != (flba, foff);
    let (tde, tl, to) = fs2.locate_in_dir(dir, LFN2_MV_TO)?;
    let a_name = tde.name() == LFN2_MV_TO && (tl, to) == (nlba, noff);
    let a_old_gone = matches!(fs2.locate_in_dir(dir, LFN2_MV_FROM), Err(FatError::NotFound));
    let mut got = alloc::vec::Vec::new();
    fs2.read_at(tde.first_cluster(), tde.size, 0, &mut got, LFN2_BYTES)?;
    let chain = tde.first_cluster() == fde.first_cluster() && tde.size == fde.size && got == want;
    let a_tomb = lfn2_tombstoned(&fs2, dir, &a_pos)?;
    // B — in place.
    let (_, blba, boff) = fs2.locate_in_dir(dir, LFN2_IP_FROM)?;
    let (_, b2l, b2o) = fs2.rename_entry(dir, LFN2_IP_FROM, LFN2_IP_TO)?;
    let fs3 = mount()?;
    let (bde, bl, bo) = fs3.locate_in_dir(dir, LFN2_IP_TO)?;
    let in_place = (b2l, b2o) == (blba, boff) && (bl, bo) == (blba, boff) && bde.name() == LFN2_IP_TO
        && matches!(fs3.locate_in_dir(dir, LFN2_IP_FROM), Err(FatError::NotFound));
    let c_pos = lfn2_positions(&fs3, dir, bl, bo, lfn2_slots_of(LFN2_IP_TO)?)?;
    // C — long -> 8.3.
    let (_, c2l, c2o) = fs3.rename_entry(dir, LFN2_IP_TO, LFN2_83)?;
    let fs4 = mount()?;
    let (cde, cl, co) = fs4.locate_in_dir(dir, LFN2_83)?;
    let to_83 = (c2l, c2o) == (bl, bo) && (cl, co) == (bl, bo) && cde.lname_len == 0 && cde.name() == LFN2_83
        && matches!(fs4.locate_in_dir(dir, LFN2_IP_TO), Err(FatError::NotFound));
    let c_tomb = lfn2_tombstoned(&fs4, dir, &c_pos[..c_pos.len() - 1])?;
    // D — refused, and nothing written.
    let snap = fatlfn_slots(&fs4, dir)?;
    let refused = matches!(fs4.rename_entry(dir, LFN2_83, LFN2_BAD), Err(FatError::Unsupported))
        && fatlfn_slots(&mount()?, dir)? == snap;
    let orphans = lfn2_orphans(&mount()?, dir)?;
    let ok = moved && a_name && a_old_gone && chain && a_tomb == a_pos.len() && in_place && to_83
        && c_tomb == c_pos.len() - 1 && refused && orphans == 0;
    let yn = |b: bool| if b { "yes" } else { "NO" };
    Ok((
        ok,
        alloc::format!(
            "renamed={} => {} slots={}=>{} moved={} readback={} old_gone={} chain={} old_tombstoned={}/{} | \
             in_place={} => {} kept_slot={} | to_83={} => {} long_name=none:{} run_tombstoned={}/{} | refused={} orphans={}",
            LFN2_MV_FROM, LFN2_MV_TO, lfn2_slots_of(LFN2_MV_FROM)?, lfn2_slots_of(LFN2_MV_TO)?, yn(moved),
            if a_name { "ok" } else { "WRONG" }, yn(a_old_gone), if chain { "kept" } else { "LOST" }, a_tomb, a_pos.len(),
            LFN2_IP_FROM, LFN2_IP_TO, yn(in_place),
            LFN2_IP_TO, LFN2_83, yn(to_83), c_tomb, c_pos.len() - 1,
            if refused { "ok" } else { "NO" }, orphans
        ),
    ))
}

/// LFN2: the one-shot delete + rename witness, called once from `fatlfn_witness_once` (whose latch and
/// write-veto check it therefore inherits). Two lines, each `-> PASS ::` or `… FAIL ::` (the spelling
/// `mbench.py`'s DEFAULT_FORBIDS and `arroyo`'s fault scan convict), and one line naming what it leaves
/// on the medium for the host.
#[cfg(feature = "witness")]
fn lfn2_witness() {
    let setup = || -> Result<(FatFs, u32, alloc::vec::Vec<u8>), FatError> {
        let fs = mount()?;
        let dir = match fs.locate_in_dir(0, FATLFN_DIR) {
            Ok((d, _, _)) => d.first_cluster(),
            Err(FatError::NotFound) => crate::fs::fixture::marked_make(&fs, FATLFN_DIR, FATLFN_TAG)?,
            Err(e) => return Err(e),
        };
        if dir == 0 {
            return Err(FatError::BadChain);
        }
        // The two rename subjects exist BEFORE the delete leg runs, so the delete's run lands at 14-19.
        let (_, ml, mo) = fs.create_in_dir(dir, LFN2_MV_FROM, 0x20)?;
        let want: alloc::vec::Vec<u8> = (0..LFN2_BYTES).map(|i| (i * 7 + 3) as u8).collect();
        fs.write_grow(0, 0, ml, mo, 0, &want)?;
        fs.create_in_dir(dir, LFN2_IP_FROM, 0x20)?;
        Ok((fs, dir, want))
    };
    let (fs, dir, want) = match setup() {
        Ok(t) => t,
        Err(e) => {
            serial_println!(":: FAT-LFN-DEL: setup ({:?}) FAIL ::", e);
            serial_println!(":: FAT-LFN-MV: setup ({:?}) FAIL ::", e);
            return;
        }
    };
    match lfn2_del(&fs, dir) {
        Ok((true, d)) => serial_println!(":: FAT-LFN-DEL: {} -> PASS ::", d),
        Ok((false, d)) => serial_println!(":: FAT-LFN-DEL: {} FAIL ::", d),
        Err(e) => serial_println!(":: FAT-LFN-DEL: VFAT long-name delete ({:?}) FAIL ::", e),
    }
    match mount().and_then(|fs| lfn2_mv(&fs, dir, &want)) {
        Ok((true, d)) => serial_println!(":: FAT-LFN-MV: {} -> PASS ::", d),
        Ok((false, d)) => serial_println!(":: FAT-LFN-MV: {} FAIL ::", d),
        Err(e) => serial_println!(":: FAT-LFN-MV: VFAT long-name rename ({:?}) FAIL ::", e),
    }
    serial_println!(
        ":: FAT-LFN-MV: end state left in /{} for the HOST-SIDE read-back — a real VFAT driver must list `{}` and `{}`, must NOT list `{}`, `{}`, `{}` or `{}`, and must count zero orphan component slots ::",
        FATLFN_DIR, LFN2_MV_TO, LFN2_83, LFN2_MV_FROM, LFN2_IP_FROM, LFN2_IP_TO, LFN2_DEL
    );
}

// ===================== LFNMV2 M2 — the device-write counter =====================

/// LFNMV2 (B202 re-open): every sector that `write_sector`/`write_sectors` got an `Ok` for, on ANY
/// source. Read before/after a verb, it answers "did anything reach the medium" without trusting the
/// verb's own success line.
static SECTOR_WRITES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// LFNMV2: total sectors successfully written through this module this boot.
pub(crate) fn sector_write_count() -> u64 {
    SECTOR_WRITES.load(core::sync::atomic::Ordering::Relaxed)
}

/// LFNMV2 M1: true when `leaf` has no 8.3 form (so a rename to it takes the long-name path).
pub(crate) fn is_long_name(leaf: &str) -> bool {
    format_83(leaf).is_none()
}


// SDHCMULTI M3 — `[fs] write run` census: how many clusters sequential writers appended, how many of
// those skipped the zero-fill (the data overwrote them whole), and the whole-sector blocks pushed
// through `write_grow`. One line per 64 appended clusters (a 15.5 MB capture is ~475), not per call.
static WRITE_RUN_CLUSTERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WRITE_RUN_ZERO_SKIPPED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WRITE_RUN_BLOCKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WRITE_RUN_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static WRITE_RUN_LAST: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn write_run_note(blocks: usize) {
    use core::sync::atomic::Ordering::Relaxed;
    WRITE_RUN_BLOCKS.fetch_add(blocks as u32, Relaxed);
    // `multi` = calls that moved at least one counted run (>= 2 whole sectors) in one block-layer span.
    if blocks >= 2 { WRITE_RUN_CALLS.fetch_add(1, Relaxed); }
    let c = WRITE_RUN_CLUSTERS.load(Relaxed);
    if c / 64 != WRITE_RUN_LAST.swap(c / 64, Relaxed) {
        serial_println!(
            "[fs] write run clusters={} blocks={} multi={} zero_skipped={}",
            c, WRITE_RUN_BLOCKS.load(Relaxed), WRITE_RUN_CALLS.load(Relaxed), WRITE_RUN_ZERO_SKIPPED.load(Relaxed)
        );
    }
}


// =================================================================================================
// SDHCMULTI2 — the FAT layer between card calls. Boot 18: the controller spent 70 ms of a 1063 ms burst;
// the rest was one-cluster-per-call FAT claim (rd + 2x RMW), FAT link (2x RMW) and a dir-entry RMW per
// cluster. M1: `claim_run` claims a contiguous run and writes the touched FAT sectors with ONE multi-block
// write per FAT copy (tail link folded in when the run needs no zero-fill). M2: the dir entry of a grown
// file on the internal SD card is DEFERRED (`PEND`) and written once — flushed before any FatFs read of its
// sector, by the burst-idle read hook, or by `flush_pending_dirent()`. M3: `write_span` already hands the
// whole contiguous run to the block layer; `max_run_blocks` witnesses it (the card driver's CMD25 bound is
// still 64 blocks = its 32 KiB DMA bounce, a driver change not made here).
// =================================================================================================
static FAT_WRITES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static DIRENT_WRITES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static MAX_RUN_BLOCKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn note_run_blocks(n: u32) { MAX_RUN_BLOCKS.fetch_max(n, core::sync::atomic::Ordering::Relaxed); }

/// Take-and-reset `(fat_writes, dirent_writes, max_run_blocks)` for the `:: SDHCWR:` witness.
pub fn wr_stats_take() -> (u32, u32, u32) {
    use core::sync::atomic::Ordering::Relaxed;
    (FAT_WRITES.swap(0, Relaxed), DIRENT_WRITES.swap(0, Relaxed), MAX_RUN_BLOCKS.swap(0, Relaxed))
}

#[derive(Clone, Copy)]
struct PendDirent { source: BlockSource, lba: u64, off: usize, first: u32, size: u32, expect: Option<u32> } // FATREPLACE: `expect` = the first cluster the slot named when this burst's first defer was compared (None = uncompared)
struct PendCell(core::cell::UnsafeCell<Option<PendDirent>>);
unsafe impl Sync for PendCell {}
static PEND: PendCell = PendCell(core::cell::UnsafeCell::new(None));
static PEND_LOCK: AtomicBool = AtomicBool::new(false);
static PEND_VALID: AtomicBool = AtomicBool::new(false);
static PEND_LBA: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn pend_lock(block: bool) -> bool {
    loop {
        if PEND_LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok() { return true; }
        if !block { return false; }
        core::hint::spin_loop();
    }
}

/// The disk whose held-back dir entry, one that nothing guards (`expect` = None), was refused and dropped: that disk's next
/// [`settle_dirent`] says so.
static PEND_LOST: crate::sync::Mutex<Option<BlockSource>> = crate::sync::Mutex::new(None);

/// Write the pending dir entry (RMW of its sector: first cluster, size, mtime) and clear it; one the disk refused stays
/// pending while its slot can be compared again (F24, SR10463). Lock held.
fn pend_write_locked() -> Result<(), FatError> {
    // SAFETY: PEND_LOCK is held by the caller.
    let slot = unsafe { &mut *PEND.0.get() };
    let Some(p) = *slot else { return Ok(()) };
    let mut done = |r: Result<(), FatError>| {
        if r.is_ok() || (p.expect.is_none() && !matches!(r, Err(FatError::Busy))) { // a busy disk said nothing about the entry: it stays
            *slot = None;
            PEND_VALID.store(false, Ordering::Release);
            if r.is_err() {
                *PEND_LOST.lock() = Some(p.source);
            }
        }
        r
    };
    let mut buf = [0u8; SECTOR_SIZE];
    if let Err(e) = read_sector(p.source, p.lba, &mut buf) {
        serial_println!("[fs] deferred dirent read FAILED lba={}", p.lba);
        return done(Err(e));
    }
    if p.expect.is_some_and(|e| !replace::slot_matches(&buf, p.off, None, e, None)) {
        replace::stale_note(p.lba); // FATREPLACE: a deferred entry whose slot no longer names its chain is dropped, never written over a replace
        return done(Ok(()));
    }
    let o = p.off;
    buf[o + 20..o + 22].copy_from_slice(&((p.first >> 16) as u16).to_le_bytes());
    buf[o + 26..o + 28].copy_from_slice(&((p.first & 0xFFFF) as u16).to_le_bytes());
    buf[o + 28..o + 32].copy_from_slice(&p.size.to_le_bytes());
    let (mt, md) = crate::clock::fat_stamp();
    if (mt, md) != (0, 0) {
        buf[o + 22..o + 24].copy_from_slice(&mt.to_le_bytes());
        buf[o + 24..o + 26].copy_from_slice(&md.to_le_bytes());
    }
    if let Err(e) = write_sector(p.source, p.lba, &buf) {
        serial_println!("[fs] deferred dirent write FAILED lba={}", p.lba);
        return done(Err(e));
    }
    DIRENT_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    done(Ok(()))
}

/// F2/F24 (SR10463), for `fsync`: the size and first cluster a grown file still owes its directory are on the disk when this
/// answers `Ok`. The disk's own answer otherwise. F32 (SR10476): asked for the disk `source` alone; another disk's entry is
/// neither written nor answered for here.
pub fn settle_dirent(source: BlockSource) -> Result<(), FatError> {
    if PEND_VALID.load(Ordering::Acquire) {
        with_dir_lock(|| {
            pend_lock(true);
            // SAFETY: PEND_LOCK held.
            let here = unsafe { &*PEND.0.get() }.as_ref().is_some_and(|p| p.source == source);
            let r = if here { pend_write_locked() } else { Ok(()) };
            PEND_LOCK.store(false, Ordering::Release);
            r
        })?;
    }
    let mut lost = PEND_LOST.lock();
    if *lost == Some(source) {
        *lost = None;
        return Err(FatError::Io);
    }
    Ok(())
}

/// Flush the deferred dir entry (blocking). `by` names the trigger for the `[fs] dirent flushed by=` line
/// (shutdown|close|sync|idle|read). A no-op (silent) when nothing is pending.
#[allow(dead_code)]
pub fn flush_pending_dirent_by(by: &str) {
    if !PEND_VALID.load(Ordering::Acquire) { return; }
    let had = with_dir_lock(|| { pend_lock(true); // FATREPLACE R14: DIR outside PEND, the one order (a deferred dirent RMW is a directory RMW)
    let had = PEND_VALID.load(Ordering::Acquire) && pend_write_locked().is_ok();
    PEND_LOCK.store(false, Ordering::Release); had });
    if had { crate::bootlog_println!("[fs] dirent flushed by={}", by); }
}

/// `flush_pending_dirent_by("close")` — for a writer that has produced its last span.
#[allow(dead_code)]
pub fn flush_pending_dirent() { flush_pending_dirent_by("close"); }

/// Non-blocking flush for the card read path's idle hook (never spins, never re-enters a flush in progress).
#[allow(dead_code)]
pub fn flush_pending_dirent_try() {
    if !PEND_VALID.load(Ordering::Acquire) { return; }
    let Some(Some(had)) = try_with_dir_lock(|| { if !pend_lock(false) { return None; } // FATREPLACE R14: DIR (never waited for) outside PEND
    let had = PEND_VALID.load(Ordering::Acquire) && pend_write_locked().is_ok();
    PEND_LOCK.store(false, Ordering::Release); Some(had) }) else { return };
    if had { serial_println!("[fs] dirent flushed by=idle"); }
}

/// Every FatFs read funnels here: a read covering the deferred entry's sector writes it first.
#[inline]
fn pend_flush_if_covers(lba: u64, n: u64) {
    if !PEND_VALID.load(Ordering::Acquire) { return; }
    let p = PEND_LBA.load(Ordering::Relaxed);
    if p >= lba && p < lba + n { flush_pending_dirent_by("read"); }
}

impl FatFs {
    /// SDHCMULTI2 M2: publish size/first-cluster for a grown file. On the internal SD card the write is
    /// deferred (one RMW per file per burst); everywhere else it is the immediate step-4 publish.
    fn publish_dirent(&self, lba: u64, off: usize, first: u32, size: u32) -> Result<(), FatError> {
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
        if self.source == BlockSource::Sdhc {
            if off + 32 > SECTOR_SIZE { return Err(FatError::Io); }
            self.in_extent(lba, 1)?;
            pend_lock(true);
            // SAFETY: PEND_LOCK held.
            let slot = unsafe { &mut *PEND.0.get() };
            if let Some(p) = slot.as_ref() { if p.lba != lba || p.off != off { if let Err(e) = pend_write_locked() { PEND_LOCK.store(false, Ordering::Release); return Err(e); } } }
            let slot = unsafe { &mut *PEND.0.get() };
            *slot = Some(PendDirent { source: self.source, lba, off, first, size, expect: None });
            PEND_LBA.store(lba, Ordering::Relaxed);
            PEND_VALID.store(true, Ordering::Release);
            PEND_LOCK.store(false, Ordering::Release);
            return Ok(());
        }
        let r = self.write_dir_entry_fields_mtime(lba, off, first, size);
        if r.is_ok() { DIRENT_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed); }
        r
    }

    /// Clusters claimed for a file that never got them: free again. The caller knows that no chain points at them. A disk that refuses this too leaves them lost, which is said.
    fn give_back(&self, run: &[u32]) {
        let per = (SECTOR_SIZE / if self.kind == FatKind::Fat32 { 4 } else { 2 }) as u32;
        for list in run.chunk_by(|a, b| a / per == b / per) {
            if let Err(e) = self.free_in_sector(list) {
                serial_println!("[fat] clusters lost: first={} count={} ({:?})", list[0], list.len(), e);
            }
        }
    }

    /// SDHCMULTI2 M1: claim a contiguous run of up to `want` free clusters (>= 1), chain them to each other
    /// and terminate the last with EOC, and when `tail` is `Some` and `link_now`, link the old tail onto
    /// the run's head in the same FAT write. The search is unlocked; the commit re-reads the touched FAT
    /// span under `FAT_MUTATION` and claims only if every entry is STILL free (the F3-M1 compare-and-claim,
    /// for a run). Touched FAT sectors go out as ONE multi-block write per FAT copy. The caller zero-fills
    /// any not-fully-overwritten cluster BEFORE linking (so it passes `link_now = false` for those).
    fn claim_run(&self, want: usize, tail: Option<u32>, link_now: bool) -> Result<alloc::vec::Vec<u32>, FatError> {
        let eb: u64 = if self.kind == FatKind::Fat32 { 4 } else { 2 };
        let last = self.count_of_clusters + 2;
        if last <= 2 || want == 0 { return Err(FatError::NoSpace); }
        // The run's FAT sectors fit one device operation, so a refused write of them wrote nothing.
        let want = want.min((crate::drivers::block::MAX_BLOCKS_PER_OP - 1) * SECTOR_SIZE / eb as usize);
        let rd_entry = |buf: &[u8; SECTOR_SIZE], within: usize| -> u32 {
            match self.kind { FatKind::Fat16 => u16le(buf, within) as u32, FatKind::Fat32 => u32le(buf, within) & 0x0FFF_FFFF }
        };
        for _attempt in 0..4 {
            let hint = ALLOC_HINT.load(Ordering::Relaxed);
            let mut c = if hint < 2 || hint >= last { 2 } else { hint };
            let span = last - 2;
            let mut visited = 0u32;
            let mut buf = [0u8; SECTOR_SIZE];
            let mut loaded = u64::MAX;
            let mut run: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
            while visited < span && run.len() < want {
                visited += 1;
                let offset = c as u64 * eb;
                let sec = offset / SECTOR_SIZE as u64;
                if sec >= self.fat_sz as u64 { break; }
                if sec != loaded { self.rd_sector(self.fat_start + sec, &mut buf)?; loaded = sec; }
                let e = rd_entry(&buf, (offset % SECTOR_SIZE as u64) as usize);
                if e == 0 {
                    if run.last().map_or(true, |&p| p + 1 == c) { run.push(c); } else { break; }
                } else if !run.is_empty() { break; }
                c += 1;
                if c >= last { if !run.is_empty() { break; } c = 2; loaded = u64::MAX; }
            }
            if run.is_empty() { return Err(FatError::NoSpace); }
            let lk = if link_now { tail } else { None };
            // The run is claimed in every copy; a re-run after a busy disk has only the tail's link left to write.
            let claimed = core::cell::Cell::new(false);
            self.fsinfo_unknown(); let ok = with_fat_lock_src(self.source, "claim_run", || -> Result<bool, FatError> {
                if claimed.get() {
                    return lk.map_or(Ok(()), |t| self.set_fat_entry_inner(t, run[0])).map(|()| true);
                }
                let sec_of = |cl: u32| cl as u64 * eb / SECTOR_SIZE as u64;
                let lo = sec_of(run[0]);
                let hi = sec_of(*run.last().unwrap());
                if hi >= self.fat_sz as u64 { return Err(FatError::BadChain); }
                let n = (hi - lo + 1) as usize;
                let mut sb = alloc::vec![0u8; n * SECTOR_SIZE];
                self.rd_sectors(self.fat_start + lo, &mut sb)?;
                let at = |cl: u32| ((cl as u64 * eb) - lo * SECTOR_SIZE as u64) as usize;
                for &cl in run.iter() {
                    let w = at(cl);
                    let cur = match self.kind { FatKind::Fat16 => u16le(&sb, w) as u32, FatKind::Fat32 => u32le(&sb, w) & 0x0FFF_FFFF };
                    if cur != 0 { return Ok(false); } // lost the race (a re-run after busy finds this claim's entries free again: nothing of it was written)
                }
                let orig = sb.clone(); let put = |sb: &mut [u8], cl: u32, v: u32| { // R14 (B): `orig` = the span before, for the rollback
                    let w = at(cl);
                    match self.kind {
                        FatKind::Fat16 => sb[w..w + 2].copy_from_slice(&((v & 0xFFFF) as u16).to_le_bytes()),
                        FatKind::Fat32 => { let ex = u32le(sb, w); sb[w..w + 4].copy_from_slice(&((ex & 0xF000_0000) | (v & 0x0FFF_FFFF)).to_le_bytes()); }
                    }
                };
                for i in 0..run.len() {
                    let v = if i + 1 < run.len() { run[i + 1] } else { self.eoc_value() };
                    put(&mut sb, run[i], v);
                }
                let mut tail_sep = None;
                if let Some(t) = lk {
                    if self.valid_cluster(t) && sec_of(t) >= lo && sec_of(t) <= hi { put(&mut sb, t, run[0]); } else { tail_sep = Some(t); }
                }
                // Copy 0 last: it says which clusters are free, and the claim above reads it. Until it is written the run is
                // free, so a disk that is busy half way is asked again from the start (`with_fat_lock_src`). Any other failure
                // puts every copy back.
                for f in (0..self.num_fats as u64).rev() {
                    if let Err(e) = self.wr_sectors(self.fat_start + f * self.fat_sz as u64 + lo, &sb) {
                        if e == FatError::Busy { self.busy_copy("claim", f, lo); return Err(e); }
                        return Err(self.fat_span_rollback(lo, &orig, self.num_fats as u32, e)); // R14 (B)
                    }
                    FAT_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                }
                if let Some(t) = tail_sep {
                    if let Err(e) = self.set_fat_entry_inner(t, run[0]) {
                        if e == FatError::Busy { claimed.set(true); return Err(e); }
                        return Err(self.fat_span_rollback(lo, &orig, self.num_fats as u32, e)); // R14 (B): the tail link failed (its own copies rolled back): the run's copies too
                    }
                }
                Ok(true)
            });
            // Only a busy disk says for certain that the tail does not point at the run: the link's copy 0 is its last write.
            if ok == Err(FatError::Busy) && claimed.get() {
                self.give_back(&run);
            }
            let ok = ok?;
            if ok {
                let l = *run.last().unwrap();
                ALLOC_HINT.store(if l + 1 >= last { 2 } else { l + 1 }, Ordering::Relaxed);
                return Ok(run);
            }
        }
        Err(FatError::Busy)
    }
}

/// POWERMENU (R75): is a deferred directory entry waiting to be written? (the `flushed=` term of `:: POWER:`).
pub fn dirent_pending() -> bool { PEND_VALID.load(Ordering::Acquire) }

// =========================================================================================
// NVMEBOOT (zenbook-ledger Z9) — the NVMe namespace as a FAT BlockSource.
//
// APPENDED AT THE FILE TAIL; every change above is a LINE-NEUTRAL fold (LAWS §5). AHCIBOOT's shape one
// controller over: the source joins `live_sources` at the END, after the SATA disks, so the walk's order
// for every machine without an NVMe namespace is byte-for-byte what it was, and the first-found root rule
// keeps binding whatever the earlier rungs bound.

/// NVMEBOOT: the FAT volume's standing write refusal on the NVMe, as [`BlockSource::write_veto`] reports it.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
const NVME_VETO: &str = "the volume rides the NVMe namespace, which is mounted READ-ONLY for FAT \u{2014} \
                         the block layer admits a write only inside the boot's NVMe root grant, one UnaFS \
                         extent (NVMEBOOT)";

/// NVMEBOOT: append the published NVMe namespace (if any) to a [`live_sources`] list, after the SATA disks.
#[cfg(all(target_arch = "x86_64", feature = "nvme"))]
fn push_nvme_sources(out: &mut alloc::vec::Vec<BlockSource>) {
    if crate::drivers::block::nvme_info().is_some() {
        out.push(BlockSource::Nvme);
    }
}

/// No NVMe handle in this image, so there is nothing to append. Byte-identical to pre-NVMEBOOT.
#[cfg(not(all(target_arch = "x86_64", feature = "nvme")))]
#[inline(always)]
fn push_nvme_sources(_out: &mut alloc::vec::Vec<BlockSource>) {}

// ── PREEMPTOFFARM (zenbook-ledger Z67) — `tests preemptaudit`'s FAT leg. FILE-TAIL append: no line above moves. ──

/// PREEMPTOFFARM: `((irq_on, held) inside [`with_fat_lock`], (irq_on, held) inside [`with_dir_lock`])` — PSTATE.I and this
/// core's preempt-off count read INSIDE each span with a closure that touches no sector (the spans' locks only).
#[cfg(target_arch = "aarch64")]
pub fn preemptoff_span_probe() -> ((bool, bool), (bool, bool)) {
    let probe = || (!crate::arch::irqs_masked(), crate::arch::sched::preemptoff::witness().0);
    (with_fat_lock(probe), with_dir_lock(probe))
}

// ── BUSYKERNEL (LEDGER SR10235) — TAIL-APPENDED: the whole-file read on a FAT handle ───────────────────────────────────
// For the stores that read before any mount table exists (users' bare-boot ladder, holocron's FAT store): the same
// `wholefile_core::read_whole` rule the mount table's `MountTable::read_whole` uses, over this handle's `read_at`. No
// busy retry here (ONE layer, fs/vfs.rs): these callers are service-pass loads that do not latch on an error and are
// asked again next pass, so a Busy is handed up as Busy.
impl FatFs {
    /// The whole of the file `de` (at most `max` bytes), or the refusal: never a part. A directory is `IsDirectory`.
    pub fn read_whole(&self, de: &DirEntry, max: usize) -> Result<alloc::vec::Vec<u8>, wholefile_core::Refusal<FatError>> {
        if de.is_dir {
            return Err(wholefile_core::Refusal::Failed { at: 0, err: FatError::IsDirectory });
        }
        let (fc, size) = (de.first_cluster(), de.size);
        let mut src = wholefile_core::FnSource(|off: u64, len: usize| {
            let mut out = alloc::vec::Vec::new();
            self.read_at(fc, size, off as u32, &mut out, len).map(|()| out)
        });
        wholefile_core::read_whole(&mut src, size as u64, max, (size as usize).max(1))
    }
}

/// BUSYKERNEL: a whole-file refusal in this file's error space — `TooBig` is `Unsupported` (not ours to adopt), a short
/// or long answer is `Io`, the source's own error passes through (Busy stays Busy).
pub fn whole_err(r: wholefile_core::Refusal<FatError>) -> FatError {
    match r {
        wholefile_core::Refusal::TooBig { .. } => FatError::Unsupported, wholefile_core::Refusal::NoMemory { .. } => FatError::NoMemory, // BUSYACCOUNTS (SR10241): no room to hold it is a retryable refusal (was Unsupported = "oversize": users.rs seeded an empty store from it)
        wholefile_core::Refusal::Short { .. } | wholefile_core::Refusal::Long { .. } => FatError::Io,
        wholefile_core::Refusal::Failed { err, .. } => err,
    }
}

// =================================================================================================
// READSIDEFIX (LEDGER SR10249) — TAIL-APPENDED: a FAT mount's refusal in the ONE absence test's words
// (`wholefile_core::presence`): no disk and no FAT volume are absence, busy is busy, a FAT this build does not mount is
// foreign, everything else a volume that is there and did not read. Used by the accounts store (`users::acct_mount_err`)
// and the aarch64 native ACL rebuild.
// =================================================================================================
pub fn answer_of(e: FatError) -> wholefile_core::presence::Answer {
    use wholefile_core::presence::Answer;
    match e {
        FatError::NoDisk => Answer::NoDevice,
        FatError::NotFat => Answer::NoVolume,
        FatError::Busy => Answer::Busy,
        FatError::Unsupported => Answer::Foreign,
        FatError::BadChain | FatError::OutOfVolume => Answer::Damaged, // READSIDEFIX (SR10249, D5): a chain that read and is wrong is damage, not a read error
        _ => Answer::Failed,
    }
}

/// The ONE absence test for a FAT store: `presence(answer_of(e)) == Absent`.
pub fn store_absent(e: FatError) -> bool {
    wholefile_core::presence::is_absent(answer_of(e))
}

// FATREPLACE (LEDGER SR10253): the kernel half of `fatswap_core`'s chain swap — a CHILD module, so it calls the
// primitives above (claim_run, write_span, read_span, rd/wr_sector, with_dir_lock_src, free_chain) instead of copying them.
pub mod replace; pub mod nameover;

// =========================================================================================
// FATREPLACE R14 (SR10253) — the directory lock's body, the PEND wrappers and the compare-under-DIR helpers.
// APPENDED AT THE FILE TAIL; the changes above are line-neutral folds (LAWS §5).

/// The owner of [`DIR_MUTATION`] plus one (0 = none), and its nesting depth. See [`with_dir_lock`].
static DIR_OWNER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DIR_DEPTH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The owner-keyed re-entrant body of [`with_dir_lock`]; the caller is already preempt-off. `irq` = the caller is
/// in IRQ context (aarch64): never nest there (no ISR takes this lock; the plain path keeps a violation visible).
#[inline]
fn dir_lock_body<R>(irq: bool, f: impl FnOnce() -> R) -> R {
    let id = replace::me().wrapping_add(1);
    if !irq && DIR_OWNER.load(Ordering::Acquire) == id {
        DIR_DEPTH.fetch_add(1, Ordering::AcqRel);
        let r = f();
        DIR_DEPTH.fetch_sub(1, Ordering::AcqRel);
        return r;
    }
    let _guard = DIR_MUTATION.lock();
    DIR_OWNER.store(id, Ordering::Release);
    DIR_DEPTH.store(1, Ordering::Release);
    #[cfg(all(target_arch = "x86_64", feature = "witness"))]
    let r = x86_rmw_tripwire(&DIR_RMW_INFLIGHT, &DIR_RMW_OVERLAPS, "directory-sector", f);
    #[cfg(not(all(target_arch = "x86_64", feature = "witness")))]
    let r = f();
    DIR_DEPTH.store(0, Ordering::Release);
    DIR_OWNER.store(0, Ordering::Release);
    r
}

/// The directory lock if it can be had without waiting (its owner already, or a free `try_lock`); `None` = held by
/// another owner, `f` not run. For the card's idle flush (x86 Sdhc), which must never spin.
#[allow(dead_code)]
fn try_with_dir_lock<R>(f: impl FnOnce() -> R) -> Option<R> {
    crate::arch::sched::preemptoff::scoped(|| {
        let id = replace::me().wrapping_add(1);
        if DIR_OWNER.load(Ordering::Acquire) == id {
            DIR_DEPTH.fetch_add(1, Ordering::AcqRel);
            let r = f();
            DIR_DEPTH.fetch_sub(1, Ordering::AcqRel);
            return Some(r);
        }
        let _guard = DIR_MUTATION.try_lock()?;
        DIR_OWNER.store(id, Ordering::Release);
        DIR_DEPTH.store(1, Ordering::Release);
        let r = f();
        DIR_DEPTH.store(0, Ordering::Release);
        DIR_OWNER.store(0, Ordering::Release);
        Some(r)
    })
}

impl FatFs {
    /// R14 (B): put each copy `0..olds.len()`'s FAT word for the entry at `(sec, within)` back to `olds[k]`; the copy
    /// whose write failed is included (a failed write may have landed). The caller holds the FAT lock. Answers `e`
    /// when every rollback write answered Ok (so a Busy stays true to "a Busy call mutated nothing", as the next
    /// reader sees it), else `Io`.
    fn fat_word_rollback(&self, sec: u64, within: usize, olds: &[u32], e: FatError) -> FatError {
        let mut ok = true;
        for (k, &w) in olds.iter().enumerate() {
            let lba = self.fat_start + k as u64 * self.fat_sz as u64 + sec;
            let mut buf = [0u8; SECTOR_SIZE];
            if self.rd_sector(lba, &mut buf).is_err() {
                ok = false;
                continue;
            }
            match self.kind {
                FatKind::Fat16 => buf[within..within + 2].copy_from_slice(&(w as u16).to_le_bytes()),
                FatKind::Fat32 => buf[within..within + 4].copy_from_slice(&w.to_le_bytes()),
            }
            ok &= self.wr_sector(lba, &buf).is_ok();
        }
        if ok { e } else { FatError::Io }
    }

    /// R14 (B): write the FAT span `orig` (sectors from `lo`) back to copies `0..copies` after a failed claim. The
    /// caller holds the FAT lock. Answers `e` when every rollback write answered Ok, else `Io`.
    fn fat_span_rollback(&self, lo: u64, orig: &[u8], copies: u32, e: FatError) -> FatError {
        let mut ok = true;
        for k in 0..copies as u64 {
            ok &= self.wr_sectors(self.fat_start + k * self.fat_sz as u64 + lo, orig).is_ok();
        }
        if ok { e } else { FatError::Io }
    }

    /// Witness: pin the allocator's first-fit hint (`tests replace` leg `claimfault`).
    #[cfg(feature = "witness")]
    pub(crate) fn set_alloc_hint(&self, c: u32) {
        ALLOC_HINT.store(c, Ordering::Relaxed);
    }
}

/// R14 (removable.rs `fat1_set`): run `f` under the FAT-table lock, for a FAT-sector RMW done outside this file.
pub(crate) fn with_fat_table_lock<R>(f: impl FnOnce() -> R) -> R {
    with_fat_lock(f)
}

impl FatFs {
    /// R14: THE create slot write (both 8.3 creates): under DIR, the scanned slot must still read free (byte 0 is 0x00 or
    /// 0xE5), else `Stale` with nothing written; then a fresh 32-byte entry: the 11-byte name, `attr` without the label
    /// bit, JD17's last-write stamp, zeros elsewhere (first cluster 0, size 0). Byte-for-byte the body the two creates
    /// carried as verbatim twins before R14.
    fn create_slot_write(&self, lba: u64, off: usize, raw: &[u8; 11], attr: u8, site: &str) -> Result<(DirEntry, u64, usize), FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, site, || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            if buf[off] != 0x00 && buf[off] != 0xE5 {
                return Err(FatError::Stale); // taken since the scan: nothing written, the caller rescans
            }
            for b in buf[off..off + 32].iter_mut() {
                *b = 0;
            }
            buf[off..off + 11].copy_from_slice(raw);
            buf[off + 11] = attr & !0x08;
            let (mt, md) = crate::clock::fat_stamp();
            buf[off + 22..off + 24].copy_from_slice(&mt.to_le_bytes());
            buf[off + 24..off + 26].copy_from_slice(&md.to_le_bytes());
            self.wr_sector(lba, &buf)?;
            match classify_dir_slot(&buf[off..off + 32]) {
                DirSlot::Entry(de) => Ok((de, lba, off)),
                _ => Err(FatError::Io), // unreachable: we just wrote a valid non-empty, non-LFN entry
            }
        })
    }

    /// Witness: the create slot write at a GIVEN slot (`tests replace` leg `stalewriters` (a)).
    #[cfg(feature = "witness")]
    pub(crate) fn create_slot_at(&self, lba: u64, off: usize, name: &str) -> Result<(DirEntry, u64, usize), FatError> {
        let raw = format_83(name).ok_or(FatError::Unsupported)?;
        self.create_slot_write(lba, off, &raw, 0x20, "create_slot_at")
    }
}

impl FatFs {
    /// R14: read the slot under DIR and require a live entry (file or directory) naming `first` (and `name`, when
    /// given); `Stale` otherwise. Writes nothing.
    fn slot_check(&self, lba: u64, off: usize, name: Option<&[u8; 11]>, first: u32) -> Result<(), FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, "slot_check", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            if replace::slot_entry_is(&buf, off, name, Some(first)) { Ok(()) } else { Err(FatError::Stale) }
        })
    }

    /// R14: [`FatFs::mark_dir_deleted`] that first re-checks, in the same RMW under DIR, that the slot is a live entry
    /// naming `first` (and `name`, when given); `Stale` with nothing written otherwise. Then the LFN run's earlier
    /// sectors, as `mark_dir_deleted` does.
    pub(crate) fn mark_dir_deleted_if(&self, dir_lba: u64, dir_off: usize, name: Option<&[u8; 11]>, first: u32) -> Result<(), FatError> {
        if dir_off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, "mark_dir_deleted_if", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(dir_lba, &mut buf)?;
            if !replace::slot_entry_is(&buf, dir_off, name, Some(first)) {
                return Err(FatError::Stale);
            }
            crate::fs::openobj::fat_slot_gone(self.source, dir_lba, dir_off); // PATHAUTH3 R2.5 (SR10269): as `mark_dir_deleted`
            let trail = lfn_retire_in_sector(&mut buf, dir_off, None);
            self.wr_sector(dir_lba, &buf)?;
            Ok(trail)
        })
        .map(|trail| self.lfn_retire_prior(dir_lba, trail))
    }

    /// R14: [`FatFs::delete_located`] that also compares the 11-byte name the caller located (closes the narrow reuse
    /// of the same slot AND the same first cluster between a locate and a delete). The FatBackend unlink uses it.
    pub fn delete_located_named(&self, dir_lba: u64, dir_off: usize, name: &[u8; 11], first_cluster: u32) -> Result<alloc::vec::Vec<u32>, FatError> {
        self.slot_check(dir_lba, dir_off, Some(name), first_cluster)?;
        let _ = self.chain_clusters(first_cluster)?;
        self.mark_dir_deleted_if(dir_lba, dir_off, Some(name), first_cluster)?;
        self.free_chain(first_cluster)
    }
}

impl FatFs {
    /// R14: [`FatFs::write_dir_entry_fields`] that first re-checks, in the same RMW under DIR, that the slot is a live
    /// entry naming `expect_first` (and `name`, when given); `Stale` with nothing written otherwise.
    fn write_dir_entry_fields_if(&self, lba: u64, off: usize, name: Option<&[u8; 11]>, expect_first: u32, first_cluster: u32, size: u32) -> Result<(), FatError> {
        if off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, "write_dir_entry_fields_if", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            if !replace::slot_entry_is(&buf, off, name, Some(expect_first)) {
                return Err(FatError::Stale);
            }
            buf[off + 20..off + 22].copy_from_slice(&((first_cluster >> 16) as u16).to_le_bytes());
            buf[off + 26..off + 28].copy_from_slice(&((first_cluster & 0xFFFF) as u16).to_le_bytes());
            buf[off + 28..off + 32].copy_from_slice(&size.to_le_bytes());
            self.wr_sector(lba, &buf)
        })
    }
}


impl FatFs {
    /// FATREPLACE R15 (review item 6, the ONE place FSInfo is touched): this driver does not keep FAT32's
    /// `FSI_Free_Count` exact, so before this volume's first FAT-table write of the boot (claim, free, or a write that
    /// may leak) the primary FSInfo sector's free count is set to `0xFFFFFFFF`, which the FAT specification defines as
    /// "unknown, compute it". `FSI_Nxt_Free` is a hint and is left alone; the backup FSInfo copy is not written. Called
    /// from the three FAT-table write entries (`set_fat_entry`, `alloc_cluster`, `claim_run`). Once per (source,
    /// partition, volume id) per boot; a failed write is retried at the next FAT write and never fails that write.
    /// Residuals: a volume removed, written exactly by another OS and re-inserted in the same boot is not re-marked; a
    /// volume whose source refuses the FSInfo write (a veto or a refusal, not Io/Busy) is "not markable": it is marked
    /// done after one logged refusal, and its free count stays whatever was on the medium.
    fn fsinfo_unknown(&self) {
        static DONE: crate::sync::Mutex<alloc::vec::Vec<(BlockSource, u64, u32)>> = crate::sync::Mutex::new(alloc::vec::Vec::new());
        if self.kind != FatKind::Fat32 {
            return;
        }
        let key = (self.source, self.part_lba, self.vol_id);
        if DONE.lock().iter().any(|k| *k == key) {
            return;
        }
        let mut boot = [0u8; SECTOR_SIZE];
        if self.rd_sector(self.part_lba, &mut boot).is_err() {
            return;
        }
        let fsi = u16le(&boot, 48) as u64;
        if fsi == 0 || fsi == 0xFFFF || fsi >= self.reserved as u64 {
            DONE.lock().push(key); // no FSInfo sector on this volume: nothing to mark
            return;
        }
        let mut s = [0u8; SECTOR_SIZE];
        if self.rd_sector(self.part_lba + fsi, &mut s).is_err() {
            return;
        }
        if u32le(&s, 0) != 0x4161_5252 || u32le(&s, 484) != 0x6141_7272 || u32le(&s, 508) != 0xAA55_0000 {
            DONE.lock().push(key); // not a valid FSInfo sector: readers ignore it
            return;
        }
        if u32le(&s, 488) != 0xFFFF_FFFF {
            s[488..492].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            match self.wr_sector(self.part_lba + fsi, &s) {
                Ok(()) => {}
                Err(FatError::Io) | Err(FatError::Busy) => return, // a device fault: retried at the next FAT write
                Err(e) => {
                    // R16 (review item 5): a veto or refusal (the boot FAT's seam, a read-only source, out of volume) will
                    // answer the same every time: mark the volume done and say so once, instead of retrying per FAT write.
                    static SAID: AtomicBool = AtomicBool::new(false);
                    if !SAID.swap(true, Ordering::Relaxed) {
                        serial_println!("[fat] fsinfo not markable lba={} err={:?} (free count left as it was)", self.part_lba + fsi, e);
                    }
                }
            }
        }
        DONE.lock().push(key);
    }
}

// ─────────── MOVEWIN R2 — the by-reference move copies the whole entry; the caller's step between W1 and W2 ───────────
impl FatFs {
    /// FATMOVE: [`FatFs::move_entry_at`] with no step between W1 and W2 (every caller but the aarch64 EL0 volume's
    /// `FatBackend::rename`, which moves the owner row there).
    pub fn move_entry(&self, src_parent: u32, leaf: &str, dst_parent: u32, new_leaf: &str) -> Result<(DirEntry, u64, usize), FatError> {
        self.move_entry_at(src_parent, leaf, dst_parent, new_leaf, &mut |_, _, _, _| true)
    }

    /// [`FatFs::rename_entry_at`] with no step before a relocating long-name rename's R1.
    pub fn rename_entry(&self, parent_first_cluster: u32, old_leaf: &str, new_leaf: &str) -> Result<(DirEntry, u64, usize), FatError> {
        self.rename_entry_at(parent_first_cluster, old_leaf, new_leaf, &mut |_, _, _, _| true)
    }

    /// MOVEWIN R2 (W2): one compared sector RMW under DIR. The slot must be a live entry carrying `name` (when given)
    /// and naming `expect_first`; then bytes 11..32 of the slot (attribute, NTRes case bits, create tenth/time/date,
    /// access date, first-cluster high, modify time/date, first-cluster low, size) become `fields`. The 11 name bytes
    /// stay the slot's own. `Stale` with nothing written on a compare miss.
    fn write_dir_entry_copy_if(&self, lba: u64, off: usize, name: Option<&[u8; 11]>, expect_first: u32, fields: &[u8]) -> Result<(), FatError> {
        if off + 32 > SECTOR_SIZE || fields.len() != 21 {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, "write_dir_entry_copy_if", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut buf)?;
            if !replace::slot_entry_is(&buf, off, name, Some(expect_first)) {
                return Err(FatError::Stale);
            }
            buf[off + 11..off + 32].copy_from_slice(fields);
            self.wr_sector(lba, &buf)
        })
    }
}

// ─────────── MOVEWIN R2 §4 — the resolve at mount: two live names on one chain become one; nothing is freed ───────────
//
// A cut between a move's W2 (the destination names the chain) and W3 (the source is retired), or between a relocating
// long-name rename's R1 and R2, leaves two live short entries naming one first cluster with the same size. The resolve
// walks every directory once, groups the live short entries by first cluster, and retires ONE name of a group of exactly
// two whose bytes 11..32 are equal except the access date (18..19) — the pair a UnaOS cut leaves, since W2 copies 11..32
// and R1 writes the old entry whole under the new name. Anything else (three names, two sizes, other fields, owner rows
// that differ on the EL0 volume, an open descriptor) is LEFT for a checker and said on the wire. It never calls
// `free_chain` and never writes a FAT entry: the only writes are directory sectors and, on the aarch64 EL0 volume, the
// owner store. Lock order: the volume slot (`vol_lock`) for the whole run, then per pair NAMESPACE (EL0 volume), then DIR.
// On the EL0 volume a pair is retired in the move's own order (M1): the owner row is copied to the kept slot, then the
// retired name gets `0xE5` (and its earlier-sector LFN slots), then the retired slot's row is cleared.
//
// A card written on another machine can carry a planted second name on a chain at a lower (lba, off); the resolve then
// keeps the planted name and retires the real one (and on the EL0 volume the owner row follows to the planted name).
// That gives nothing that write access to the card does not already give: such a writer can delete the name or
// cross-link the chain directly.

/// What one resolve run did.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resolve {
    /// Live short entries walked (files and folders, `.`/`..`, LFN slots and labels not counted).
    pub scanned: u32,
    /// Groups of exactly two names with equal size and kind (candidates).
    pub pairs: u32,
    /// Names retired.
    pub retired: u32,
    /// Groups left for a checker (logged).
    pub left: u32,
    /// Nothing was resolved: a read failed, the entry cap was passed, or the volume slot was busy.
    pub skipped: bool,
    /// Skipped because the volume or the disk was busy: worth asking again (F76, SR10531).
    pub busy: bool,
    /// The smallest first cluster of any record (`u32::MAX` = none): the fixture's witness that the `first < 2`
    /// skip held.
    pub min_first: u32,
}

/// One live short entry, as walked.
#[derive(Clone, Copy)]
struct ResRec {
    first: u32,
    size: u32,
    lba: u64,
    off: usize,
    is_dir: bool,
    parent: u32,
    name: [u8; 11],
}

/// More records than this: resolve nothing (about 48 B per record, 3 MiB at the cap).
const RESOLVE_CAP: usize = 65_536;

/// M4: two 32-byte entries are one file's if bytes 11..32 agree except the access date (18..19); or a cut `nameover::over` left them.
fn resolve_fields_match(x: &[u8], y: &[u8]) -> bool {
    x[11..18] == y[11..18] && x[20..32] == y[20..32] || nameover::stays_first(x, y).is_some()
}

/// The 8.3 display of an 11-byte name field (`NAME.EXT`), the owner rebuild's key for a root entry.
fn resolve_name83(n: &[u8; 11]) -> String {
    let base = core::str::from_utf8(&n[0..8]).unwrap_or("").trim_end();
    let ext = core::str::from_utf8(&n[8..11]).unwrap_or("").trim_end();
    if ext.is_empty() { String::from(base) } else { alloc::format!("{}.{}", base, ext) }
}

impl FatFs {
    /// MOVEWIN R2: resolve two-name pairs on this volume (see the block above). `why` is `dirty`, `boot` or `fixture`.
    pub fn resolve_duplicates(&self, why: &str) -> Resolve {
        let vol = self.source.name();
        let mut out = Resolve { min_first: u32::MAX, ..Default::default() };
        let Some(_vl) = replace::vol_lock("resolve", self.source) else {
            serial_println!("[fat] resolve: vol={} skipped busy ::", vol);
            (out.skipped, out.busy) = (true, true);
            return out;
        };
        let root_key = match self.kind {
            FatKind::Fat32 => self.root_cluster,
            FatKind::Fat16 => 0,
        };
        // Walk: breadth-first from the root, every directory chain read once.
        let mut recs: alloc::vec::Vec<ResRec> = alloc::vec::Vec::new();
        let mut queue: alloc::collections::VecDeque<(u32, Option<u32>)> = alloc::collections::VecDeque::new();
        let mut seen: alloc::collections::BTreeSet<u32> = alloc::collections::BTreeSet::new();
        queue.push_back((root_key, self.dir_start(0)));
        seen.insert(root_key);
        let mut over = false;
        let mut read_err = false;
        while let Some((key, start)) = queue.pop_front() {
            let r = self.walk_dir_sectors(start, |lba, sec| {
                for i in 0..(SECTOR_SIZE / 32) {
                    let o = i * 32;
                    let b0 = sec[o];
                    if b0 == 0x00 {
                        return true; // the directory's end marker
                    }
                    let attr = sec[o + 11];
                    if b0 == 0xE5 || attr & 0x3F == 0x0F || attr & 0x08 != 0 {
                        continue;
                    }
                    if &sec[o..o + 11] == b".          " || &sec[o..o + 11] == b"..         " {
                        continue;
                    }
                    out.scanned += 1;
                    let first = replace::slot_first(sec, o);
                    let is_dir = attr & 0x10 != 0;
                    if is_dir && self.valid_cluster(first) && seen.insert(first) {
                        queue.push_back((first, Some(first)));
                    }
                    if first < 2 || first >= self.count_of_clusters + 2 {
                        continue; // empty files all share first 0 and are never touched; an out-of-volume head is a checker's
                    }
                    if recs.len() >= RESOLVE_CAP {
                        over = true;
                        return true;
                    }
                    let mut name = [0u8; 11];
                    name.copy_from_slice(&sec[o..o + 11]);
                    out.min_first = out.min_first.min(first);
                    recs.push(ResRec { first, size: u32le(sec, o + 28), lba, off: o, is_dir, parent: key, name });
                }
                false
            });
            if let Err(e) = r {
                read_err = true;
                out.busy = e == FatError::Busy;
                break;
            }
            if over {
                break;
            }
        }
        if read_err {
            serial_println!("[fat] resolve: vol={} skipped read-error ::", vol);
            out.skipped = true;
            return out;
        }
        if over {
            serial_println!("[fat] resolve: vol={} skipped entries>{} ::", vol, RESOLVE_CAP);
            out.skipped = true;
            return out;
        }
        // Group by first cluster.
        recs.sort_unstable_by_key(|r| (r.first, r.lba, r.off));
        let mut i = 0usize;
        while i < recs.len() {
            let mut j = i + 1;
            while j < recs.len() && recs[j].first == recs[i].first {
                j += 1;
            }
            let g = &recs[i..j];
            i = j;
            if g.len() < 2 {
                continue;
            }
            let first = g[0].first;
            match self.fat_entry_copy(first, 0) {
                Ok(e) if e == 0 || self.is_bad(e) => continue, // a free or bad head: a broken entry, never a candidate
                Ok(_) => {}
                Err(_) => {
                    out.left += 1;
                    serial_println!("[fat] resolve: first={} names={} left for a checker reason=fat-read", first, g.len());
                    continue;
                }
            }
            let sizes = g.iter().map(|r| alloc::format!("{}", r.size)).collect::<alloc::vec::Vec<_>>().join(",");
            if g.len() != 2 || g[0].size != g[1].size || g[0].is_dir != g[1].is_dir {
                out.left += 1;
                serial_println!("[fat] resolve: first={} names={} sizes={} left for a checker reason=group", first, g.len(), sizes);
                continue;
            }
            out.pairs += 1;
            match self.resolve_pair(&g[0], &g[1], root_key) {
                Ok((k, r)) => {
                    out.retired += 1;
                    serial_println!("[fat] resolve: first={} kept={}:{} retired={}:{} kind={}", first, k.lba, k.off, r.lba, r.off, if k.is_dir { "dir" } else { "file" });
                }
                Err(why) => {
                    out.left += 1;
                    serial_println!("[fat] resolve: first={} names=2 sizes={} left for a checker reason={}", first, sizes, why);
                }
            }
        }
        serial_println!("[fat] resolve: vol={} why={} scanned={} pairs={} retired={} left={} freed=0 ::", vol, why, out.scanned, out.pairs, out.retired, out.left);
        out
    }

    /// The `..` entry of the folder whose chain starts at `first` (the second slot of its first sector): the first cluster
    /// it names, `None` when that slot is not a `..` entry or does not read.
    fn resolve_dotdot(&self, first: u32) -> Option<u32> {
        let mut b = [0u8; SECTOR_SIZE];
        self.rd_sector(self.cluster_lba(first), &mut b).ok()?;
        if &b[32..43] != b"..         " {
            return None;
        }
        Some(replace::slot_first(&b, 32))
    }

    /// One candidate pair (`a` is the lower (lba, off)): retire one name, or say why it is left.
    fn resolve_pair(&self, a: &ResRec, b: &ResRec, root_key: u32) -> Result<(ResRec, ResRec), &'static str> {
        // M4: the fields, read now (the walk kept only the name, head and size).
        let (mut sa, mut sb) = ([0u8; SECTOR_SIZE], [0u8; SECTOR_SIZE]);
        self.rd_sector(a.lba, &mut sa).map_err(|_| "read")?;
        self.rd_sector(b.lba, &mut sb).map_err(|_| "read")?;
        if !resolve_fields_match(&sa[a.off..a.off + 32], &sb[b.off..b.off + 32]) {
            return Err("fields");
        }
        // NATIVEFILE: a cut `nameover::over` says itself which name stays.
        let told = nameover::stays_first(&sa[a.off..a.off + 32], &sb[b.off..b.off + 32]);
        // Which name: a file keeps the lower (lba, off); a folder keeps the name whose parent its `..` names (M5: a `..` of 0
        // is the root), else the lower.
        let (mut kept, mut ret) = if let Some(first) = told {
            if first { (*a, *b) } else { (*b, *a) }
        } else if a.is_dir {
            match self.resolve_dotdot(a.first) {
                Some(d) => {
                    let d = if d == 0 { root_key } else { d };
                    match (a.parent == d, b.parent == d) {
                        (false, true) => (*b, *a),
                        _ => (*a, *b),
                    }
                }
                None => (*a, *b),
            }
        } else {
            (*a, *b)
        };
        let src = self.source;
        let _ns = replace::ns_hold(src); // M6: the volume slot, then NAMESPACE, then DIR
        if replace::slot_open(src, a.lba, a.off) || replace::slot_open(src, b.lba, b.off) {
            return Err("open");
        }
        // SR10299: a marked file's row may be on the volume only; one that cannot be read now leaves the pair as it is.
        let ma = replace::acl_load(self, src, a.lba, a.off, a.first).map_err(|_| "rows-unread")?;
        let mb = replace::acl_load(self, src, b.lba, b.off, b.first).map_err(|_| "rows-unread")?;
        let marked = ma == Some(true) || mb == Some(true);
        let mut rows = replace::acl_rows(src, (kept.lba, kept.off), (ret.lba, ret.off));
        // REVIEW-R1 condition 2b: a root/subfolder file pair where only the ROOT slot is owned keeps the root name. A
        // root slot's row is the durable one (the rebuild resolves root names only, LEDGER SO35); moving it onto the
        // subfolder name would leave a RAM-only row and the file public after the next reboot.
        if told.is_none() && rows == 2 && ret.parent == root_key && kept.parent != root_key {
            core::mem::swap(&mut kept, &mut ret);
            rows = 1;
        }
        if rows == 4 && told.is_none() {
            return Err("rows"); // M4: both slots owned, by different rows
        }
        // M1: the row to the kept slot first (only when the kept slot has none), then the 0xE5, then the retired row.
        if rows == 0 || rows == 2 {
            replace::rtrace::step(b'm');
            let key = if kept.parent == root_key { Some(resolve_name83(&kept.name)) } else { None };
            if !replace::acl_move(src, ret.lba, ret.off, kept.lba, kept.off, key.as_deref(), kept.first, marked) {
                return Err("acl");
            }
        }
        replace::rtrace::step(b'e');
        self.resolve_retire_if(&kept, &ret).map_err(|_| "stale")?;
        replace::rtrace::step(b'c');
        let _ = replace::acl_clear(src, ret.lba, ret.off);
        Ok((kept, ret))
    }

    /// The retire under DIR: both slots must still be the live entries walked (name, head) with fields equal (M4); then the
    /// retired short entry gets `0xE5` with its same-sector LFN slots in one write, then its earlier-sector LFN slots.
    fn resolve_retire_if(&self, kept: &ResRec, ret: &ResRec) -> Result<(), FatError> {
        let trail = with_dir_lock_src(self.source, "resolve_retire", || {
            let mut rb = [0u8; SECTOR_SIZE];
            self.rd_sector(ret.lba, &mut rb)?;
            let mut kb = [0u8; SECTOR_SIZE];
            if kept.lba == ret.lba {
                kb = rb;
            } else {
                self.rd_sector(kept.lba, &mut kb)?;
            }
            if !replace::slot_entry_is(&kb, kept.off, Some(&kept.name), Some(kept.first))
                || !replace::slot_entry_is(&rb, ret.off, Some(&ret.name), Some(ret.first))
                || !resolve_fields_match(&kb[kept.off..kept.off + 32], &rb[ret.off..ret.off + 32])
            {
                return Err(FatError::Stale);
            }
            let t = lfn_retire_in_sector(&mut rb, ret.off, None);
            self.wr_sector(ret.lba, &rb)?;
            Ok(t)
        })?;
        self.lfn_retire_prior(ret.lba, trail);
        Ok(())
    }
}

/// NATIVEFILE: x86, where the boot FAT is the system's writable volume (it is read-only beside a native root): [`resolve_boot_once`] in a
/// task of its own, when the volume says that it was not closed cleanly. A removable disk is mended before it is mounted (`removable::resolve_task`).
#[cfg(target_arch = "x86_64")]
fn resolve_boot_task(_: usize) {
    resolve_boot_once();
}

/// MOVEWIN R2 (M2): the aarch64 EL0 volume's resolve, once per boot, after the owner rows are rebuilt and before the EL0
/// fixture chain runs (`u7_launcher`). That volume has no managed clean bit, so every boot is treated as dirty.
pub fn resolve_boot_once() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Ok(fs) = mount() {
        let _ = fs.resolve_duplicates("boot");
    }
}

impl FatFs {
    /// MOVEWIN R2 (M11, the aarch64 planted-pair leg): plant a two-name pair in the root — `a` a live file with `data`,
    /// `b` a second entry carrying `a`'s bytes 11..32 (its head, size and fields) — the state another OS's cross-link,
    /// or a cut move, leaves. Answers `(a_lba, a_off, b_lba, b_off, first)`. Leftovers of an earlier boot are removed
    /// first. Witness builds only.
    #[cfg(feature = "witness")]
    pub fn fx_plant_pair(&self, a: &str, b: &str, data: &[u8]) -> Option<(u64, usize, u64, usize, u32)> {
        if let Ok((_, l, o)) = self.find_located(b) {
            let _ = self.mark_dir_deleted(l, o);
        }
        if let Ok((d, l, o)) = self.find_located(a) {
            let _ = self.delete_located(l, o, d.first_cluster());
        }
        let (_, la, oa) = self.create_in_dir(0, a, 0x20).ok()?;
        self.write_grow(0, 0, la, oa, 0, data).ok()?;
        let (ade, la, oa) = self.find_located(a).ok()?;
        let (_, lb, ob) = self.create_in_dir(0, b, 0x20).ok()?;
        let mut sa = [0u8; SECTOR_SIZE];
        self.rd_sector(la, &mut sa).ok()?;
        let mut f = [0u8; 21];
        f.copy_from_slice(&sa[oa + 11..oa + 32]);
        let raw = format_83(b)?;
        self.write_dir_entry_copy_if(lb, ob, Some(&raw), 0, &f).ok()?;
        Some((la, oa, lb, ob, ade.first_cluster()))
    }
}

// PATHAUTH3 R2.6 (LEDGER SR10269): the raw 32 bytes of the directory slot at (`dir_lba`, `dir_off`) — one sector read.
// `DirEntry` does not keep the create stamp; `pathauth_core::fat_obj_live` compares it.
impl FatFs {
    pub fn entry_raw_at(&self, dir_lba: u64, dir_off: usize) -> Result<[u8; 32], FatError> {
        if dir_off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        let mut buf = [0u8; SECTOR_SIZE];
        self.rd_sector(dir_lba, &mut buf)?;
        let mut raw = [0u8; 32];
        raw.copy_from_slice(&buf[dir_off..dir_off + 32]);
        Ok(raw)
    }
}

// =====================================================================================================================
// HELDHOME (LEDGER SR10305) — a FOLDER moved to another parent, in steps `fs::heldhome::fat_move` journals. `move_entry`
// still refuses folders. A folder's clusters never move and are never freed here.
// =====================================================================================================================
impl FatFs {
    /// The data cluster the sector `lba` is in (`None`: before the data region or past it).
    pub fn lba_cluster(&self, lba: u64) -> Option<u32> {
        let first = self.cluster_lba(2);
        let c = lba.checked_sub(first)? / self.sec_per_clus as u64 + 2;
        u32::try_from(c).ok().filter(|&c| self.valid_cluster(c))
    }

    /// Is `cluster` in use, and does it start a folder whose `.` entry names it?
    pub fn dir_names_itself(&self, cluster: u32) -> bool {
        if !self.valid_cluster(cluster) || !matches!(self.fat_entry_copy(cluster, 0), Ok(e) if e != 0) {
            return false;
        }
        let mut b = [0u8; SECTOR_SIZE];
        self.rd_sector(self.cluster_lba(cluster), &mut b).is_ok()
            && &b[0..11] == b".          "
            && b[11] & 0x10 != 0
            && &b[32..43] == b"..         "
            && pathauth_core::fat_raw_cluster(b[0..32].try_into().unwrap_or(&[0; 32])) == cluster
    }

    /// Point an entry at `cluster` with `size` (the witness plants a loop and a shared chain, and mends them).
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub fn heldwit_entry(&self, lba: u64, off: usize, cluster: u32, size: u32) -> bool {
        self.write_dir_entry_fields(lba, off, cluster, size).is_ok()
    }

    /// The first cluster the folder's `..` entry names (the witness's question).
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub fn dotdot(&self, cluster: u32) -> Option<u32> {
        self.entry_raw_at(self.cluster_lba(cluster), 32).ok().map(|r| pathauth_core::fat_raw_cluster(&r))
    }

    /// Point the `..` entry of the folder at `cluster` at `parent` (0 = the volume's root). One sector write.
    pub fn set_dotdot(&self, cluster: u32, parent: u32) -> Result<(), FatError> {
        if !self.dir_names_itself(cluster) {
            return Err(FatError::BadChain);
        }
        let lba = self.cluster_lba(cluster);
        with_dir_lock_src(self.source, "set_dotdot", || {
            let mut b = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut b)?;
            b[52..54].copy_from_slice(&((parent >> 16) as u16).to_le_bytes());
            b[58..60].copy_from_slice(&(parent as u16).to_le_bytes());
            self.wr_sector(lba, &b)
        })
    }

    /// Make sure the folder at `dir` has a free slot, growing it when it is full.
    pub fn reserve_slot(&self, dir: u32) -> Result<(), FatError> {
        self.free_slot_in_dir_chain(dir).map(|_| ())
    }

    /// Give the folder whose entry is at (`src_lba`, `src_off`) a second name, `leaf` (8.3), in the folder at `dir`: one
    /// slot, one sector write, its cluster already in it. The caller marks the first name deleted next.
    pub fn link_dir(&self, dir: u32, leaf: &str, src_lba: u64, src_off: usize) -> Result<(), FatError> {
        let name = format_83(leaf).ok_or(FatError::Unsupported)?;
        let mut raw = self.entry_raw_at(src_lba, src_off)?;
        if raw[11] & 0x18 != 0x10 || pathauth_core::fat_raw_cluster(&raw) < 2 {
            return Err(FatError::Unsupported);
        }
        raw[..11].copy_from_slice(&name);
        raw[12] = 0; // the case bits belonged to the old name
        match self.locate_in_dir(dir, leaf) {
            Err(FatError::NotFound) => {}
            Ok(_) => return Err(FatError::Unsupported),
            Err(e) => return Err(e),
        }
        let (lba, off) = self.free_slot_in_dir_chain(dir)?;
        with_dir_lock_src(self.source, "link_dir", || {
            let mut b = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut b)?;
            if b[off] != 0 && b[off] != 0xE5 {
                return Err(FatError::Io); // the slot was taken since it was found
            }
            b[off..off + 32].copy_from_slice(&raw);
            self.wr_sector(lba, &b)
        })
    }
}

// ── SR10299: the owned mark. FILE-TAIL append: no line above moves. ──

/// The bit of a directory entry's reserved byte 12 that says "this file has an owner row on the native volume". Bits 3
/// and 4 are the lowercase flags other systems use; this one no system assigns. A rename and a size publish keep it.
#[cfg(target_arch = "aarch64")]
const OWNED_MARK: u8 = 0x40;
/// The same byte: a file laid beside the one it replaces (`bus write`), not in its place yet. The boot looks for it.
#[cfg(target_arch = "aarch64")]
const BESIDE_MARK: u8 = 0x20;

#[cfg(target_arch = "aarch64")]
impl FatFs {
    /// Does the entry at (`dir_lba`, `dir_off`) carry the owned mark?
    pub fn owned_mark(&self, dir_lba: u64, dir_off: usize) -> Result<bool, FatError> {
        self.entry_mark(dir_lba, dir_off, OWNED_MARK)
    }

    /// Is this a file laid beside another and not in its place yet?
    pub fn beside_mark(&self, dir_lba: u64, dir_off: usize) -> Result<bool, FatError> {
        self.entry_mark(dir_lba, dir_off, BESIDE_MARK)
    }

    /// Mark this entry as laid beside, or take that mark off.
    pub fn mark_beside(&self, dir_lba: u64, dir_off: usize, on: bool) -> Result<(), FatError> {
        self.set_entry_mark(dir_lba, dir_off, BESIDE_MARK, on)
    }

    fn entry_mark(&self, dir_lba: u64, dir_off: usize, bit: u8) -> Result<bool, FatError> {
        if dir_off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        let mut buf = [0u8; SECTOR_SIZE];
        self.rd_sector(dir_lba, &mut buf)?;
        Ok(buf[dir_off + 12] & bit != 0)
    }

    /// Set or clear the owned mark, a sector RMW under the directory lock. No write when it already reads so.
    pub fn mark_owned(&self, dir_lba: u64, dir_off: usize, on: bool) -> Result<(), FatError> {
        self.set_entry_mark(dir_lba, dir_off, OWNED_MARK, on)
    }

    fn set_entry_mark(&self, dir_lba: u64, dir_off: usize, bit: u8, on: bool) -> Result<(), FatError> {
        if dir_off + 32 > SECTOR_SIZE {
            return Err(FatError::Io);
        }
        with_dir_lock_src(self.source, "set_entry_mark", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(dir_lba, &mut buf)?;
            let was = buf[dir_off + 12];
            let now = if on { was | bit } else { was & !bit };
            if now == was {
                return Ok(());
            }
            buf[dir_off + 12] = now;
            self.wr_sector(dir_lba, &buf)
        })
    }
}

// ── SR10299: an empty file in place. FILE-TAIL append: no line above moves. ──

impl FatFs {
    /// Make the file at this slot 0 bytes long, IN PLACE: its name, its attributes and its owned mark stay. `Stale` when the
    /// slot no longer names `first_cluster`. The chain is NOT freed here: the caller frees it after its NAMESPACE hold, unless
    /// an open descriptor keeps it (a cut between leaves lost clusters, never a live entry over free ones).
    pub fn empty_located(&self, dir_lba: u64, dir_off: usize, first_cluster: u32) -> Result<(), FatError> {
        with_dir_lock_src(self.source, "empty_located", || {
            let mut buf = [0u8; SECTOR_SIZE];
            self.rd_sector(dir_lba, &mut buf)?;
            if !replace::slot_entry_is(&buf, dir_off, None, Some(first_cluster)) {
                return Err(FatError::Stale);
            }
            self.write_dir_entry_fields_mtime(dir_lba, dir_off, 0, 0)
        })
    }
}

/// `tests glassauth` (QUARRYPRINCIPAL C9, SR10298): sector 0 of the FAT volume the root is on, read from the medium.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_sector0() -> Option<alloc::vec::Vec<u8>> {
    let fs = mount_program_source().ok()?;
    let mut b = [0u8; SECTOR_SIZE];
    read_sector(fs.source(), 0, &mut b).ok()?;
    Some(b.to_vec())
}

impl FatFs {
    /// NATIVEFILE: the file at this slot, whose chain starts at `first`, ends at `len` bytes: more than none, fewer than it has. The
    /// entry goes to the disk first, then the chain is ended and what follows is freed: a power cut between leaves a chain
    /// longer than its file, or lost clusters. The caller holds the volume lock.
    pub fn cut_located(&self, dir_lba: u64, dir_off: usize, first: u32, len: u32) -> Result<(), FatError> {
        let chain = self.chain_clusters(first)?;
        let keep = (len as usize).div_ceil(self.sec_per_clus as usize * SECTOR_SIZE);
        if keep == 0 || keep > chain.len() {
            return Err(FatError::BadChain);
        }
        replace::publish_dirent_if(self, first, dir_lba, dir_off, first, len)?;
        settle_dirent(self.source)?; // the internal card holds an entry back
        replace::seq_moved();
        if keep < chain.len() {
            self.set_fat_entry(chain[keep - 1], 0x0FFF_FFFF)?;
            self.free_chain(chain[keep])?;
        }
        Ok(())
    }
}

impl FatFs {
    /// NATIVEFILE: the last change `(time, date)` and the day of the last access of the live file at this slot, whose chain is `first`.
    pub fn times_located(&self, lba: u64, off: usize, first: u32, modified: Option<(u16, u16)>, accessed: Option<u16>) -> Result<(), FatError> {
        with_dir_lock_src(self.source, "times_located", || {
            let mut b = [0u8; SECTOR_SIZE];
            self.rd_sector(lba, &mut b)?;
            if !replace::slot_entry_is(&b, off, None, Some(first)) {
                return Err(FatError::Stale);
            }
            if let Some(day) = accessed {
                b[off + 18..off + 20].copy_from_slice(&day.to_le_bytes());
            }
            if let Some((time, date)) = modified {
                b[off + 22..off + 24].copy_from_slice(&time.to_le_bytes());
                b[off + 24..off + 26].copy_from_slice(&date.to_le_bytes());
            }
            self.wr_sector(lba, &b)
        })
    }
}
