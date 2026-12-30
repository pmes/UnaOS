// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// una-card — the x86 card image with a UnaFS system volume (UNAFSX86 M3, SH-2 rung 1), now laid by
// `amber_core` (SELFINSTALL2, rmbp-ledger B310). Replaces `unaos/scripts/make-x86-card.py`.
//
//   p1  EFI System Partition  FAT32, holds target/x86_64_esp/ + target/x86_64_data/ (amber_core::fat32_tree, SELFFAT LEDGER SR2163).
//   p2  UnaFS system volume   the bytes `tools/unafs init` produced; found by the kernel by SUPERBLOCK
//                             MAGIC (`locate_unafs`), the type GUID is advisory.
//
// The GPT (protective MBR, both headers, both arrays, CRCs) is `amber_core::Plan::for_image` +
// `Plan::gpt` — byte-for-byte the table the retired script wrote (the core's golden KAT pins it) —
// laid by `amber_core::plan_apply::apply` (AMBER1), the same write list `amber plan` dry-runs.
//
// Usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096]
//        [--date SECONDS]
//        una-card show IMG
//        una-card resalt CARD [--dry]
//
// `resalt`, and an OUT that is a device: a written card gets an identity of its own (twins.rs, SELFFAT-TWINS, LEDGER SR2191).
//
// `--date`: the date of every file on p1, in seconds since 1970, UTC: the commit's (SELFFAT-DATE, LEDGER SR2190; `builder
// commit-time` prints it). Without it they say 1980-01-01, never the clock: the same trees and date give the same card.
//
// ROOTDISK2 (rmbp-ledger B401, R94): `--skip NAME` leaves a top-level entry of either tree off p1 (arroyo passes
// `--skip APPS --skip LIB`: those live on the UnaFS volume, staged by `tools/unafs put`), and p2 is copied SPARSE —
// an all-zero MiB of the UnaFS image is seeked over, not written, so a 4 GiB volume costs the host what it holds.          (print the plan read back off an image)

use amber_core::fat32_format::FormatParams;
use amber_core::fat32_host::HostTree;
use amber_core::fat32_tree::Planned;
use amber_core::file_block::FileBlock;
use amber_core::plan::{PartKind, PartReq, Plan, Size};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

mod twins;

const SECTOR: u64 = 512;

fn die(msg: &str) -> ! {
    eprintln!("una-card: {msg}");
    std::process::exit(1);
}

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

fn show(img: &Path) {
    let bytes = fs::read(img).unwrap_or_else(|e| die(&format!("{}: {e}", img.display())));
    let t = amber_core::gpt::parse_image(&bytes).unwrap_or_else(|e| die(&format!("{}: {e}", img.display())));
    for (slot, e) in &t.entries {
        println!(
            "slot {slot} {:<5} lba {}..{} {} MiB {}",
            amber_core::gpt::type_name(&e.type_guid),
            e.first_lba,
            e.last_lba,
            amber_core::sectors_mib(e.sectors()),
            e.name_string()
        );
    }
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("show") {
        match args.get(1) {
            Some(p) => return show(Path::new(p)),
            None => die("usage: una-card show IMG"),
        }
    }
    if args.first().map(String::as_str) == Some("resalt") {
        let (dry, path) = match &args[1..] {
            [p] => (false, p),
            [p, d] if d == "--dry" => (true, p),
            _ => die("usage: una-card resalt CARD [--dry]"),
        };
        return twins::resalt(Path::new(path), dry).unwrap_or_else(|e| die(&format!("{path}: {e}")));
    }
    let (mut esp, mut data, mut unafs, mut out, mut fat_mb, mut lba) = (None, None, None, None, 0u64, 512usize);
    let mut date = None;
    let mut skip: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().unwrap_or_else(|| die(&format!("{a} needs a value")));
        match a.as_str() {
            "--esp" => esp = Some(PathBuf::from(val())),
            "--data" => data = Some(PathBuf::from(val())),
            "--unafs" => unafs = Some(PathBuf::from(val())),
            "-o" | "--out" => out = Some(PathBuf::from(val())),
            "--fat-mb" => fat_mb = val().parse().unwrap_or_else(|_| die("--fat-mb takes a number")),
            "--skip" => skip.push(val()),
            "--date" => date = Some(val().parse::<u64>().unwrap_or_else(|_| die("--date takes seconds since 1970"))),
            "--lba" => lba = val().parse().ok().filter(|l| amber_core::gpt::lba_ratio(*l).is_ok()).unwrap_or_else(|| die("--lba takes 512, 1024, 2048 or 4096")), // NVME4KN-FIXTURE (Z40)
            _ => die("usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096] [--date SECONDS] | una-card show IMG | una-card resalt CARD [--dry]"),
        }
    }
    let (Some(esp), Some(data), Some(unafs), Some(out)) = (esp, data, unafs, out) else {
        die("usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096] [--date SECONDS]");
    };

    let trees: Vec<PathBuf> = [esp, data].into_iter().filter(|d| d.is_dir()).collect();
    let fat_mb = if fat_mb > 0 { fat_mb } else { 128.max((trees_bytes(&trees, &skip) >> 20) + 64) };
    let fat_sectors = fat_mb * 2048;
    let unafs_bytes = fs::metadata(&unafs).unwrap_or_else(|e| die(&format!("{}: {e}", unafs.display()))).len();
    if unafs_bytes % 4096 != 0 {
        die(&format!("{} is not a whole number of 4 KiB blocks", unafs.display()));
    }
    let unafs_sectors = unafs_bytes / SECTOR;

    let device = twins::is_device(&out);
    let mut plan = Plan::for_image(
        b"UNAOS-X86-CARD",
        &[
            PartReq { kind: PartKind::Esp, size: Size::Sectors(fat_sectors), name: "UNAOS-ESP", seed: b"UNAOS-X86-ESP" },
            PartReq { kind: PartKind::UnaFS, size: Size::Sectors(unafs_sectors), name: "UNAOS-UNAFS", seed: b"UNAOS-X86-UFS" },
        ],
    )
    .unwrap_or_else(|e| die(&e.to_string()));
    // A device gets an identity of its own; a file stays a function of its content.
    let draw = device.then(|| twins::draw().unwrap_or_else(|e| die(&format!("{}: {e}", out.display()))));
    if let Some(d) = &draw {
        amber_core::salt::plan(&mut plan, d);
    }
    let (p1, p2) = (&plan.parts[0], &plan.parts[1]);

    // p1's files are placed before anything is written: a tree that does not fit leaves no card.
    let mut files = HostTree::new();
    date.into_iter().for_each(|d| files.date(d));
    draw.iter().for_each(|d| files.salt(amber_core::salt::fat(d)));
    for d in &trees {
        files.add_folder(d, &|n| skipped(Path::new(n), &skip)).unwrap_or_else(|e| die(&e));
    }
    let params = FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(p1.first) };
    let placed = files.plan(fat_sectors, &params).unwrap_or_else(|e| die(&format!("p1: {e}")));
    let open = || -> io::Result<File> {
        if device {
            twins::open(&out)
        } else {
            let f = File::options().read(true).write(true).create(true).truncate(true).open(&out)?;
            f.set_len(plan.disk_sectors * SECTOR).map(|_| f)
        }
    };
    let res = open().and_then(|f| lay(f, &plan, lba, &unafs, &files, &placed, !device));
    if let Err(e) = res {
        if device {
            die(&format!("{}: {e}; if anything was written, the device holds no whole card: write it again", out.display()));
        }
        let _ = fs::remove_file(&out); // half a card must not be flashed
        die(&format!("{}: {e}", out.display()));
    }
    if draw.is_some() {
        println!(":: X86-CARD: a device: it has a FAT serial and GPT GUIDs of its own (SELFFAT-TWINS) ::");
    }
    for line in plan.lines() {
        println!("{line}");
    }
    // The line the retired script printed, unchanged, so a log reader keys on the same words.
    println!(
        ":: X86-CARD: p1=esp lba={} sectors={} p2=unafs lba={} sectors={} total_mb={} ::",
        p1.first,
        p1.sectors(),
        p2.first,
        p2.sectors(),
        plan.disk_sectors / 2048
    );
    if !skip.is_empty() {
        println!(":: X86-CARD: p1 skipped={} (ROOTDISK2, R94: they live on the UnaFS volume) ::", skip.join(","));
    }
    if lba != 512 {
        let k = (lba / SECTOR as usize) as u64;
        println!(
            ":: X86-CARD: lba={} p1 lba={} p2 lba={} total_lbas={} (NVME4KN-FIXTURE: a 4Kn NVMe image, not a 512 B card) ::",
            lba,
            p1.first / k,
            p2.first / k,
            plan.disk_sectors / k
        );
    }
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
