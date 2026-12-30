// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The x86 card, laid from its trees and its UnaFS volume over `amber_core`: what the program una-card and `builder card`
//! (SELFSTAGE, LEDGER SR2227) both call. main.rs tells what each part is for.

use amber_core::block::{Block, BlockError, Window, read_vec, zero};
use amber_core::fat32_format::FormatParams;
use amber_core::fat32_host::HostTree;
use amber_core::fat32_tree::Planned;
use amber_core::file_block::FileBlock;
use amber_core::plan::{PartKind, PartReq, Plan, Size};
use amber_core::{gpt, plan_apply};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub mod device;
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

/// The plan read back off an image.
pub fn show(img: &Path) -> Result<Vec<String>, String> {
    let bad = |e: String| format!("{}: {e}", img.display());
    let bytes = fs::read(img).map_err(|e| bad(e.to_string()))?;
    let t = amber_core::gpt::parse_image(&bytes).map_err(|e| bad(e.to_string()))?;
    Ok(t.entries.iter().map(|(slot, e)| format!("slot {slot} {:<5} lba {}..{} {} MiB {}", amber_core::gpt::type_name(&e.type_guid), e.first_lba, e.last_lba, amber_core::sectors_mib(e.sectors()), e.name_string())).collect())
}

/// What is done with p2, through a window on the card: sector 0 is its first.
pub type Step<'a> = dyn FnMut(&mut dyn Block) -> Result<(), String> + 'a;

/// Where p2 comes from.
pub enum P2<'a> {
    /// A file that holds the volume.
    File(&'a Path),
    /// It is made in its place in the card: `fill` writes it, on zeros, and `check` looks at it in the finished card, which
    /// is opened again for that and only to read. (CARDSTRAIGHT, LEDGER SR2228)
    Made { bytes: u64, fill: &'a mut Step<'a>, check: &'a mut Step<'a> },
}

/// What is asked for.
pub struct Order<'a> {
    /// The folders whose files go on p1, one over the other; one that is absent is no fault.
    pub trees: &'a [PathBuf],
    pub p2: P2<'a>,
    /// A file that is made, or a device that is written: the caller names it.
    pub out: &'a Path,
    /// p1 in MiB; 0: from what goes on it.
    pub fat_mb: u64,
    /// Top-level names of the trees that stay off p1.
    pub skip: &'a [String],
    /// The date of every file on p1, in seconds since 1970; none: 1980.
    pub date: Option<u64>,
    pub lba: usize,
    /// A device may hold something that is no card of ours, and lose it.
    pub erase_foreign: bool,
    /// Say what would be done, and write nothing.
    pub dry: bool,
}

/// What a run asks the host for besides reading and writing; a test puts its own in place.
struct Host<'a> {
    mountinfo: &'a str,
    /// Before anything is made durable. A sync that failed is told once (the kernel forgets it), so an error here or from the
    /// sync itself ends the run: it is not asked again and not passed over.
    sync: &'a dyn Fn() -> io::Result<()>,
}

/// The card being written.
struct Card<'a> {
    blk: FileBlock,
    host: &'a Host<'a>,
}

impl Block for Card<'_> {
    fn sectors(&self) -> u64 {
        self.blk.sectors()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.blk.read(lba, buf)
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), BlockError> {
        self.blk.write(lba, buf)
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        (self.host.sync)().map_err(|_| BlockError::Io)?;
        self.blk.flush()
    }
}

/// Where a card file is made: its name comes with the rename, when it is whole and was looked at.
pub fn part_of(out: &Path) -> PathBuf {
    let mut n = OsString::from(out);
    n.push(".part");
    n.into()
}

/// Make the card, and what to say of it. Whatever can refuse without writing is asked first, and leaves `out` as it was.
/// After that a card file exists whole or not at all, and a device that failed holds no partition table.
pub fn make(o: Order) -> Result<Vec<String>, String> {
    make_on(o, &Host { mountinfo: "/proc/self/mountinfo", sync: &|| Ok(()) })
}

fn make_on(o: Order, host: &Host) -> Result<Vec<String>, String> {
    let (out, lba) = (o.out, o.lba);
    let trees: Vec<PathBuf> = o.trees.iter().filter(|d| d.is_dir()).cloned().collect();
    let fat_mb = if o.fat_mb > 0 { o.fat_mb } else { 128.max((trees_bytes(&trees, o.skip) >> 20) + 64) };
    let fat_sectors = fat_mb * 2048;
    let (p2_bytes, p2_name) = match &o.p2 {
        P2::File(f) => (fs::metadata(f).map_err(|e| format!("{}: {e}", f.display()))?.len(), f.display().to_string()),
        P2::Made { bytes, .. } => (*bytes, "p2".into()),
    };
    if p2_bytes % 4096 != 0 {
        return Err(format!("{p2_name} is not a whole number of 4 KiB blocks"));
    }

    let device = twins::is_device(out);
    let mut plan = Plan::for_image(
        b"UNAOS-X86-CARD",
        &[
            PartReq { kind: PartKind::Esp, size: Size::Sectors(fat_sectors), name: "UNAOS-ESP", seed: b"UNAOS-X86-ESP" },
            PartReq { kind: PartKind::UnaFS, size: Size::Sectors(p2_bytes / SECTOR), name: "UNAOS-UNAFS", seed: b"UNAOS-X86-UFS" },
        ],
    )
    .map_err(|e| e.to_string())?;
    // A device gets an identity of its own; a file stays a function of its content.
    let of = |e: String| format!("{}: {e}", out.display());
    let draw = if device { Some(twins::draw().map_err(of)?) } else { None };
    if let Some(d) = &draw {
        amber_core::salt::plan(&mut plan, d);
    }

    // p1's files are placed before anything is written.
    let mut files = HostTree::new();
    o.date.into_iter().for_each(|d| files.date(d));
    draw.iter().for_each(|d| files.salt(amber_core::salt::fat(d)));
    for d in &trees {
        files.add_folder(d, &|n| skipped(Path::new(n), o.skip))?;
    }
    let params = FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(plan.parts[0].first) };
    let placed = files.plan(fat_sectors, &params).map_err(|e| format!("p1: {e}"))?;

    let mut said = Vec::new();
    let part = part_of(out);
    let mut card = if device {
        let (blk, found) = look(out, &plan, o.erase_foreign, o.dry, host).map_err(of)?;
        said.extend(found);
        blk
    } else {
        if out.is_dir() {
            return Err(of("is a folder".into()));
        }
        None
    };
    let table: Vec<String> = plan.lines();
    if o.dry {
        said.extend(table);
        said.push(format!("would write: p2 ({} MiB), p1 ({fat_mb} MiB), and last the partition table{}", p2_bytes >> 20, if device { "; before them zeros over the old table, both copies, and over p2" } else { "" }));
        said.push(format!("una-card: {}: --dry: nothing was written", out.display()));
        return Ok(said);
    }

    // From here on it is written to.
    if !device {
        match fs::remove_file(&part) {
            Ok(()) => said.push(format!("una-card: {}: left by a run that was cut off; removed", part.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", part.display())),
        }
        match fs::remove_file(out) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(of(e.to_string())),
            _ => {}
        }
    }
    let at = if device { out } else { &part };
    let done = (|| {
        let blk = match card.take() {
            Some(b) => b,
            None => new_file(&part, plan.disk_sectors).map_err(|e| e.to_string())?,
        };
        let mut dev = Card { blk, host };
        let (mut p2, mut check) = match o.p2 {
            P2::File(f) => (Laying::Copy(f), None),
            P2::Made { fill, check, .. } => (Laying::Fill(fill), Some(check)),
        };
        lay(&mut dev, &plan, lba, &mut p2, &files, &placed, device).map_err(|e| match dev.blk.trouble() {
            Some(t) if !e.contains(&t.to_string()) => format!("{e}: {t}"),
            _ => e,
        })?;
        drop(dev);
        look_again(at, &plan, lba, check.as_mut().map(|c| &mut **c))
    })();
    if let Err(e) = done {
        if device {
            return Err(format!("{e}; the device holds no whole card, and no partition table: write it again")).map_err(of);
        }
        let _ = fs::remove_file(&part);
        return Err(of(e));
    }
    if !device {
        // The folder too, before and after: a name that a power cut takes back is no card either.
        let folder = || (host.sync)().and_then(|()| sync_folder(out));
        let named = folder().and_then(|()| fs::rename(&part, out)).and_then(|()| folder());
        if let Err(e) = named {
            let _ = fs::remove_file(&part);
            let _ = fs::remove_file(out);
            return Err(of(format!("the card is whole and could not get its name: {e}")));
        }
    }
    if draw.is_some() {
        said.push(":: X86-CARD: a device: it has a FAT serial and GPT GUIDs of its own (SELFFAT-TWINS) ::".into());
    }
    said.extend(table);
    let (p1, p2) = (&plan.parts[0], &plan.parts[1]);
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

/// A device before it is written: free, large enough, and holding nothing that would be missed. Opened, unless `dry`.
fn look(out: &Path, plan: &Plan, erase: bool, dry: bool, host: &Host) -> Result<(Option<FileBlock>, Vec<String>), String> {
    let mut said = Vec::new();
    // For --dry a refusal is one more thing to say.
    let mut no = |e: String| if dry { said.push(format!("it would be refused: {e}")); Ok(()) } else { Err(e) };
    device::free_by(out, host.mountinfo).or_else(&mut no)?;
    let file = if dry { File::open(out) } else { twins::open(out) }.map_err(|e| e.to_string())?;
    let mut blk = FileBlock::from_file(file, None).map_err(|e| e.to_string())?;
    let room = blk.sectors();
    if room < plan.disk_sectors {
        no(format!("{room} sectors, and the card needs {}", plan.disk_sectors))?;
    }
    let found = if room == 0 { device::Holds::Nothing } else { device::holds(&mut blk)? };
    if let device::Holds::Foreign(what) = &found {
        if !erase {
            no(format!("it holds {what}. If that may be lost, say {}", device::ERASE))?;
        }
    }
    said.insert(0, format!("{}: a device of {room} sectors ({} MiB)", out.display(), room / 2048));
    said.insert(1, match found {
        device::Holds::Nothing => "it holds nothing: both its ends are empty".into(),
        device::Holds::OurCard => "it holds a card of una-card".into(),
        device::Holds::Foreign(what) => format!("it holds {what}"),
    });
    Ok(((!dry).then_some(blk), said))
}

/// A new file of that size, all holes. An older one of its name is refused: nobody else's file is written into.
fn new_file(p: &Path, sectors: u64) -> io::Result<FileBlock> {
    let f = File::options().read(true).write(true).create_new(true).open(p)?;
    f.set_len(sectors * SECTOR)?;
    FileBlock::from_file(f, Some(sectors))
}

/// Make the folder's list of names durable, where the system lets a folder be synced.
fn sync_folder(of: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let d = of.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        File::open(d)?.sync_all()?;
    }
    let _ = of;
    Ok(())
}

enum Laying<'a> {
    Copy(&'a Path),
    Fill(&'a mut Step<'a>),
}

/// The last sectors of a disk, where the second copy of a GPT is: 34 at 512 bytes, 40 at 4096.
const TAIL: u64 = 64;

/// The card onto `dev`: p2, p1, and last the table, so that nothing that was cut off looks like a card. What a device had
/// where the card has holes, and its old table in all three places, goes before that.
fn lay(dev: &mut dyn Block, plan: &Plan, lba: usize, p2: &mut Laying, files: &HostTree, placed: &Planned, device: bool) -> Result<(), String> {
    let (first, second, total) = (&plan.parts[0], &plan.parts[1], plan.disk_sectors);
    if device {
        let (all, e) = (dev.sectors(), |e| format!("the old contents could not be erased ({e})"));
        zero(dev, 0, first.first).map_err(e)?;
        zero(dev, all - TAIL, TAIL).map_err(e)?;
        // Where a card of this size had its second copy, on a larger device.
        zero(dev, second.last + 1, total - second.last - 1).and_then(|()| dev.flush()).map_err(e)?;
        zero(dev, second.first, second.sectors()).map_err(e)?;
    }
    fn part<'a>(dev: &'a mut dyn Block, p: &amber_core::plan::Part) -> Result<Window<'a>, String> {
        Window::new(dev, p.first, p.sectors()).ok_or("a partition is outside the card".into())
    }
    match p2 {
        Laying::Fill(f) => f(&mut part(dev, second)?)?,
        Laying::Copy(from) => copy(from, &mut part(dev, second)?).map_err(|e| format!("p2: {e}"))?,
    }
    dev.flush().map_err(|e| format!("p2: {e}"))?;
    files.write(placed, &mut part(dev, first)?).map_err(|e| format!("p1: {e}"))?;
    dev.flush().map_err(|e| format!("p1: {e}"))?;
    // AMBER1 (SR34): the table goes down through `amber_core::plan_apply::apply` — the write list the `amber plan` dry run
    // shows, issued, flushed and verified on read-back; in the card's own size, for a device may be larger.
    // NVME4KN-FIXTURE (zenbook-ledger Z40): `--lba 4096` lays the SAME plan's table at 4 KiB LBAs (`lay_lba`).
    let mut whole = Window::new(dev, 0, total).ok_or("the card is larger than its device")?;
    if lba == 512 { plan_apply::apply(plan, &mut whole, plan_apply::Mode::Write).map(drop).map_err(|e| e.to_string()) } else { lay_lba(plan, lba, &mut whole) }?;
    dev.flush().map_err(|e| format!("the table: {e}"))
}

/// A file onto p2, which holds zeros: a MiB of them is passed over, so that a file card keeps its holes.
fn copy(from: &Path, to: &mut dyn Block) -> Result<(), String> {
    let mut f = File::open(from).map_err(|e| e.to_string())?;
    let (mut buf, mut at) = (vec![0u8; 1 << 20], 0);
    while at < to.sectors() {
        let n = buf.len().min(((to.sectors() - at) * SECTOR) as usize);
        f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        if buf[..n].iter().any(|b| *b != 0) {
            to.write(at, &buf[..n]).map_err(|e| e.to_string())?;
        }
        at += n as u64 / SECTOR;
    }
    Ok(())
}

/// Where p2 is, by the table of the card in `dev`: its first sector and how many, in 512 bytes.
fn find_p2(dev: &mut dyn Block, total: u64, lba: usize) -> Result<(u64, u64), String> {
    let k = lba as u64 / SECTOR;
    let t = gpt::read_table_with(total / k, |l, buf: &mut [u8]| dev.read(l * k, buf).is_ok()).map_err(|e| format!("its table: {e}"))?;
    let mut p2 = t.entries.iter().map(|(_, e)| e).filter(|e| e.type_guid == PartKind::UnaFS.type_guid());
    match (p2.next(), p2.next()) {
        (Some(e), None) => Ok((e.first_lba * k, e.sectors() * k)),
        _ => Err("its table has no UnaFS partition, or two".into()),
    }
}

/// The finished card, opened again and only to read: its size, its table, and p2 as its maker looks at it.
fn look_again(at: &Path, plan: &Plan, lba: usize, check: Option<&mut Step>) -> Result<(), String> {
    let no = |e: String| format!("the card was written and does not hold: {e}");
    let mut dev = FileBlock::open(at).map_err(|e| no(e.to_string()))?;
    let device = twins::is_device(at);
    if dev.sectors() != plan.disk_sectors && !(device && dev.sectors() > plan.disk_sectors) {
        return Err(no(format!("it has {} sectors and not {}", dev.sectors(), plan.disk_sectors)));
    }
    let (first, n) = find_p2(&mut dev, plan.disk_sectors, lba).map_err(no)?;
    let want = &plan.parts[1];
    if (first, n) != (want.first, want.sectors()) {
        return Err(no(format!("its table puts p2 at {first}, {n} sectors, and it is at {}, {}", want.first, want.sectors())));
    }
    match check {
        Some(c) => c(&mut Window::new(&mut dev, first, n).ok_or(no("p2 is outside it".into()))?).map_err(no),
        None => Ok(()),
    }
}

/// p2 of a card, by its table, as a file of its own: for tools that open a volume and no card. The file must be new.
pub fn take_p2(card: &Path, to: &Path) -> Result<String, String> {
    let of = |e: String| format!("{}: {e}", card.display());
    let mut dev = FileBlock::open(card).map_err(|e| of(e.to_string()))?;
    let total = dev.sectors();
    let (first, n) = [512, 4096].iter().find_map(|&l| find_p2(&mut dev, total, l).ok()).ok_or_else(|| of("no table with one UnaFS partition".into()))?;
    let mut out = File::options().write(true).create_new(true).open(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut write = || {
        out.set_len(n * SECTOR).map_err(|e| e.to_string())?;
        let mut at = 0;
        while at < n {
            let some = (n - at).min(2048);
            let b = read_vec(&mut dev, first + at, some).map_err(|e| e.to_string())?;
            if b.iter().any(|b| *b != 0) {
                out.seek(SeekFrom::Start(at * SECTOR)).and_then(|_| out.write_all(&b)).map_err(|e| e.to_string())?;
            }
            at += some;
        }
        out.sync_all().map_err(|e| e.to_string())
    };
    write().map_err(|e| {
        let _ = fs::remove_file(to);
        format!("{}: {e}", to.display())
    })?;
    Ok(format!("una-card: p2 of {}: {} MiB from sector {first} into {}", card.display(), n / 2048, to.display()))
}

// =================================================================================================
// NVME4KN-FIXTURE (zenbook-ledger Z40) — the card's table at `lba`-byte LBAs, for the QEMU 4Kn NVMe lane
// (`UNAOS_NVME_4K=1`: arroyo's `esp_x86_unafs_card` passes `--lba 4096`). The table is amber_core's ONE writer
// (`Plan::gpt_lba` -> `gpt::Image::build_lba`); its five writes go at `lba * lba_bytes` (the `Block` seam
// `plan_apply::apply` rides is 512 B sectors: NVME4KN-PLANAPPLY owed), and the read-back is THE reader,
// `gpt::read_table_with`, at the same byte offsets — the shape the kernel's `nvme_lba_spans` reads a 4Kn
// namespace with. The partitions' CONTENT is unchanged: p2's UnaFS blocks are 4 KiB already.
// =================================================================================================

fn lay_lba(plan: &Plan, lba: usize, dev: &mut dyn Block) -> Result<(), String> {
    let k = lba as u64 / SECTOR;
    let img = plan.gpt_lba(lba).map_err(|e| format!("4Kn table: {e}"))?;
    for (l, bytes) in img.writes() {
        dev.write(l * k, bytes).map_err(|e| format!("4Kn table: {e}"))?;
    }
    dev.flush().map_err(|e| format!("4Kn table: {e}"))?;
    let t = gpt::read_table_with(img.total_sectors, |l, buf: &mut [u8]| dev.read(l * k, buf).is_ok()).map_err(|e| format!("4Kn read-back: {e}"))?;
    let want: Vec<(u64, u64)> = plan.parts.iter().map(|p| (p.first / k, (p.last + 1) / k - 1)).collect();
    let got: Vec<(u64, u64)> = t.entries.iter().map(|(_, e)| (e.first_lba, e.last_lba)).collect();
    if got != want {
        return Err(format!("4Kn read-back: entries {got:?} != plan {want:?}"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
