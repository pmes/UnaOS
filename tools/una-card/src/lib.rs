// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The x86 card, laid from its trees and its UnaFS volume over `amber_core`: what the program una-card and `builder card`
//! (SELFSTAGE, LEDGER SR2227) both call. main.rs tells what each part is for.

use amber_core::fat32_format::FormatParams;
use amber_core::fat32_host::HostTree;
use amber_core::fat32_tree::Planned;
use amber_core::file_block::FileBlock;
use amber_core::plan::{PartKind, PartReq, Plan, Size};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub mod twins;

const SECTOR: u64 = 512;

fn tree_bytes(d: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => total += tree_bytes(&p),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

fn skipped(p: &Path, skip: &[String]) -> bool {
    p.file_name().is_some_and(|n| skip.iter().any(|s| n.to_string_lossy().eq_ignore_ascii_case(s)))
}

fn trees_bytes(trees: &[PathBuf], skip: &[String]) -> u64 {
    let mut total = 0;
    for d in trees {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if skipped(&p, skip) {
                continue;
            }
            match e.metadata() {
                Ok(m) if m.is_dir() => total += tree_bytes(&p),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

/// `sparse`: OUT is a new file, whose holes are zeros already. A device holds what was on it.
fn copy_into(out: &mut File, src: &Path, first_lba: u64, sparse: bool) -> io::Result<()> {
    out.seek(SeekFrom::Start(first_lba * SECTOR))?;
    let mut i = File::open(src)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = i.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        if sparse && buf[..n].iter().all(|b| *b == 0) {
            out.seek(SeekFrom::Current(n as i64))?; // ROOTDISK2: sparse — the image file is pre-sized (zeros)
        } else {
            out.write_all(&buf[..n])?;
        }
    }
}

/// The plan read back off an image.
pub fn show(img: &Path) -> Result<Vec<String>, String> {
    let bad = |e: String| format!("{}: {e}", img.display());
    let bytes = fs::read(img).map_err(|e| bad(e.to_string()))?;
    let t = amber_core::gpt::parse_image(&bytes).map_err(|e| bad(e.to_string()))?;
    Ok(t.entries.iter().map(|(slot, e)| format!("slot {slot} {:<5} lba {}..{} {} MiB {}", amber_core::gpt::type_name(&e.type_guid), e.first_lba, e.last_lba, amber_core::sectors_mib(e.sectors()), e.name_string())).collect())
}

/// The whole card into `f`: the table, p2, p1.
fn lay(mut f: File, plan: &Plan, lba: usize, unafs: &Path, files: &HostTree, placed: &Planned, sparse: bool) -> io::Result<()> {
    let room = f.seek(SeekFrom::End(0))? / SECTOR;
    if room < plan.disk_sectors {
        return Err(io::Error::other(format!("{room} sectors, and the card needs {}", plan.disk_sectors)));
    }
    let (p1, p2) = (&plan.parts[0], &plan.parts[1]);
    if !sparse {
        // What a device held around the partitions is no part of the card. The table is laid over it.
        let mut blk = FileBlock::from_file(f.try_clone()?, Some(plan.disk_sectors))?;
        for (from, to) in [(0, p1.first), (p2.last + 1, plan.disk_sectors)] {
            amber_core::block::zero(&mut blk, from, to - from).map_err(|e| io::Error::other(e.to_string()))?;
        }
    }
    // AMBER1 (SR34): the table goes down through `amber_core::plan_apply::apply` — the write
    // list the `amber plan` dry run shows, issued, flushed and verified on read-back.
    // NVME4KN-FIXTURE (zenbook-ledger Z40): `--lba 4096` lays the SAME plan's table at 4 KiB LBAs (`lay_lba`).
    if lba != 512 {
        lay_lba(plan, lba, &mut f)?;
    } else {
        // The card's own size: a device may be larger, and the backup table belongs at the card's end.
        let mut blk = FileBlock::from_file(f.try_clone()?, Some(plan.disk_sectors))?;
        amber_core::plan_apply::apply(plan, &mut blk, amber_core::plan_apply::Mode::Write).map_err(|e| io::Error::other(e.to_string()))?;
    }
    copy_into(&mut f, unafs, p2.first, sparse)?;
    f.sync_all()?;
    let mut card = FileBlock::from_file(f, Some(plan.disk_sectors))?;
    let mut esp = amber_core::block::Window::new(&mut card, p1.first, p1.sectors()).ok_or_else(|| io::Error::other("p1 is outside the card"))?;
    files.write(placed, &mut esp).map(drop).map_err(|e| io::Error::other(format!("p1: {e}")))
}

/// What is asked for.
pub struct Order<'a> {
    /// The folders whose files go on p1, one over the other; one that is absent is no fault.
    pub trees: &'a [PathBuf],
    /// The volume that becomes p2.
    pub unafs: &'a Path,
    /// A file that is made, or a device that is written: the caller names it.
    pub out: &'a Path,
    /// p1 in MiB; 0: from what goes on it.
    pub fat_mb: u64,
    /// Top-level names of the trees that stay off p1.
    pub skip: &'a [String],
    /// The date of every file on p1, in seconds since 1970; none: 1980.
    pub date: Option<u64>,
    pub lba: usize,
}

/// Make the card, and what to say of it. After a refusal there is no card file; a device is never removed.
pub fn make(o: &Order) -> Result<Vec<String>, String> {
    let (out, lba) = (o.out, o.lba);
    let trees: Vec<PathBuf> = o.trees.iter().filter(|d| d.is_dir()).cloned().collect();
    let fat_mb = if o.fat_mb > 0 { o.fat_mb } else { 128.max((trees_bytes(&trees, o.skip) >> 20) + 64) };
    let fat_sectors = fat_mb * 2048;
    let unafs_bytes = fs::metadata(o.unafs).map_err(|e| format!("{}: {e}", o.unafs.display()))?.len();
    if unafs_bytes % 4096 != 0 {
        return Err(format!("{} is not a whole number of 4 KiB blocks", o.unafs.display()));
    }
    let unafs_sectors = unafs_bytes / SECTOR;

    let device = twins::is_device(out);
    let mut plan = Plan::for_image(
        b"UNAOS-X86-CARD",
        &[
            PartReq { kind: PartKind::Esp, size: Size::Sectors(fat_sectors), name: "UNAOS-ESP", seed: b"UNAOS-X86-ESP" },
            PartReq { kind: PartKind::UnaFS, size: Size::Sectors(unafs_sectors), name: "UNAOS-UNAFS", seed: b"UNAOS-X86-UFS" },
        ],
    )
    .map_err(|e| e.to_string())?;
    // A device gets an identity of its own; a file stays a function of its content.
    let draw = if device { Some(twins::draw().map_err(|e| format!("{}: {e}", out.display()))?) } else { None };
    if let Some(d) = &draw {
        amber_core::salt::plan(&mut plan, d);
    }
    let (p1, p2) = (&plan.parts[0], &plan.parts[1]);

    // p1's files are placed before anything is written: a tree that does not fit leaves no card.
    let mut files = HostTree::new();
    o.date.into_iter().for_each(|d| files.date(d));
    draw.iter().for_each(|d| files.salt(amber_core::salt::fat(d)));
    for d in &trees {
        files.add_folder(d, &|n| skipped(Path::new(n), o.skip))?;
    }
    let params = FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(p1.first) };
    let placed = files.plan(fat_sectors, &params).map_err(|e| format!("p1: {e}"))?;
    let open = || -> io::Result<File> {
        if device {
            twins::open(out)
        } else {
            let f = File::options().read(true).write(true).create(true).truncate(true).open(out)?;
            f.set_len(plan.disk_sectors * SECTOR).map(|_| f)
        }
    };
    let res = open().and_then(|f| lay(f, &plan, lba, o.unafs, &files, &placed, !device));
    if let Err(e) = res {
        if device {
            return Err(format!("{}: {e}; if anything was written, the device holds no whole card: write it again", out.display()));
        }
        let _ = fs::remove_file(out); // half a card must not be flashed
        return Err(format!("{}: {e}", out.display()));
    }
    let mut said = Vec::new();
    if draw.is_some() {
        said.push(":: X86-CARD: a device: it has a FAT serial and GPT GUIDs of its own (SELFFAT-TWINS) ::".into());
    }
    said.extend(plan.lines());
    // The line the retired script printed, unchanged, so a log reader keys on the same words.
    said.push(format!(
        ":: X86-CARD: p1=esp lba={} sectors={} p2=unafs lba={} sectors={} total_mb={} ::",
        p1.first,
        p1.sectors(),
        p2.first,
        p2.sectors(),
        plan.disk_sectors / 2048
    ));
    if !o.skip.is_empty() {
        said.push(format!(":: X86-CARD: p1 skipped={} (ROOTDISK2, R94: they live on the UnaFS volume) ::", o.skip.join(",")));
    }
    if lba != 512 {
        let k = (lba / SECTOR as usize) as u64;
        said.push(format!(
            ":: X86-CARD: lba={} p1 lba={} p2 lba={} total_lbas={} (NVME4KN-FIXTURE: a 4Kn NVMe image, not a 512 B card) ::",
            lba,
            p1.first / k,
            p2.first / k,
            plan.disk_sectors / k
        ));
    }
    Ok(said)
}

// =================================================================================================
// NVME4KN-FIXTURE (zenbook-ledger Z40) — the card's table at `lba`-byte LBAs, for the QEMU 4Kn NVMe lane
// (`UNAOS_NVME_4K=1`: arroyo's `esp_x86_unafs_card` passes `--lba 4096`). The table is amber_core's ONE writer
// (`Plan::gpt_lba` -> `gpt::Image::build_lba`); its five writes go at `lba * lba_bytes` (the `Block` seam
// `plan_apply::apply` rides is 512 B sectors: NVME4KN-PLANAPPLY owed), and the read-back is THE reader,
// `gpt::read_table_with`, at the same byte offsets — the shape the kernel's `nvme_lba_spans` reads a 4Kn
// namespace with. The partitions' CONTENT is unchanged: p2's UnaFS blocks are 4 KiB already.
// =================================================================================================

fn lay_lba(plan: &Plan, lba: usize, o: &mut File) -> io::Result<()> {
    let img = plan.gpt_lba(lba).map_err(|e| io::Error::other(format!("4Kn table: {e}")))?;
    for (l, bytes) in img.writes() {
        o.seek(SeekFrom::Start(l * lba as u64))?;
        o.write_all(bytes)?;
    }
    o.sync_all()?;
    let t = amber_core::gpt::read_table_with(img.total_sectors, |l, buf: &mut [u8]| {
        o.seek(SeekFrom::Start(l * lba as u64)).and_then(|_| o.read_exact(buf)).is_ok()
    })
    .map_err(|e| io::Error::other(format!("4Kn read-back: {e}")))?;
    let k = (lba / SECTOR as usize) as u64;
    let want: Vec<(u64, u64)> = plan.parts.iter().map(|p| (p.first / k, (p.last + 1) / k - 1)).collect();
    let got: Vec<(u64, u64)> = t.entries.iter().map(|(_, e)| (e.first_lba, e.last_lba)).collect();
    if got != want {
        return Err(io::Error::other(format!("4Kn read-back: entries {got:?} != plan {want:?}")));
    }
    Ok(())
}
