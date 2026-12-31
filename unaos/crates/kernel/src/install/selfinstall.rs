// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFINSTALL (ROADMAP §1c rung SH-3) — the card UnaOS booted from clones itself onto the rMBP's
// INTERNAL SATA SSD without a host PC, and the machine then boots from the SSD.
//
//   install ssd --dry-run   M1: enumerate the AHCI disk, classify it (blank | ours | stranger), print
//                           the plan, write NOTHING.
//   install ssd --write     M2: on blank|ours ONLY (and a build with `ahci-write`): lay a GPT with one
//                           512 MiB ESP and mirror the running card's volume onto it, sha-verifying
//                           every file off the SSD. A stranger verdict REFUSES and says what it saw (R20).
//
// The write path is the engine's own, unforked: `gpt::write_gpt_sized` -> `partition::write_partition`
// (`clone::write_tree`: format, tree, read-back). What is new is the
// whole-disk capability: [`AhciDisk`] is an `InstallTarget` whose writes go through
// `block::write_sectors_granted` with a `WriteGrant` that `partition::mint_disk_grant` only produces
// from a [`Verdict`] of Blank/Ours. `install/mod.rs`'s plain `BlockTarget` Ahci write arm is untouched
// and still refuses in every cfg (B91).

use super::{partition, InstallError, InstallTarget};
use crate::drivers::block::{self, BlockDeviceId, BlockHandle};
use crate::fs::{bootdisk::source_words, fat::{self, BlockSource}};
use alloc::string::String;

/// The ESP the self-install lays: 512 MiB of 512-byte sectors.
pub const ESP_SECTORS: u64 = 512 * 1024 * 1024 / 512;
/// The x86 heap is 256 MiB; the card's volume (kernel + SRC.TGZ + blobs) is buffered whole.
const SNAP_MAX_FILE: usize = 128 * 1024 * 1024;
const SNAP_MAX_TOTAL: usize = 160 * 1024 * 1024;

/// What the self-guard says about the disk. The write grant is minted from this and nothing else.
pub enum Verdict {
    /// Zero head (first 64 sectors), or a valid GPT with no partitions: nothing to lose.
    Blank,
    /// A GPT whose every partition is an ESP carrying UnaOS (EFI/BOOT/BOOTX64.EFI + kernel.elf).
    Ours,
    /// Anything else — somebody's OS, an unreadable table over data, a foreign volume. Carries what was seen.
    Stranger(String),
    /// AHCIROOT (B332): a Stranger the OPERATOR cleared by typing the confirmation token the refusal
    /// printed (`--erase-stranger ERASE-<port>-<sectors>`). Carries what was seen, for the wire.
    #[cfg(feature = "ahciroot")]
    Confirmed(String),
}

impl Verdict {
    pub fn tag(&self) -> &'static str {
        match self {
            Verdict::Blank => "blank",
            Verdict::Ours => "ours",
            Verdict::Stranger(_) => "stranger",
            #[cfg(feature = "ahciroot")]
            Verdict::Confirmed(_) => "confirmed",
        }
    }
    pub fn writable(&self) -> bool {
        !matches!(self, Verdict::Stranger(_))
    }
}

/// Everything the dry run prints.
pub struct Probe {
    pub id: BlockDeviceId,
    pub port: u8,
    pub model: String,
    pub sectors: u64,
    pub gpt: &'static str,
    pub parts: usize,
    pub verdict: Verdict,
    pub saw: String,
    /// SELFINSTALL2: a UnaFS volume (by superblock magic) already lives on the target — `--write`
    /// then needs `--force`.
    pub unafs_present: bool,
}

/// INSTALL4 (B619): the SATA disk `install ssd` names — the first one that is NOT the boot disk, else the
/// first one (so the refusal still names it). Index 0 alone named the q35 boot ESP (`ide.0` = AHCI port 0)
/// on every QEMU lane and never the virtual SSD beside it; on the rMBP (SSD = port 0, boot = the SD card)
/// the answer is the one it always was.
fn first_ahci() -> Option<(u8, BlockDeviceId)> {
    let mut first = None;
    for ix in 0..block::MAX_AHCI_DISKS {
        if let Some(d) = block::ahci_disk(ix) {
            let id = d.info.id(BlockHandle::Ahci { port: d.port });
            if !is_boot_disk(id) {
                return Some((d.port, id));
            }
            first = first.or(Some((d.port, id)));
        }
    }
    first
}

/// INSTALL4 (B619): is this SATA disk the one the system booted from? `selfguard` answers for the handles
/// it enumerates; for a SATA handle the installer's own serial check (`partition::sata_is_boot_device`).
fn is_boot_disk(id: BlockDeviceId) -> bool {
    #[cfg(feature = "ahci-write")]
    if partition::sata_is_boot_device(id.handle) {
        return true;
    }
    super::selfguard::refuses(id)
}

/// Does the FAT volume on this AHCI port carry UnaOS (the card's ESP shape)?
fn port_carries_unaos(port: u8) -> bool {
    crate::fs::bootdisk::unaos_on(BlockSource::Ahci(port)) == amber_core::source::Holds::UnaOS
}

/// M1 core: READ-ONLY classification of the AHCI disk. Writes nothing, mints nothing.
pub fn probe(sel: BlockDeviceId, port: u8) -> Result<Probe, InstallError> {
    let t = super::BlockTarget::bind_id(sel)?;
    let (v, p) = t.vendor_product();
    let model: String = alloc::format!("{} {}", v, p).trim().into();
    let sectors = t.capacity_sectors();
    let mut head = alloc::vec![0u8; 64 * 512];
    t.read_sectors(0, &mut head)?;
    let zero_head = head.iter().all(|&b| b == 0);
    let mk = |gpt: &'static str, parts: usize, verdict: Verdict, saw: String| Probe {
        id: sel, port, model: model.clone(), sectors, gpt, parts, verdict, saw, unafs_present: false,
    };
    let table = match super::gpt::read_table(&t) {
        Ok(tb) => tb,
        Err(_) if zero_head => {
            return Ok(match super::nothing_on(&t)? {
                None => mk("none", 0, Verdict::Blank, String::from("no table and no data")),
                Some(at) => mk("none", 0, Verdict::Stranger(alloc::format!("no partition table, but there is data on it (sector {})", at)), String::from("zero head, data behind it")),
            })
        }
        Err(_) => {
            return Ok(mk(
                "unreadable",
                0,
                Verdict::Stranger(String::from("no readable GPT over a non-zero head (MBR/superfloppy/foreign table)")),
                String::from("non-zero head, no GPT"),
            ))
        }
    };
    // HALFSTORE (SR11115): nothing here but a whole-disk install of ours that did not finish: the same command runs it again.
    if table.entries.len() == 2 && unfinished_on(&t)? {
        return Ok(mk("valid", 2, Verdict::Ours, String::from("an install of UnaOS that did not finish")));
    }
    let c = partition::census(&t)?;
    let mut saw = String::new();
    for r in &c.rows {
        if !saw.is_empty() {
            saw.push(',');
        }
        saw.push_str(&alloc::format!("part{}:{}", r.entry.index, r.content.tag()));
    }
    if table.entries.is_empty() && (super::gpt::read_raw_table(&t).is_err() || super::old_table(&t)?) {
        // DATADISK (SR11148): the other copy of the table, or the old-style one in sector 0, does not say so.
        return Ok(mk("valid", 0, Verdict::Stranger(String::from("the copies of its partition table differ, or an old-style table names partitions")), String::from("an empty table, another one behind it")));
    }
    if table.entries.is_empty() {
        return Ok(mk("valid", 0, Verdict::Blank, String::from("valid GPT, zero partitions")));
    }
    if saw.is_empty() {
        saw.push('-');
    }
    let n = c.rows.len();
    // SELFINSTALL2: what a previous `install ssd --write` leaves — an ESP-typed FAT volume carrying
    // UnaOS plus (now) a UnaFS volume — is OURS, not a stranger. Before this the census counted our own
    // FAT ESP as `foreign` (FAT is somebody's filesystem in R25's model) and a UnaFS volume as `friend`,
    // so a re-install over our own SSD could never reach the Ours verdict. A foreign TYPE GUID anywhere,
    // a non-ESP FAT, or any unknown content still makes the whole disk a stranger.
    let unafs_present = c.rows.iter().any(|r| r.content == partition::Content::UnaFs);
    let ours_shaped = |r: &partition::CensusRow| {
        partition::foreign_type(&r.entry.type_guid).is_none()
            && ((r.entry.is_esp() && matches!(r.content, partition::Content::Fat | partition::Content::Esp))
                || r.content == partition::Content::UnaFs)
    };
    if c.rows.iter().all(ours_shaped) && c.rows.iter().any(|r| r.entry.is_esp()) && port_carries_unaos(port) {
        let mut pr = mk("valid", n, Verdict::Ours, saw);
        pr.unafs_present = unafs_present;
        return Ok(pr);
    }
    if c.foreign > 0 || c.friend > 0 {
        let why = alloc::format!("foreign={} friend={} [{}] — a stranger's OS lives here", c.foreign, c.friend, saw);
        let mut pr = mk("valid", n, Verdict::Stranger(why), saw);
        pr.unafs_present = unafs_present;
        return Ok(pr);
    }
    let all_esp = c.rows.iter().all(|r| r.entry.is_esp());
    if all_esp && port_carries_unaos(port) {
        return Ok(mk("valid", n, Verdict::Ours, saw));
    }
    let why = alloc::format!("partitions [{}] but no UnaOS ESP (EFI/BOOT/BOOTX64.EFI + kernel.elf) was found", saw);
    Ok(mk("valid", n, Verdict::Stranger(why), saw))
}

/// Count files and bytes of the card's volume without reading any data (for the plan line).
fn tree_size(fs: &fat::FatFs, rows: &[crate::fs::fat::DirEntry], depth: u32, files: &mut usize, bytes: &mut u64) {
    if depth > 6 {
        return;
    }
    for e in rows {
        let n = e.name();
        if n == "." || n == ".." {
            continue;
        }
        if e.is_dir {
            if let Ok(sub) = fs.read_dir(e.first_cluster()) {
                tree_size(fs, &sub, depth + 1, files, bytes);
            }
        } else {
            *files += 1;
            *bytes += e.size as u64;
        }
    }
}

/// Where the clone comes from, and its name: the running system's own disk, found by CONTENT (bootdisk). INSTALLSOURCE
/// (SR10491): with none found (nobody's desktop) it is the attached disk a person named (`want`), and never another.
fn running_source(port: u8, want: Option<&str>) -> Result<(BlockSource, String), String> {
    if let crate::fs::bootdisk::Verdict::Bound(f) = crate::fs::bootdisk::locate() {
        let name = source_words(f.source);
        return if want.is_some() { Err(alloc::format!("this computer runs from {}; UnaOS is copied from there", name)) } else { Ok((f.source, name)) };
    }
    if !crate::fs::sysdisk::none_chosen() {
        return Err(String::from("running volume not found"));
    }
    let (from, disks) = crate::fs::bootdisk::sources_beside(port);
    amber_core::source::choose(&disks, want).map(|i| (from[i], disks[i].name.clone())).map_err(|r| alloc::format!("{}", r))
}

/// The source's files, whole, from the disk that was named and no other put in its place (F53, SR10500).
fn read_source(src: BlockSource, want: Option<&str>) -> Result<super::clone::SnapTree, super::clone::Stopped> {
    let gone = |why: String| super::clone::Stopped { why, err: InstallError::Io };
    let fs = fat::mount_source(src).map_err(|e| gone(alloc::format!("it could not be opened ({:?})", e)))?;
    let t = super::clone::snapshot_capped(&fs, SNAP_MAX_FILE, SNAP_MAX_TOTAL)?;
    crate::fs::bootdisk::still_source(src, want).then_some(t).ok_or_else(|| gone(String::from("another disk is in its place")))
}

/// INSTALLSAYS: a stage of the install begins; the person is told, and the log.
#[cfg(feature = "ahci-write")]
fn begins(out: &mut dyn FnMut(&str), what: &str) {
    serial_println!("[install] says \"{}\"", what);
    out(what);
}

/// How far a long stage is: one line that takes its own place, at most once a second. Said between two disk commands, with no disk
/// and no lock held.
#[cfg(feature = "ahci-write")]
struct Progress<'a> {
    out: &'a mut dyn FnMut(&str),
    at: Option<u64>,
}

#[cfg(feature = "ahci-write")]
impl Progress<'_> {
    fn new(out: &mut dyn FnMut(&str)) -> Progress<'_> {
        Progress { out, at: None }
    }
    fn say(&mut self, last: bool, text: impl FnOnce() -> String) {
        let now = crate::arch::ms();
        if last || self.at.is_none_or(|t| now.wrapping_sub(t) >= 1_000) {
            (self.out)(&alloc::format!("{}{}", crate::console::PROGRESS, text()));
            self.at = Some(crate::arch::ms()); // the line's own time is not counted: painting never follows painting
        }
    }
    /// How far what was written is read back, of `all` sectors.
    #[cfg(feature = "unafs")]
    fn read_back(&mut self, all: u64) -> impl FnMut(u64) + '_ {
        move |done| self.say(done == all, || alloc::format!("Reading the copy back: {} of {} MB", thousands(amber_core::sectors_mib(done)), thousands(amber_core::sectors_mib(all))))
    }
    /// What a check of the copy says as it reads.
    fn checked(&mut self) -> impl FnMut(u64) + '_ {
        move |bytes| self.say(false, || alloc::format!("Checking the copy: {} MB read", thousands(bytes >> 20)))
    }
}

/// 4096 as "4,096".
fn thousands(n: u64) -> String {
    let d = alloc::format!("{}", n);
    let mut s = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            s.push(',');
        }
        s.push(c);
    }
    s
}

/// A whole-disk plan with GUIDs of this install's own.
#[cfg(feature = "ahci-write")]
fn own_guids(mut plan: amber_core::Plan) -> amber_core::Plan {
    amber_core::salt::plan(&mut plan, &super::gpt::guid_draw());
    plan
}

/// SR11003: what can keep the files or the system volume off the planned partitions, asked before the partition table is touched.
#[cfg(feature = "ahci-write")]
fn foreseen(tree: &super::clone::SnapTree, plan: &amber_core::Plan) -> Result<(), String> {
    use amber_core::PartKind;
    let esp = plan.part(PartKind::Esp).map_or(0, |p| p.sectors());
    super::clone::check(tree, esp).map_err(|e| alloc::format!("cannot be copied: {}", e))?;
    #[cfg(feature = "unafs")]
    if let Some(s) = mirror_source()? {
        // KEYCOPY (SR11117): the copy of a keyed volume is opened with the key the system holds.
        let keyed = crate::fs::unafs::with_unafs_read(|fs| fs.key_slot().is_some()).map_err(|_| String::from("cannot be copied: the system volume could not be read"))?;
        if keyed && crate::fs::unafs::root_key(s.handle).is_none() {
            return Err(String::from("cannot be copied: the system volume opens only with its key"));
        }
        if plan.part(PartKind::UnaFS).and_then(|d| amber_core::ClonePlan::into_part(s.span.base_lba, s.sectors(), d)).is_none() {
            return Err(String::from("cannot be copied: the system volume does not fit its partition"));
        }
    }
    Ok(())
}

/// The plan's sentence about the source, or why there is none.
fn from_words(port: u8, want: Option<&str>) -> String {
    running_source(port, want).map_or_else(|why| why, |(_, n)| amber_core::source::copied_from(&n))
}

/// The installer window's list, before its confirm: `(token, name)`; the running system's own disk has no token.
#[cfg(feature = "ahciroot")]
pub fn sources(port: u8) -> Result<alloc::vec::Vec<(Option<String>, String)>, String> {
    if matches!(crate::fs::bootdisk::locate(), crate::fs::bootdisk::Verdict::Bound(_)) || !crate::fs::sysdisk::none_chosen() {
        return running_source(port, None).map(|(_, n)| alloc::vec![(None, n)]);
    }
    let (_, disks) = crate::fs::bootdisk::sources_beside(port);
    amber_core::source::offer(&disks).map(|v| v.iter().map(|&i| (Some(disks[i].token.clone()), disks[i].name.clone())).collect()).map_err(|r| alloc::format!("{}", r))
}

/// INSTALL4 (B619): is the running volume on the TARGET disk? Only that is refused: a system booted from
/// one SATA disk (every QEMU lane, an rMBP booted off an installed SSD) may clone onto ANOTHER one.
fn source_on_port(s: BlockSource, port: u8) -> bool {
    matches!(s, BlockSource::Ahci(p) if p == port)
}

fn plan_text(p: &Probe, beside: &Result<BesidePlan, String>, want: Option<&str>) -> String {
    if let Verdict::Stranger(_) = &p.verdict {
        return beside_text(p, beside, want); // INSTALL4 (B619): the stranger's plan is BESIDE, or a named refusal — never a wipe
    }
    if !p.verdict.writable() {
        return String::from("REFUSE(stranger: R20, no destructive work on a disk that is not ours)");
    }
    let (src, name) = match running_source(p.port, want) {
        Ok(s) => s,
        Err(why) => return alloc::format!("NO-SOURCE({})", why),
    };
    if source_on_port(src, p.port) {
        return String::from("NO-SOURCE(already running from the SSD)");
    }
    let (mut files, mut bytes) = (0usize, 0u64);
    if let Ok(fs) = fat::mount_source(src) {
        if let Ok(rows) = fs.read_root() {
            tree_size(&fs, &rows, 0, &mut files, &mut bytes);
        }
    }
    alloc::format!("gpt+esp512M+clone(src={} files={} bytes={}) then --write; {}", src.name(), files, bytes, amber_core::source::copied_from(&name))
}

/// M1: print the `[install] target=…` plan line. Returns the probe so a fixture can assert on it.
pub fn dry_run(out: &mut dyn FnMut(&str), want: Option<&str>) -> Option<Probe> {
    let Some((port, sel)) = first_ahci() else {
        serial_println!("[install] target=ahci:- no AHCI disk is registered (build needs UNAOS_AHCI=1 and a SATA disk) plan=none");
        out("install ssd: no AHCI disk registered");
        return None;
    };
    match probe(sel, port) {
        Err(e) => {
            serial_println!("[install] target=ahci:{} probe err={:?} verdict=stranger plan=REFUSE(unreadable: nothing is claimed about it)", port, e);
            out("install ssd: cannot read the disk; refusing");
            None
        }
        Ok(p) => {
            // DRYSAME (SR11119): yes here means that the write's own checks before its first write said yes.
            #[cfg(feature = "ahciroot")]
            let beside = if matches!(p.verdict, Verdict::Stranger(_)) { beside_ready(out, &p, None, want).map(|r| r.bp) } else { Err(String::new()) };
            #[cfg(not(feature = "ahciroot"))]
            let beside = if matches!(p.verdict, Verdict::Stranger(_)) { beside_for(&p) } else { Err(String::new()) };
            let plan = plan_text(&p, &beside, want);
            serial_println!(
                "[install] target=ahci:{} model={} sectors={} gpt={} verdict={} plan={}",
                p.port, p.model, p.sectors, p.gpt, p.verdict.tag(), plan
            );
            if let Verdict::Stranger(why) = &p.verdict {
                serial_println!("[install] saw: {}", why);
            }
            out(&alloc::format!(
                "install ssd (dry run, nothing written): ahci:{} {} sectors={} gpt={} verdict={}",
                p.port, p.model, p.sectors, p.gpt, p.verdict.tag()
            ));
            if beside.is_ok() || !matches!(p.verdict, Verdict::Stranger(_)) {
                out(&alloc::format!("  plan: {}", plan)); // a refusal is said once, below
            }
            if matches!(p.verdict, Verdict::Stranger(_)) { print_beside(&p, &beside, out); } else {
                print_plan(&p, out);
                #[cfg(feature = "ahci-write")]
                let _ = write_ssd_inner(out, false, None, want, None, true);
            } // INSTALL4 (B619): a stranger's disk never gets the whole-disk layout printed as its plan
            Some(p)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// M2 — the write.
// ---------------------------------------------------------------------------------------------

/// The whole-disk `InstallTarget` for the WRITE path: reads through the (read-open) `BlockTarget`,
/// writes ONLY through a `WriteGrant` minted from a Blank/Ours verdict.
#[cfg(feature = "ahci-write")]
pub struct AhciDisk {
    rd: super::BlockTarget,
    grant: block::WriteGrant,
    /// `block::losses` of the disk before the first write.
    losses: u32,
    /// Sectors of the system volume read back and found the same, and how many there are to be: what the last line says.
    system: (u64, u64),
    /// Why the disk cannot be trusted with this install, once it is known.
    stop: Option<&'static str>,
    /// What the last line says besides: where the copy differs, or that the system did not get the whole partition.
    said: String,
}

#[cfg(feature = "ahci-write")]
impl AhciDisk {
    fn on(rd: super::BlockTarget, grant: block::WriteGrant) -> Self {
        let losses = block::losses(rd.handle());
        Self { rd, grant, losses, system: (0, 0), stop: None, said: String::new() }
    }
    /// The disk had to be restarted since: what it had not yet saved is gone, and nothing says which writes that was.
    fn lost(&self) -> bool {
        block::losses(self.rd.handle()) != self.losses
    }
    /// Is all of the system volume that was copied read back and the same?
    fn whole(&self) -> bool {
        self.system.0 == self.system.1
    }
    /// What was read back and is the same, for the log's last line and for the person. Nothing else is called checked.
    fn same(&self, w: &partition::Written) -> (String, String) {
        let mib = amber_core::sectors_mib;
        (
            alloc::format!("esp_files={}/{} system_read_back_mib={}/{}", w.verified, w.files, mib(self.system.0), mib(self.system.1)),
            alloc::format!("read back and the same: {} of {} start files, {} of {} MB of the system{}", w.verified, w.files, thousands(mib(self.system.0)), thousands(mib(self.system.1)), self.said),
        )
    }
    /// What a person reads when the disk itself ended the install.
    fn stopped(&self) -> Option<&'static str> {
        if self.lost() { Some(RESTARTED) } else { self.stop }
    }
    /// READBACK (SR11116): the disk saves what it holds, then everything in `sent` is read back from it and compared.
    #[cfg(feature = "unafs")]
    fn kept(&mut self, sent: &crate::fs::readback::Sent, flush: &dyn Fn() -> bool, said: &mut dyn FnMut(u64)) -> Option<u64> {
        let t0 = crate::arch::ms();
        if !flush() {
            serial_println!("[install] read back: the disk did not confirm that all is saved");
            self.stop = Some(NOT_SAVED);
            return None;
        }
        match sent.check(&mut |lba, b| self.read_sectors(lba, b).is_ok(), said) {
            Ok(n) => {
                serial_println!("[install] read back sectors={} same=all ms={}", n, crate::arch::ms().wrapping_sub(t0));
                Some(n)
            }
            Err(w) => {
                serial_println!("[install] read back lba {}..{} {}: stopped", w.first, w.last, w.how);
                self.stop = Some(NOT_KEPT);
                self.said = alloc::format!("; the system {} at {} MB", if w.how == "differs" { "differs" } else { "could not be read" }, thousands(amber_core::sectors_mib(w.first - sent.first())));
                None
            }
        }
    }
    pub fn new(sel: BlockDeviceId, v: &Verdict) -> Result<Self, InstallError> {
        let rd = super::BlockTarget::bind_id(sel)?;
        let grant = partition::mint_disk_grant(sel, rd.capacity_sectors(), v).ok_or(InstallError::NotBlank)?;
        Ok(Self::on(rd, grant))
    }
}

#[cfg(feature = "ahci-write")]
impl InstallTarget for AhciDisk {
    fn capacity_sectors(&self) -> u64 {
        self.rd.capacity_sectors()
    }
    fn id(&self) -> String {
        self.rd.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.rd.read_sectors(lba, buf)
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        let write = || block::write_sectors_granted(&self.grant, lba, buf);
        #[cfg(feature = "witness")]
        let r = match fixture::flip(buf) {
            Some(b) => block::write_sectors_granted(&self.grant, lba, &b),
            None => fixture::write(write),
        };
        #[cfg(not(feature = "witness"))]
        let r = write();
        // INSTALLSTOPS: no later flush of this install can say that all of it is saved, so it ends here and not after gigabytes more.
        if self.lost() {
            serial_println!("[install] the disk was restarted at lba {}: stopped", lba);
            return Err(InstallError::Io);
        }
        r.map_err(|_| InstallError::Io)
    }
}

/// The lane's faults for the next typed install, on its real road: `install ssd --write .. --fixture slow|reset|name|flip|grow|source`.
#[cfg(all(feature = "ahci-write", feature = "witness"))]
mod fixture {
    use crate::drivers::diskcmd::inject;
    use alloc::string::String;
    use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
    /// Writes until the fault, and which: 1 slow, 2 reset, 3 a name no FAT volume can have, 4 one bit, 5 a grow that is refused; 0 none.
    static LEFT: AtomicU32 = AtomicU32::new(0);
    static WHAT: AtomicU32 = AtomicU32::new(0);

    pub fn arm(what: &str) {
        WHAT.store(match what { "slow" => 1, "reset" => 2, "name" => 3, "flip" => 4, "grow" => 5, _ => 0 }, Relaxed);
        LEFT.store(3_000, Relaxed); // past the start partition, in the system's copy
        #[cfg(feature = "unafs")]
        super::super::unafsmirror::DEAF.store(what == "source", Relaxed);
        serial_println!("[install] fixture {} armed", what);
    }
    /// Is fault `what` due here? Once.
    pub fn takes(what: u32) -> bool {
        WHAT.compare_exchange(what, 0, Relaxed, Relaxed).is_ok()
    }
    pub fn spoil(mut t: crate::install::clone::SnapTree) -> crate::install::clone::SnapTree {
        if WHAT.compare_exchange(3, 0, Relaxed, Relaxed).is_ok() {
            if let Some(f) = t.root.files.last_mut() {
                f.name = String::from("a|b.txt");
            }
        }
        t
    }
    /// What reaches the disk in place of `buf`, once: one bit is another.
    pub fn flip(buf: &[u8]) -> Option<alloc::vec::Vec<u8>> {
        // Not a hole: the piece has something in it.
        if WHAT.load(Relaxed) != 4 || LEFT.load(Relaxed) > 1 && LEFT.fetch_sub(1, Relaxed) != 1 || buf[buf.len() / 2..][..512].iter().all(|&b| b == 0) {
            return None;
        }
        WHAT.store(0, Relaxed);
        let mut b = buf.to_vec();
        b[buf.len() / 2 + 100] ^= 0x10;
        serial_println!("[install] fixture flips one bit");
        Some(b)
    }
    pub fn write<R>(f: impl FnOnce() -> R) -> R {
        if !matches!(WHAT.load(Relaxed), 1 | 2) || LEFT.fetch_sub(1, Relaxed) != 1 {
            return f();
        }
        serial_println!("[install] fixture fires");
        match WHAT.swap(0, Relaxed) {
            1 => inject::slow(2_000, f),
            _ => inject::miss(1, false, f),
        }
    }
}

#[cfg(feature = "ahci-write")]
fn tree_has_boot_files(tree: &super::clone::SnapTree) -> bool {
    let kernel = tree.root.files.iter().any(|f| f.name.eq_ignore_ascii_case("kernel.elf"));
    let efi = tree.root.subdirs.iter().find(|(n, _)| n.eq_ignore_ascii_case("EFI"));
    let boot = efi.and_then(|(_, d)| d.subdirs.iter().find(|(n, _)| n.eq_ignore_ascii_case("BOOT")));
    let loader = boot.map_or(false, |(_, d)| d.files.iter().any(|f| f.name.eq_ignore_ascii_case("BOOTX64.EFI")));
    kernel && loader
}

#[cfg(feature = "ahci-write")]
fn fail(out: &mut dyn FnMut(&str), why: &str) {
    serial_println!(":: SELFINSTALL: files=0 bytes=0 ms=0 esp_files=0/0 system_read_back_mib=0/0 reason={} -> FAIL ::", why);
    out(&alloc::format!("install ssd --write: {}", why));
}

/// What a person reads when the install stopped because the disk had to be restarted.
#[cfg(feature = "ahci-write")]
const NOT_KEPT: &str = "The disk does not hold what was written to it. The install was stopped. Do not start from this disk; run the install again.";
#[cfg(feature = "ahci-write")]
const RESTARTED: &str = "The disk stopped answering and had to be restarted, and lost what it had not saved yet. The install was stopped. Do not start from this disk; run the install again.";

/// What a person reads when the disk did not say that everything is on it.
const NOT_SAVED: &str = "The disk did not confirm that it saved everything. Do not start from it; run the install again.";

/// A second install after one that finished (SR11141): the same first sentence on every road.
const ALREADY: &str = "UnaOS is already installed on this disk.";
/// Beside another system there is no second install yet.
#[cfg_attr(not(feature = "ahciroot"), allow(dead_code))]
const BESIDE_PRESENT: &str = "beside-present (UnaOS is already installed on this disk. This version cannot install it a second time next to another system)";

/// What the person does next, in two lines of a dialog (it cuts a line at 50 characters); the terminal's last line says the same.
#[cfg(feature = "ahci-write")]
fn next_step(src: BlockSource) -> String {
    let away = match src {
        BlockSource::Usb | BlockSource::UsbN(_) => " and remove the stick",
        // The first stick is `global` as well.
        BlockSource::Default if fat::source_unit(src).is_some() => " and remove the stick",
        #[cfg(feature = "sdhcblk")]
        BlockSource::Sdhc => " and remove the card",
        _ => "",
    };
    if crate::hw::is_mac() {
        alloc::format!("Shut down{}. To start UnaOS,\nhold Option at the start and pick EFI Boot.", away)
    } else {
        alloc::format!("Shut down{}. Then start, and\npick this disk in the start menu (often F12).", away)
    }
}

#[cfg(feature = "ahci-write")]
use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
/// INSTALLEND (SR11140): the end of an install that passed, in a dialog that stays until it is answered. Owed until a screen takes it:
/// another dialog may be up, or the screen may be locked.
#[cfg(feature = "ahci-write")]
static ENDING: crate::sync::Mutex<Option<String>> = crate::sync::Mutex::new(None);
#[cfg(feature = "ahci-write")]
static ENDING_OWED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "ahci-write")]
fn ending(src: BlockSource) {
    let text = alloc::format!("The copy was read back and is the same.\n{}", next_step(src));
    let _was = core::mem::replace(&mut *ENDING.lock(), Some(text));
    ENDING_OWED.store(true, Release);
    ending_tell();
}

/// Tells what [`ending`] owes, once.
#[cfg(feature = "ahci-write")]
pub fn ending_tell() {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = crate::arch::ms();
    if !ENDING_OWED.load(Acquire) || now < NEXT.load(Relaxed) || locked() {
        return;
    }
    NEXT.store(now + 1_000, Relaxed);
    let Some(text) = ENDING.lock().clone() else { return };
    if crate::fs::pathauth::notice(b"UnaOS is installed", text.as_bytes()) && ENDING_OWED.swap(false, AcqRel) {
        serial_println!("[install] ending shown=1 text={:?}", text);
    }
}

#[cfg(feature = "ahci-write")]
fn locked() -> bool {
    #[cfg(all(feature = "login", feature = "wc"))]
    return crate::video::lock::active();
    #[cfg(not(all(feature = "login", feature = "wc")))]
    false
}

/// FLUSHDOUBT (SR10861): the disk can start only when all of it is saved. The head of the start partition (boot sector, FAT32
/// information and their copies) is what makes a firmware see a file system there; it is kept back in memory, its place on the
/// disk is empty, and it is written last. A failed install, at whatever step, leaves a disk that does not start.
#[cfg(feature = "ahci-write")]
pub struct BootLast {
    first: u64,
    head: alloc::vec::Vec<u8>,
    /// What stands in the first sector meanwhile: zeros, or [`beside_mark`].
    meanwhile: [u8; super::SECTOR],
}

/// The sectors kept back.
#[cfg(feature = "ahci-write")]
const HEAD: usize = 8;

#[cfg(feature = "ahci-write")]
impl BootLast {
    /// Empties the place, and has that confirmed (`flush`) before anything else is written: an earlier install's head may be there.
    fn begin<T: InstallTarget>(disk: &mut T, first: u64, meanwhile: [u8; super::SECTOR], flush: &dyn Fn() -> bool) -> Option<Self> {
        let head = alloc::vec![0u8; HEAD * super::SECTOR];
        // The first sector first: once it is written, nothing starts.
        let ok = disk.write_sectors(first, &meanwhile).is_ok() && disk.write_sectors(first + 1, &head[super::SECTOR..]).is_ok() && flush();
        ok.then_some(BootLast { first, head, meanwhile })
    }

    /// Everything but the first sector is confirmed, then that one sector is written and confirmed: a disk writes one sector whole
    /// or not at all. `false`: what stood there meanwhile is back, as far as the disk obeys.
    fn finish<T: InstallTarget>(self, disk: &mut T, flush: &dyn Fn() -> bool) -> bool {
        let (start, rest) = self.head.split_at(super::SECTOR);
        if disk.write_sectors(self.first + 1, rest).is_err() || !flush() {
            return false;
        }
        if disk.write_sectors(self.first, start).is_ok() && flush() {
            let mut back = alloc::vec![0u8; self.head.len()];
            if disk.read_sectors(self.first, &mut back).is_ok() && back[..] == self.head[..] {
                return true;
            }
        }
        let _ = disk.write_sectors(self.first, &self.meanwhile);
        let _ = flush();
        false
    }
}

/// The disk with that head kept back.
#[cfg(feature = "ahci-write")]
struct Withheld<'a, T>(&'a mut T, &'a mut BootLast);

#[cfg(feature = "ahci-write")]
impl<T: InstallTarget> InstallTarget for Withheld<'_, T> {
    fn capacity_sectors(&self) -> u64 {
        self.0.capacity_sectors()
    }
    fn id(&self) -> String {
        self.0.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.0.read_sectors(lba, buf)?;
        for (i, s) in buf.chunks_mut(super::SECTOR).enumerate() {
            if let Some(k) = (lba + i as u64).checked_sub(self.1.first).filter(|&k| k < HEAD as u64) {
                s.copy_from_slice(&self.1.head[k as usize * super::SECTOR..][..super::SECTOR]);
            }
        }
        Ok(())
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        let (first, n) = (self.1.first, (buf.len() / super::SECTOR) as u64);
        if lba >= first + HEAD as u64 || lba + n <= first {
            return self.0.write_sectors(lba, buf);
        }
        for (i, s) in buf.chunks(super::SECTOR).enumerate() {
            let at = lba + i as u64;
            match at.checked_sub(first).filter(|&k| k < HEAD as u64) {
                Some(k) => self.1.head[k as usize * super::SECTOR..][..super::SECTOR].copy_from_slice(s),
                None => self.0.write_sectors(at, s)?,
            }
        }
        Ok(())
    }
}

/// M2: `install ssd --write`.
#[cfg(feature = "ahci-write")]
pub fn write_ssd(out: &mut dyn FnMut(&str), force: bool, want: Option<&str>) {
    write_ssd_confirmed(out, force, None, want)
}

/// AHCIROOT (B332): `install ssd --write [--force] [--erase-stranger <token>]` — `confirm` is the token
/// the operator typed; it clears a Stranger verdict only when [`erase_armed`] says so.
#[cfg(feature = "ahci-write")]
pub fn write_ssd_confirmed(out: &mut dyn FnMut(&str), force: bool, _confirm: Option<&str>, want: Option<&str>) {
    let _ = write_ssd_inner(out, force, _confirm, want, None, false);
}

/// The one body behind `install ssd --write` (glass = `None`) and the installer window's confirm screen
/// (INSTALL3, B342: glass = `Some`, naming the operator's disk, layout and dry-run choice and receiving
/// the stage lines). Every refusal, the grant and the write are this function's for both callers.
#[cfg(feature = "ahci-write")]
fn write_ssd_inner(out: &mut dyn FnMut(&str), force: bool, _confirm: Option<&str>, want: Option<&str>, mut glass: Option<Glass<'_>>, dry: bool) -> GlassOutcome {
    let _patient = crate::drivers::diskcmd::patient();
    let (gport, glayout, dry) = match &glass {
        Some(g) => (Some(g.port), g.layout, g.dry_run),
        None => (None, None, dry),
    };
    let windowed = glass.is_some();
    let mut stage = |name: &str, what: &str| {
        serial_println!("[install] stage={} {}", name, what);
        if let Some(g) = glass.as_mut() {
            (g.stage)(name, what);
        }
    };
    let oc = |grant: bool, pass: bool, why: &str| GlassOutcome { grant, pass, reason: String::from(why) };
    let target = match gport {
        Some(gp) => block::ahci_info_port(gp).map(|i| (gp, i.id(BlockHandle::Ahci { port: gp }))),
        None => first_ahci(),
    };
    let Some((port, sel)) = target else {
        out("install ssd: no AHCI disk registered");
        stage("probe", "refused (no AHCI disk on that port)");
        return oc(false, false, "no AHCI disk on that port");
    };
    #[cfg_attr(not(feature = "ahciroot"), allow(unused_mut))] let mut p = match probe(sel, port) {
        Ok(p) => p,
        Err(e) => {
            serial_println!("[install] target=ahci:{} probe err={:?} — nothing written", port, e);
            out("install ssd --write: cannot read the disk; nothing written");
            stage("probe", "refused (the disk cannot be read)");
            return oc(false, false, "the disk cannot be read");
        }
    };
    let there = match super::BlockTarget::bind_id(sel).map_err(|e| alloc::format!("unreadable ({:?})", e)).and_then(|t| installed(&p, &t)) {
        Ok(there) => there,
        Err(why) => {
            serial_println!("[install] target=ahci:{} probe {} — nothing written", port, why);
            out("install ssd --write: cannot read the disk; nothing written");
            stage("probe", "refused (the disk cannot be read)");
            return oc(false, false, "the disk cannot be read");
        }
    };
    stage("probe", &alloc::format!("ok ahci:{} verdict={}", port, p.verdict.tag()));
    #[cfg(feature = "ahciroot")]
    if let Some((gp, _, _, k)) = block::ahci_live_grant() {
        // AHCIROOT (B332): one SATA write grant at a time; the running root's is held as long as the system runs.
        serial_println!("[install] REFUSED target=ahci:{} reason={} (port {} holds the grant, kind={}) — nothing written ::", port, if k == block::GrantKind::Root { "ssd-is-live-root" } else { "grant-slot-held" }, gp, k.tag());
        let why = match k {
            // Next to another system the stick would refuse it as well.
            block::GrantKind::Root if gp == port && matches!(p.verdict, Verdict::Stranger(_)) => alloc::format!("{} This computer is running from it.", ALREADY),
            block::GrantKind::Root if gp == port => alloc::format!("{} This computer is running from it. To install again, start from the stick.", ALREADY),
            block::GrantKind::Root => String::from("This computer is running from another disk inside it. To install, start from the stick."),
            _ => String::from("Another install is using the disk. Try again when it has finished."),
        };
        out(&alloc::format!("install ssd: {} Nothing was written.", why));
        stage("guard", "refused (a SATA disk is in use)");
        return oc(false, false, &why);
    }
    #[cfg(feature = "ahciroot")] if let (Verdict::Stranger(why), Some(tok)) = (&p.verdict, _confirm) { if erase_armed(port, tok) { serial_println!("[install] target=ahci:{} verdict=stranger CONFIRMED by the operator token — {} (R25: the operator's word, typed)", port, if dry { "dry run, nothing is erased" } else { "the disk will be erased" }); p.verdict = Verdict::Confirmed(why.clone()); } } // AHCIROOT (B332)
    serial_println!(
        "[install] target=ahci:{} model={} sectors={} gpt={} verdict={} saw={}",
        p.port, p.model, p.sectors, p.gpt, p.verdict.tag(), p.saw
    );
    if let Verdict::Stranger(why) = &p.verdict {
        // R20: no destructive work on a disk that is not ours.
        serial_println!("[install] REFUSED target=ahci:{} verdict=stranger saw: {} — nothing was written (R20) ::", port, why);
        #[cfg(feature = "ahciroot")]
        if there {
            out(&alloc::format!("install ssd: {} This version cannot install it a second time next to another system. Nothing was written.", ALREADY));
            stage("guard", "refused (UnaOS is already installed)");
            return oc(false, false, ALREADY);
        }
        out(&alloc::format!("install ssd --write: REFUSED — this disk is not ours ({}). Nothing was written.", why));
        #[cfg(feature = "ahciroot")]
        if let Ok(b) = beside_for(&p) {
            out(&alloc::format!("  to install BESIDE it (every partition on it kept): `install ssd --dry-run` prints the plan, then install ssd --write --beside {}", beside_token(port, &b.base)));
        }
        #[cfg(feature = "ahciroot")] out("  Erasing the whole disk is a separate command with its own dry run: install ssd --erase-stranger");
        stage("guard", "refused (not ours, and not confirmed)");
        return oc(false, false, "the disk is not ours and the erase was not confirmed");
    }
    // SELFINSTALL2: the boot disk itself is refused here by name (selfguard), before the grant's own
    // refusal one step later, and an existing UnaFS volume is not overwritten without `--force`.
    if super::selfguard::refuses(sel) {
        serial_println!("[install] REFUSED target=ahci:{} reason=boot-device (selfguard) — nothing written ::", port);
        out("install ssd --write: REFUSED — this disk is the one the system booted from. Nothing was written.");
        stage("guard", "refused (the boot disk)");
        return oc(false, false, "the disk is the one the system booted from");
    }
    #[cfg(feature = "ahciroot")]
    if there && !force && matches!(p.verdict, Verdict::Confirmed(_)) {
        serial_println!("[install] REFUSED target=ahci:{} reason=unafs-present (next to another system) — nothing written ::", port);
        out(&alloc::format!("install ssd: {} This version cannot erase a disk that has it next to another system. Nothing was written.", ALREADY));
        stage("guard", "refused (UnaOS is already installed)");
        return oc(false, false, ALREADY);
    }
    if there && !force {
        serial_println!("[install] REFUSED target=ahci:{} reason=unafs-present (a UnaFS volume is already on the target; --force replaces it) — nothing written ::", port);
        out(&alloc::format!("install ssd: {} To replace it and lose every file on it: install ssd --write --force. Nothing was written.", ALREADY));
        stage("guard", "refused (a UnaFS volume is present; --force)");
        return oc(false, false, "a UnaFS volume is present");
    }
    stage("guard", &alloc::format!("ok verdict={}", p.verdict.tag()));
    #[cfg(feature = "unafs")]
    let unafs_src = match mirror_source() {
        Ok(s) => s,
        Err(why) => {
            fail(out, why);
            stage("snapshot", &alloc::format!("fail ({})", why));
            return oc(false, false, why);
        }
    };
    #[cfg(not(feature = "unafs"))]
    let unafs_src: Option<()> = None;
    #[cfg(feature = "unafs")] let unafs_sectors = unafs_src.map(|s| s.sectors()); #[cfg(not(feature = "unafs"))] let unafs_sectors: Option<u64> = None;
    let plan_for = |sectors: u64| match glayout {
        Some((esp, ufs)) => ssd_plan_layout(sectors, esp, ufs, unafs_sectors),
        None => ssd_plan(sectors, unafs_sectors),
    };
    let t0 = crate::arch::ticks();
    // Source: the running card's volume, buffered whole BEFORE any destructive write.
    let (src_id, src_name) = match running_source(port, want) {
        Ok(s) => s,
        Err(why) => {
            fail(out, &why);
            stage("snapshot", &alloc::format!("fail ({})", why));
            return oc(false, false, &why);
        }
    };
    out(&alloc::format!("install ssd: {}", amber_core::source::copied_from(&src_name)));
    if source_on_port(src_id, port) {
        fail(out, "already running from the SSD; boot the card to clone");
        stage("snapshot", "fail (already running from the SSD)");
        return oc(false, false, "already running from the SSD");
    }
    begins(out, "Reading the boot files.");
    let tree = read_source(src_id, want);
    #[cfg(feature = "witness")]
    let tree = tree.map(fixture::spoil);
    let tree = match tree {
        Ok(t) => t,
        Err(e) => {
            serial_println!("[install] snapshot of {} failed err={:?} why={}", src_id.name(), e.err, e);
            let why = alloc::format!("snapshot of the card volume failed: {}", e);
            fail(out, &why);
            stage("snapshot", &alloc::format!("fail ({})", e));
            return oc(false, false, &why);
        }
    };
    if !tree_has_boot_files(&tree) {
        fail(out, "the card volume lacks EFI/BOOT/BOOTX64.EFI or kernel.elf; not a bootable UnaOS volume");
        stage("snapshot", "fail (not a bootable UnaOS volume)");
        return oc(false, false, "the card volume is not bootable");
    }
    serial_println!("[install] snapshot src={} files={} bytes={}", src_id.name(), tree.file_count, tree.total_bytes);
    let from = if crate::fs::sysdisk::none_chosen() { alloc::format!(" from {}", src_name) } else { String::new() };
    stage("snapshot", &alloc::format!("ok files={} bytes={}{}", tree.file_count, tree.total_bytes, from));
    let mut disk = match if dry { AhciDisk::new_quiet(sel, &p.verdict) } else { AhciDisk::new(sel, &p.verdict) } {
        Ok(d) => d,
        Err(e) => {
            serial_println!("[install] write grant refused err={:?} (boot-device or too small) — nothing written", e);
            fail(out, "write grant refused (boot device, or disk too small)");
            stage("grant", "refused");
            return oc(false, false, "the write grant was refused");
        }
    };
    // DRYSAME (SR11119): the dry run is this function up to the first write; only the grant is dropped unheld.
    if dry {
        stage("grant", "issued (dry run: minted, never held)");
    }
    // SELFINSTALL2: the table comes from the shared core's Plan — ESP + (when the running system has
    // one) a UnaFS partition the size of the running volume.
    let plan = match plan_for(p.sectors).map(own_guids) {
        Ok(pl) => pl,
        Err(e) => {
            serial_println!("[install] plan refused: {}", e);
            fail(out, "the SSD is too small for the plan");
            stage("gpt", "fail (the SSD is too small for the plan)");
            return oc(true, false, "the SSD is too small for the plan");
        }
    };
    for line in plan.lines() {
        serial_println!("[install] {}", line);
    }
    if let Err(why) = foreseen(&tree, &plan) {
        serial_println!("[install] REFUSED reason={} — nothing written ::", why);
        fail(out, &why);
        stage("snapshot", &alloc::format!("fail ({})", why));
        return oc(false, false, &why);
    }
    if dry {
        if windowed {
            witness(&plan, 0, "skip", "DRY");
        }
        for s in ["gpt", "esp", "unafs", "fsck", "grow", "flush"] {
            stage(s, "dry (not run)");
        }
        stage("done", "dry run — nothing written");
        return oc(true, true, "dry run — nothing written");
    }
    #[cfg(feature = "ahciroot")] let hold = match block::hold_ahci_grant(disk.grant, block::GrantKind::Install) { Some(h) => h, None => { fail(out, "the SATA write grant slot is held (the SSD is the live root, or a test holds it)"); stage("grant", "refused (the grant slot is held)"); return oc(false, false, "the grant slot is held") } }; // AHCIROOT (B332) M1: the kernel-held grant, dropped (and the drive flushed) when this verb returns
    stage("grant", "issued (held for this install)");
    // FLUSHDOUBT (SR10861): the disk itself says that all of it is saved, or the install failed and the disk does not start.
    #[cfg(feature = "ahciroot")]
    let flush = || hold.saved();
    #[cfg(not(feature = "ahciroot"))]
    let flush = || true; // that build has no flush to ask
    let start = plan.part(amber_core::PartKind::Esp).expect("plan carries an ESP").first;
    begins(out, "Writing the partition table.");
    // HALFSTORE (SR11115): the mark of an install that did not finish, on this road too: half a copy is nobody's root.
    let meanwhile = if plan.parts.len() == 2 { beside_mark(&plan) } else { [0; super::SECTOR] };
    let Some(mut last) = BootLast::begin(&mut disk, start, meanwhile, &flush) else {
        out(&alloc::format!("install ssd --write: {}", NOT_SAVED));
        stage("flush", "fail");
        return oc(true, false, NOT_SAVED);
    };
    if let Err(e) = super::gpt::write_plan(&mut disk, &plan) {
        serial_println!("[install] GPT write failed err={:?}", e);
        fail(out, "GPT write/verify failed");
        stage("gpt", "fail");
        return oc(true, false, "GPT write/verify failed");
    }
    let esp_part = plan.part(amber_core::PartKind::Esp).expect("plan carries an ESP");
    let layout = super::gpt::GptLayout {
        esp_first_lba: esp_part.first,
        esp_last_lba: esp_part.last,
        data_first_lba: 0,
        data_last_lba: 0,
        total_sectors: plan.disk_sectors,
    };
    serial_println!(
        "[install] gpt written esp={}..{} sectors={}",
        layout.esp_first_lba, layout.esp_last_lba, layout.esp_last_lba - layout.esp_first_lba + 1
    );
    stage("gpt", &alloc::format!("ok {} parts", plan.parts.len()));
    let entry = super::gpt::GptEntryView {
        index: 0,
        type_guid: super::gpt::ESP_TYPE_GUID,
        first_lba: layout.esp_first_lba,
        last_lba: layout.esp_last_lba,
    };
    begins(out, "Copying the boot files.");
    let w = match partition::write_partition(&mut Withheld(&mut disk, &mut last), &entry, &tree, partition::no_grant()) {
        Ok(w) => w,
        Err(e) => {
            serial_println!("[install] ESP write failed err={:?} why={}", e.err, e);
            let why = alloc::format!("ESP format/clone failed: {}", e);
            let why = disk.stopped().map_or(why, String::from);
            fail(out, &why);
            stage("esp", &alloc::format!("fail ({})", e));
            return oc(true, false, &why);
        }
    };
    stage("esp", &alloc::format!("ok, read back {} of {} files", w.verified, w.files));
    // SELFINSTALL2 M2: mirror the UnaFS volume (sector clone of the running span) and fsck the copy.
    #[cfg(feature = "unafs")] let (cloned_mib, fsck_tag, unafs_ok) = mirror_unafs(&mut disk, &plan, unafs_src, &flush, out); #[cfg(not(feature = "unafs"))] let (cloned_mib, fsck_tag, unafs_ok) = { let _ = unafs_src; (0u64, "skip", true) };
    #[cfg(feature = "ahciroot")] let (cloned_mib, fsck_tag, unafs_ok) = if unafs_src.is_none() { fresh_unafs(&mut disk, &plan, &flush, out) } else { (cloned_mib, fsck_tag, unafs_ok) }; // AHCIROOT (B332) M3
    let read = alloc::format!("read back {} of {} MB", thousands(amber_core::sectors_mib(disk.system.0)), thousands(amber_core::sectors_mib(disk.system.1)));
    stage("unafs", &alloc::format!("{}, {}", if unafs_ok { "ok" } else { "fail" }, read));
    stage("fsck", fsck_tag);
    #[cfg(feature = "unafs")] let unafs_ok = if unafs_ok && fsck_tag == "ok" { drop(tree); let (what, ok) = grow_unafs(&mut disk, &plan, unafs_src, &flush, out); stage("grow", &what); ok } else { stage("grow", "skip (the volume did not fsck clean)"); unafs_ok }; // UNAFSGROW (B347) M2: the volume grows to p2 (the snapshot buffer is freed first: the grown map needs the heap)
    let ms = crate::arch::ticks().wrapping_sub(t0);
    let whole = w.files > 0 && w.verified == w.files && unafs_ok && disk.whole();
    let (same, same_said) = disk.same(&w);
    let saved = !whole || last.finish(&mut disk, &flush); // the last write; not made for an install that failed already
    if let Some(why) = disk.stopped() {
        out(&alloc::format!("install ssd --write: {}", why));
    }
    stage("flush", if !whole { "skip (the install failed before it)" } else if !saved { "fail" } else if cfg!(feature = "ahciroot") { "ok" } else { "not asked" });
    if !saved {
        out(&alloc::format!("install ssd --write: {}", NOT_SAVED));
    }
    let pass = whole && saved;
    serial_println!(
        ":: SELFINSTALL: files={} bytes={} ms={} {} -> {} ::",
        w.files, w.bytes, ms, same, if pass { "PASS" } else { "FAIL" }
    );
    witness(&plan, cloned_mib, fsck_tag, if pass { "PASS" } else { "FAIL" });
    out(&alloc::format!(
        "install ssd --write: {}{}",
        same_said,
        if pass { alloc::format!(". {}", next_step(src_id).replace('\n', " ")) } else { String::from(" — NOT trustworthy") }
    ));
    stage("done", if pass { "PASS" } else { "FAIL" });
    if pass {
        ending(src_id);
    }
    oc(true, pass, if pass { "the SSD carries UnaOS" } else if !saved { NOT_SAVED } else { disk.stopped().unwrap_or("the install is NOT trustworthy") })
}

#[cfg(not(feature = "ahci-write"))]
pub fn write_ssd(out: &mut dyn FnMut(&str), _force: bool, _want: Option<&str>) {
    serial_println!("[install] --write REFUSED reason=transport-write-disabled transport=ahci knob=UNAOS_AHCI_WRITE");
    out("install ssd --write: this build has no SATA write path (rebuild with UNAOS_AHCI_WRITE=1)");
}

/// The shell arm: `install ssd [--dry-run|--write]` (`args` is what follows `ssd`).
pub fn verb(out: &mut dyn FnMut(&str), args: &[&str]) {
    #[cfg(feature = "login")]
    if let (Some("--write"), Err(w)) = (args.first().copied(), crate::fs::users::admin_authority("install-ssd-write")) {
        return out(&alloc::format!("install ssd --write: {}", crate::fs::users::install_words(w))); // FIRSTUSER (B409)
    }
    // The lane's faults: no image but the tests' knows the word.
    #[cfg(all(feature = "ahci-write", feature = "witness", feature = "tests-at-boot"))]
    let args = match args {
        [rest @ .., "--fixture", what] => {
            fixture::arm(what);
            rest
        }
        _ => args,
    };
    // SR10491: `--from <token>`, last, names the disk UnaOS is copied from when this computer runs from none of its disks
    let (args, want) = match args {
        [rest @ .., "--from", t] => (rest, Some(*t)),
        _ => (args, None),
    };
    match args.first().copied() {
        Some("--dry-run") if args.len() == 1 => {
            let _ = dry_run(out, want);
            #[cfg(feature = "login")]
            if let Err(w) = crate::fs::users::admin_authority("install-ssd-write") {
                out(&alloc::format!("  install ssd --write: {}", crate::fs::users::install_words(w)));
            }
        }
        Some("--write") if args.len() == 1 => write_ssd(out, false, want),
        Some("--write") if args.len() == 2 && args[1] == "--force" => write_ssd(out, true, want),
        #[cfg(feature = "ahciroot")]
        Some("--erase-stranger") if args.len() == 1 => erase_dry(out, want),
        #[cfg(feature = "ahciroot")]
        Some("--write") if args.len() == 3 && args[1] == "--erase-stranger" => write_ssd_confirmed(out, false, Some(args[2]), want),
        #[cfg(feature = "ahciroot")]
        Some("--write") if args.len() == 3 && args[1] == "--beside" => write_beside(out, args[2], want), // INSTALL4 (B619)
        #[cfg(not(feature = "ahciroot"))]
        Some("--write") if args.len() == 3 && args[1] == "--beside" => out("install ssd --write --beside: this build has no beside install (rebuild with UNAOS_AHCIROOT=1)"),
        _ => out("usage: install ssd --dry-run | install ssd --write [--force] | install ssd --write --beside <token>; --from <token> names the disk to copy from   (the SSD install: ESP + UnaFS; --write needs UNAOS_AHCI_WRITE=1, refuses a stranger's disk — the dry run prints the beside plan and its token — and needs --force over an existing UnaFS volume)"),
    }
}

/// A disk in memory: what was written, and whether the last write that was not zeros was the head of the start partition.
#[cfg(all(feature = "ahci-write", feature = "witness"))]
struct RamDisk {
    at: alloc::collections::BTreeMap<u64, [u8; super::SECTOR]>,
    first: u64,
    head_last: bool,
    size: u64,
    /// So many sectors more, then one write fails; every later one too if it `dies`.
    left: u64,
    dies: bool,
}

#[cfg(all(feature = "ahci-write", feature = "witness"))]
impl InstallTarget for RamDisk {
    fn capacity_sectors(&self) -> u64 {
        self.size
    }
    fn id(&self) -> String {
        String::from("ram")
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        for (i, s) in buf.chunks_mut(super::SECTOR).enumerate() {
            s.copy_from_slice(self.at.get(&(lba + i as u64)).unwrap_or(&[0; super::SECTOR]));
        }
        Ok(())
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        for (i, s) in buf.chunks(super::SECTOR).enumerate() {
            if self.left == 0 {
                self.left = if self.dies { 0 } else { u64::MAX };
                return Err(InstallError::Io);
            }
            self.left -= 1;
            if s.iter().all(|&b| b == 0) {
                self.at.remove(&(lba + i as u64));
                continue;
            }
            self.head_last = (self.first..self.first + HEAD as u64).contains(&(lba + i as u64));
            let mut b = [0u8; super::SECTOR];
            b.copy_from_slice(s);
            self.at.insert(lba + i as u64, b);
        }
        Ok(())
    }
}

/// `tests selfinstall`, and at the boot of a test build: the installer's own steps on a disk in memory that had an earlier install, once with every flush confirmed
/// and once with each of the three refused. `:: BOOTLAST: confirmed=starts head_last=ok refused_said_ok=0/3 refused_starts=0/3 -> PASS ::`
#[cfg(all(feature = "ahci-write", feature = "witness"))]
pub fn bootlast_leg() {
    const FIRST: u64 = 2048;
    let entry = super::gpt::GptEntryView { index: 0, type_guid: super::gpt::ESP_TYPE_GUID, first_lba: FIRST, last_lba: FIRST + (96 << 11) - 1 };
    let file = super::clone::SnapFile { name: String::from("KERNEL.ELF"), data: alloc::vec![7u8; 40_960] };
    let root = super::clone::SnapDir { files: alloc::vec![file], subdirs: alloc::vec::Vec::new() };
    let tree = super::clone::SnapTree { root, file_count: 1, total_bytes: 40_960 };
    let run = |refuse: u32| {
        let mut disk = RamDisk { at: alloc::collections::BTreeMap::new(), first: FIRST, head_last: false, size: 1 << 20, left: u64::MAX, dies: false };
        let mut old = [0u8; super::SECTOR];
        old[510..].copy_from_slice(&[0x55, 0xAA]);
        let _ = disk.write_sectors(FIRST, &old);
        let asked = core::cell::Cell::new(0);
        let flush = || {
            asked.set(asked.get() + 1);
            asked.get() != refuse
        };
        let said = BootLast::begin(&mut disk, FIRST, [0; super::SECTOR], &flush).is_some_and(|mut last| {
            let w = partition::write_partition(&mut Withheld(&mut disk, &mut last), &entry, &tree, partition::no_grant());
            matches!(w, Ok(w) if w.files > 0 && w.verified == w.files) && last.finish(&mut disk, &flush)
        });
        let mut b = [0u8; super::SECTOR];
        let _ = disk.read_sectors(FIRST, &mut b);
        let starts = b[510..] == [0x55, 0xAA];
        (said, starts, starts && b[0] == 0xEB && b[28..32] == (FIRST as u32).to_le_bytes() && disk.head_last)
    };
    let good = run(0);
    let bad: alloc::vec::Vec<_> = (1..=3).map(run).collect();
    let (said, starts) = (bad.iter().filter(|r| r.0).count(), bad.iter().filter(|r| r.1).count());
    let pass = good == (true, true, true) && said == 0 && starts == 0;
    serial_println!(
        ":: BOOTLAST: confirmed={} head_last={} refused_said_ok={}/3 refused_starts={}/3 -> {} ::",
        if good.0 && good.1 { "starts" } else { "FAIL" }, if good.2 { "ok" } else { "FAIL" }, said, starts, if pass { "PASS" } else { "FAIL" }
    );
}

/// READBACK (SR11116): a copy in pieces, one of them sent twice, and a volume formatted and grown, on a disk in memory; read back
/// as they were sent, with one bit another in each piece, and with the second sending lost.
/// `:: READBACK: same=ok flipped=6/6 stale=named again=ok part=refused volume=ok volume_flipped=named -> PASS ::`
#[cfg(all(feature = "ahciroot", feature = "unafs", feature = "witness"))]
pub fn readback_leg() {
    use super::unafsmirror::{format_target, Noting};
    use crate::fs::readback::{Sent, Wrong};
    const FIRST: u64 = 2048;
    const PIECE: usize = 64 * super::SECTOR;
    let ram = || RamDisk { at: alloc::collections::BTreeMap::new(), first: FIRST, head_last: false, size: 1 << 20, left: u64::MAX, dies: false };
    let flip = |d: &mut RamDisk, lba: u64| {
        let mut b = [0u8; super::SECTOR];
        let _ = d.read_sectors(lba, &mut b);
        b[300] ^= 4;
        let _ = d.write_sectors(lba, &b);
    };
    let check = |d: &RamDisk, sent: &Sent| sent.check(&mut |lba, b| d.read_sectors(lba, b).is_ok(), &mut |_| {});
    let (mut d, mut sent) = (ram(), Sent::new(FIRST, 64));
    let data = |k: u64, with: u8| alloc::vec![k as u8 ^ with; if k == 5 { 7 * super::SECTOR } else { PIECE }];
    let mut to = Noting(&mut d, &mut sent);
    let mut ok = (0..6).all(|k| to.write_sectors(FIRST + k * 64, &data(k, 0x50)).is_ok());
    ok &= to.write_sectors(FIRST + 2 * 64, &data(2, 0xA0)).is_ok();
    let part = to.write_sectors(FIRST + 1, &data(0, 0)).is_err() && to.write_sectors(FIRST, &data(0, 0)[..super::SECTOR]).is_err();
    let same = ok && check(&d, &sent) == Ok(5 * 64 + 7);
    let named = |r: Result<u64, Wrong>, k: u64| r == Err(Wrong { first: FIRST + k * 64, last: FIRST + k * 64 + if k == 5 { 6 } else { 63 }, how: "differs" });
    let flipped = (0..6).filter(|&k| {
        flip(&mut d, FIRST + k * 64 + k);
        let r = check(&d, &sent);
        flip(&mut d, FIRST + k * 64 + k);
        named(r, k)
    }).count();
    let _ = d.write_sectors(FIRST + 2 * 64, &data(2, 0x50));
    let stale = named(check(&d, &sent), 2);
    let _ = d.write_sectors(FIRST + 2 * 64, &data(2, 0xA0));
    let again = check(&d, &sent).is_ok();
    // The volume's own writes: made, then grown.
    let (mut d, mut sent) = (ram(), Sent::new(FIRST, 1));
    let made = format_target(&mut Noting(&mut d, &mut sent), FIRST, 16) == Ok(16 * 256);
    let grown = matches!(super::unafsmirror::grow_target(&mut Noting(&mut d, &mut sent), FIRST, 24 * 256, 24 * 256, None, &mut |_| {}), Ok((_, 6144, true)));
    let volume = made && grown && check(&d, &sent).is_ok();
    flip(&mut d, FIRST + 3); // block 0, which the grow wrote again
    let volume_flipped = check(&d, &sent) == Err(Wrong { first: FIRST + 3, last: FIRST + 3, how: "differs" });
    let pass = same && flipped == 6 && stale && again && part && volume && volume_flipped;
    let w = |b: bool, yes: &'static str| if b { yes } else { "FAIL" };
    serial_println!(
        ":: READBACK: same={} flipped={}/6 stale={} again={} part={} volume={} volume_flipped={} -> {} ::",
        w(same, "ok"), flipped, w(stale, "named"), w(again, "ok"), w(part, "refused"), w(volume, "ok"), w(volume_flipped, "named"), if pass { "PASS" } else { "FAIL" }
    );
}

/// KEYCOPY (SR11117): a keyed volume copied sector by sector, checked and grown with the key the system holds, on disks in memory.
/// Without the key nothing opens it; after the grow the password and the recovery words give the same key as before.
/// `:: KEYCOPY: locked=refused checked=ok grown=ok slot=same password=opens words=open wrong=refused unkeyed_copy=refused -> PASS ::`
#[cfg(all(feature = "ahciroot", feature = "unafs", feature = "witness"))]
pub fn keycopy_leg() {
    use super::unafsmirror::{format_target, fsck_target, grow_target};
    use ::unafs::{KdfParams, KeySlot, Unlock};
    const FIRST: u64 = 2048;
    const BLOCKS: u64 = 16 * 256;
    let ram = || RamDisk { at: alloc::collections::BTreeMap::new(), first: FIRST, head_last: false, size: 1 << 20, left: u64::MAX, dies: false };
    let sealed = KeySlot::seal(b"keycopy-pw", KdfParams { m_kib: 19 * 1024, t: 2, p: 1 }, &mut |b: &mut [u8]| {
        let _ = crate::rand::drbg_fill(b);
    });
    let mut d = ram();
    let (Ok((slot, words)), Ok(_)) = (sealed, format_target(&mut d, FIRST, 16)) else {
        serial_println!(":: KEYCOPY: -> FAIL (no keyed volume could be made) ::");
        return;
    };
    let Ok(key) = slot.unwrap(&Unlock::Password(b"keycopy-pw")) else {
        serial_println!(":: KEYCOPY: -> FAIL (the slot does not open) ::");
        return;
    };
    let mut quiet = |_: u64| {};
    let unkeyed = fsck_target(&mut d, FIRST, BLOCKS, Some(&key), &mut quiet).is_err();
    let mut head = alloc::vec![0u8; 4096];
    let _ = d.read_sectors(FIRST, &mut head);
    slot.encode_into(&mut head);
    let _ = d.write_sectors(FIRST, &head);
    let mut copy = ram();
    copy.at = d.at.clone();
    let locked = fsck_target(&mut copy, FIRST, BLOCKS, None, &mut quiet).is_err() && grow_target(&mut copy, FIRST, 24 * 256, 24 * 256, None, &mut quiet).is_err();
    let checked = fsck_target(&mut copy, FIRST, BLOCKS, Some(&key), &mut quiet) == Ok(true);
    let grown = grow_target(&mut copy, FIRST, 24 * 256, 24 * 256, Some(&key), &mut quiet) == Ok((BLOCKS, 24 * 256, true)) && fsck_target(&mut copy, FIRST, 24 * 256, Some(&key), &mut quiet) == Ok(true);
    let mut after = alloc::vec![0u8; 4096];
    let _ = copy.read_sectors(FIRST, &mut after);
    let same = head[super::SECTOR..2 * super::SECTOR] == after[super::SECTOR..2 * super::SECTOR];
    let now = KeySlot::parse(&after).ok().flatten();
    let opens = |u: &Unlock<'_>| now.as_ref().and_then(|s| s.unwrap(u).ok()).is_some_and(|k| k.bytes() == key.bytes());
    let (pw, rc, wrong) = (opens(&Unlock::Password(b"keycopy-pw")), opens(&Unlock::Recovery(words.as_str())), !opens(&Unlock::Password(b"keycopy-pX")));
    let pass = locked && checked && grown && same && pw && rc && wrong && unkeyed;
    let w = |b: bool, yes: &'static str| if b { yes } else { "FAIL" };
    serial_println!(
        ":: KEYCOPY: locked={} checked={} grown={} slot={} password={} words={} wrong={} unkeyed_copy={} -> {} ::",
        w(locked, "refused"), w(checked, "ok"), w(grown, "ok"), w(same, "same"), w(pw, "opens"), w(rc, "open"), w(wrong, "refused"), w(unkeyed, "refused"), if pass { "PASS" } else { "FAIL" }
    );
}

/// BESIDERERUN (SR10861): the installer's own steps beside a stranger on a disk in memory, stopped at each step (the disk gone from
/// then on, one write refused, one flush refused), then run again on a well disk: it must start, in the same two partitions, with
/// the stranger's as they were. And what only looks like ours is not taken.
/// `:: BESIDERERUN: stopped=N said_ok=0 started=0 stranger=N/N rerun=N/N same_place=N/N alike_taken=0/5 finished_taken=0 -> PASS ::`
#[cfg(all(feature = "ahciroot", feature = "witness"))]
pub fn beside_rerun_leg() {
    use amber_core::gpt::{encode_array, Entry, Header};
    use core::cell::Cell;
    const SIZE: u64 = 1 << 24;
    let theirs = Entry::new([0xAF; 16], [7; 16], 2048, 2048 + 0xFFFF, "Macintosh HD");
    let table = |d: &mut RamDisk, entries: &[Entry], guid: u8| {
        let raw = encode_array(entries).unwrap_or_default();
        let crc = amber_core::crc32(&raw);
        let _ = d.write_sectors(1, &Header::standard(1, SIZE - 1, 34, SIZE - 34, [guid; 16], 2, crc).encode());
        let _ = d.write_sectors(2, &raw);
        let _ = d.write_sectors(SIZE - 33, &raw);
        let _ = d.write_sectors(SIZE - 1, &Header::standard(SIZE - 1, 1, 34, SIZE - 34, [guid; 16], SIZE - 33, crc).encode());
    };
    let fresh = || {
        let mut d = RamDisk { at: alloc::collections::BTreeMap::new(), first: 0, head_last: false, size: SIZE, left: u64::MAX, dies: false };
        table(&mut d, &[theirs], 9);
        let _ = d.write_sectors(0, &[0x4D; super::SECTOR]);
        let _ = d.write_sectors(theirs.first_lba, &[0x58; super::SECTOR]);
        d
    };
    let file = super::clone::SnapFile { name: String::from("KERNEL.ELF"), data: alloc::vec![7u8; 4_096] };
    let root = super::clone::SnapDir { files: alloc::vec![file], subdirs: alloc::vec::Vec::new() };
    let tree = super::clone::SnapTree { root, file_count: 1, total_bytes: 4_096 };
    // Where it went and whether it says it is done. `refuse`: that flush is refused; so is every one of a disk that is gone.
    let install = |d: &mut RamDisk, refuse: u32| -> (Option<(u64, u64)>, bool) {
        let Ok(b) = beside_find(d, None) else { return (None, false) };
        let (esp, ufs) = (&b.plan.parts[0], &b.plan.parts[1]);
        let (asked, gone) = (Cell::new(0), Cell::new(false));
        let flush = || {
            asked.set(asked.get() + 1);
            asked.get() != refuse && !gone.get()
        };
        d.first = esp.first;
        let entry = super::gpt::GptEntryView { index: b.slots[0], type_guid: super::gpt::ESP_TYPE_GUID, first_lba: esp.first, last_lba: esp.last };
        let mut steps = || {
            let mut last = BootLast::begin(d, esp.first, beside_mark(&b.plan), &flush)?;
            beside_lay(d, &b, &flush).ok()?;
            let w = partition::write_partition(&mut Withheld(d, &mut last), &entry, &tree, partition::no_grant()).ok()?;
            d.write_sectors(ufs.first, &[0x55; super::SECTOR]).ok()?;
            gone.set(d.dies && d.left == 0);
            (w.files > 0 && w.verified == w.files && last.finish(d, &flush)).then_some(())
        };
        let done = steps().is_some();
        (Some((esp.first, ufs.last)), done)
    };
    let starts = |d: &RamDisk, at: u64| {
        let mut b = [0u8; super::SECTOR];
        d.read_sectors(at, &mut b).is_ok() && b[510..] == [0x55, 0xAA]
    };
    let kept = |d: &RamDisk| {
        let (mut a, mut b) = ([0u8; super::SECTOR], [0u8; super::SECTOR]);
        let read = d.read_sectors(0, &mut a).is_ok() && d.read_sectors(theirs.first_lba, &mut b).is_ok();
        read && a == [0x4D; super::SECTOR] && b == [0x58; super::SECTOR]
            && super::gpt::read_cut_table(d).is_ok_and(|t| t.entries.first() == Some(&(0, theirs)))
    };
    let mut whole = fresh();
    whole.left = 1 << 40;
    let (place, done) = install(&mut whole, 0);
    let n = (1 << 40) - whole.left;
    let good = done && place.is_some_and(|p| starts(&whole, p.0));
    // Sectors written before the stop: the mark (8), the backup table (32 + 1), the primary (32 + 1), the partitions, the head (7 + 1).
    let at = [0, 1, 5, 8, 9, 30, 40, 41, 42, 60, 73, 74, 75, n / 3, n / 2, n - 40, n - 9, n - 8, n - 4, n - 1];
    let stops = at.iter().flat_map(|&k| [(k, true, 0), (k, false, 0)]).chain((1..=5).map(|r| (u64::MAX, false, r)));
    let (mut stopped, mut said, mut started, mut stranger, mut rerun, mut same) = (0, 0, 0, 0, 0, 0);
    let mut half = fresh();
    for (left, dies, refuse) in stops {
        let mut d = fresh();
        (d.left, d.dies) = (left, dies);
        let (p, ok) = install(&mut d, refuse);
        stopped += 1;
        said += ok as u32;
        started += p.map_or(true, |p| starts(&d, p.0)) as u32;
        let mut well = kept(&d);
        (d.left, d.dies) = (u64::MAX, false);
        if left == n / 3 {
            half = RamDisk { at: d.at.clone(), ..fresh() };
        }
        let (p2, ok) = install(&mut d, 0);
        let entries = super::gpt::read_raw_table(&d).map_or(0, |t| t.entries.len());
        well &= kept(&d);
        stranger += well as u32;
        rerun += (ok && entries == 3 && p2.is_some_and(|p| starts(&d, p.0) && unfinished_on(&d) == Ok(false))) as u32;
        same += (p2 == place) as u32;
    }
    // GPTUNIQUE: two installs of each kind have no GUID in common; the stranger's disk keeps its own.
    let guids = |d: &RamDisk| super::gpt::read_raw_table(d).map_or(alloc::vec::Vec::new(), |t| t.entries.iter().filter(|x| x.1 != theirs).map(|x| x.1.unique_guid).collect::<alloc::vec::Vec<_>>());
    let mut second = fresh();
    install(&mut second, 0);
    let beside: alloc::vec::Vec<_> = guids(&whole).into_iter().chain(guids(&second)).collect();
    let all = |p: &amber_core::Plan| p.parts.iter().map(|x| x.guid).chain([p.disk_guid]).collect::<alloc::vec::Vec<_>>();
    let disks: alloc::vec::Vec<_> = (0..2).filter_map(|_| ssd_plan(1 << 25, None).ok().map(own_guids)).flat_map(|p| all(&p)).collect();
    let apart = |v: &[[u8; 16]]| v.iter().enumerate().all(|(i, g)| !v[..i].contains(g));
    let ok = beside.len() == 4 && apart(&beside) && disks.len() >= 4 && apart(&disks) && kept(&second);
    serial_println!(":: GPTUNIQUE: beside={} whole_disk={} apart={} source={} -> {} ::", beside.len(), disks.len(), (apart(&beside) && apart(&disks)) as u8, crate::rand::source().name(), if ok { "PASS" } else { "FAIL" });
    // Each differs in one thing from an install of ours that did not finish; the first is it.
    let is_ours = unfinished_on(&half) == Ok(true);
    let (e, u) = place.map_or((0, 0), |p| (p.0, p.1));
    let ours: alloc::vec::Vec<Entry> = super::gpt::read_raw_table(&half).map_or(alloc::vec::Vec::new(), |t| t.entries.iter().map(|x| x.1).collect());
    let mut alike = 0;
    for k in 0..5 {
        let mut d = RamDisk { at: half.at.clone(), ..fresh() };
        let mut v = ours.clone();
        if v.len() != 3 {
            alike = 5;
            break;
        }
        match k {
            0 => drop(d.write_sectors(e, &[0; super::SECTOR])),
            1 => v[2].last_lba = u - 2048,
            2 => v[1].unique_guid[0] ^= 1,
            3 => v[1].name = theirs.name,
            _ => {}
        }
        table(&mut d, &v, if k == 4 { 8 } else { 9 });
        alike += (unfinished_on(&d) != Ok(false) || beside_find(&d, None).is_ok_and(|b| b.again)) as u32;
    }
    let finished = (unfinished_on(&whole) != Ok(false) || beside_find(&whole, None).is_ok()) as u32;
    let pass = good && is_ours && stopped > 0 && said == 0 && started == 0 && stranger == stopped && rerun == stopped && same == stopped && alike == 0 && finished == 0;
    serial_println!(
        ":: BESIDERERUN: sectors={} stopped={} said_ok={} started={} stranger={}/{} rerun={}/{} same_place={}/{} alike_taken={}/5 finished_taken={} -> {} ::",
        n, stopped, said, started, stranger, stopped, rerun, stopped, same, stopped, alike, finished, if pass { "PASS" } else { "FAIL" }
    );
}

/// SR11003: the names of the owner's card and the odd ones on a disk in memory, and what cannot be copied: refused with nothing
/// written, by the file's name. `:: LONGNAMES: files=9/9 refused=7/7 named=7/7 stopped=named [..] -> PASS ::`
#[cfg(all(feature = "ahci-write", feature = "witness"))]
pub fn longnames_leg() {
    #[cfg(feature = "unafs")]
    {
        crate::fs::copywatch::leg();
        super::unafsmirror::watched_leg();
    }
    use super::clone::{SnapDir, SnapFile, SnapTree};
    const FIRST: u64 = 2048;
    const SECTORS: u64 = 40 << 11;
    let entry = super::gpt::GptEntryView { index: 0, type_guid: super::gpt::ESP_TYPE_GUID, first_lba: FIRST, last_lba: FIRST + SECTORS - 1 };
    let dir = |names: &[&str]| SnapDir {
        files: names.iter().enumerate().map(|(i, n)| SnapFile { name: String::from(*n), data: alloc::vec![i as u8 + 1; 700 * i] }).collect(),
        subdirs: alloc::vec::Vec::new(),
    };
    let tree = |root: &[&str], folder: &str, names: &[&str]| {
        let mut root = dir(root);
        root.subdirs.push((String::from(folder), dir(names)));
        SnapTree { root, file_count: 0, total_bytes: 0 }
    };
    let disk = || RamDisk { at: alloc::collections::BTreeMap::new(), first: FIRST, head_last: false, size: 1 << 20, left: u64::MAX, dies: false };
    let longest = "n".repeat(255);
    let good = tree(&["KERNEL.ELF", "Mixed Case.Txt", &longest, "gr\u{fc}n.txt", "same alias 1.txt", "same alias 2.txt"], "FIRMWARE", &["ucode29_mimo.fw", "ht0initvals29.fw", "ht0bsinitvals29.fw"]);
    let mut d = disk();
    let files = partition::write_partition(&mut d, &entry, &good, partition::no_grant()).map_or(0, |w| if w.files == w.verified { w.files } else { 0 });
    let (long, big) = ("n".repeat(256), "BIG.BIN");
    let bad = [
        ("FIRMWARE/a:b.fw", tree(&[], "FIRMWARE", &["a:b.fw"])),
        ("FIRMWARE/dot.", tree(&[], "FIRMWARE", &["dot."])),
        ("FIRMWARE/end ", tree(&[], "FIRMWARE", &["end "])),
        ("FIRMWARE/nnnn", tree(&[], "FIRMWARE", &[&long])),
        ("FIRMWARE/One", tree(&[], "FIRMWARE", &["ONE", "One"])),
        ("Q?", tree(&[], "Q?", &["ONE"])),
        ("too small", {
            let mut t = tree(&[big], "FIRMWARE", &[]);
            t.root.files[0].data = alloc::vec![1; (SECTORS as usize + 1) * super::SECTOR];
            t
        }),
    ];
    let (mut refused, mut named) = (0, 0);
    for (what, t) in &bad {
        let mut d = disk();
        let e = super::clone::check(t, SECTORS).err();
        named += e.is_some_and(|e| alloc::format!("{}", e).contains(what)) as u32;
        refused += (partition::write_partition(&mut d, &entry, t, partition::no_grant()).is_err() && d.at.is_empty()) as u32;
    }
    // A write that fails late names the file it was at; after the files come two table sectors and the four of the head.
    let mut d = disk();
    d.left = 1 << 40;
    let _ = partition::write_partition(&mut d, &entry, &good, partition::no_grant());
    let written = (1 << 40) - d.left;
    let mut names = alloc::vec::Vec::new();
    for back in [0, 1, 8, written] {
        let mut d = disk();
        d.left = written - back.min(written);
        names.push(partition::write_partition(&mut d, &entry, &good, partition::no_grant()).map_or_else(|e| e.why, |_| String::from("whole")));
    }
    let told = names[0] == "whole" && ["tables: could not be written", ".fw: could not be written", "tables: could not be written"].iter().zip(&names[1..]).all(|(w, n)| n.contains(w));
    let pass = files == 9 && refused == 7 && named == 7 && told;
    serial_println!(":: LONGNAMES: files={}/9 refused={}/7 named={}/7 stopped={} [{}] -> {} ::", files, refused, named, if told { "named" } else { "FAIL" }, names[1..].join(" | "), if pass { "PASS" } else { "FAIL" });
}

/// DRYSAME (SR11119): the dry run's reason and the write's are one. Writes nothing: it asks [`beside_ready`], the write's own
/// checks, as the dry run does and as the write does. Needs a disk with another system on it.
#[cfg(all(feature = "ahciroot", feature = "witness"))]
fn drysame_leg() {
    let probed = first_ahci().and_then(|(port, sel)| probe(sel, port).ok()).filter(|p| matches!(p.verdict, Verdict::Stranger(_)));
    let Some(mut p) = probed else { return serial_println!(":: DRYSAME: -> SKIP (no disk with another system on it) ::") };
    let tok = beside_for(&p).map_or_else(|_| String::new(), |b| beside_token(p.port, &b.base));
    let mut said = String::new();
    let mut same = 0;
    let mut ask = |name: &str, p: &Probe, spoil: bool, reason: Option<&str>| {
        let mut one = |typed: Option<&str>| {
            if spoil {
                fixture::arm("name");
            }
            beside_ready(&mut |_| {}, p, typed, None).err()
        };
        let (dry, write) = (one(None), one(Some(&tok)));
        let ok = dry == write && dry.as_deref().map(beside_reason) == reason;
        same += ok as u32;
        said.push_str(&alloc::format!(" {}={}", name, if ok { reason.unwrap_or("yes") } else { "DIFFERS" }));
        if !ok {
            serial_println!("[install] drysame {} dry={:?} write={:?}", name, dry, write);
        }
    };
    ask("as-it-is", &p, false, None);
    ask("name", &p, true, Some("not-copyable"));
    p.unafs_present = true;
    ask("second", &p, false, Some("beside-present"));
    p.unafs_present = false;
    let foreign = core::mem::replace(&mut p.verdict, Verdict::Blank);
    ask("blank", &p, false, Some("not-a-stranger"));
    p.verdict = foreign;
    let held = beside_ready(&mut |_| {}, &p, None, None).ok().and_then(|r| block::hold_ahci_grant(r.grants.1, block::GrantKind::Install));
    ask("held", &p, false, Some("grant-slot-held"));
    drop(held);
    serial_println!(":: DRYSAME: same={}/5{} -> {} ::", same, said, if same == 5 { "PASS" } else { "FAIL" });
}

/// DATADISK (SR11148): what may be called an empty disk, on disks in memory: nothing on it; and with data in one place, which the old
/// rule (the first 64 sectors are zero) takes for empty each time. `drawn`: a small file is missed by some draws and found by
/// others, so the places do move.
/// `:: DATADISK: empty=blank data_named=5/5 old_rule_blank=5/5 drawn=moves(<n>/64) old_table=seen unread=error -> PASS ::`
#[cfg(all(feature = "ahci-write", feature = "witness"))]
fn datadisk_leg() {
    const SIZE: u64 = 1 << 22;
    const EACH: u64 = (SIZE - 8) / 1_024;
    let with = |runs: &[(u64, u64)]| {
        let mut d = RamDisk { at: alloc::collections::BTreeMap::new(), first: 0, head_last: false, size: SIZE, left: u64::MAX, dies: false };
        for &(lba, n) in runs {
            let _ = d.write_sectors(lba, &alloc::vec![0xA5; n as usize * super::SECTOR]);
        }
        d
    };
    let empty = super::nothing_on(&with(&[])) == Ok(None);
    // The backup table's header, its array, behind the head, where a first partition starts; a file that fills a stretch.
    let places = [(SIZE - 1, 1), (SIZE - 33, 32), (100, 1), (2_048, 1), (500 * EACH, 2 * EACH)];
    let old = |d: &RamDisk| {
        let mut head = alloc::vec![0u8; 64 * super::SECTOR];
        d.read_sectors(0, &mut head).is_ok() && head.iter().all(|&b| b == 0)
    };
    let (mut named, mut taken) = (0, 0);
    for run in places {
        let d = with(&[run]);
        named += matches!(super::nothing_on(&d), Ok(Some(_))) as u32;
        taken += old(&d) as u32;
    }
    let small = with(&[(300 * EACH, EACH / 2)]);
    let found = (0..64).filter(|_| matches!(super::nothing_drawn(&small, 1), Ok(Some(_)))).count();
    let unread = super::nothing_on(&Unread(&with(&[]), SIZE - 64)).is_err();
    // An empty GPT beside an old-style table that names a partition, and one with the entry that stands for the GPT alone.
    let old_style = |kind: u8| {
        let mut s = [0u8; super::SECTOR];
        (s[450], s[510], s[511]) = (kind, 0x55, 0xAA);
        let mut d = with(&[]);
        let _ = d.write_sectors(0, &s);
        super::old_table(&d) == Ok(true)
    };
    let sector0 = old_style(0x07) && !old_style(0xEE);
    let pass = empty && named == 5 && taken == 5 && sector0 && (1..64).contains(&found) && unread;
    serial_println!(
        ":: DATADISK: empty={} data_named={}/5 old_rule_blank={}/5 drawn={}({}/64) old_table={} unread={} -> {} ::",
        if empty { "blank" } else { "FAIL" }, named, taken, if (1..64).contains(&found) { "moves" } else { "FAIL" }, found, if sector0 { "seen" } else { "FAIL" }, if unread { "error" } else { "FAIL" }, if pass { "PASS" } else { "FAIL" }
    );
}

/// A disk one of whose sectors cannot be read.
#[cfg(all(feature = "ahci-write", feature = "witness"))]
struct Unread<'a>(&'a RamDisk, u64);

#[cfg(all(feature = "ahci-write", feature = "witness"))]
impl InstallTarget for Unread<'_> {
    fn capacity_sectors(&self) -> u64 {
        self.0.capacity_sectors()
    }
    fn id(&self) -> String {
        self.0.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        if (lba..lba + (buf.len() / super::SECTOR) as u64).contains(&self.1) { Err(InstallError::Io) } else { self.0.read_sectors(lba, buf) }
    }
    fn write_sectors(&mut self, _: u64, _: &[u8]) -> Result<(), InstallError> {
        Err(InstallError::BadArg)
    }
}

/// `tests selfinstall` = the dry run. Prints the plan on the lane's AHCI disk, or SKIPs without one.
pub fn selftest() {
    #[cfg(all(feature = "ahci-write", feature = "witness"))]
    bootlast_leg();
    #[cfg(all(feature = "ahci-write", feature = "witness"))]
    datadisk_leg();
    #[cfg(all(feature = "ahciroot", feature = "unafs", feature = "witness"))]
    readback_leg();
    #[cfg(all(feature = "ahciroot", feature = "unafs", feature = "witness"))]
    keycopy_leg();
    #[cfg(all(feature = "ahci-write", feature = "witness"))]
    longnames_leg();
    #[cfg(all(feature = "ahciroot", feature = "witness"))]
    beside_rerun_leg();
    #[cfg(all(feature = "ahciroot", feature = "witness"))]
    drysame_leg();
    let mut sink = |_s: &str| {};
    match dry_run(&mut sink, None) {
        None => serial_println!(":: SELFINSTALL: dry-run disks=0 -> SKIP (no AHCI disk on this lane) ::"),
        Some(p) => serial_println!(
            ":: SELFINSTALL: dry-run target=ahci:{} verdict={} gpt={} parts={} -> PASS ::",
            p.port, p.verdict.tag(), p.gpt, p.parts
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// SELFINSTALL2 (rmbp-ledger B310) — the two-partition plan from the shared core, the dry run's plan
// print, the UnaFS mirror step, and the witness. File tail: nothing above moves.
// ---------------------------------------------------------------------------------------------

/// The SSD plan: ESP (512 MiB) and, when the running system has a UnaFS volume, a UnaFS partition of
/// exactly that volume's size — laid by `amber_core::Plan`, the same planner `tools/una-card` uses.
pub fn ssd_plan(disk_sectors: u64, unafs_sectors: Option<u64>) -> Result<amber_core::Plan, amber_core::PlanError> {
    use amber_core::{PartKind, PartReq, Size};
    let esp = PartReq { kind: PartKind::Esp, size: Size::Sectors(ESP_SECTORS), name: "UNAOS-ESP", seed: b"UNAOS-INSTALL-ESP" };
    #[cfg(feature = "ahciroot")] let unafs_sectors = Some(unafs_sectors.filter(|&n| n > 0).unwrap_or(super::ahciroot::FRESH_UNAFS_MIB * 2048) + super::ahciroot::SCRATCH_SECTORS); // AHCIROOT (B332) M3: p2 always (cloned or fresh), plus the 64-sector scratch tail outside the volume
    match unafs_sectors {
        Some(n) if n > 0 => {
            let ufs = PartReq { kind: PartKind::UnaFS, size: Size::Sectors(n), name: "UNAOS-UNAFS", seed: b"UNAOS-INSTALL-UFS" };
            amber_core::Plan::layout(disk_sectors, super::gpt::INSTALL_DISK_SEED, &[esp, ufs])
        }
        _ => amber_core::Plan::layout(disk_sectors, super::gpt::INSTALL_DISK_SEED, &[esp]),
    }
}

/// The root the NEXT boot picks when the card and the SSD both carry this kernel (bootdisk `pick_root`).
fn boot_pick() -> &'static str {
    if cfg!(feature = "root-prefer-ahci") { "ahci" } else { "sdhc" }
}

/// `:: SELFINSTALL2: plan=<n parts> esp=<MiB> unafs=<MiB> cloned=<MiB> fsck=<ok|skip|fail> boot_pick=<ahci|sdhc> -> PASS|DRY|FAIL ::`
fn witness(plan: &amber_core::Plan, cloned_mib: u64, fsck: &str, verdict: &str) {
    let mib = |k| plan.part(k).map_or(0, |p: &amber_core::Part| amber_core::sectors_mib(p.sectors()));
    serial_println!(
        ":: SELFINSTALL2: plan={} esp={} unafs={} cloned={} fsck={} boot_pick={} -> {} ::",
        plan.parts.len(), mib(amber_core::PartKind::Esp), mib(amber_core::PartKind::UnaFS), cloned_mib, fsck, boot_pick(), verdict
    );
}

/// The plan the dry run (and the installer window) shows for the first AHCI disk, as display lines.
/// `None` when there is no AHCI disk, the probe fails, or the disk cannot hold the plan.
pub fn plan_lines() -> Option<alloc::vec::Vec<String>> {
    let (port, sel) = first_ahci()?;
    let p = probe(sel, port).ok()?;
    if matches!(p.verdict, Verdict::Stranger(_)) {
        return Some(beside_lines(&p)); // INSTALL4 (B619)
    }
    #[cfg(feature = "unafs")] let ufs = super::unafsmirror::source().filter(|s| !s.is_ahci()); #[cfg(not(feature = "unafs"))] let ufs: Option<()> = None;
    #[cfg(feature = "unafs")] let n = ufs.map(|s| s.sectors()); #[cfg(not(feature = "unafs"))] let n: Option<u64> = { let _ = ufs; None };
    let plan = ssd_plan(p.sectors, n).ok()?;
    let mut lines = plan.lines();
    #[cfg(feature = "unafs")]
    if let (Some(s), Some(dst)) = (ufs, plan.part(amber_core::PartKind::UnaFS)) {
        if let Some(cp) = amber_core::ClonePlan::into_part(s.span.base_lba, s.sectors(), dst) {
            lines.push(alloc::format!("  then: mirror the ESP files, {}", cp));
            lines.push(String::from(lock_line(&s)));
        }
    }
    lines.push(alloc::format!("  {}", from_words(p.port, None)));
    lines.push(alloc::format!("  verdict={} — `install ssd --write` lays it", p.verdict.tag()));
    Some(lines)
}

/// Dry run: the whole plan from `amber_core::Plan`, the clone byte count, the ETA from a measured read.
fn print_plan(p: &Probe, out: &mut dyn FnMut(&str)) {
    #[cfg(feature = "unafs")] let ufs = super::unafsmirror::source().filter(|s| !s.is_ahci()); #[cfg(not(feature = "unafs"))] let ufs: Option<()> = None;
    #[cfg(feature = "unafs")] let n = ufs.map(|s| s.sectors()); #[cfg(not(feature = "unafs"))] let n: Option<u64> = { let _ = ufs; None };
    let plan = match ssd_plan(p.sectors, n) {
        Ok(pl) => pl,
        Err(e) => {
            serial_println!("[install] plan: none ({})", e);
            out(&alloc::format!("  plan: none ({})", e));
            return;
        }
    };
    for line in plan.lines() {
        serial_println!("[install] {}", line);
        out(&alloc::format!("  {}", line));
    }
    let mut cloned = 0u64;
    #[cfg(feature = "unafs")]
    match (ufs, plan.part(amber_core::PartKind::UnaFS)) {
        (Some(s), Some(dst)) => {
            if let Some(cp) = amber_core::ClonePlan::into_part(s.span.base_lba, s.sectors(), dst) {
                let rate = super::unafsmirror::measure_rate(&s, 2048);
                let eta = rate.and_then(|r| cp.eta_ms(r));
                serial_println!(
                    "[install] unafs mirror: {} src={} rate={}KiB/s eta_ms={}",
                    cp, super::unafsmirror::handle_name(s.handle), rate.map_or(0, |r| r / 1024), eta.unwrap_or(0)
                );
                out(&alloc::format!("  unafs: {} — about {} s at the measured {} KiB/s", cp, eta.unwrap_or(0) / 1000, rate.map_or(0, |r| r / 1024)));
                cloned = amber_core::sectors_mib(cp.sectors);
            }
            out(lock_line(&s));
        }
        _ => {
            #[cfg(feature = "ahciroot")] { serial_println!("[install] unafs: fresh {} MiB volume (UnaFS::format, the `unafs init` code) + {} scratch sectors — the running system has no UnaFS root to mirror", super::ahciroot::FRESH_UNAFS_MIB, super::ahciroot::SCRATCH_SECTORS); out("  unafs: a fresh UnaFS volume (UnaFS::format) — the running system has no UnaFS root to mirror"); }
            #[cfg(not(feature = "ahciroot"))] { serial_println!("[install] unafs mirror: none (the running system has no UnaFS root to mirror; the SSD gets the ESP only)");
            out("  unafs: none — the running system has no UnaFS root; the SSD gets the ESP only"); }
        }
    }
    let _ = &mut cloned;
    witness(&plan, cloned, "skip", "DRY");
}

/// `--write`'s UnaFS leg: sector-clone the running volume into the plan's UnaFS partition, then fsck
/// the copy through the grant. Returns `(cloned MiB, fsck tag, ok)`.
#[cfg(all(feature = "unafs", feature = "ahci-write"))]
fn mirror_unafs(
    disk: &mut AhciDisk,
    plan: &amber_core::Plan,
    src: Option<super::unafsmirror::Source>,
    flush: &dyn Fn() -> bool,
    out: &mut dyn FnMut(&str),
) -> (u64, &'static str, bool) {
    let (Some(s), Some(dst)) = (src, plan.part(amber_core::PartKind::UnaFS)) else {
        serial_println!("[install] unafs mirror: none (no UnaFS root on the running system)");
        return (0, "skip", true);
    };
    let Some(cp) = amber_core::ClonePlan::into_part(s.span.base_lba, s.sectors(), dst) else {
        serial_println!("[install] unafs mirror: the volume does not fit the planned partition");
        out("install ssd --write: the UnaFS volume does not fit its partition — NOT mirrored");
        return (0, "skip", false);
    };
    serial_println!("[install] unafs mirror: {} src={}", cp, super::unafsmirror::handle_name(s.handle));
    let mut far = Progress::new(out);
    let mut sent = crate::fs::readback::Sent::new(dst.first, 64);
    let copied = super::unafsmirror::clone_span(&mut super::unafsmirror::Noting(disk, &mut sent), &s, &cp, &mut |done| far.say(done == cp.sectors, || {
        alloc::format!("Copying the system: {} of {} MB", thousands(amber_core::sectors_mib(done)), thousands(amber_core::sectors_mib(cp.sectors)))
    }));
    match copied {
        Ok(c) => serial_println!("[install] unafs mirror done {} MiB ms={} saved_meanwhile={} rounds={} again_kib={}", amber_core::sectors_mib(cp.sectors), c.ms, c.saved as u8, c.rounds, c.again / 2),
        Err(e) => {
            serial_println!("[install] unafs mirror FAILED err={:?} (SourceMoved = the system wrote to its volume faster than it was copied)", e);
            out("install ssd --write: the UnaFS mirror FAILED — the SSD's UnaFS partition is not trustworthy");
            return (0, "skip", false);
        }
    }
    let cloned = amber_core::sectors_mib(cp.sectors);
    begins(out, "Reading the copy back.");
    disk.system.1 = cp.sectors;
    let Some(n) = disk.kept(&sent, flush, &mut Progress::new(out).read_back(cp.sectors)) else {
        return (cloned, "skip", false);
    };
    disk.system.0 = n;
    drop(sent);
    begins(out, "Checking the copy.");
    // The check may finish what the volume had begun: what it writes is read back too.
    let mut sent = crate::fs::readback::Sent::new(dst.first, 1);
    let clean = super::unafsmirror::fsck_target(&mut super::unafsmirror::Noting(disk, &mut sent), dst.first, s.span.block_count, crate::fs::unafs::root_key(s.handle).as_ref(), &mut Progress::new(out).checked());
    if disk.kept(&sent, flush, &mut |_| {}).is_none() {
        return (cloned, "fail", false);
    }
    match clean {
        Ok(true) => (cloned, "ok", true),
        Ok(false) => {
            serial_println!("[install] unafs fsck of the copy: NOT clean");
            (cloned, "fail", false)
        }
        Err(why) => {
            serial_println!("[install] unafs fsck of the copy: {}", why);
            (cloned, "fail", false)
        }
    }
}

/// SELFINSTALL2 M4: `tests install` — the shared core's GPT encode/decode KATs and the planner on a
/// synthetic disk, IN-KERNEL and with no I/O, then the real dry run (which prints `-> DRY`, or SKIPs on
/// a machine with no SATA disk). Nothing is written on any path.
pub fn install_selftest() {
    let kat = amber_core::kat::run();
    // A synthetic 500 GB SSD and a 512 MiB running volume: the two-partition plan, 1 MiB aligned.
    let synth = ssd_plan(976_773_168, Some(1_048_576));
    let planner_ok = synth.as_ref().is_ok_and(|p| {
        p.parts.len() == 2
            && p.parts[0].first == 2048
            && p.parts[1].first == 2048 + ESP_SECTORS
            && p.parts[1].sectors() == 1_048_576 + PLAN_SCRATCH
            && p.gpt().is_ok()
    });
    let tiny_refused = ssd_plan(500_000, Some(1_048_576)).is_err();
    let pass = kat.is_ok() && planner_ok && tiny_refused;
    serial_println!(
        ":: SELFINSTALL2: kat={} planner={} tiny={} -> {} ::",
        match kat { Ok(n) => alloc::format!("{}", n), Err(why) => alloc::format!("FAIL({})", why) },
        if planner_ok { "ok" } else { "bad" },
        if tiny_refused { "refused" } else { "ACCEPTED" },
        if pass { "PASS" } else { "FAIL" }
    );
    let mut sink = |_s: &str| {};
    if dry_run(&mut sink, None).is_none() {
        serial_println!(":: SELFINSTALL2: dry-run disks=0 -> SKIP (no AHCI disk on this machine) ::");
    }
}

// ---------------------------------------------------------------------------------------------
// AHCIROOT (rmbp-ledger B332) — the operator's confirmation token for a Stranger disk.
// ---------------------------------------------------------------------------------------------

/// TOKENSTATE (SR11146): the one erase that may be made. Kept in memory only, so it ends with this start of the computer.
#[cfg(feature = "ahciroot")]
struct Armed {
    token: String,
    /// A sum of the disk's partition table as it was when its contents were listed.
    table: [u8; 32],
}
#[cfg(feature = "ahciroot")]
static ARMED: crate::sync::Mutex<Option<Armed>> = crate::sync::Mutex::new(None);

/// The first 34 sectors and the last 33: the start sector and both tables where a standard table keeps them.
#[cfg(feature = "ahciroot")]
fn table_sum(port: u8) -> Option<[u8; 32]> {
    let t = super::BlockTarget::bind_id(block::ahci_info_port(port)?.id(BlockHandle::Ahci { port })).ok()?;
    let mut b = alloc::vec![0u8; 67 * super::SECTOR];
    let (head, tail) = b.split_at_mut(34 * super::SECTOR);
    t.read_sectors(0, head).ok()?;
    t.read_sectors(t.capacity_sectors().checked_sub(33)?, tail).ok()?;
    Some(super::hash::sha256(&b))
}

/// The token `--erase-stranger` must repeat: the port, the sector count and a random value of this moment. The erase dry run makes it
/// when it has listed what would be lost, and the installer window when the disk's name was typed; the one before it is void.
#[cfg(feature = "ahciroot")]
pub fn stranger_token(port: u8, sectors: u64) -> String {
    let mut r = [0u8; 32];
    crate::rand::fill(&mut r);
    let token = alloc::format!("ERASE-{}-{}-{:02X}{:02X}{:02X}{:02X}", port, sectors, r[0], r[1], r[2], r[3]);
    let armed = table_sum(port).map(|table| Armed { token: token.clone(), table });
    let _was = core::mem::replace(&mut *ARMED.lock(), armed);
    token
}

/// Was `typed` made in this start for this disk, and does its table still read as it did then?
#[cfg(feature = "ahciroot")]
fn erase_armed(port: u8, typed: &str) -> bool {
    let table = ARMED.lock().as_ref().filter(|a| a.token.eq_ignore_ascii_case(typed)).map(|a| a.table);
    table.is_some_and(|t| table_sum(port) == Some(t))
}

/// ERASEAPART (SR11141): `install ssd --erase-stranger` writes nothing. Lists what an erase would lose, and only then prints the command.
#[cfg(feature = "ahciroot")]
fn erase_dry(out: &mut dyn FnMut(&str), want: Option<&str>) {
    let Some((port, sel)) = first_ahci() else { return out("install ssd: no AHCI disk registered") };
    let Ok(p) = probe(sel, port) else { return out("install ssd: cannot read the disk; refusing") };
    if !matches!(p.verdict, Verdict::Stranger(_)) {
        return out("install ssd --erase-stranger: no other system is on this disk. See install ssd --dry-run.");
    }
    let mib = |n: u64| thousands(amber_core::sectors_mib(n));
    out(&alloc::format!("Erasing the whole disk (dry run, nothing written): {}, {} MB. This would be lost:", p.model, mib(p.sectors)));
    let rows = super::BlockTarget::bind_id(sel).ok().and_then(|t| super::gpt::read_raw_table(&t).ok()).map(|rt| rt.entries);
    match rows {
        Some(rows) => for (slot, e) in &rows {
            let n = e.name_string();
            serial_println!("[install] erase would lose part{} lba={}..{} name={}", slot + 1, e.first_lba, e.last_lba, n);
            out(&alloc::format!("  {}: {}, {} MB", slot + 1, if n.is_empty() { "no name" } else { n.as_str() }, mib(e.last_lba - e.first_lba + 1)));
        },
        None => out("  everything on it: its partition table cannot be read, so nothing can be listed"),
    }
    let tok = stranger_token(port, p.sectors);
    let done = write_ssd_inner(out, false, Some(&tok), want, None, true);
    if done.pass {
        out(&alloc::format!("  to erase all of it and install UnaOS alone: install ssd --write --erase-stranger {}", tok));
    } else {
        let _was = core::mem::take(&mut *ARMED.lock());
    }
}

/// AHCIROOT (B332): the scratch tail the plan adds to p2 (0 without the knob) — `tests install`'s
/// planner check reads it so the synthetic plan is asserted in both polarities.
#[cfg(feature = "ahciroot")]
const PLAN_SCRATCH: u64 = super::ahciroot::SCRATCH_SECTORS;
#[cfg(not(feature = "ahciroot"))]
const PLAN_SCRATCH: u64 = 0;

/// AHCIROOT (B332) M3: `--write`'s UnaFS leg when there is no running volume to mirror — format p2 with
/// `UnaFS::format` through the held install grant, then fsck the result. Returns `(0, fsck tag, ok)`.
#[cfg(feature = "ahciroot")]
fn fresh_unafs(disk: &mut AhciDisk, plan: &amber_core::Plan, flush: &dyn Fn() -> bool, out: &mut dyn FnMut(&str)) -> (u64, &'static str, bool) {
    let Some(dst) = plan.part(amber_core::PartKind::UnaFS) else { return (0, "skip", false) };
    let mib = super::ahciroot::FRESH_UNAFS_MIB;
    serial_println!("[install] unafs fresh: UnaFS::format {} MiB at lba={} (p2 {}..{}, scratch tail {} sectors)", mib, dst.first, dst.first, dst.last, super::ahciroot::SCRATCH_SECTORS);
    begins(out, "Making an empty system volume.");
    let mut sent = crate::fs::readback::Sent::new(dst.first, 1);
    super::ahciroot::root_changes();
    let blocks = match super::unafsmirror::format_target(&mut super::unafsmirror::Noting(disk, &mut sent), dst.first, mib) {
        Ok(n) => n,
        Err(why) => {
            serial_println!("[install] unafs fresh FAILED: {}", why);
            out("install ssd --write: formatting the SSD's UnaFS partition FAILED");
            return (0, "skip", false);
        }
    };
    begins(out, "Checking the new system volume.");
    let Some(n) = disk.kept(&sent, flush, &mut |_| {}) else {
        return (0, "skip", false);
    };
    disk.system = (n, n); // an empty volume: what was written of it
    match super::unafsmirror::fsck_target(disk, dst.first, blocks, None, &mut Progress::new(out).checked()) {
        Ok(true) => (0, "ok", true),
        Ok(false) => (0, "fail", false),
        Err(why) => {
            serial_println!("[install] unafs fsck of the fresh volume: {}", why);
            (0, "fail", false)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// INSTALL3 (rmbp-ledger B342) — the installer window's door into `write_ssd_inner`. File tail.
// ---------------------------------------------------------------------------------------------

/// What the installer window hands the write body: the disk the operator chose (by port), the layout
/// they chose (`(esp_sectors, Some(p2 sectors incl. scratch) | None = the rest)`, or `None` for the
/// verb's own plan), the dry-run choice, and where the stage lines go.
#[cfg(feature = "ahci-write")]
pub struct Glass<'a> {
    pub port: u8,
    pub layout: Option<(u64, Option<u64>)>,
    pub dry_run: bool,
    /// The source the confirm screen named and the person confirmed (SR10491); `None`: the running system's own disk.
    pub from: Option<String>,
    pub stage: &'a mut dyn FnMut(&str, &str),
}

/// What the write body answers the window: was the grant issued (minted from the verdict), did the
/// install (or the dry run) pass, and the reason in words for the result screen.
#[cfg(feature = "ahci-write")]
pub struct GlassOutcome {
    pub grant: bool,
    pub pass: bool,
    pub reason: String,
}

/// The installer window's confirm: `confirm` is the shell token (`stranger_token`) the window derived
/// from the disk name the operator typed, or `None` (an empty or ours disk). The operator's click IS the
/// consent `--force` stands for, so an existing UnaFS volume on an ours disk is replaced.
#[cfg(feature = "ahci-write")]
pub fn write_ssd_glass(out: &mut dyn FnMut(&str), confirm: Option<&str>, glass: Glass<'_>) -> GlassOutcome {
    let want = glass.from.clone();
    write_ssd_inner(out, true, confirm, want.as_deref(), Some(glass), false)
}

/// The smallest p2 the plan accepts: the volume it will carry (the running one mirrored, or the fresh
/// one) plus the scratch tail. The window's layout screen never offers less.
pub fn p2_min_sectors(unafs_sectors: Option<u64>) -> u64 {
    #[cfg(feature = "ahciroot")]
    return unafs_sectors.filter(|&n| n > 0).unwrap_or(super::ahciroot::FRESH_UNAFS_MIB * 2048) + super::ahciroot::SCRATCH_SECTORS;
    #[cfg(not(feature = "ahciroot"))]
    return unafs_sectors.unwrap_or(0);
}

/// The operator's layout through the same planner: ESP of `esp_sectors`, then p2 of `p2` sectors (the
/// scratch tail included) or the rest of the disk. Refused when p2 cannot hold [`p2_min_sectors`].
pub fn ssd_plan_layout(disk_sectors: u64, esp_sectors: u64, p2: Option<u64>, unafs_sectors: Option<u64>) -> Result<amber_core::Plan, amber_core::PlanError> {
    use amber_core::{PartKind, PartReq, Size};
    let min = p2_min_sectors(unafs_sectors);
    if p2.is_some_and(|n| n < min) {
        return Err(amber_core::PlanError::TooSmall);
    }
    let esp = PartReq { kind: PartKind::Esp, size: Size::Sectors(esp_sectors), name: "UNAOS-ESP", seed: b"UNAOS-INSTALL-ESP" };
    let ufs = PartReq { kind: PartKind::UnaFS, size: p2.map_or(Size::Rest, Size::Sectors), name: "UNAOS-UNAFS", seed: b"UNAOS-INSTALL-UFS" };
    let plan = amber_core::Plan::layout(disk_sectors, super::gpt::INSTALL_DISK_SEED, &[esp, ufs])?;
    match plan.part(PartKind::UnaFS) {
        Some(u) if u.sectors() >= min => Ok(plan),
        _ => Err(amber_core::PlanError::TooSmall),
    }
}

/// The running system's volume, to be copied. `None`: the system has none, and the disk gets a new, empty one. SOURCEBUSY (SR11148):
/// one that is there and does not answer is not "none".
#[cfg(feature = "unafs")]
fn mirror_source() -> Result<Option<super::unafsmirror::Source>, &'static str> {
    // The copy is made of what the disk has, so a pause does no harm to it; but the disk must be taking writes again before a long copy.
    if !crate::fs::unafs::writeheal::wait_open(20_000) {
        return Err("cannot be copied: saving to its disk is paused");
    }
    super::unafsmirror::source_now().map(|s| s.filter(|s| !s.is_ahci())).map_err(|()| "cannot be copied: the system volume could not be read")
}

/// The lock that a copy of `s` will have, as the disk has it now.
#[cfg(feature = "unafs")]
fn lock_line(s: &super::unafsmirror::Source) -> &'static str {
    match crate::fs::unafs::lock_on_disk(s.handle) {
        Ok(Some(_)) if crate::fs::users::keyboot_words_were_seen() => "  its lock: the same as here, and its 24 recovery words were shown",
        Ok(Some(_)) => "  its lock: the same as here; nothing says that its 24 recovery words were shown",
        Ok(None) => "  its lock: none, this system is not locked",
        Err(()) => "  its lock: not known, the disk could not be read",
    }
}

/// The running UnaFS volume's sectors when there is one to mirror (the layout screen's minimum).
pub fn mirror_source_sectors() -> Option<u64> {
    #[cfg(feature = "unafs")]
    return super::unafsmirror::source().filter(|s| !s.is_ahci()).map(|s| s.sectors());
    #[cfg(not(feature = "unafs"))]
    return None;
}

// ---------------------------------------------------------------------------------------------
// UNAFSGROW (rmbp-ledger B347) M2 — the copied (or fresh) volume grows to its partition. File tail.
// ---------------------------------------------------------------------------------------------

/// The largest volume the installer grows to: the paged UnaFS format's own wall (2^31 blocks = 8 TiB),
/// i.e. the partition. UNAFSMAP (B354) made the refcount map a paged tree — RAM is 16 B per 4 MiB leaf
/// plus a 4 MiB leaf cache (a 500 GB volume mounts in about 2 MiB of heap, see unafs `map_bench`) and a
/// commit writes only its dirty leaves — so the 16 GiB cap UNAFSGROW (B347) needed is gone.
pub const GROW_CAP_BLOCKS: u64 = 1 << 31;
// The installer's cap IS the crate's wall (a literal above: this file also builds without `unafs`).
#[cfg(feature = "unafs")]
const _: () = assert!(GROW_CAP_BLOCKS == ::unafs::superblock::MAX_BLOCK_COUNT_PAGED);

/// The block count the installer grows p2's volume to: the partition minus the scratch tail, in whole
/// 4 KiB blocks, capped at [`GROW_CAP_BLOCKS`]. Pure; `tests unafsgrow` prints it for a synthetic plan.
pub fn grow_target_blocks(p2_sectors: u64) -> u64 {
    (p2_sectors.saturating_sub(PLAN_SCRATCH) / 8).min(GROW_CAP_BLOCKS)
}

/// `--write`'s grow leg, after the volume was copied (or formatted) and fsck'd clean: grow it to
/// [`grow_target_blocks`] through the held grant and fsck it again. Returns the stage text and whether
/// the volume is still trustworthy (after a grow that failed: checked again at the size it has).
#[cfg(all(feature = "unafs", feature = "ahci-write"))]
fn grow_unafs(disk: &mut AhciDisk, plan: &amber_core::Plan, src: Option<super::unafsmirror::Source>, flush: &dyn Fn() -> bool, out: &mut dyn FnMut(&str)) -> (String, bool) {
    let Some(dst) = plan.part(amber_core::PartKind::UnaFS) else { return (String::from("skip (no UnaFS partition)"), true) };
    let want = grow_target_blocks(dst.sectors());
    begins(out, "Giving the system the whole partition, and checking it again.");
    let mut sent = crate::fs::readback::Sent::new(dst.first, 1);
    let key = src.and_then(|s| crate::fs::unafs::root_key(s.handle));
    let mut note = super::unafsmirror::Noting(disk, &mut sent);
    let span = dst.sectors() / 8;
    #[cfg(feature = "witness")]
    let refused = fixture::takes(5);
    #[cfg(not(feature = "witness"))]
    let refused = false;
    let grown = if refused { Err("the grow was refused") } else { super::unafsmirror::grow_target(&mut note, dst.first, span, want, key.as_ref(), &mut Progress::new(out).checked()) };
    // GROWCHECK (SR11148): it can fail when it has begun, so the volume is checked again as it is now.
    let grown = grown.map_err(|why| (why, super::unafsmirror::fsck_target(&mut note, dst.first, span, key.as_ref(), &mut Progress::new(out).checked()) == Ok(true)));
    if disk.kept(&sent, flush, &mut |_| {}).is_none() {
        return (String::from("fail (the disk does not hold what was written)"), false);
    }
    match grown {
        Ok((from, to, true)) => {
            serial_println!("[install] unafs grow: from={} to={} blocks ({} MiB -> {} MiB) fsck=ok", from, to, from / 256, to / 256);
            (alloc::format!("from={} to={} ok", from, to), true)
        }
        Ok((from, to, false)) => {
            serial_println!("[install] unafs grow: from={} to={} fsck NOT clean", from, to);
            (alloc::format!("from={} to={} fail (fsck not clean)", from, to), false)
        }
        Err((why, clean)) => {
            let have = if disk.system.1 == 0 { super::ahciroot::FRESH_UNAFS_MIB } else { amber_core::sectors_mib(disk.system.1) };
            serial_println!("[install] unafs grow: {} — the volume keeps its size, fsck={}", why, if clean { "ok" } else { "NOT clean" });
            disk.said = alloc::format!("; the system uses {} MB of its partition's {} MB", thousands(have), thousands(amber_core::sectors_mib(dst.sectors())));
            (alloc::format!("from=? to={} fail ({}; {})", want, why, if clean { "the volume keeps its size" } else { "fsck not clean" }), clean)
        }
    }
}

/// UNAFSGROW (B347) M3: the dry run's grant — the same judgment as [`AhciDisk::new`], minted silently
/// (`partition::mint_disk_grant_quiet`) and dropped by the caller unheld.
#[cfg(all(target_arch = "x86_64", feature = "ahci-write"))]
impl AhciDisk {
    pub fn new_quiet(sel: BlockDeviceId, v: &Verdict) -> Result<Self, InstallError> {
        let rd = super::BlockTarget::bind_id(sel)?;
        let grant = partition::mint_disk_grant_quiet(sel, rd.capacity_sectors(), v).ok_or(InstallError::NotBlank)?;
        Ok(Self::on(rd, grant))
    }
}

// ---------------------------------------------------------------------------------------------
// INSTALL4 (rmbp-ledger B619) — BESIDE A STRANGER, never over it. R25: a non-UnaOS disk changes only by
// the operator's explicit act; the arc's rule on top of it: a stranger's disk gets an ADDITIVE plan (an
// ESP and a UnaFS partition in free space, every existing partition kept) or a named refusal — the
// whole-disk layout is never printed as its plan. The write takes the typed `BESIDE-<port>-<sectors>`
// token, mints grants that cover only free space and the two GPT tables (`partition::mint_beside_*`),
// adds two entries in empty slots (`gpt::add_entries`), then runs the SAME ESP and UnaFS legs the
// whole-disk install runs, through an `AhciDisk` whose grant is the new partitions only. File tail.
// ---------------------------------------------------------------------------------------------

/// The token `install ssd --write --beside` must repeat: the port, the disk's exact sector count, and a sum of its table as the dry
/// run read it, without our own two entries (TOKENSTATE, SR11146): the partitions that are to stay are the ones that were shown, and
/// the command of an install that was cut stays the same.
fn beside_token(port: u8, others: &super::gpt::RawTable) -> String {
    let mut v = alloc::vec::Vec::from(&others.primary.disk_guid[..]);
    for (slot, e) in &others.entries {
        let at = v.len() + 4;
        v.extend_from_slice(&slot.to_le_bytes());
        v.resize(at + 128, 0);
        e.encode_into(&mut v[at..]);
    }
    let sum = super::hash::sha256(&v);
    alloc::format!("BESIDE-{}-{}-{:02X}{:02X}{:02X}{:02X}", port, others.total_sectors, sum[0], sum[1], sum[2], sum[3])
}

/// The additive plan: two partitions laid in the largest free extent, in two empty slots.
pub struct BesidePlan {
    pub plan: amber_core::Plan,
    pub free: (u64, u64),
    pub slots: [u32; 2],
    pub existing: usize,
    /// The table without the two entries: everybody else's.
    base: super::gpt::RawTable,
    /// The two partitions are those of our own install that did not finish.
    pub again: bool,
    /// Both entries are in a table that is whole: it is not written again.
    laid: bool,
}

/// What stands in the first sector of the start partition while a beside install is not finished; the last write replaces it. It
/// names this disk and both extents, so it says nothing about any other partition, and is no boot sector (no 0x55AA at its end).
fn beside_mark(plan: &amber_core::Plan) -> [u8; super::SECTOR] {
    let mut v = alloc::vec::Vec::from(&b"UNAOS-BESIDE-UNFINISHED\x01"[..]);
    v.extend_from_slice(&plan.disk_guid);
    for p in &plan.parts {
        v.extend_from_slice(&p.guid);
        v.extend_from_slice(&p.first.to_le_bytes());
        v.extend_from_slice(&p.last.to_le_bytes());
    }
    let sha = super::hash::sha256(&v);
    v.extend_from_slice(&sha);
    let mut s = [0u8; super::SECTOR];
    s[..v.len()].copy_from_slice(&v);
    s
}

fn beside_marked<T: InstallTarget>(t: &T, plan: &amber_core::Plan) -> bool {
    let mut s = [0u8; super::SECTOR];
    t.read_sectors(plan.parts[0].first, &mut s).is_ok() && s == beside_mark(plan)
}

/// The two GUIDs a mark at the plan's first sector gives, into the plan. Whether it is a mark is [`beside_marked`]'s to say.
fn beside_mark_guids<T: InstallTarget>(t: &T, plan: &mut amber_core::Plan) {
    let mut s = [0u8; super::SECTOR];
    if t.read_sectors(plan.parts[0].first, &mut s).is_ok() {
        for (p, at) in plan.parts.iter_mut().zip([40, 72]) {
            p.guid.copy_from_slice(&s[at..at + 16]);
        }
    }
}

fn beside_parts(esp: (u64, u64), ufs: (u64, u64), guids: [[u8; 16]; 2]) -> alloc::vec::Vec<amber_core::Part> {
    use amber_core::{Part, PartKind};
    alloc::vec![
        Part { kind: PartKind::Esp, first: esp.0, last: esp.1, guid: guids[0], name: String::from("UNAOS-ESP") },
        Part { kind: PartKind::UnaFS, first: ufs.0, last: ufs.1, guid: guids[1], name: String::from("UNAOS-UNAFS") },
    ]
}

/// The two partitions of a beside install of ours that did not finish: entries equal in type, name and attributes to what the
/// installer writes, and [`beside_mark`] in the first of them, made for this disk, these extents and these two GUIDs.
fn beside_unfinished<T: InstallTarget>(t: &T, rt: &super::gpt::RawTable) -> Option<BesidePlan> {
    let like = beside_parts((0, 0), (0, 0), [[0; 16]; 2]);
    let of = |p: &amber_core::Part| {
        let want = p.entry();
        rt.entries.iter().filter(move |(_, e)| amber_core::gpt::Entry { first_lba: 0, last_lba: 0, unique_guid: [0; 16], ..*e } == want)
    };
    let (s0, s1, plan) = of(&like[0]).flat_map(|a| of(&like[1]).map(move |b| (a, b))).find_map(|((s0, e), (s1, u))| {
        let parts = beside_parts((e.first_lba, e.last_lba), (u.first_lba, u.last_lba), [e.unique_guid, u.unique_guid]);
        let plan = amber_core::Plan { disk_sectors: rt.total_sectors, disk_guid: rt.primary.disk_guid, parts };
        (e.last_lba < u.first_lba && beside_marked(t, &plan)).then_some((*s0, *s1, plan))
    })?;
    let (esp, ufs) = ((plan.parts[0].first, 0), (0, plan.parts[1].last));
    let base = rt.without(&[s0, s1]);
    Some(BesidePlan { plan, free: (esp.0, ufs.1), slots: [s0, s1], existing: base.entries.len(), base, again: true, laid: true })
}

impl Probe {
    /// [`unfinished_on`], asked of the probed disk.
    pub fn unfinished_on<T: InstallTarget>(&self, t: &T) -> Result<bool, InstallError> {
        unfinished_on(t)
    }
}

/// Does this disk hold an install, beside another system or on the whole disk, that did not finish? Then its UnaFS volume is not a root (`ahciroot`). A disk that could
/// not be read is an error, not a "no".
pub fn unfinished_on<T: InstallTarget>(t: &T) -> Result<bool, InstallError> {
    let t = Noted(t, core::cell::Cell::new(false));
    let found = super::gpt::read_raw_table(&t).is_ok_and(|rt| beside_unfinished(&t, &rt).is_some());
    if t.1.get() && !found { Err(InstallError::Io) } else { Ok(found) }
}

/// A disk that is only read, and whether a read failed.
struct Noted<'a, T>(&'a T, core::cell::Cell<bool>);

impl<T: InstallTarget> InstallTarget for Noted<'_, T> {
    fn capacity_sectors(&self) -> u64 {
        self.0.capacity_sectors()
    }
    fn id(&self) -> String {
        self.0.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.0.read_sectors(lba, buf).inspect_err(|_| self.1.set(true))
    }
    fn write_sectors(&mut self, _: u64, _: &[u8]) -> Result<(), InstallError> {
        Err(InstallError::BadArg)
    }
}

/// BESIDERERUN (SR10861): where a beside install goes: the two partitions of one that did not finish, or else free space. A table
/// whose two copies differ is taken only when the mark says that it was our edit that was cut.
fn beside_find<T: InstallTarget>(t: &T, unafs_sectors: Option<u64>) -> Result<BesidePlan, String> {
    let odd = || String::from("gpt-not-standard (no self-consistent primary + backup table pair, or an array where a standard table does not keep it)");
    let (rt, whole) = match super::gpt::read_raw_table(t) {
        Ok(rt) => (rt, true),
        Err(_) => (super::gpt::read_cut_table(t).map_err(|_| odd())?, false),
    };
    if let Some(b) = beside_unfinished(t, &rt) {
        let (have, need) = (b.plan.parts[1].sectors(), p2_min_sectors(unafs_sectors).max(1));
        if have < need {
            return Err(alloc::format!("no-free-space (have={} MiB need={} MiB in the partitions of the install that did not finish)", amber_core::sectors_mib(have), amber_core::sectors_mib(need)));
        }
        return Ok(BesidePlan { laid: whole, ..b });
    }
    match beside_plan(&rt, unafs_sectors) {
        Ok(b) if whole => Ok(b),
        // The cut table does not hold our entries whole; the mark, written before it, has their GUIDs.
        Ok(mut b) => {
            beside_mark_guids(t, &mut b.plan);
            if beside_marked(t, &b.plan) { Ok(BesidePlan { again: true, ..b }) } else { Err(odd()) }
        }
        Err(why) if whole => Err(why),
        _ => Err(odd()),
    }
}

/// The two entries into the table, unless they are there.
#[cfg(feature = "ahci-write")]
fn beside_lay<T: InstallTarget>(t: &mut T, b: &BesidePlan, flush: &dyn Fn() -> bool) -> Result<(), bool> {
    if b.laid {
        return Ok(());
    }
    super::gpt::add_entries(t, &b.base, &[(b.slots[0], b.plan.parts[0].entry()), (b.slots[1], b.plan.parts[1].entry())], flush)
}

/// The beside plan for a table, or the named refusal (`<token> (<words>)`). The ESP is 512 MiB at the
/// free extent's first 1 MiB boundary, the UnaFS partition runs from the next boundary to the extent's
/// end and must hold [`p2_min_sectors`] (the volume to mirror, or the fresh one, plus the scratch tail).
pub fn beside_plan(rt: &super::gpt::RawTable, unafs_sectors: Option<u64>) -> Result<BesidePlan, String> {
    use amber_core::gpt::ALIGN;
    use amber_core::sectors_mib;
    let slots = rt.empty_slots();
    if slots.len() < 2 {
        return Err(String::from("no-free-slot (the partition table has fewer than two empty entries)"));
    }
    let need = p2_min_sectors(unafs_sectors).max(1);
    let want_mib = sectors_mib(ESP_SECTORS + need + 2 * ALIGN);
    let align = |x: u64| x.div_ceil(ALIGN) * ALIGN;
    let Some((a, b)) = rt.free_extents().into_iter().max_by_key(|&(a, b)| b - a) else {
        return Err(alloc::format!("no-free-space (have=0 MiB need={} MiB; make room in macOS first: diskutil apfs resizeContainer <container> <smaller size>)", want_mib));
    };
    let esp_first = align(a);
    let esp_last = esp_first.saturating_add(ESP_SECTORS - 1);
    let ufs_first = align(esp_last.saturating_add(1));
    if ufs_first > b || b - ufs_first + 1 < need {
        return Err(alloc::format!(
            "no-free-space (have={} MiB need={} MiB; make room in macOS first: diskutil apfs resizeContainer <container> <smaller size>)",
            sectors_mib(b - a + 1), want_mib
        ));
    }
    let draw = super::gpt::guid_draw();
    let guids = [amber_core::salt::guid(&draw, 1), amber_core::salt::guid(&draw, 2)];
    let plan = amber_core::Plan { disk_sectors: rt.total_sectors, disk_guid: rt.primary.disk_guid, parts: beside_parts((esp_first, esp_last), (ufs_first, b), guids) };
    Ok(BesidePlan { plan, free: (a, b), slots: [slots[0], slots[1]], existing: rt.entries.len(), base: rt.without(&[]), again: false, laid: false })
}

/// HALFSAID (SR11147): is there a system on the probed disk whose install finished? Every road asks this one before it says "already
/// installed": half a copy looks like a system too.
fn installed<T: InstallTarget>(p: &Probe, t: &T) -> Result<bool, String> {
    if !p.unafs_present {
        return Ok(false);
    }
    unfinished_on(t).map(|half| !half).map_err(|e| alloc::format!("unreadable ({:?})", e))
}

/// The beside plan for the probed disk ([`beside_find`]). A finished install is not written over.
fn beside_for(p: &Probe) -> Result<BesidePlan, String> {
    let t = super::BlockTarget::bind_id(p.id).map_err(|e| alloc::format!("unreadable ({:?})", e))?;
    if installed(p, &t)? {
        return Err(String::from(BESIDE_PRESENT));
    }
    beside_find(&t, mirror_source_sectors())
}

fn beside_reason(why: &str) -> &str {
    why.split(' ').next().unwrap_or(why)
}

/// The `plan=` field of the dry run's target line for a stranger.
fn beside_text(p: &Probe, beside: &Result<BesidePlan, String>, want: Option<&str>) -> String {
    match beside {
        Ok(b) => alloc::format!(
            "beside(free={}..{} {} MiB: esp {} MiB + unafs {} MiB in empty slots {},{}; the {} existing partitions untouched) then --write --beside {}; {}",
            b.free.0, b.free.1, amber_core::sectors_mib(b.free.1 - b.free.0 + 1),
            amber_core::sectors_mib(b.plan.parts[0].sectors()), amber_core::sectors_mib(b.plan.parts[1].sectors()),
            b.slots[0], b.slots[1], b.existing, beside_token(p.port, &b.base), from_words(p.port, want)
        ),
        Err(why) => alloc::format!("REFUSE(stranger: {} — never a wipe)", why),
    }
}

/// The dry run's beside block: the extent, the plan's lines, the token, the witness.
fn print_beside(p: &Probe, beside: &Result<BesidePlan, String>, out: &mut dyn FnMut(&str)) {
    match beside {
        Ok(b) => {
            serial_println!(
                "[install] beside free={}..{} ({} MiB) slots={},{} existing={} again={} — LBA 0 and every existing partition stay outside every write",
                b.free.0, b.free.1, amber_core::sectors_mib(b.free.1 - b.free.0 + 1), b.slots[0], b.slots[1], b.existing, b.again as u8
            );
            out(&alloc::format!(
                "  beside: the {} existing partitions stay as they are; UnaOS goes in the {}", b.existing,
                if b.again { "two partitions of the install that did not finish" } else { "free space" }
            ));
            for line in b.plan.lines() {
                serial_println!("[install] {}", line);
                out(&alloc::format!("  {}", line));
            }
            #[cfg(feature = "unafs")]
            out(&match mirror_source() {
                Ok(Some(s)) => alloc::format!("  the system: a copy of this one, {} MB\n{}", thousands(amber_core::sectors_mib(s.sectors())), lock_line(&s)),
                Ok(None) => String::from("  the system: new and empty"),
                Err(why) => alloc::format!("  the system {}", why),
            });
            let tok = beside_token(p.port, &b.base);
            serial_println!("[install] beside token={}", tok);
            out(&alloc::format!("  to install it (administrator; UNAOS_AHCIROOT build): install ssd --write --beside {}", tok));
            serial_println!(
                ":: INSTALL4: beside port={} free={}..{} esp={} unafs={} slots={},{} existing={} -> DRY ::",
                p.port, b.free.0, b.free.1,
                amber_core::sectors_mib(b.plan.parts[0].sectors()), amber_core::sectors_mib(b.plan.parts[1].sectors()),
                b.slots[0], b.slots[1], b.existing
            );
        }
        Err(why) => {
            serial_println!(":: INSTALL4: beside port={} reason={} -> REFUSED ::", p.port, beside_reason(why));
            serial_println!("[install] beside refused: {}", why);
            if beside_reason(why) == "beside-present" {
                return out(&alloc::format!("  {} This version cannot install it a second time next to another system.", ALREADY));
            }
            out(&alloc::format!("  beside: REFUSED — {}", why));
        }
    }
}

/// The installer window's plan view for a stranger.
fn beside_lines(p: &Probe) -> alloc::vec::Vec<String> {
    match beside_for(p) {
        Ok(b) => {
            let mut v = b.plan.lines();
            #[cfg(feature = "unafs")]
            if let Some(s) = super::unafsmirror::source() {
                v.push(String::from(lock_line(&s)));
            }
            v.push(alloc::format!("  beside: the {} existing partitions stay; `install ssd --dry-run` checks everything and prints the command", b.existing));
            v
        }
        Err(why) => alloc::vec![alloc::format!("REFUSE(stranger: {} — never a wipe)", why)],
    }
}

/// The operator's typed consent to an install BESIDE a stranger's partitions on ONE disk. The fields are
/// private and [`beside_consent`] is the only constructor: the beside grants take one (`partition.rs`).
#[cfg(feature = "ahciroot")]
pub struct BesideConsent {
    port: u8,
    sectors: u64,
}

#[cfg(feature = "ahciroot")]
impl BesideConsent {
    pub fn port(&self) -> u8 {
        self.port
    }
    pub fn sectors(&self) -> u64 {
        self.sectors
    }
}

#[cfg(feature = "ahciroot")]
fn beside_consent(port: u8, others: &super::gpt::RawTable, typed: &str) -> Option<BesideConsent> {
    let sectors = others.total_sectors;
    // Case-blind: the token binds the port, the exact sector count and the table, not the shift key (the QEMU typist
    // types letters lower-case, and so may a person).
    typed.eq_ignore_ascii_case(&beside_token(port, others)).then_some(BesideConsent { port, sectors })
}

/// The table editor's target: reads through the disk, writes ONLY through the two table grants.
#[cfg(feature = "ahciroot")]
struct TableTarget {
    rd: super::BlockTarget,
    head: block::WriteGrant,
    tail: block::WriteGrant,
}

#[cfg(feature = "ahciroot")]
impl InstallTarget for TableTarget {
    fn capacity_sectors(&self) -> u64 {
        self.rd.capacity_sectors()
    }
    fn id(&self) -> String {
        self.rd.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.rd.read_sectors(lba, buf)
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        let g = if self.head.allows(lba) { &self.head } else { &self.tail };
        block::write_sectors_granted(g, lba, buf).map_err(|_| InstallError::Io)
    }
}

/// SHA-256 of LBA 0 (slot `u32::MAX`) and of every in-use partition's first 4 KiB — read before and after.
#[cfg(feature = "ahciroot")]
fn part_heads<T: InstallTarget>(t: &T, rt: &super::gpt::RawTable) -> Option<alloc::vec::Vec<(u32, [u8; 32])>> {
    let mut v = alloc::vec::Vec::new();
    let mut lba0 = [0u8; 512];
    t.read_sectors(0, &mut lba0).ok()?;
    v.push((u32::MAX, super::hash::sha256(&lba0)));
    for (slot, e) in &rt.entries {
        let n = core::cmp::min(8, e.last_lba - e.first_lba + 1) as usize;
        let mut buf = alloc::vec![0u8; n * 512];
        t.read_sectors(e.first_lba, &mut buf).ok()?;
        v.push((*slot, super::hash::sha256(&buf)));
    }
    Some(v)
}

#[cfg(feature = "ahciroot")]
fn beside_refuse(out: &mut dyn FnMut(&str), why: &str) {
    serial_println!(":: INSTALL4: beside REFUSED reason={} — nothing written ::", beside_reason(why));
    serial_println!("[install] beside refused: {}", why);
    if why == BESIDE_PRESENT {
        return out(&alloc::format!("install ssd: {} This version cannot install it a second time next to another system. Nothing was written.", ALREADY));
    }
    out(&alloc::format!("install ssd --write --beside: REFUSED — {}. Nothing was written.", why));
}

/// DRYSAME (SR11119): what a beside install needs before its first write.
#[cfg(feature = "ahciroot")]
struct BesideReady {
    bp: BesidePlan,
    rd: super::BlockTarget,
    before: alloc::vec::Vec<(u32, [u8; 32])>,
    src: BlockSource,
    unafs_src: Option<super::unafsmirror::Source>,
    tree: super::clone::SnapTree,
    /// Both new partitions; the UnaFS one alone, for the slot; the two tables.
    grants: (block::WriteGrant, block::WriteGrant, (block::WriteGrant, block::WriteGrant)),
}

/// Every check of `--write --beside` before the first write. The dry run asks this one too (`typed` is `None`: it takes the token
/// it is about to print), so what it says yes to is not refused by the write.
#[cfg(feature = "ahciroot")]
fn beside_ready(out: &mut dyn FnMut(&str), p: &Probe, typed: Option<&str>, want: Option<&str>) -> Result<BesideReady, String> {
    let (port, sel) = (p.port, p.id);
    serial_println!("[install] beside target=ahci:{} model={} sectors={} gpt={} verdict={} saw={}", port, p.model, p.sectors, p.gpt, p.verdict.tag(), p.saw);
    if !matches!(p.verdict, Verdict::Stranger(_)) {
        return Err(alloc::format!("not-a-stranger (verdict={}; a blank or ours disk takes `install ssd --write`)", p.verdict.tag()));
    }
    let rd = match super::BlockTarget::bind_id(sel) {
        Ok(t) => t,
        Err(_) => return Err(String::from("target-gone (the disk left the registry)")),
    };
    // Before what this computer runs from: the one sentence, wherever it is typed.
    if installed(p, &rd)? {
        return Err(String::from(BESIDE_PRESENT));
    }
    if is_boot_disk(sel) {
        return Err(String::from("boot-device (this disk is the one the system booted from)"));
    }
    if let Some((gp, _, _, k)) = block::ahci_live_grant() {
        return Err(alloc::format!("grant-slot-held (port {} kind={})", gp, k.tag()));
    }
    let unafs_src = mirror_source().map_err(|why| alloc::format!("not-copyable ({})", why))?;
    let bp = beside_find(&rd, unafs_src.map(|s| s.sectors()))?;
    let rt = &bp.base;
    let Some(consent) = beside_consent(port, rt, typed.unwrap_or(&beside_token(port, rt))) else {
        return Err(String::from("token-mismatch (`install ssd --dry-run` prints this disk's token)"));
    };
    serial_println!("[install] beside again={} table={}", bp.again as u8, if bp.laid { "kept" } else { "to-write" });
    let (esp, ufs) = (bp.plan.parts[0].clone(), bp.plan.parts[1].clone());
    for line in bp.plan.lines() {
        serial_println!("[install] {}", line);
    }
    let Some(before) = part_heads(&rd, rt) else { return Err(String::from("unreadable (a partition head could not be read)")) };
    // The payload, buffered whole BEFORE the first write.
    let (src, src_name) = match running_source(port, want) {
        Ok(s) => s,
        Err(why) => return Err(alloc::format!("no-source ({})", why)),
    };
    out(&alloc::format!("install ssd: {}", amber_core::source::copied_from(&src_name)));
    if source_on_port(src, port) {
        return Err(String::from("source-on-target (the running volume is on this disk)"));
    }
    begins(out, "Reading the boot files.");
    let tree = read_source(src, want);
    #[cfg(feature = "witness")]
    let tree = tree.map(fixture::spoil);
    let tree = match tree {
        Ok(t) if tree_has_boot_files(&t) => t,
        Ok(_) => return Err(String::from("not-bootable (the running volume lacks EFI/BOOT/BOOTX64.EFI or kernel.elf)")),
        Err(e) => return Err(alloc::format!("snapshot-failed (the running volume could not be read whole: {})", e)),
    };
    if let Err(why) = foreseen(&tree, &bp.plan) {
        return Err(alloc::format!("not-copyable ({})", why));
    }
    serial_println!("[install] snapshot src={} files={} bytes={}", src.name(), tree.file_count, tree.total_bytes);
    // The grants: free space (both new partitions; the UnaFS one alone for the slot) and the two tables.
    let Some(pg) = partition::mint_beside_part_grant(&consent, rt, esp.first, ufs.last) else { return Err(String::from("grant-refused (the planned extent is not free space)")) };
    let Some(ug) = partition::mint_beside_part_grant(&consent, rt, ufs.first, ufs.last) else { return Err(String::from("grant-refused (the UnaFS extent is not free space)")) };
    let Some((hg, tg)) = partition::mint_beside_table_grants(&consent, rt) else { return Err(String::from("grant-refused (the tables are not outside the usable range)")) };
    Ok(BesideReady { before, src, unafs_src, tree, grants: (pg, ug, (hg, tg)), rd, bp })
}

/// `install ssd --write --beside <token>`: every refusal before the first write, then table → ESP →
/// UnaFS → the neighbours read back. The verb's `login` gate (R100) runs before this.
#[cfg(feature = "ahciroot")]
pub fn write_beside(out: &mut dyn FnMut(&str), typed: &str, want: Option<&str>) {
    let _patient = crate::drivers::diskcmd::patient();
    let Some((port, sel)) = first_ahci() else { return beside_refuse(out, "no-disk (no AHCI disk is registered)") };
    let p = match probe(sel, port) {
        Ok(p) => p,
        Err(_) => return beside_refuse(out, "unreadable (the disk cannot be read)"),
    };
    let BesideReady { bp, rd, before, src, unafs_src, tree, grants: (pg, ug, (hg, tg)) } = match beside_ready(out, &p, Some(typed), want) {
        Ok(r) => r,
        Err(why) => return beside_refuse(out, &why),
    };
    let rt = &bp.base;
    let (esp, ufs) = (bp.plan.parts[0].clone(), bp.plan.parts[1].clone());
    let Some(hold) = block::hold_ahci_grant(ug, block::GrantKind::Install) else { return beside_refuse(out, "grant-slot-held") };
    let t0 = crate::arch::ticks();
    let tt_rd = match super::BlockTarget::bind_id(sel) {
        Ok(t) => t,
        Err(_) => return beside_refuse(out, "target-gone (the disk left the registry)"),
    };
    let mut tt = TableTarget { rd: tt_rd, head: hg, tail: tg };
    let mut disk = AhciDisk::on(rd, pg);
    let flush = || hold.saved(); // FLUSHDOUBT (SR10861)
    begins(out, "Writing the partition table.");
    let Some(mut last) = BootLast::begin(&mut disk, esp.first, beside_mark(&bp.plan), &flush) else {
        serial_println!(":: INSTALL4: beside port={} table=not-written start=not-emptied -> FAIL ::", port);
        return out(&alloc::format!("install ssd --write --beside: {}", NOT_SAVED));
    };
    if let Err(back) = beside_lay(&mut tt, &bp, &flush) {
        serial_println!(":: INSTALL4: beside port={} table=fail put_back={} -> FAIL ::", port, if back { "ok" } else { "fail" });
        return if back {
            out("install ssd --write --beside: the partition-table edit FAILED; the table was put back as it was read and nothing else was written")
        } else {
            out(&alloc::format!("install ssd --write --beside: {}", NOT_SAVED))
        };
    }
    serial_println!("[install] beside table=ok slots={},{} esp={}..{} unafs={}..{} (both headers, both arrays, CRCs, re-read)", bp.slots[0], bp.slots[1], esp.first, esp.last, ufs.first, ufs.last);
    let entry = super::gpt::GptEntryView { index: bp.slots[0], type_guid: super::gpt::ESP_TYPE_GUID, first_lba: esp.first, last_lba: esp.last };
    begins(out, "Copying the boot files.");
    let w = match partition::write_partition(&mut Withheld(&mut disk, &mut last), &entry, &tree, partition::no_grant()) {
        Ok(w) => w,
        Err(e) => {
            serial_println!(":: INSTALL4: beside port={} table=ok esp=fail err={:?} why={} -> FAIL ::", port, e.err, e);
            if disk.lost() {
                return out(&alloc::format!("install ssd --write --beside: {}", RESTARTED));
            }
            out(&alloc::format!("install ssd --write --beside: the ESP format/clone FAILED ({}) — the new partitions are not trustworthy (the stranger's partitions were not written)", e));
            return;
        }
    };
    let (cloned_mib, fsck_tag, unafs_ok) = if unafs_src.is_some() { mirror_unafs(&mut disk, &bp.plan, unafs_src, &flush, out) } else { fresh_unafs(&mut disk, &bp.plan, &flush, out) };
    drop(tree);
    let unafs_ok = if unafs_ok && fsck_tag == "ok" {
        let (what, ok) = grow_unafs(&mut disk, &bp.plan, unafs_src, &flush, out);
        serial_println!("[install] beside grow {}", what);
        ok
    } else {
        unafs_ok
    };
    let after = part_heads(&disk.rd, rt);
    let untouched = after.as_ref().map_or(0, |a| before.iter().filter(|&h| a.contains(h)).count());
    let ms = crate::arch::ticks().wrapping_sub(t0);
    let whole = w.files > 0 && w.verified == w.files && unafs_ok && disk.whole() && fsck_tag == "ok" && untouched == before.len();
    let (same, same_said) = disk.same(&w);
    let saved = !whole || last.finish(&mut disk, &flush); // the last write
    if let Some(why) = disk.stopped() {
        out(&alloc::format!("install ssd --write --beside: {}", why));
    }
    if !saved {
        out(&alloc::format!("install ssd --write --beside: {}", NOT_SAVED));
    }
    let pass = whole && saved;
    serial_println!(
        ":: INSTALL4: beside port={} table=ok old={}/{} untouched={}/{} esp={} unafs={} cloned={} {} fsck={} ms={} -> {} ::",
        port, rt.entries.len(), rt.entries.len(), untouched, before.len(),
        amber_core::sectors_mib(esp.sectors()), amber_core::sectors_mib(ufs.sectors()), cloned_mib,
        same, fsck_tag, ms, if pass { "PASS" } else { "FAIL" }
    );
    serial_println!(
        ":: SELFINSTALL: files={} bytes={} ms={} {} -> {} ::",
        w.files, w.bytes, ms, same, if pass { "PASS" } else { "FAIL" }
    );
    out(&alloc::format!(
        "install ssd --write --beside: {}; UnaFS fsck={}, the first 4 KB of the {} existing partitions {}{}",
        same_said, fsck_tag, rt.entries.len(),
        if untouched == before.len() { "as before" } else { "CHANGED" },
        if pass { alloc::format!(". {}", next_step(src).replace('\n', " ")) } else { String::from(" — NOT trustworthy") }
    ));
    if pass {
        ending(src);
    }
}
