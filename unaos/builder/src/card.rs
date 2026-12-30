// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFSTAGE (LEDGER SR2227): `builder card [-o <card>] [--bootlist] [--dry] [--erase-foreign-disk]` lays the x86 card out of target/x86_64_esp and
// target/x86_64_data: p1 the boot files, p2 a UnaFS volume with the programs, the libraries, /system, the FILETYPES registry
// and the jobs. It does what arroyo's esp_x86_unafs_card did with thirteen `cargo run`s, in its order and with its lines, and
// starts no program: the volume is filled by unafs_stage, which tools/unafs and handlers/mica call too, and the card is laid
// by una-card's library.
//
// Knobs, as arroyo reads them: UNAOS_X86_UNAFS_MB, UNAOS_NETRING3 and UNAOS_LUMEN (they ask for the trust bundle),
// UNAOS_AUTOLOCK_FIXTURE, UNAOS_WIFI_FW_PATH, UNAOS_MT7925_FW_PATH, UNAOS_KEPLER_FW_PATH, UNAOS_NVME_4K.
//
// One file is written, the card: the volume is made in its place in it, through amber_core's Window under unafs's own
// BlockAdapter (CARDSTRAIGHT, LEDGER SR2228). What can refuse without writing is asked first and leaves the older card as it was.
// Then the card is made as <card>.part, opened again, its volume found by its table, mounted only to read, checked by fsck, and
// every job read back; the rename is last. After a run that stops there is no card. A device is used only if `-o` names it:
// what una-card asks of it stands in its device.rs, and it gets an identity of its own (SELFFAT-TWINS).

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crypto_core::sha2::Sha256;
use amber_core::block::Block;
use unafs::{AttributeValue, BlockAdapter, SectorDevice, SectorError, UnaFS};
use unafs_stage::host;
use unafs_stage::{Error, jobs, jobs_core, volume};

use crate::src_along;

type Res<T> = Result<T, String>;

/// The top-level folders of the trees that live on p2.
const ON_VOLUME: [&str; 3] = ["APPS", "LIB", "system"];
/// The room beside the content, and the least the volume has, in MiB (the card is 64 GB, LIB/rustc alone some 420 MB).
const ROOM: (u64, u64) = (512, 4096);

/// Firmware that is never in the tree (CLEAN_ROOM_POLICY 4): it comes from the bench's own folder. The kernel takes only a set
/// whose every digest is its pin; here the digests are shown beside the pins.
struct Firmware {
    tag: &'static str,
    knob: &'static str,
    /// Where on the ESP.
    esp: &'static str,
    pins: &'static str,
    /// File and the pin's role.
    files: &'static [(&'static str, &'static str)],
    /// Where on the volume, if there too.
    volume: Option<&'static str>,
}

const FIRMWARE: [Firmware; 3] = [
    Firmware {
        tag: "WIFI-FW",
        knob: "UNAOS_WIFI_FW_PATH",
        esp: "FIRMWARE",
        pins: "b43.pins",
        files: &[("ucode29_mimo.fw", "ucode"), ("ht0initvals29.fw", "initvals"), ("ht0bsinitvals29.fw", "bsinitvals")],
        volume: Some("/FIRMWARE"),
    },
    Firmware {
        tag: "MT7925-FW",
        knob: "UNAOS_MT7925_FW_PATH",
        esp: "FW/MT7925",
        pins: "mt7925.pins",
        files: &[("WIFI_MT7925_PATCH_MCU_1_1_hdr.bin", "patch"), ("WIFI_RAM_CODE_MT7925_1_1.bin", "ram")],
        volume: None,
    },
    Firmware {
        tag: "KEPLER-FW",
        knob: "UNAOS_KEPLER_FW_PATH",
        esp: "FW/KEPLER",
        pins: "kepler.pins",
        files: &[("fuc409c", "fecs_code"), ("fuc409d", "fecs_data"), ("fuc41ac", "gpccs_code"), ("fuc41ad", "gpccs_data")],
        volume: None,
    },
];

/// What a run is given. `knob` reads the environment, so that a test can give its own.
struct Ask<'a> {
    /// The source's root; arroyo's WORKSPACE_DIR is unaos/ in it.
    root: &'a Path,
    target: &'a Path,
    out: &'a Path,
    bootlist: bool,
    /// The commit's time, for the files on p1.
    date: Option<u64>,
    knob: &'a dyn Fn(&str) -> Option<String>,
    room: (u64, u64),
    /// Say it and write nothing.
    dry: bool,
    /// A device may hold something else than a card of ours, and lose it.
    erase_foreign: bool,
    say: &'a dyn Fn(&str),
}

macro_rules! say {
    ($a:expr, $($t:tt)*) => { ($a.say)(&format!($($t)*)) };
}
fn io(p: &Path, e: std::io::Error) -> String {
    format!("{}: {e}", p.display())
}
/// An error of the volume's code, with what it came from.
fn whole(e: Error) -> String {
    let mut s = e.to_string();
    let mut from = std::error::Error::source(&e);
    while let Some(f) = from {
        s += &format!(": {f}");
        from = f.source();
    }
    s
}
fn sha256_of(p: &Path) -> Res<String> {
    let mut f = fs::File::open(p).map_err(|e| io(p, e))?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match f.read(&mut buf).map_err(|e| io(p, e))? {
            0 => return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => h.update(&buf[..n]),
        }
    }
}

/// The room a folder takes, in whole KiB, a file and a folder each in whole blocks of 4 KiB.
fn takes_kib(d: &Path) -> Res<u64> {
    let mut n = 4;
    for e in fs::read_dir(d).map_err(|e| io(d, e))? {
        let e = e.map_err(|e| io(d, e))?;
        let t = e.file_type().map_err(|x| io(&e.path(), x))?;
        n += if t.is_dir() { takes_kib(&e.path())? } else if t.is_file() { e.metadata().map_err(|x| io(&e.path(), x))?.len().div_ceil(4096) * 4 } else { 0 };
    }
    Ok(n)
}

/// The content, a quarter more, and the room beside it; no less than the floor. The knob raises it and never lowers it.
fn volume_mib(content: u64, asked: Option<&str>, (beside, floor): (u64, u64)) -> u64 {
    let m = (content + content / 4 + beside).max(floor);
    asked.and_then(|a| a.parse().ok()).map_or(m, |a: u64| a.max(m))
}

/// TRUSTSTAGE: a card whose kernel can ask the net carries the pinned trust bundle, or is not made.
fn trust(a: &Ask) -> Res<()> {
    let on = |k| (a.knob)(k).is_some_and(|v| !v.is_empty());
    if !on("UNAOS_NETRING3") && !on("UNAOS_LUMEN") {
        say!(a, "⚡ TRUST: not needed (no NETRING3)");
        return Ok(());
    }
    let pem = a.target.join("x86_64_data/system/trust/roots.pem");
    let have = match fs::metadata(&pem) {
        Ok(m) if m.is_file() => sha256_of(&pem)?,
        _ => return Err("TRUST: system/trust/roots.pem absent and the line arms NETRING3/LUMEN — run tools/trust-bundle".into()),
    };
    let pin = fs::read_to_string(a.root.join("system/trust/roots.pem.sha256")).ok().and_then(|t| t.split_whitespace().next().map(String::from));
    if pin.as_deref() != Some(have.as_str()) {
        return Err(format!("TRUST: system/trust/roots.pem sha256 {have} != pin {} — run tools/trust-bundle", pin.as_deref().unwrap_or("none")));
    }
    say!(a, "⚡ TRUST: card carries /system/trust/roots.pem ({} B, pin {}) for NETRING3/LUMEN", fs::metadata(&pem).map_err(|e| io(&pem, e))?.len(), &have[..8]);
    Ok(())
}

/// A set that was asked for, read whole.
struct Set {
    of: &'static Firmware,
    from: PathBuf,
    files: Vec<Vec<u8>>,
}

impl Firmware {
    /// Its files, if the knob is set. Nothing is written.
    fn read(&'static self, a: &Ask) -> Res<Option<Set>> {
        let Some(from) = (a.knob)(self.knob).filter(|v| !v.is_empty()) else { return Ok(None) };
        let (tag, from) = (self.tag, PathBuf::from(from));
        if !from.is_absolute() {
            return Err(format!("{tag}: {} must be absolute: {}", self.knob, from.display()));
        }
        let read = |f: &str| fs::read(from.join(f)).map_err(|e| format!("{tag}: {} missing or unreadable ({e})", from.join(f).display()));
        let files = self.files.iter().map(|(f, _)| read(f)).collect::<Res<_>>()?;
        Ok(Some(Set { of: self, from, files }))
    }
}

impl Set {
    /// Into a folder of their own, which is returned, and onto the ESP tree; with their digests beside the pins.
    fn stage(&self, a: &Ask) -> Res<PathBuf> {
        let (of, tag) = (self.of, self.of.tag);
        let (stage, esp) = (a.target.join(tag.to_lowercase()), a.target.join("x86_64_esp").join(of.esp));
        match fs::remove_dir_all(&stage) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(io(&stage, e)),
            _ => {}
        }
        for d in [&stage, &esp] {
            fs::create_dir_all(d).map_err(|e| format!("{tag}: {}", io(d, e)))?;
        }
        say!(a, "⚡ {tag}: {} files from {} onto the ESP at {}/ ({}; bench-only, never in-tree)", self.files.len(), self.from.display(), of.esp, of.knob);
        let pins = fs::read_to_string(a.root.join("unaos/firmware").join(of.pins)).unwrap_or_default();
        let mut state = "MATCH";
        for ((f, role), bytes) in of.files.iter().zip(&self.files) {
            for d in [&stage, &esp] {
                fs::write(d.join(f), bytes).map_err(|e| format!("{tag}: {}", io(&d.join(f), e)))?;
            }
            let sum: String = crypto_core::sha2::sha256(bytes).iter().map(|b| format!("{b:02x}")).collect();
            say!(a, "⚡ {tag}: {f} sha256={sum} bytes={} pin-row: {role} {sum}", bytes.len());
            let pin = pins.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|w| w.len() == 2 && w[0] == *role).map(|w| w[1].to_lowercase());
            match pin {
                None if state == "MATCH" => state = "UNPINNED",
                Some(p) if p != sum => state = "MISMATCH",
                _ => {}
            }
        }
        say!(a, "⚡ {tag}: firmware/{} vs the staged set -> {state} (the kernel accepts only a pinned match; UNPINNED/MISMATCH read unpinned/mismatch on its wire)", of.pins);
        Ok(stage)
    }
}

/// The time a volume's files get, for the crate that asks for a function: 0 is the system's.
static NOW: AtomicU64 = AtomicU64::new(0);
fn now() -> u64 {
    match NOW.load(Ordering::Relaxed) {
        0 => std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs()),
        t => t,
    }
}

/// amber_core's seam for a stretch of a disk, seen as the one unafs's adapter stands on.
struct OnBlock<'a>(&'a mut dyn Block);

fn told(e: amber_core::block::BlockError) -> SectorError {
    SectorError::Io(e.to_string())
}

impl SectorDevice for OnBlock<'_> {
    fn read_sector(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        self.0.read(lba, buf).map_err(told)
    }
    fn write_sector(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        self.0.write(lba, buf).map_err(told)
    }
    fn sector_count(&self) -> u64 {
        self.0.sectors()
    }
    fn flush(&mut self) -> Result<(), SectorError> {
        self.0.flush().map_err(told)
    }
    // A block of the volume is eight sectors: one call.
    fn read_sectors(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), SectorError> {
        self.0.read(lba, buf).map_err(told)
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), SectorError> {
        self.0.write(lba, buf).map_err(told)
    }
}

/// The volume, mounted for one step, as each of the tools mounted it: what they wrote is what this writes.
fn mount(vol: &mut dyn Block) -> Res<UnaFS<BlockAdapter<OnBlock<'_>>>> {
    UnaFS::mount(BlockAdapter::whole(OnBlock(vol))).map_err(|e| format!("the volume: {e}"))
}

/// Fill the volume.
fn fill(a: &Ask, vol: &mut dyn Block, jobs: &Jobs) -> Res<()> {
    let (esp, data) = (a.target.join("x86_64_esp"), a.target.join("x86_64_data"));
    // The programs and the libraries, and `system/`: the boot partition is no place for them (R94, R99).
    for (from, to) in [(esp.join("APPS"), "/apps"), (data.join("APPS"), "/apps"), (esp.join("LIB"), "/lib"), (esp.join("system"), "/system"), (data.join("system"), "/system")] {
        if from.is_dir() {
            let (dirs, files, bytes) = host::put_tree(&mut mount(vol)?, &from, to).map_err(|e| format!("ROOTDISK2: {} -> {to}: {}", from.display(), whole(e)))?;
            say!(a, "⚡ ROOTDISK2: {} into {to} ({dirs} dirs, {files} files, {bytes} bytes)", from.strip_prefix(a.target).unwrap_or(&from).display());
        }
    }
    // Before /system gets its owner row, as the kernel's first build would leave it (CARDREGISTRY).
    let (n, created, stamp) = volume::stage_filetypes(&mut mount(vol)?).map_err(|e| format!("CARDREGISTRY: {}", whole(e)))?;
    say!(a, "[unafs-tool] filetypes staged n={n} created={created} stamp={stamp}");
    if (a.knob)("UNAOS_AUTOLOCK_FIXTURE").is_some_and(|v| !v.is_empty()) {
        let d = a.target.join("autolock-fixture");
        fs::create_dir_all(&d).and_then(|()| fs::write(d.join("autolock.cred"), "una\ncorrect-horse\n")).map_err(|e| format!("AUTOLOCK3: {}", io(&d, e)))?;
        host::put_tree(&mut mount(vol)?, &d, "/system/fixtures").map_err(|e| format!("AUTOLOCK3: {}", whole(e)))?;
        say!(a, "⚡ AUTOLOCK3: /system/fixtures/autolock.cred staged user=una (fixture card only)");
    }
    for tree in ["/apps", "/lib", "/system"] {
        let mut fs = mount(vol)?;
        if let Ok(id) = fs.resolve_path(tree) {
            fs.set_attribute(id, "owner".into(), AttributeValue::String("system".into())).map_err(|e| format!("ROOTACL: {tree}: {e}"))?;
            say!(a, "⚡ ROOTACL: {tree} owner=system");
        }
    }
    jobs.put(a, vol).map_err(|e| format!("UNAOSVOLUME: {}", whole(e)))
}

/// Said where the source carries no evidence, which a card's does not (src_along.rs).
const NO_PAPERS: &str = "This source has no flight papers, so the card does not say what the last flight still owed.";

/// The jobs as the source's text has them, and what is needed of the evidence.
struct Jobs {
    src: jobs::Sources,
    recs: Vec<jobs_core::Record>,
    /// The last flight and what it owed; none without evidence.
    owed: Option<(String, Vec<String>)>,
}

impl Jobs {
    fn read(root: &Path) -> unafs_stage::Result<Jobs> {
        let src = jobs::Sources::read(root)?;
        let recs = src.records()?;
        let owed = if root.join("docs/dev/evidence").is_dir() { Some(host::owed_from_repo(root, None)?) } else { None };
        Ok(Jobs { src, recs, owed })
    }

    fn put(&self, a: &Ask, vol: &mut dyn Block) -> unafs_stage::Result<()> {
        let mut fs = mount(vol).map_err(Error::new)?;
        jobs::populate(&mut fs, &self.recs)?;
        let w = if let Some((flight, owed)) = &self.owed {
            jobs::write_owed(&mut fs, flight, owed)?;
            host::witness_on(a.root, &self.src, &mut fs)?
        } else {
            say!(a, "[jobs] {NO_PAPERS}");
            say!(a, "[jobs] The lines that claims quote from flights were not checked, for the same reason.");
            jobs::read_back(&self.src, &mut fs)?.1
        };
        w.failed.iter().for_each(|id| say!(a, "[jobs] verify FAILED {id}"));
        say!(a, "[jobs] built volume=/jobs records={}", self.recs.len());
        say!(a, "{}", w.line());
        self.whole(&w)
    }

    fn whole(&self, w: &jobs::Witness) -> unafs_stage::Result<()> {
        if w.identical && w.census.records == self.recs.len() { Ok(()) } else { Err(Error::new("the volume's export differs from the git text")) }
    }
}

/// p2 of the finished card: its own check, and every job as the source has it.
fn check(a: &Ask, vol: &mut dyn Block, jobs: &Jobs) -> Res<()> {
    let mut fs = mount(vol)?;
    let r = fs.fsck(false).map_err(|e| format!("fsck: {e}"))?;
    if !r.is_clean() {
        return Err(format!("fsck: the volume is not clean: {r:?}"));
    }
    let (back, w) = jobs::read_back(&jobs.src, &mut fs).map_err(|e| format!("the jobs: {}", whole(e)))?;
    jobs.whole(&w).map_err(|e| format!("the jobs: {}", whole(e)))?;
    say!(a, "⚡ CARDSTRAIGHT: the finished card was opened again: fsck clean, {} blocks in use, {} jobs read back", r.blocks_in_use, back.len());
    Ok(())
}

/// The volume from nothing, on zeros.
fn make(a: &Ask, vol: &mut dyn Block, mib: u64, jobs: &Jobs, staged: &[(&Firmware, PathBuf)]) -> Res<()> {
    say!(a, "⚡ UNAFSX86: formatting the x86 UnaFS system volume ({mib} MiB)...");
    let made = unafs::format(&mut BlockAdapter::whole(OnBlock(&mut *vol)), &unafs::FormatParams::sized_mb(mib)).map_err(|e| format!("UNAFSX86: {e}"))?;
    say!(a, "   v{} · {} blocks · generation {} · {} free", made.version, made.blocks, made.generation, made.free_blocks);
    fill(a, &mut *vol, jobs)?;
    for (f, from) in staged {
        let Some(to) = f.volume else { continue };
        host::put_tree(&mut mount(&mut *vol)?, from, to).map_err(|e| format!("{}: {}", f.tag, whole(e)))?;
        say!(a, "⚡ {}: target/{} onto the UnaFS root at {to}/ (bench-only, never in-tree)", f.tag, f.tag.to_lowercase());
    }
    Ok(())
}

fn lay(a: &Ask) -> Res<()> {
    let (esp, data) = (a.target.join("x86_64_esp"), a.target.join("x86_64_data"));
    // What can refuse without writing.
    if !esp.join("kernel.elf").is_file() {
        return Err(format!("{}: no kernel.elf there, so there is nothing to boot", esp.display()));
    }
    let on_volume = ON_VOLUME.iter().flat_map(|n| [esp.join(n), data.join(n)]).filter(|d| d.is_dir());
    let content = on_volume.map(|d| takes_kib(&d)).sum::<Res<u64>>()? / 1024;
    let mib = volume_mib(content, (a.knob)("UNAOS_X86_UNAFS_MB").as_deref(), a.room);
    say!(a, "⚡ ROOTDISK2: UnaFS volume {mib} MiB (content {content} MiB: apps + lib + system; floor {})", a.room.1);
    trust(a)?;
    let sets: Vec<Set> = FIRMWARE.iter().filter_map(|f| f.read(a).transpose()).collect::<Res<_>>()?;
    let jobs = Jobs::read(a.root).map_err(|e| format!("UNAOSVOLUME: {}", whole(e)))?;

    // The build's own trees get what still goes on them; the card is not touched yet.
    let mut staged: Vec<(&Firmware, PathBuf)> = Vec::new();
    if a.dry {
        sets.iter().for_each(|s| say!(a, "⚡ {}: {} files would go onto the ESP at {}/; p1 below is counted without them", s.of.tag, s.files.len(), s.of.esp));
    } else {
        if a.bootlist {
            for f in ["TESTS.LIST", "TESTS.HEAVY"] {
                let from = a.root.join("unaos/fixtures").join(f);
                if from.is_file() {
                    fs::copy(&from, esp.join(f)).map_err(|e| io(&esp.join(f), e))?;
                    say!(a, "   BOOTLIST (B817/B874): staged {f} onto target/x86_64_esp (the kernel runs it at [desktop] built; @board lines filtered there)");
                }
            }
        }
        for s in &sets {
            staged.push((s.of, s.stage(a)?));
        }
    }

    let lba = if (a.knob)("UNAOS_NVME_4K").is_some_and(|v| !v.is_empty()) { 4096 } else { 512 };
    let order = una_card::Order {
        trees: &[esp, data],
        p2: una_card::P2::Made { bytes: mib << 20, fill: &mut |vol| make(a, vol, mib, &jobs, &staged), check: &mut |vol| check(a, vol, &jobs) },
        out: a.out,
        fat_mb: 0,
        skip: &ON_VOLUME.map(String::from),
        date: a.date,
        lba,
        erase_foreign: a.erase_foreign,
        dry: a.dry,
    };
    una_card::make(order).map_err(|e| format!("UNAFSX86: {e}"))?.iter().for_each(|l| (a.say)(l));
    if a.dry {
        return Ok(());
    }
    say!(a, "✅ x86 CARD (UnaFS root): {}", a.out.display());
    if !una_card::twins::is_device(a.out) {
        say!(a, "   sha256: {}", sha256_of(a.out)?);
    }
    say!(a, "   p1 = ESP (FAT32, loader + kernel + firmware + EL0 fixtures; R99: no APPS/LIB/system) · p2 = UnaFS system volume ({mib} MiB: /apps /lib /system)");
    Ok(())
}

/// `builder card [-o <card>] [--bootlist] [--dry] [--erase-foreign-disk]`: true if this was that command.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("card") {
        return false;
    }
    // The builder runs in unaos/builder.
    let target = Path::new("../target");
    let (mut out, mut bootlist, mut dry, mut erase_foreign, mut good, mut rest) = (target.join("unaos-x86-card.img"), false, false, false, true, a[1..].iter());
    while let Some(x) = rest.next() {
        match (x.as_str(), rest.as_slice()) {
            ("-o", [o, ..]) => {
                out = o.into();
                rest.next();
            }
            ("--bootlist", _) => bootlist = true,
            ("--dry", _) => dry = true,
            (una_card::device::ERASE, _) => erase_foreign = true,
            _ => good = false,
        }
    }
    if !good {
        eprintln!("usage: builder card [-o <card>] [--bootlist] [--dry] [--erase-foreign-disk]");
        std::process::exit(2);
    }
    let root = Path::new("../..");
    unafs::clock::set_clock_hook(now);
    let done = src_along::commit_time(root).and_then(|t| lay(&Ask { root, target, out: &out, bootlist, date: Some(t), knob: &|k| std::env::var(k).ok(), room: ROOM, dry, erase_foreign, say: &|l| println!("{l}") }));
    if let Err(e) = done {
        eprintln!("❌ {e} — no new card");
        std::process::exit(1);
    }
    true
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
