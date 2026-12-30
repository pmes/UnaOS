// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFSTAGE (LEDGER SR2227): `builder card [-o <card>] [--bootlist]` lays the x86 card out of target/x86_64_esp and
// target/x86_64_data: p1 the boot files, p2 a UnaFS volume with the programs, the libraries, /system, the FILETYPES registry
// and the jobs. It does what arroyo's esp_x86_unafs_card did with thirteen `cargo run`s, in its order and with its lines, and
// starts no program: the volume is filled by unafs_stage, which tools/unafs and handlers/mica call too, and the card is laid
// by una-card's library.
//
// Knobs, as arroyo reads them: UNAOS_X86_UNAFS_MB, UNAOS_NETRING3 and UNAOS_LUMEN (they ask for the trust bundle),
// UNAOS_AUTOLOCK_FIXTURE, UNAOS_WIFI_FW_PATH, UNAOS_MT7925_FW_PATH, UNAOS_KEPLER_FW_PATH, UNAOS_NVME_4K.
//
// After a refusal there is no card and no volume. The card goes where `-o` says; a device is used only if `-o` names it, and
// then it gets an identity of its own (una-card, SELFFAT-TWINS). The volume is a second file beside the build's others.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crypto_core::sha2::Sha256;
use unafs::{AttributeValue, UnaFS};
use unafs_stage::host::{self, FileVolume};
use unafs_stage::{Error, jobs, volume};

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
fn remove(p: &Path) -> Res<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(io(p, e)),
        _ => Ok(()),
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

impl Firmware {
    /// The files into a folder of their own and onto the ESP; that folder, if the knob is set.
    fn stage(&self, a: &Ask) -> Res<Option<PathBuf>> {
        let Some(from) = (a.knob)(self.knob).filter(|v| !v.is_empty()) else { return Ok(None) };
        let (tag, from) = (self.tag, PathBuf::from(from));
        if !from.is_absolute() {
            return Err(format!("{tag}: {} must be absolute: {}", self.knob, from.display()));
        }
        let (stage, esp) = (a.target.join(tag.to_lowercase()), a.target.join("x86_64_esp").join(self.esp));
        // All are read before any is written.
        let read = |f: &str| fs::read(from.join(f)).map_err(|e| format!("{tag}: {} missing or unreadable ({e})", from.join(f).display()));
        let files: Vec<Vec<u8>> = self.files.iter().map(|(f, _)| read(f)).collect::<Res<_>>()?;
        match fs::remove_dir_all(&stage) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(io(&stage, e)),
            _ => {}
        }
        for d in [&stage, &esp] {
            fs::create_dir_all(d).map_err(|e| format!("{tag}: {}", io(d, e)))?;
        }
        say!(a, "⚡ {tag}: {} files from {} onto the ESP at {}/ ({}; bench-only, never in-tree)", files.len(), from.display(), self.esp, self.knob);
        let pins = fs::read_to_string(a.root.join("unaos/firmware").join(self.pins)).unwrap_or_default();
        let mut state = "MATCH";
        for ((f, role), bytes) in self.files.iter().zip(&files) {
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
        say!(a, "⚡ {tag}: firmware/{} vs the staged set -> {state} (the kernel accepts only a pinned match; UNPINNED/MISMATCH read unpinned/mismatch on its wire)", self.pins);
        Ok(Some(stage))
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

/// Files that must not outlive a refusal.
struct Unfinished<'a>(Vec<&'a Path>);
impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        self.0.iter().for_each(|p| drop(fs::remove_file(p)));
    }
}

/// The volume, mounted for one step, as each of the tools mounted it: what they wrote is what this writes.
fn mount(vol: &Path) -> Res<UnaFS<FileVolume>> {
    UnaFS::mount(FileVolume::open(vol).map_err(|e| io(vol, e))?).map_err(|e| format!("{}: {e}", vol.display()))
}

/// Fill the volume at `vol`.
fn fill(a: &Ask, vol: &Path) -> Res<()> {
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
    the_jobs(a, vol).map_err(|e| format!("UNAOSVOLUME: {}", whole(e)))
}

/// Said where the source carries no evidence, which a card's does not (src_along.rs).
const NO_PAPERS: &str = "This source has no flight papers, so the card does not say what the last flight still owed.";

fn the_jobs(a: &Ask, vol: &Path) -> unafs_stage::Result<()> {
    let root = a.root;
    let src = jobs::Sources::read(root)?;
    let recs = src.records()?;
    let mut fs = mount(vol).map_err(Error::new)?;
    jobs::populate(&mut fs, &recs)?;
    let w = if root.join("docs/dev/evidence").is_dir() {
        let (flight, owed) = host::owed_from_repo(root, None)?;
        jobs::write_owed(&mut fs, &flight, &owed)?;
        host::witness_on(root, &src, &mut fs)?
    } else {
        say!(a, "[jobs] {NO_PAPERS}");
        say!(a, "[jobs] The lines that claims quote from flights were not checked, for the same reason.");
        jobs::read_back(&src, &mut fs)?.1
    };
    w.failed.iter().for_each(|id| say!(a, "[jobs] verify FAILED {id}"));
    say!(a, "[jobs] built {} volume=/jobs records={}", vol.display(), recs.len());
    say!(a, "{}", w.line());
    if w.identical { Ok(()) } else { Err(Error::new("the volume's export differs from the git text")) }
}

fn lay(a: &Ask) -> Res<()> {
    let (esp, data) = (a.target.join("x86_64_esp"), a.target.join("x86_64_data"));
    let device = una_card::twins::is_device(a.out);
    let vol = a.target.join("unafs-x86.img");
    // The old ones go first, whatever comes.
    remove(&vol)?;
    if !device {
        remove(a.out)?;
    }
    if !esp.join("kernel.elf").is_file() {
        return Err(format!("{}: no kernel.elf there, so there is nothing to boot", esp.display()));
    }
    if a.bootlist {
        for f in ["TESTS.LIST", "TESTS.HEAVY"] {
            let from = a.root.join("unaos/fixtures").join(f);
            if from.is_file() {
                fs::copy(&from, esp.join(f)).map_err(|e| io(&esp.join(f), e))?;
                say!(a, "   BOOTLIST (B817/B874): staged {f} onto target/x86_64_esp (the kernel runs it at [desktop] built; @board lines filtered there)");
            }
        }
    }
    let on_volume = ON_VOLUME.iter().flat_map(|n| [esp.join(n), data.join(n)]).filter(|d| d.is_dir());
    let content = on_volume.map(|d| takes_kib(&d)).sum::<Res<u64>>()? / 1024;
    let mib = volume_mib(content, (a.knob)("UNAOS_X86_UNAFS_MB").as_deref(), a.room);
    say!(a, "⚡ ROOTDISK2: UnaFS volume {mib} MiB (content {content} MiB: apps + lib + system; floor {})", a.room.1);
    trust(a)?;

    let mut unfinished = Unfinished(vec![&vol]);
    if !device {
        unfinished.0.push(a.out);
    }
    say!(a, "⚡ UNAFSX86: formatting the x86 UnaFS system volume ({mib} MiB)...");
    let made = FileVolume::create(&vol, mib << 20).map_err(|e| io(&vol, e)).and_then(|mut v| unafs::format(&mut v, &unafs::FormatParams::sized_mb(mib)).map_err(|e| format!("UNAFSX86: {e}")))?;
    say!(a, "   v{} · {} blocks · generation {} · {} free", made.version, made.blocks, made.generation, made.free_blocks);
    fill(a, &vol)?;
    for f in &FIRMWARE {
        if let (Some(from), Some(to)) = (f.stage(a)?, f.volume) {
            host::put_tree(&mut mount(&vol)?, &from, to).map_err(|e| format!("{}: {}", f.tag, whole(e)))?;
            say!(a, "⚡ {}: target/{} onto the UnaFS root at {to}/ (bench-only, never in-tree)", f.tag, f.tag.to_lowercase());
        }
    }
    let lba = if (a.knob)("UNAOS_NVME_4K").is_some_and(|v| !v.is_empty()) { 4096 } else { 512 };
    let order = una_card::Order { trees: &[esp, data], unafs: &vol, out: a.out, fat_mb: 0, skip: &ON_VOLUME.map(String::from), date: a.date, lba };
    una_card::make(&order).map_err(|e| format!("UNAFSX86: {e}"))?.iter().for_each(|l| (a.say)(l));
    say!(a, "✅ x86 CARD (UnaFS root): {}", a.out.display());
    if !device {
        say!(a, "   sha256: {}", sha256_of(a.out)?);
    }
    say!(a, "   p1 = ESP (FAT32, loader + kernel + firmware + EL0 fixtures; R99: no APPS/LIB/system) · p2 = UnaFS system volume ({mib} MiB: /apps /lib /system)");
    // The card is whole; only the volume goes.
    unfinished.0.truncate(1);
    Ok(())
}

/// `builder card [-o <card>] [--bootlist]`: true if this was that command.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("card") {
        return false;
    }
    // The builder runs in unaos/builder.
    let target = Path::new("../target");
    let (mut out, mut bootlist, mut good, mut rest) = (target.join("unaos-x86-card.img"), false, true, a[1..].iter());
    while let Some(x) = rest.next() {
        match (x.as_str(), rest.as_slice()) {
            ("-o", [o, ..]) => {
                out = o.into();
                rest.next();
            }
            ("--bootlist", _) => bootlist = true,
            _ => good = false,
        }
    }
    if !good {
        eprintln!("usage: builder card [-o <card>] [--bootlist]");
        std::process::exit(2);
    }
    let root = Path::new("../..");
    unafs::clock::set_clock_hook(now);
    let done = src_along::commit_time(root).and_then(|t| lay(&Ask { root, target, out: &out, bootlist, date: Some(t), knob: &|k| std::env::var(k).ok(), room: ROOM, say: &|l| println!("{l}") }));
    if let Err(e) = done {
        eprintln!("❌ {e} — no card image");
        std::process::exit(1);
    }
    true
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
