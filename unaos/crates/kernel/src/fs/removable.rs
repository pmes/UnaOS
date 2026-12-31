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

//! CHARTER: Kernel — fs-core
//!
//! USBSTOR (rmbp-ledger B384, R95) — a removable disk is a volume while it is inserted.
//!
//! Flight 25: the card in the hub's USB reader was claimed after login (`STORSLOT: claim slot=6 …
//! diag=armed`) and NOTHING mounted it — `fs::bootdisk::survey` caches the first walk that bound a
//! root, so HOMESOIL's `others` is a boot-time list and nothing listened for an attach after it.
//!
//! The seam: no second store. The block registry (`drivers::block::USB_DISKS`) stays the one record
//! of what is attached and `USB_PUBLISH_GEN` its change signal (it moves on every publish AND every
//! retraction); the mount table is rebuilt at each change (`fs::mountcache`, SR10302) by `fs::bootdisk::bind`, which asks [`bind`]
//! here for the removable mounts and no longer takes USB disks from the boot-time cache ([`owns`]);
//! Quarry's `volume_gen` (publish gen + `fs::NS_GEN`) carries the live update, and [`service`] bumps
//! `NS_GEN` after each change so a listing taken between the publish and the mount is re-read.
//!
//! Detach: the retraction empties the registry entry, the next pass drops the mount, and every open
//! path under it re-resolves through the mount table on its next operation and errors (-ENODEV: UNPLUG,
//! B703 — the name is DEPARTED until the same stick comes back and takes it again); a sector issued
//! against the dead slot is refused by the block layer (`NotReady`) — never a hang. A pull says
//! `[storage] pull vol=<n> -> unsafe dirty=<0|1>`; Quarry's sidebar Eject flushes first
//! (`[storage] eject vol=<n> flushed=<n> -> safe`). Fixture: `tests unplug`.
//!
//! What is mounted: the FIRST FAT volume on the disk (superfloppy, GPT or MBR — `fat::mount_source`'s
//! one rule). A disk with no FAT volume is said on the wire with what it carries instead
//! (`fs=exfat`, `fs=ntfs`, `fs=unknown`); an exFAT disk then mounts through `fs/exfat.rs` (EXFAT, B392) — a 64 GB SDXC card ships
//! exFAT — which is what flight 25's card most likely was (`0 FAT volume(s)` on it, f25:437).

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use crate::drivers::masklock::MaskedMutex as Mutex; // F83 (SR10539): a system call asks for these lists with interrupts masked, so no holder may be switched out

use crate::fs::fat::{self, BlockSource};
use crate::fs::mountcache::DiskId;

/// One removable volume currently mounted under `/volumes`.
#[derive(Clone)]
struct RemVol {
    /// Registry index (0 is spelled `BlockSource::Usb`).
    ix: usize,
    /// The enumerator's identity — a replug lands on a new slot and reads as a new disk.
    slot_id: u8,
    /// The unique leaf under `/volumes`.
    name: String,
    /// `fat16` / `fat32` / `exfat` (EXFAT, B392).
    fs: &'static str,
    /// UNPLUG (B703): the FAT volume's fingerprint `(BS_VolID, clusters)` — a replug of the same stick
    /// takes back the name it left under ([`DEPARTED`]). `None` on exFAT (named by its label alone).
    serial: Option<(u32, u32)>,
    /// UNPLUG (B703): where FAT[1]'s clean-shutdown bit lives on this volume. `None` on exFAT (the
    /// read-only backend writes nothing) or when the boot sector did not read back sane.
    fat1: Option<Fat1>,
    /// UNPLUG (B703): the write state every per-verb backend over this mount shares.
    st: Arc<VolState>,
    /// REMFAT C4 (SR10272): this mount's number, from [`MOUNT_SEQ`]; a remount (a clone card, the same card back)
    /// gets a new one, so an armed immediate delete never carries over to it.
    mount_gen: u64, disk: DiskId, // SR10302: the very disk it was mounted from
}
/// REMFAT C4: the mount numbers handed out (`RemVol::mount_gen`).
static MOUNT_SEQ: AtomicU64 = AtomicU64::new(0);

impl RemVol {
    fn source(&self) -> BlockSource {
        source_of_ix(self.ix)
    }
}

/// The live removable mounts. Touched only from the main loop ([`service`]) and the per-verb table
/// builder ([`bind`]); never from an interrupt handler.
static MOUNTED: crate::sync::Tracked<Vec<RemVol>> = crate::sync::Tracked::new(Vec::new(), crate::fs::mountcache::changed); // SR10302: every write to it is a change the mount table is rebuilt for
/// Disks seen but not mountable, so a no-FAT card is said once per insert.
static REFUSED: Mutex<Vec<DiskId>> = Mutex::new(Vec::new());
/// Of those, the disks on which nothing here recognised a file system (SR11006). Only [`witness`] asks.
static NO_FS: Mutex<Vec<DiskId>> = Mutex::new(Vec::new());
/// The `USB_PUBLISH_GEN` this module last reconciled against. `u64::MAX` = never.
static SEEN_GEN: AtomicU64 = AtomicU64::new(u64::MAX);
/// Witness facts.
static STICK_AT_BOOT: AtomicBool = AtomicBool::new(false);
static HOTPLUG: AtomicU8 = AtomicU8::new(0); // 0 none, 1 a post-boot mount/unmount landed
static REGISTERED: AtomicBool = AtomicBool::new(false);

/// A USB disk published before this uptime is "in from power-on": the rMBP's xHCI enumerates a
/// cold-plugged disk ~7.5 s into the boot (f25 `BPACE: pci-usb t=7521ms`), and a hand plugging one
/// inside 20 s of the power button is not the case this separates.
const AT_BOOT_MS: u64 = 20_000;

fn source_of_ix(ix: usize) -> BlockSource {
    if ix == 0 { BlockSource::Usb } else { BlockSource::UsbN(ix as u8) }
}

/// Does the removable path own this source, so `bootdisk::bind` must not mount it from its boot-time
/// cache? x86 only: on aarch64 nothing calls [`service`] (the Pi's loop runs `piusb27_service`), so
/// the cache keeps its USB disks there exactly as before.
pub fn owns(source: BlockSource) -> bool {
    if !cfg!(target_arch = "x86_64") {
        return false;
    }
    match source {
        BlockSource::Usb | BlockSource::UsbN(_) => true,
        BlockSource::Default => fat::source_unit(BlockSource::Default).is_some(),
        #[allow(unreachable_patterns)]
        _ => false,
    }
}

/// `bootdisk::bind`'s half: mount every live removable volume into the per-verb table. Rebuilt from
/// the list [`service`] reconciles, so a detached disk is simply absent from the next table.
pub fn bind(mt: &mut crate::fs::vfs::MountTable) {
    use crate::fs::vfs::{FatBackend, KERNEL_PRINCIPAL};
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let vols = MOUNTED.lock().clone();
    for v in vols.iter() {
        // SR10302: the disk at this index is not the one mounted (a pull, or a swap `reconcile` has not seen): the name keeps
        // an entry with no disk behind it, which answers an error, never the new stick.
        let v = &if v.disk.here() { v.clone() } else { RemVol { ix: u8::MAX as usize, fat1: None, ..v.clone() } };
        let point = alloc::format!("{}/{}", crate::fs::bootdisk::VOLUMES, v.name);
        if v.fs == "exfat" { mt.mount(&point, alloc::boxed::Box::new(crate::fs::exfat::ExfatBackend::new(&v.name, v.source()))); continue; } // EXFAT (B392): the shared core's read-only backend
        let inner = FatBackend::new_source(&v.name, KERNEL_PRINCIPAL, true, v.source());
        mt.mount(&point, alloc::boxed::Box::new(RemFat { inner, ix: v.ix, fat1: v.fat1, st: v.st.clone() })); // UNPLUG (B703): the FAT backend, counted (the pull's `dirty=`) and dirty-marked on disk at its first write
    }
}

/// The names already taken under `/volumes` by the FIXED disks: the R89 aliases and HOMESOIL's
/// non-USB volumes. A removable volume takes the next free spelling (`Untitled 1`, the macOS shape).
fn fixed_names(s: &crate::fs::bootdisk::Survey) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    for n in ["UnaOS", "boot", "data"] {
        used.push(String::from(n));
    }
    for h in s.others.iter() {
        if !owns(h.source) {
            used.push(h.name.clone());
        }
    }
    used
}

/// What a disk with no FAT volume carries, by the OEM id of its first volume boot sector (LBA 0 for
/// a superfloppy, else MBR partition 1's start). A NAME for the wire, never a mount decision.
fn sniff(ix: usize, blocks: u64) -> (&'static str, u8) {
    let mut sec = [0u8; 512];
    let not_read = |e| if e == crate::drivers::block::BlockError::Busy { "busy" } else { "unreadable" };
    if let Err(e) = crate::drivers::block::read_block_usb_ix(ix, 0, &mut sec) {
        return (not_read(e), 0);
    }
    let oem = |s: &[u8]| -> Option<&'static str> {
        match &s[3..11] {
            b"EXFAT   " => Some("exfat"),
            b"NTFS    " => Some("ntfs"),
            _ => None,
        }
    };
    if let Some(k) = oem(&sec) {
        return (k, 0);
    }
    let Some(t) = crate::drivers::block::decode_mbr(&sec, blocks) else { return ("unknown", 0) };
    let Some(p) = t.iter().next() else { return ("unknown", 0) };
    let mut pbs = [0u8; 512];
    if let Err(e) = crate::drivers::block::read_block_usb_ix(ix, p.start_lba, &mut pbs) {
        return (not_read(e), p.type_byte);
    }
    (oem(&pbs).unwrap_or(if p.type_byte == 0xEE { "gpt-nofat" } else { "unknown" }), p.type_byte)
}

/// The main-loop half. Cheap on the idle path (two atomic loads); on a registry change it re-reads
/// the registry, mounts what arrived, drops what left and says each on the wire. MUST run unmasked
/// and lock-free (sector reads) — `flight_recorder::service` is its caller, on every x86 loop.
pub fn service() {
    crate::drivers::block::pin_boot_medium_once();
    if !REGISTERED.swap(true, Ordering::Relaxed) {
        let _ = crate::tests::defer("usbstor", selftest);
        let _ = crate::tests::defer("exfat", crate::fs::exfat::selftest); // EXFAT (B392): `tests exfat`, never at boot (R80)
    }
    #[cfg(target_arch = "x86_64")]
    resolve_overdue(); // MOVEWIN R2 (REVIEW-R1 condition 5): a dirty stick whose resolve task never started is released
    #[cfg(feature = "tests-at-boot")]
    remtrash_at_mount(); // before the generation check: a registration later than the mount is still served
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    crate::arch::linuxabi::settle_left(); // SR10528: the files of a killed program whose call has returned
    let again = AGAIN_AT.load(Ordering::Acquire);
    if again != 0 && crate::arch::ms() >= again {
        AGAIN_AT.store(0, Ordering::Release);
        look_again();
    }
    let g = crate::drivers::block::usb_publish_gen();
    if SEEN_GEN.swap(g, Ordering::AcqRel) == g {
        return;
    }
    reconcile(); // REMFAT (SR10272): the QEMU lane's card mounts long after the boot's fixtures ran, so `tests remtrash` runs here, once, at the first mount
}

/// F76 (SR10531): `arch::ms` when a disk whose first read answered busy is asked again; 0 = none.
static AGAIN_AT: AtomicU64 = AtomicU64::new(0);
const AGAIN_MS: u64 = 2_000;

fn ask_again(src: BlockSource) {
    serial_println!("[volumes] source={} is busy: it is asked again in {} ms ::", src.name(), AGAIN_MS);
    AGAIN_AT.store(crate::arch::ms() + AGAIN_MS, Ordering::Release);
}

/// F81 (SR10537): one number per [`reconcile`], taken before it reads the registry. Only the newest may change the lists.
static PASS: AtomicU64 = AtomicU64::new(0);

/// Asked while the list to be changed is held.
fn newest(pass: u64) -> bool {
    PASS.load(Ordering::Acquire) == pass
}

/// SR10535: gives `v` its name and lists it, to be checked first (`check`: since when) or mounted. `None`: it is not to be listed: its
/// disk is listed already, ejected, refused or gone, or a newer [`reconcile`] than `pass` has begun.
///
/// F80 (SR10536): a mounted volume is bound to the session in the hold that lists it. Nothing is printed in a hold.
/// Every volume is listed here, under RESOLVING, and `resolve_task` moves one to MOUNTED under it too, with the name it has. So from
/// the reading of the names to the entry nobody can list another: two [`reconcile`] can run at once, when the pump is restarted in
/// the middle of one. MOUNTED is taken under RESOLVING, as `resolve_task` does.
fn enter(mut v: RemVol, label: &str, fixed: &[String], check: Option<u64>, pass: u64) -> Option<String> {
    let mut used = fixed.to_vec();
    let mut r = RESOLVING.lock();
    let mut m = MOUNTED.lock();
    let listed = r.iter().map(|x| &x.0).chain(m.iter()).any(|x| x.disk == v.disk);
    if listed || !newest(pass) || !v.disk.here() || EJECTED.lock().contains(&v.disk) || REFUSED.lock().contains(&v.disk) {
        return None;
    }
    used.extend(r.iter().map(|x| &x.0).chain(m.iter()).map(|x| x.name.clone()));
    let departed = DEPARTED.lock().clone();
    // UNPLUG (B703): the same stick back (its fingerprint departed) takes back its own name when free.
    let prior = departed.iter().find(|(n, s)| s.is_some() && *s == v.serial && !used.contains(n));
    v.name = match prior {
        Some((n, _)) => n.clone(),
        None => {
            if v.serial.is_some() {
                used.extend(departed.iter().map(|(n, _)| n.clone())); // crawl B 22: another stick never takes a DEPARTED name (BP-storage-20)
            }
            crate::fs::bootdisk::next_volume_point(&mut used, label).0
        }
    };
    let name = v.name.clone();
    undepart(&name);
    let bound = match check {
        Some(since) => {
            r.push((v, false, since));
            None
        }
        None => {
            let b = crate::fs::volbind::attach_disk(v.source(), v.disk);
            m.push(v);
            Some(b)
        }
    };
    drop(m);
    drop(r);
    if let Some(b) = bound {
        b.say();
    }
    Some(name)
}

fn reconcile() {
    let pass = PASS.fetch_add(1, Ordering::AcqRel) + 1;
    let now = crate::arch::ms();
    let at_boot = now < AT_BOOT_MS;
    // Live registry, minus the disk this kernel is running from (QEMU's USB test disk, a card in a USB
    // reader): that one is `/`, `/boot`, never a removable volume.
    let survey = crate::fs::bootdisk::survey();
    let root_dev = survey.root.as_ref().and_then(|f| fat::source_device(f.source));
    let mut live: Vec<(usize, DiskId)> = Vec::new();
    for ix in 0..crate::drivers::block::MAX_USB_DISKS {
        if let Some(d) = crate::fs::mountcache::usb_id(ix) {
            #[cfg(feature = "witness")]
            if crate::drivers::block::usb_info_ix(ix).is_some_and(|i| i.vendor == *b"UNAOS-FX") {
                continue; // a fixture's disk: there for microseconds, no medium behind it
            }
            if root_dev.map(|r| r.slot_id != 0 && r.slot_id == d.slot_id && r.num_blocks == d.num_blocks).unwrap_or(false) {
                continue;
            }
            live.push((ix, d));
        }
    }
    if at_boot && !live.is_empty() {
        STICK_AT_BOOT.store(true, Ordering::Relaxed);
    }
    let mut changed = false;

    // Detach first, so a replug that reuses index 0 frees its old name before taking one.
    // Each leaves the list, its binding and (pulled) its name in one hold.
    let gone: Vec<(RemVol, bool)> = {
        let mut m = MOUNTED.lock();
        if !newest(pass) {
            return; // F81 (SR10537): the newer one read the registry later and does all of this
        }
        let (keep, gone): (Vec<RemVol>, Vec<RemVol>) = m.drain(..).partition(|v| {
            live.iter().any(|(_, d)| *d == v.disk)
        });
        *m = keep;
        gone.into_iter().map(|v| { let pulled = unlist(&v); (v, pulled) }).collect()
    };
    for (v, pulled) in gone.iter() {
        if !*pulled {
            // SR10512: not pulled. It is the disk this kernel runs from, listed before the root was known: `/`, `/boot` only.
            let (n, kept) = flush(v); // F65 (SR10519): a write through this name marked it dirty; nobody would clear that later
            if kept == Kept::Unsafe {
                serial_println!("[volumes] /volumes/{} left marked dirty: flushed={} (busy, or the write failed)", v.name, n);
            }
            serial_println!("[volumes] unmounted /volumes/{} reason=system-disk slot={} ::", v.name, v.slot_id);
            changed = true;
            continue;
        }
        // UNPLUG (B703): a pull without Eject. `dirty` = a write reached this volume since its mount (or since
        // the last flush) — the FAT's own clean bit was cleared on disk at that first write, so the next OS to
        // mount the stick sees the same answer. The name departs: every path under it answers -ENODEV until a
        // replug of the same stick takes the name back.
        say_pull(v);
        serial_println!("[volumes] unmounted /volumes/{} reason=detached slot={} ::", v.name, v.slot_id); say(b"Disk removed", pulled_says(v).as_bytes()); // NOTIFY (B418): the detach is a notification
        changed = true;
    }
    REFUSED.lock().retain(|d| d.here());
    NO_FS.lock().retain(|d| d.here());
    EJECTED.lock().retain(|d| d.here());

    let fixed = fixed_names(&survey);
    for (ix, d) in live.iter() {
        if !newest(pass) {
            break;
        }
        // SR10535: one lock at a time. RESOLVING first, as `resolve_task` moves a volume: one on its way is not missed.
        let checked = RESOLVING.lock().iter().any(|(v, _, _)| v.disk == *d); // MOVEWIN R2 (M7): a volume in its resolve is not mounted twice
        let mounted = MOUNTED.lock().iter().any(|v| v.disk == *d);
        let refused = REFUSED.lock().contains(d) || EJECTED.lock().contains(d); // QUARRY3 (B413): an ejected disk stays unmounted until it is replugged
        if checked || mounted || refused {
            continue;
        }
        let src = source_of_ix(*ix);
        let read = fat::mount_source(src);
        let Some((fat1, came_dirty)) = (match &read {
            Ok(fs) => fat1_state(*d, fs),
            Err(fat::FatError::Busy) => None,
            Err(_) => Some((None, false)),
        }) else {
            ask_again(src);
            continue;
        };
        match read {
            Ok(fs) => {
                let (name, _) = crate::fs::bootdisk::sanitize_label(&fs.label_raw());
                let fp = fs.volume_fingerprint();
                let st = Arc::new(VolState { writes: AtomicU64::new(0), marked: AtomicBool::new(false), said_dirty: AtomicBool::new(false), unsaid: AtomicBool::new(false), came_dirty: AtomicBool::new(came_dirty) });
                let kind = match fs.kind() {
                    fat::FatKind::Fat16 => "fat16",
                    fat::FatKind::Fat32 => "fat32",
                };
                let vol = RemVol { ix: *ix, slot_id: d.slot_id, disk: *d, name: String::new(), fs: kind, serial: Some(fp), fat1, st, mount_gen: MOUNT_SEQ.fetch_add(1, Ordering::Relaxed) + 1 };
                #[cfg(target_arch = "x86_64")]
                if came_dirty && src.write_veto().is_none() && crate::fs::bootfat::unchosen_veto(src).is_none() {
                    // MOVEWIN R2 (M7): a FAT stick that arrived dirty is resolved BEFORE it enters MOUNTED, in a task (this is
                    // the x86 main loop, which must stay unmasked and lock-free); the task publishes the mount after it.
                    let Some(uniq) = enter(vol, &name, &fixed, Some(now), pass) else { continue };
                    serial_println!("[volumes] resolving /volumes/{} source={} slot={} fs={} came_dirty=1 ::", uniq, src.name(), d.slot_id, kind);
                    crate::arch::sched::spawn_stack("fat-resolve", resolve_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, RESOLVE_STACK);
                    continue;
                }
                let Some(uniq) = enter(vol, &name, &fixed, None, pass) else { continue };
                serial_println!(
                    "[volumes] mounted /volumes/{} source={} slot={} fs={} removable=1 ::",
                    uniq, src.name(), d.slot_id, kind
                );
                say_mounted(&uniq); // NOTIFY (B418): the mount is a notification, `Open` = Quarry at the volume
                changed = true;
            }
            Err(_) if !d.here() => continue, // pulled while it was read: it went, it is not a disk that cannot be opened (SR10694)
            Err(e) => {
                let (kind, ty) = sniff(*ix, d.num_blocks);
                // EXFAT (B392): no FAT volume and the boot sector says exFAT — the shared core mounts it.
                let ex = if kind == "exfat" { Some(crate::fs::exfat::probe(*ix)) } else { None };
                if kind == "busy" || matches!(ex, Some(Err("exfat-busy"))) {
                    ask_again(src);
                    continue;
                }
                if let Some(Ok(name)) = ex.as_ref() {
                    let vol = RemVol { ix: *ix, slot_id: d.slot_id, disk: *d, name: String::new(), fs: "exfat", serial: None, fat1: None, st: Arc::new(VolState { writes: AtomicU64::new(0), marked: AtomicBool::new(false), said_dirty: AtomicBool::new(false), unsaid: AtomicBool::new(false), came_dirty: AtomicBool::new(false) }), mount_gen: MOUNT_SEQ.fetch_add(1, Ordering::Relaxed) + 1 };
                    let Some(uniq) = enter(vol, name, &fixed, None, pass) else { continue };
                    serial_println!(
                        "[volumes] mounted /volumes/{} source={} slot={} fs=exfat removable=1 ::",
                        uniq, src.name(), d.slot_id
                    );
                    say_mounted(&uniq); // NOTIFY (B418)
                    changed = true;
                    continue;
                }
                let reason = match kind {
                    "exfat" => match ex { Some(Err(r)) => r, _ => "no-exfat-reader" },
                    "ntfs" => "no-ntfs-reader",
                    _ => match e { fat::FatError::NotFat => "no-fat-volume", fat::FatError::Io => "io", fat::FatError::Unsupported => "sector-size", _ => "mount-error" },
                };
                serial_println!(
                    "[volumes] not mounted source={} slot={} fs={} part_type={} reason={} ::",
                    src.name(), d.slot_id, kind, ty, reason
                );
                if matches!(e, fat::FatError::NotFat) && matches!(kind, "unknown" | "gpt-nofat") {
                    NO_FS.lock().push(*d);
                }
                REFUSED.lock().push(*d);
                changed = true;
            }
        }
    }
    if changed {
        if !at_boot {
            HOTPLUG.store(1, Ordering::Relaxed);
        }
        crate::fs::NS_GEN.fetch_add(1, Ordering::Release); // Quarry's volume_gen moves: the sidebar and the Volumes listing re-read
        witness();
    }
}

/// `:: USBSTOR: … ::` — one line per removable change (an event line, R80) and by `tests usbstor`.
fn witness() {
    let kept = crate::drivers::block::boot_medium_kept();
    #[cfg(feature = "login")]
    let store = crate::fs::users::boot80_store_probe();
    #[cfg(not(feature = "login"))]
    let store = "-";
    let pw = if store == "dat" { "ok" } else { store };
    let names: Vec<String> = MOUNTED.lock().iter().map(|v| alloc::format!("{}:{}", v.name, v.fs)).collect();
    let refused = REFUSED.lock().len();
    let global_usb = fat::source_unit(BlockSource::Default).is_some();
    let ok = kept && !global_usb && pw == "ok" && refused == 0; let nsd = !kept && crate::drivers::block::boot_medium_not_sdhc(); let skip = nsd && refused == 0; // QEMUCLASS1 (B604): the pin's subject is a boot from the Sdhc card (R95); a boot the pin found elsewhere has no medium to keep — SKIP, unless a disk was refused (a red on any boot)
    // A stick without a file system can not be mounted by anybody: there is nothing to judge (SR11006).
    let no_fs = refused > 0 && (nsd || kept && !global_usb && pw == "ok") && REFUSED.lock().iter().all(|d| NO_FS.lock().contains(d));
    let reason = if no_fs {
        "no-file-system-on-disk"
    } else if !kept {
        if skip { "boot-medium-not-sdhc" } else if nsd { "unmountable-disk" } else { "boot-medium-not-pinned" }
    } else if global_usb {
        "usb-in-global-slot"
    } else if pw != "ok" {
        "users-store"
    } else if refused > 0 {
        "unmountable-disk"
    } else {
        "-"
    };
    serial_println!(
        ":: USBSTOR: boot_medium_kept={} stick_at_boot={} pw_write={} mounted={} hotplug={} -> {} :: reason={} refused={} ::",
        kept as u8,
        STICK_AT_BOOT.load(Ordering::Relaxed) as u8,
        pw,
        if names.is_empty() { String::from("-") } else { names.join(",") },
        if HOTPLUG.load(Ordering::Relaxed) == 1 { "ok" } else { "-" },
        if ok { "PASS" } else if skip { "SKIP reason=boot-medium-not-sdhc" } else if no_fs { "NOT RUN" } else { "FAIL" },
        reason,
        refused
    );
}

/// `tests usbstor` — the same line, on demand.
pub fn selftest() {
    witness();
}

/// EXFAT (B392): the exFAT removables mounted now, `(registry index, name under /volumes)` — what
/// `tests exfat` audits.
pub fn exfat_mounts() -> Vec<(usize, String)> {
    MOUNTED.lock().iter().filter(|v| v.fs == "exfat").map(|v| (v.ix, v.name.clone())).collect()
}

// ── QUARRY3 (rmbp-ledger B413) — the sidebar's Locations and its eject ──────────────────────────────

/// Disks the person ejected while they stay inserted. A replug is another [`DiskId`] and mounts fresh; [`reconcile`]
/// drops the record when the disk leaves, and the list is bounded (the oldest record goes first).
static EJECTED: Mutex<Vec<DiskId>> = Mutex::new(Vec::new());

/// The removable volumes mounted now — their leaves under `/volumes` (Quarry's sidebar marks them ejectable).
pub fn mounted_names() -> Vec<String> {
    MOUNTED.lock().iter().map(|v| v.name.clone()).collect()
}

/// The block source of the disk mounted as `name`.
#[cfg(feature = "witness")]
pub fn source_named(name: &str) -> Option<BlockSource> {
    MOUNTED.lock().iter().find(|v| v.name == name).map(|v| v.source())
}

/// QUARRYPRINCIPAL review R1 (SR10298): the person at the glass ejects `name`. Their own medium, or an administrator any;
/// another person's, or one a closed session left, is refused with the reason in a person's words.
pub fn eject_as_person(name: &str) -> Result<Kept, &'static str> {
    let a = crate::fs::pathauth::Actor::person().map_err(|w| w.clause())?;
    let src = MOUNTED.lock().iter().find(|v| v.name == name).map(|v| v.source()).ok_or(pathauth_core::WHY_GONE)?;
    let mine = a.is_kernel() || crate::fs::volbind::kind_of(crate::fs::volbind::Key::Src(src), a.who()).is_none_or(|(_, mine)| mine);
    #[cfg(feature = "login")]
    if !mine && crate::fs::users::admin_authority("eject").is_err() {
        return Err(pathauth_core::WHY_OTHERS);
    }
    let _ = mine;
    eject(name).ok_or(pathauth_core::WHY_GONE)
}

/// **Eject** `name` (a leaf under `/volumes`): the detach path's unmount — the mount leaves the table on the
/// next per-verb rebuild (`bind` reads [`MOUNTED`]), `NS_GEN` moves so every listing re-reads, and the disk is
/// parked so [`reconcile`] does not mount it again while it stays in. `None` = no such removable volume.
/// `[volumes] unmounted /volumes/<name> reason=eject slot=<n> ::`.
pub fn eject(name: &str) -> Option<Kept> {
    let v = {
        let mut m = MOUNTED.lock();
        let i = m.iter().position(|v| v.name == name)?;
        // F81 (SR10537): ejected, and its name gone, in the hold that unlists it: no [`reconcile`] sees it in neither list.
        let mut e = EJECTED.lock();
        if e.len() >= 8 {
            e.remove(0);
        }
        e.push(m[i].disk);
        drop(e);
        depart(&m[i].name, m[i].serial);
        m.remove(i)
    };
    // UNPLUG (B703) M2: safe removal. The mount is already out of MOUNTED (no new per-verb table binds it), so
    // the flush is the last writer: the deferred dir entry, then FAT[1]'s clean bit set back in every FAT copy
    // when THIS mount cleared it, read back from copy 0. `flushed` = sectors the flush wrote.
    let (flushed, kept) = flush(&v);
    serial_println!(
        "[storage] eject vol={} flushed={} -> {} :: arrived_dirty={} writes={} ::",
        v.name, flushed, kept.word(), v.st.came_dirty.load(Ordering::Acquire) as u8, v.st.writes.load(Ordering::Acquire)
    );
    *LAST_EJECT.lock() = Some((v.name.clone(), flushed, kept));
    serial_println!("[volumes] unmounted /volumes/{} reason=eject slot={} ::", v.name, v.slot_id);
    crate::fs::NS_GEN.fetch_add(1, Ordering::Release);
    Some(kept)
}

// ── UNPLUG (rmbp-ledger B703) — detach is an unmount; Eject is a flush ────────────────────────────────────────

/// One mount's write state, shared (`Arc`) by every per-verb backend [`bind`] builds over the volume and by
/// [`MOUNTED`]'s record, so the pull line and the Eject read what the writers counted.
struct VolState {
    /// Successful mutations through the mount since it was mounted (or since the last flush).
    writes: AtomicU64,
    /// This mount cleared FAT[1]'s clean bit on disk (at its first write) and owes setting it back.
    marked: AtomicBool,
    /// MARKDIRTY (SR10864): a mount that came dirty has seen to it that the disk says so (it never sets the bit back).
    said_dirty: AtomicBool,
    /// EJECTSAID (SR10843): the disk has not yet said that what this mount wrote is on the medium.
    unsaid: AtomicBool,
    /// The volume arrived with the clean bit already clear (another OS's unsafe pull, or ours): it stays
    /// dirty until something that checks it says otherwise — an Eject never claims it clean.
    came_dirty: AtomicBool,
}

/// Where FAT[1]'s clean-shutdown bit lives: the sector of the FIRST FAT holding entry 1, the stride to the next
/// copy, the copy count, the byte offset of the entry and the bit (FAT16 bit 15, FAT32 bit 27; set = clean).
#[derive(Clone, Copy)]
struct Fat1 {
    lba0: u64,
    stride: u64,
    copies: u32,
    off: usize,
    mask: u32,
    wide: bool,
    /// The bit is written on this disk only.
    disk: DiskId,
}

/// Read the volume's boot sector off its own registry entry and place FAT[1]. Cross-checked against the mount's
/// own geometry (`num_fats`); anything that does not read back sane is `None` and the volume is simply never
/// dirty-marked (its writes are still counted).
fn fat1_locate(disk: DiskId, fs: &fat::FatFs) -> Result<Option<Fat1>, crate::drivers::block::BlockError> {
    let ix = disk.ix;
    let part_lba = fs.extent().0;
    let mut bs = [0u8; 512];
    crate::drivers::block::read_block_usb_ix(ix, part_lba, &mut bs)?;
    let le16 = |o: usize| u16::from_le_bytes([bs[o], bs[o + 1]]) as u64;
    let le32 = |o: usize| u32::from_le_bytes([bs[o], bs[o + 1], bs[o + 2], bs[o + 3]]) as u64;
    if le16(11) != 512 {
        return Ok(None);
    }
    let rsvd = le16(14);
    let copies = bs[16] as u32;
    let fat_sz = if le16(22) != 0 { le16(22) } else { le32(36) };
    if rsvd == 0 || fat_sz == 0 || copies == 0 || copies != fs.num_fats() {
        return Ok(None);
    }
    let wide = matches!(fs.kind(), fat::FatKind::Fat32);
    Ok(Some(Fat1 {
        lba0: part_lba + rsvd,
        stride: fat_sz,
        copies,
        off: if wide { 4 } else { 2 },
        mask: if wide { 0x0800_0000 } else { 0x8000 },
        wide,
        disk,
    }))
}

/// [`fat1_locate`] once more, for a disk whose boot sector did not read when it was mounted.
fn fat1_again(ix: usize) -> Option<Fat1> {
    fat1_locate(crate::fs::mountcache::usb_id(ix)?, &fat::mount_source(source_of_ix(ix)).ok()?).ok()?
}

/// Where the clean bit is, and whether the disk came in dirty (or could not say, so it is checked too). `None`: the disk is busy, so neither is known.
fn fat1_state(disk: DiskId, fs: &fat::FatFs) -> Option<(Option<Fat1>, bool)> {
    use crate::drivers::block::BlockError::Busy;
    let fat1 = match fat1_locate(disk, fs) {
        Err(Busy) => return None,
        Err(_) => return Some((None, true)), // CLEANUNREAD (SR10846): a mark that cannot be read does not say "clean"
        Ok(f) => f,
    };
    match fat1.as_ref().map(|f| fat1_clean(disk.ix, f)) {
        Some(Err(Busy)) => None,
        c => Some((fat1, matches!(c, Some(Ok(false) | Err(_))))),
    }
}

fn fat1_word(sec: &[u8; 512], f: &Fat1) -> u32 {
    if f.wide {
        u32::from_le_bytes([sec[f.off], sec[f.off + 1], sec[f.off + 2], sec[f.off + 3]])
    } else {
        u16::from_le_bytes([sec[f.off], sec[f.off + 1]]) as u32
    }
}

/// Copy 0's clean bit: `Ok(true)` = clean.
fn fat1_clean(ix: usize, f: &Fat1) -> Result<bool, crate::drivers::block::BlockError> {
    let mut sec = [0u8; 512];
    crate::drivers::block::read_block_usb_ix(ix, f.lba0, &mut sec)?;
    Ok(fat1_word(&sec, f) & f.mask != 0)
}

/// Set (`clean`) or clear the bit in EVERY FAT copy (a one-copy edit is a disagreeing volume), read-modify-write
/// of the one sector per copy; the volume's write posture is asked first (BP-storage-5: `write_veto` is the one
/// definition). Returns the sectors written.
fn fat1_set(ix: usize, f: &Fat1, clean: bool) -> Result<u32, ()> {
    if source_of_ix(ix).write_veto().is_some() {
        return Err(());
    }
    // FATREPLACE R14: the per-copy RMW of FAT sector 0 runs under the FAT-table lock (it shares that sector with
    // cluster claims of clusters 2.., which take the same lock), and a failed copy puts every copy written so far,
    // and the failed one (it may have landed), back to its sector as read. A driver Busy is Err(()) here, no retry.
    // R15 (review item 3): EVERY copy is read before ANY is written, so a read failure leaves all copies as they were.
    fat::with_fat_table_lock(|| {
        let mut n = 0u32;
        let mut done: alloc::vec::Vec<(u64, [u8; 512])> = alloc::vec::Vec::new();
        let mut read: alloc::vec::Vec<(u64, [u8; 512])> = alloc::vec::Vec::new();
        for c in 0..f.copies as u64 {
            let lba = f.lba0 + c * f.stride;
            let mut sec = [0u8; 512];
            crate::drivers::block::read_block_usb_ix(ix, lba, &mut sec).map_err(|_| ())?;
            read.push((lba, sec));
        }
        if !f.disk.here() {
            return Err(()); // the sectors read may be another disk's, and none of it is written
        }
        for (lba, mut sec) in read.into_iter() {
            let w = fat1_word(&sec, f);
            let nw = if clean { w | f.mask } else { w & !f.mask };
            if nw == w {
                continue;
            }
            let orig = sec;
            if f.wide {
                sec[f.off..f.off + 4].copy_from_slice(&nw.to_le_bytes());
            } else {
                sec[f.off..f.off + 2].copy_from_slice(&(nw as u16).to_le_bytes());
            }
            done.push((lba, orig));
            if !f.disk.here() {
                return Err(()); // nor is anything put back on another disk
            }
            if crate::drivers::block::write_block_usb_ix(ix, lba, &sec).is_err() {
                for (l, o) in done.iter().filter(|_| f.disk.here()) {
                    let _ = crate::drivers::block::write_block_usb_ix(ix, *l, o);
                }
                return Err(());
            }
            n += 1;
        }
        Ok(n)
    })
}

/// EJECTSAID (LEDGER SR10843): what can be said of a disk's contents when it is let go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    /// Everything written to it is on the medium, or nothing was written.
    Safe,
    /// Every write reached the disk; it was not asked to empty its own cache, or could not say that it did.
    Unconfirmed,
    /// Something did not reach it.
    Unsafe,
}

impl Kept {
    pub fn word(self) -> &'static str {
        match self {
            Kept::Safe => "safe",
            Kept::Unconfirmed => "unconfirmed",
            Kept::Unsafe => "unsafe",
        }
    }
}

/// What a person reads when `name` was ejected.
pub fn ejected_says(name: &str, kept: Kept) -> String {
    match kept {
        Kept::Safe => alloc::format!("{} is ejected. You can remove it.", name),
        Kept::Unconfirmed => alloc::format!("{} is ejected but may still be saving. Wait a moment before you remove it.", name),
        Kept::Unsafe => alloc::format!("{} is ejected, but its last changes may not be on it.", name),
    }
}

/// Eject's flush: `(sectors written, what can be said)`. The clean bit, when this mount cleared it, must read set again in
/// copy 0; then the disk is asked for its own flush (`fs::diskflush`), and only its answer makes `Safe`. A mount that wrote
/// nothing owes nothing (an exFAT mount is read-only).
fn flush(v: &RemVol) -> (u32, Kept) {
    if !v.disk.here() {
        return (0, Kept::Unsafe); // another disk is in its place, or none: what this mount owed is not written there
    }
    let Some(_vl) = fat::replace::vol_lock("flush", v.source()) else {
        return (0, Kept::Unsafe); // F59 (SR10510): somebody is writing: the disk stays marked dirty
    };
    let mut n = 0u32;
    if fat::dirent_pending() {
        fat::flush_pending_dirent_by("eject");
        if !fat::dirent_pending() {
            n += 1;
        }
    }
    if v.st.writes.load(Ordering::Acquire) > 0 || v.st.marked.load(Ordering::Acquire) {
        v.st.unsaid.store(true, Ordering::Release);
    }
    let sent = match v.fat1 {
        Some(f) if v.st.marked.load(Ordering::Acquire) => match fat1_set(v.ix, &f, true) {
            Ok(w) => {
                n += w;
                v.st.marked.store(false, Ordering::Release);
                matches!(fat1_clean(v.ix, &f), Ok(true))
            }
            Err(()) => false,
        },
        _ => crate::drivers::block::usb_disk_present(v.ix),
    };
    if !sent {
        return (n, Kept::Unsafe);
    }
    v.st.writes.store(0, Ordering::Release);
    if !v.st.unsaid.load(Ordering::Acquire) {
        return (n, Kept::Safe);
    }
    use crate::fs::diskflush::{run, Reached, Which};
    match run(Which::Of(v.source())) {
        Ok(Reached::Medium) => {
            v.st.unsaid.store(false, Ordering::Release);
            (n, Kept::Safe)
        }
        Ok(Reached::Sent) => (n, Kept::Unconfirmed),
        Err(_) => (n, Kept::Unsafe),
    }
}

/// The FAT backend over a removable mount: every verb is the FAT backend's own; a MUTATING verb first clears the
/// on-disk clean bit (once per mount, before the first sector moves — so a pull mid-write leaves the volume
/// marked dirty for whoever mounts it next) and counts its success.
struct RemFat {
    inner: crate::fs::vfs::FatBackend,
    ix: usize,
    fat1: Option<Fat1>,
    st: Arc<VolState>,
}

impl RemFat {
    /// MARKDIRTY (SR10864): the bit, or its place, could not be read at the mount, so it may still say "clean".
    fn say_dirty(&self) {
        if self.st.came_dirty.load(Ordering::Acquire) && !self.st.said_dirty.load(Ordering::Acquire) {
            let said = self.fat1.or_else(|| fat1_again(self.ix)).is_some_and(|f1| fat1_set(self.ix, &f1, false).is_ok());
            self.st.said_dirty.store(said, Ordering::Release);
        }
    }

    fn mutate<T>(&self, f: impl FnOnce() -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> {
        use crate::fs::vfs::VfsBackend;
        if crate::fs::diskwait::over(source_of_ix(self.ix)) {
            return Err(crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY)); // SR10528: before the mark
        }
        // F59 (SR10510): the mark and the write are one hold of the volume, so [`flush`] never sets the clean mark between them.
        let _vl = fat::replace::vol_lock("removable", source_of_ix(self.ix)).ok_or(crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY))?;
        if let Some(f1) = self.fat1 {
            if !self.st.came_dirty.load(Ordering::Acquire)
                && self.inner.write_veto().is_none()
                && self.st.marked.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_ok()
                && fat1_set(self.ix, &f1, false).is_err()
            {
                self.st.marked.store(false, Ordering::Release);
            }
        }
        if self.inner.write_veto().is_none() {
            self.say_dirty();
        }
        let r = f();
        match &r {
            Ok(_) => {
                self.st.writes.fetch_add(1, Ordering::AcqRel);
            }
            // It may have failed part-way: the disk holds something it was not asked about.
            Err(crate::fs::vfs::VfsError::Backend(w)) if *w != crate::fs::vfs::BUSY => self.st.unsaid.store(true, Ordering::Release),
            Err(_) => {}
        }
        r
    }
}

impl crate::fs::vfs::VfsBackend for RemFat {
    fn volume_name(&self) -> &str { self.inner.volume_name() }
    fn fat_slot(&self, rel: &str) -> Option<Result<crate::fs::vfs::FatSlot, crate::fs::vfs::VfsError>> { self.inner.fat_slot(rel) } // PATHAUTH3 R2.6 (SR10269)
    fn fat_pin_write(&self, rel: &str, w: crate::fs::vfs::FatPinWrite<'_>) -> Result<crate::fs::vfs::FatPut, crate::fs::vfs::VfsError> { self.mutate(|| self.inner.fat_pin_write(rel, w)) }
    fn mount_root(&self) -> &str { self.inner.mount_root() }
    fn in_folder(&self, h: &crate::fs::vfs::folderat::HeldFolders<'_>, change: bool, f: &mut dyn FnMut(&dyn crate::fs::vfs::VfsBackend) -> Result<(), crate::fs::vfs::VfsError>) -> Result<(), crate::fs::vfs::VfsError> { if change { self.mutate(|| self.inner.in_folder(h, change, f)) } else { self.inner.in_folder(h, change, f) } } // NATIVEFILE
    fn room(&self) -> Result<crate::fs::vfs::folderat::Room, crate::fs::vfs::VfsError> { self.inner.room() }
    fn fat_folder(&self, pin: &crate::fs::openobj::Pin, wall: bool) -> Option<Result<crate::fs::vfs::FatBackend, crate::fs::vfs::VfsError>> { self.inner.fat_folder(pin, wall) }
    fn rename_new(&self, from: &str, to: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.rename_new(from, to, p)) }
    fn on_volume(&self, rel: &str) -> String { self.inner.on_volume(rel) }
    fn read_dir(&self, rel: &str) -> Result<Vec<crate::fs::vfs::DirEnt>, crate::fs::vfs::VfsError> { self.inner.read_dir(rel) }
    fn read_dir_kinds(&self, rel: &str) -> Result<Vec<(String, crate::fs::vfs::NodeKind)>, crate::fs::vfs::VfsError> { self.inner.read_dir_kinds(rel) }
    fn stat(&self, rel: &str) -> Result<crate::fs::vfs::Stat, crate::fs::vfs::VfsError> { self.inner.stat(rel) }
    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, crate::fs::vfs::VfsError> { self.inner.read(rel, offset, len) }
    fn authorize_read(&self, rel: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.inner.authorize_read(rel, p) }
    fn open_read(&self, rel: &str, p: &str) -> Result<crate::fs::vfs::Stat, crate::fs::vfs::VfsError> { self.inner.open_read(rel, p) }
    fn authorize_write(&self, rel: &str, p: &str, want: pathauth_core::Want) -> Result<(), crate::fs::vfs::VfsError> { self.inner.authorize_write(rel, p, want) }
    fn desk_write(&self, rel: &str, p: &str) -> bool { self.inner.desk_write(rel, p) } // QUARRYPRINCIPAL C10 (SR10298)
    fn create(&self, rel: &str, kind: crate::fs::vfs::NodeKind, p: &str) -> Result<crate::fs::vfs::Stat, crate::fs::vfs::VfsError> { self.mutate(|| self.inner.create(rel, kind, p)) }
    fn write(&self, rel: &str, offset: u64, data: &[u8], p: &str) -> Result<usize, crate::fs::vfs::VfsError> { self.mutate(|| self.inner.write(rel, offset, data, p)) }
    fn truncate(&self, rel: &str, size: u64, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.truncate(rel, size, p)) }
    fn unlink(&self, rel: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.unlink(rel, p)) }
    fn write_veto(&self) -> Option<&'static str> { self.inner.write_veto() }
    fn rename(&self, from: &str, to: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.rename(from, to, p)) }
    fn rename_over(&self, from: &str, to: &str, p: &str, who: &str, keep: crate::fs::vfs::Keep) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.rename_over(from, to, p, who, keep)) }
    fn remove_dir(&self, rel: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.remove_dir(rel, p)) }
    fn remove_attr(&self, rel: &str, key: &str, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.remove_attr(rel, key, p)) }
    fn set_attr(&self, rel: &str, key: &str, value: crate::fs::vfs::AttrValue, p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.set_attr(rel, key, value, p)) }
    fn set_attrs(&self, rel: &str, kv: &[(String, Option<crate::fs::vfs::AttrValue>)], p: &str) -> Result<(), crate::fs::vfs::VfsError> { self.mutate(|| self.inner.set_attrs(rel, kv, p)) }
    fn create_files_batch(&self, rel: &str, files: Vec<(String, Vec<(String, crate::fs::vfs::AttrValue)>)>, p: &str) -> Result<usize, crate::fs::vfs::VfsError> { self.mutate(|| self.inner.create_files_batch(rel, files, p)) }
    fn get_attr(&self, rel: &str, key: &str, p: &str) -> Result<crate::fs::vfs::AttrValue, crate::fs::vfs::VfsError> { self.inner.get_attr(rel, key, p) }
    fn list_attrs(&self, rel: &str, p: &str) -> Result<Vec<(String, crate::fs::vfs::AttrValue)>, crate::fs::vfs::VfsError> { self.inner.list_attrs(rel, p) }
    fn query(&self, expr: &str, p: &str) -> Result<Vec<(u64, String)>, crate::fs::vfs::VfsError> { self.inner.query(expr, p) }
    fn volume_bytes(&self) -> Option<u64> { self.inner.volume_bytes() }
    fn describe(&self) -> Option<String> { self.inner.describe() }
    fn volume_id(&self) -> Option<u64> { self.inner.volume_id() } fn fat_source(&self) -> Option<crate::fs::fat::BlockSource> { self.inner.fat_source() } // FATREPLACE (SR10253): forwarded so a stick's composite holds the FAT volume lock; `replace` is NOT forwarded (a stick answers Kept(Unsupported))
}

/// Names that left (a pull, or an Eject) and have not come back: `(leaf, FAT fingerprint)`. Bounded (the oldest
/// goes first). [`departed_name`] is what `vfs::MountTable::resolve` asks, so a path under one answers
/// `NoSuchVolume` (-ENODEV) instead of falling through to the root's -ENOENT.
static DEPARTED: Mutex<Vec<(String, Option<(u32, u32)>)>> = Mutex::new(Vec::new());
/// `DEPARTED.len()`, so the resolver's idle path is one atomic load and never a lock.
static DEPARTED_N: AtomicUsize = AtomicUsize::new(0);
/// The last pull `(name, dirty)` and the last Eject `(name, flushed, kept)`, for `tests unplug`.
static LAST_PULL: Mutex<Option<(String, bool)>> = Mutex::new(None);
static LAST_EJECT: Mutex<Option<(String, u32, Kept)>> = Mutex::new(None);

fn depart(name: &str, serial: Option<(u32, u32)>) {
    let mut d = DEPARTED.lock();
    d.retain(|(n, _)| n != name);
    if d.len() >= 8 {
        d.remove(0);
    }
    d.push((String::from(name), serial));
    DEPARTED_N.store(d.len(), Ordering::Release);
}

/// `v` leaves the lists, in their hold: its own binding goes (F82, SR10538), and when it was pulled (`true`) its name departs.
fn unlist(v: &RemVol) -> bool {
    let pulled = !v.disk.here();
    crate::fs::volbind::detach_disk(v.disk); // PATHAUTH3 R2.2 (SR10269): a re-insert is a new instance
    if pulled {
        depart(&v.name, v.serial);
    }
    pulled
}

/// What a person reads when a disk was pulled out without Eject.
fn pulled_says(v: &RemVol) -> String {
    if v.st.writes.load(Ordering::Acquire) > 0 || v.st.unsaid.load(Ordering::Acquire) {
        alloc::format!("{} may have lost its last changes", v.name)
    } else {
        alloc::format!("{} was removed.", v.name)
    }
}

fn say_pull(v: &RemVol) {
    let dirty = v.st.writes.load(Ordering::Acquire) > 0;
    serial_println!("[storage] pull vol={} slot={} -> unsafe dirty={}", v.name, v.slot_id, dirty as u8);
    *LAST_PULL.lock() = Some((v.name.clone(), dirty));
}

fn undepart(name: &str) {
    let mut d = DEPARTED.lock();
    d.retain(|(n, _)| n != name);
    DEPARTED_N.store(d.len(), Ordering::Release);
}

/// The departed volume `path` lies on (`/volumes/<name>` or below), if any.
pub fn departed_name(path: &str) -> Option<String> {
    if DEPARTED_N.load(Ordering::Acquire) == 0 {
        return None;
    }
    let rest = path.strip_prefix(crate::fs::bootdisk::VOLUMES)?.strip_prefix('/')?;
    let leaf = rest.split('/').next().unwrap_or("");
    if leaf.is_empty() {
        return None;
    }
    DEPARTED.lock().iter().find(|(n, _)| n == leaf).map(|(n, _)| n.clone())
}

/// `MountTable::resolve`'s question: is `path` on a volume that left?
pub fn departed(path: &str) -> bool {
    departed_name(path).is_some()
}

/// `tests unplug`: the first FAT removable mounted now, `(name, registry index)`.
pub fn unplug_target() -> Option<(String, usize)> {
    MOUNTED.lock().iter().find(|v| v.fs != "exfat").map(|v| (v.name.clone(), v.ix))
}

/// `tests ejectsaid`: `name`'s mount counts one more write that reached the disk (no byte is written).
#[cfg(feature = "witness")]
pub fn as_if_written(name: &str) {
    if let Some(v) = MOUNTED.lock().iter().find(|v| v.name == name) {
        v.st.writes.fetch_add(1, Ordering::AcqRel);
    }
}

/// `tests ejectsaid` (MARKDIRTY SR10864), no file is written: `name` as a disk whose clean mark could not be read at the mount,
/// its bit saying "clean": `(the first write clears it, a write that failed part-way is owed a flush)`. As found afterwards.
/// `None`: nobody is signed in, so no write may reach the disk (SR10494); QEMU's own stick is then asked past [`RemFat::mutate`],
/// whose question before the call is not run there.
#[cfg(feature = "witness")]
pub fn mark_leg(name: &str) -> (Option<bool>, bool) {
    use crate::fs::vfs::{FatBackend, VfsBackend, VfsError, KERNEL_PRINCIPAL};
    let Some((source, ix, fat1, st)) = MOUNTED.lock().iter().find(|v| v.name == name).map(|v| (v.source(), v.ix, v.fat1, v.st.clone())) else {
        return (Some(false), false);
    };
    let Some(f1) = fat1 else { return (Some(false), false) };
    let was = st.came_dirty.swap(true, Ordering::AcqRel);
    let clean = fat1_clean(ix, &f1) == Ok(true);
    let rem = RemFat { inner: FatBackend::new_source(name, KERNEL_PRINCIPAL, true, source), ix, fat1: None, st: st.clone() } /* as if its place had not been read */;
    let _ = rem.mutate(|| Err::<(), _>(VfsError::Unsupported));
    let refused = rem.inner.write_veto().is_some();
    let qemu = crate::drivers::block::usb_disk(ix).is_some_and(|d| d.info.vendor.starts_with(b"QEMU"));
    if refused && qemu {
        rem.say_dirty();
    }
    let marked = clean && fat1_clean(ix, &f1) == Ok(false) && !st.unsaid.load(Ordering::Acquire);
    let _ = rem.mutate(|| Err::<(), _>(VfsError::Backend("io")));
    let owed = st.unsaid.swap(false, Ordering::AcqRel);
    let back = (refused && !qemu) || fat1_set(ix, &f1, clean).is_ok();
    st.said_dirty.store(false, Ordering::Release);
    st.came_dirty.store(was, Ordering::Release);
    ((!refused || qemu).then_some(marked && back), owed)
}

/// `tests unplug`: the last pull `(name, dirty)`.
pub fn last_pull() -> Option<(String, bool)> {
    LAST_PULL.lock().clone()
}

/// `tests unplug`: the last Eject `(name, flushed, kept)`.
pub fn last_eject() -> Option<(String, u32, Kept)> {
    LAST_EJECT.lock().clone()
}

// ── MOVEWIN R2 (SR10271, M7) — a dirty stick is resolved before it is mounted ─────────────────────────────────────────

/// Volumes between their mount and their publish: the resolve runs on them (`true` = a task took it; the `u64` is the
/// `arch::ms()` of the hand-over). Their names are taken and `reconcile` does not mount them again.
static RESOLVING: Mutex<Vec<(RemVol, bool, u64)>> = Mutex::new(Vec::new());

/// The bound on a resolve task that never starts: a volume no task has taken this long after its hand-over is released.
#[cfg(target_arch = "x86_64")]
const RESOLVE_START_MS: u64 = 10_000;

/// MOVEWIN R2 (REVIEW-R1 condition 5), on the main loop: `sched::spawn` answers nothing, so a resolve task that never
/// runs (no scheduler, no core) would hold the stick's name forever and never mount it. Every volume no task has taken
/// within [`RESOLVE_START_MS`] is dropped from RESOLVING (its name is free again) and refused until it is replugged
/// (REFUSED, as an unmountable disk), and the wire and the person are told. A volume a task HAS taken is left to it.
/// `try_lock`: the main loop never waits here; a busy lock is the next pass's.
#[cfg(target_arch = "x86_64")]
fn resolve_overdue() {
    let now = crate::arch::ms();
    let dropped: Vec<RemVol> = {
        let Some(mut r) = RESOLVING.try_lock() else { return };
        if r.is_empty() {
            return;
        }
        let mut out = Vec::new();
        r.retain(|(v, taken, t)| {
            let late = !*taken && now.saturating_sub(*t) > RESOLVE_START_MS;
            if late {
                out.push(v.clone());
            }
            !late
        });
        REFUSED.lock().extend(out.iter().map(|v| v.disk)); // in this hold: no [`reconcile`] sees the disk in neither
        out
    };
    for v in dropped {
        serial_println!("[volumes] not mounted /volumes/{} reason=resolve-task-never-ran waited_ms>{} slot={} :: The disk could not be checked and was not mounted.", v.name, RESOLVE_START_MS, v.slot_id);
        say(b"Disk not mounted", b"The disk could not be checked and was not mounted.");
    }
}

/// F63 (SR10517): `resolve_task` takes 17,016 B by direct calls (the FAT login image's disassembly), over the 16 KiB it had: twice
/// that, in whole pages.
#[cfg(target_arch = "x86_64")]
const RESOLVE_STACK: usize = 36 * 1024;

/// The resolve task: for each volume waiting, `FatFs::resolve_duplicates("dirty")` under the volume slot, then the mount
/// is published into MOUNTED (the same lines `reconcile` says) and the next main-loop pass re-reads the registry, so a
/// pull during the resolve is seen as a detach. A retire counts as a write (the pull's `dirty=`).
/// Off the main loop (REVIEW-R1 condition 5, read at video/mod.rs:1258 and here): `video::notify` is queue-only (no heap,
/// no `wm`; its doc says "from anywhere"); `witness()` reads atomics, takes MOUNTED and REFUSED (never held by this task
/// at the call) and, with `login`, reads the users store through `store_mount` (FAT reads, which a task may block on).
#[cfg(target_arch = "x86_64")]
fn resolve_task(_: usize) {
    loop {
        let v = {
            let mut r = RESOLVING.lock();
            match r.iter().position(|(_, taken, _)| !*taken) {
                Some(i) => {
                    r[i].1 = true;
                    r[i].0.clone()
                }
                None => return,
            }
        };
        // F76 (SR10531): a call of the last session can still hold the volume. The mount waits for it, and is never made unchecked
        // for that; a pull ends the wait.
        let mut said = false;
        while v.disk.here() {
            let busy = match fat::mount_source(v.source()) {
                Ok(fs) => {
                    let res = fs.resolve_duplicates("dirty");
                    if res.retired > 0 {
                        v.st.writes.fetch_add(res.retired as u64, Ordering::AcqRel);
                    }
                    res.busy
                }
                Err(e) => e == fat::FatError::Busy,
            };
            if !busy {
                break;
            }
            if !said {
                serial_println!("[volumes] /volumes/{} waits for its check: the disk is busy ::", v.name);
                said = true;
            }
            crate::arch::sched::sleep_ticks(1_000);
        }
        // F82 (SR10538): a stick pulled during its check is not published; the next one may be at its index already.
        let bound = {
            let mut r = RESOLVING.lock();
            let mut m = MOUNTED.lock();
            r.retain(|(x, _, _)| x.disk != v.disk);
            if v.disk.here() {
                let b = crate::fs::volbind::attach_disk(v.source(), v.disk); // PATHAUTH3 R2.2 (SR10269): before anyone can see it
                m.push(v.clone());
                Some(b)
            } else {
                unlist(&v);
                None
            }
        };
        if let Some(b) = bound {
            b.say();
            serial_println!("[volumes] mounted /volumes/{} source={} slot={} fs={} removable=1 ::", v.name, v.source().name(), v.slot_id, v.fs);
            say_mounted(&v.name);
        } else {
            say_pull(&v);
            serial_println!("[volumes] not mounted /volumes/{} reason=pulled-during-check slot={} ::", v.name, v.slot_id);
        }
        crate::fs::NS_GEN.fetch_add(1, Ordering::Release);
        SEEN_GEN.store(u64::MAX, Ordering::Release); // the next `service` pass reconciles against the live registry
        witness();
    }
}

// ── REMFAT (LEDGER SR10272, REMFAT-R2) — a removable card has no Trash — TAIL-APPENDED ────────────────────────────
// Which paths are ON a removable card is decided by the mount record ([`MOUNTED`]), never by a name pattern: a path is
// on a card iff it is `/volumes/<leaf>` or below and `<leaf>` names a live removable mount (case-insensitive, the same
// list as [`mounted_names`]). x86 only in practice: [`bind`] returns early off x86 and nothing calls [`service`] on
// aarch64, so MOUNTED is always empty there and every answer is `false` (REMFAT F8). An internal disk mounted by
// `bootdisk` (the x86 internal SD reader included, REMFAT F6) is not in MOUNTED and is not a card.

/// The leaf `path` names under `/volumes`, when `path` is NORMALISED: `/volumes/<leaf>` or below, no empty, `.` or
/// `..` component and no trailing `/` (REMFAT F5: an unnormalised path is never on a card).
fn card_leaf(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(crate::fs::bootdisk::VOLUMES)?.strip_prefix('/')?;
    if rest.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    rest.split('/').next()
}

/// REMFAT: is `path` on a removable card (the card's own root included)? `false` for any unnormalised path (F5).
pub fn on_removable(path: &str) -> bool {
    card_of(path).is_some()
}

/// REMFAT F2: what identifies the card a path lies on — the leaf it is mounted under, the FAT fingerprint
/// `(BS_VolID, clusters)` (`None` on exFAT), its file system, whether its mount takes no writes (exFAT is
/// read-only, REMFAT F7; or the source's write posture vetoes writes), and (C4) the mount's own number, so two cards
/// cloned from one image, or the same card pulled and put back, are two identities.
#[derive(Clone, PartialEq, Eq)]
pub struct CardId {
    pub leaf: String,
    pub serial: Option<(u32, u32)>,
    pub fs: &'static str,
    pub read_only: bool,
    pub mount_gen: u64,
}

/// REMFAT: the card `path` lies on, or `None` when it is not on one (or is unnormalised, F5).
pub fn card_of(path: &str) -> Option<CardId> {
    let leaf = card_leaf(path)?;
    let v = MOUNTED.lock().iter().find(|v| v.name.eq_ignore_ascii_case(leaf)).cloned()?;
    let read_only = v.fs == "exfat" || v.source().write_veto().is_some();
    Some(CardId { leaf: v.name, serial: v.serial, fs: v.fs, read_only, mount_gen: v.mount_gen })
}

/// REMFAT C4: what is at `path` on its card now — the directory entry's first cluster and size — read from the card's
/// FAT, so an armed immediate delete can see that a different file was put at an armed path. `None` off a card, on
/// exFAT, or when the entry cannot be read.
pub fn card_file_key(path: &str) -> Option<(u32, u64)> {
    let leaf = card_leaf(path)?;
    let src = {
        let m = MOUNTED.lock();
        let v = m.iter().find(|v| v.name.eq_ignore_ascii_case(leaf))?;
        if v.fs == "exfat" {
            return None;
        }
        v.source()
    };
    let fs = fat::mount_source(src).ok()?;
    let rest = &path[crate::fs::bootdisk::VOLUMES.len() + 1 + leaf.len()..];
    let mut dir = fs.read_root().ok()?;
    let mut found = None;
    for c in rest.split('/').filter(|c| !c.is_empty()) {
        let e = dir.into_iter().find(|e| e.name().eq_ignore_ascii_case(c))?;
        dir = if e.is_dir { fs.read_dir(e.first_cluster()).ok()? } else { Vec::new() };
        found = Some(e);
    }
    found.map(|e| (e.first_cluster(), e.size as u64))
}

/// REMFAT: is `path` the card's own root (`/volumes/<leaf>`)? The card itself is never deleted.
pub fn is_card_root(path: &str) -> bool {
    card_leaf(path).is_some() && path[crate::fs::bootdisk::VOLUMES.len() + 1..].find('/').is_none()
}

/// REMFAT (SR10272): on a `tests-at-boot` build, run `tests remtrash` once, at the first removable mount. The lane's
/// second stick is published ~50 s into the QEMU boot, after every boot fixture has run, so a registration beside
/// `tests trash` only ever SKIPped. A boot with no card never runs it here. C7: the fixture waits (two presses half a
/// second apart, several times), so it runs on its own task on a worker core, never on the main loop that calls
/// [`service`]; a build with no worker core runs it inline and says so.
///
/// JOINHOOK (SR10296): the fixture is the Trash's and registers itself ([`on_first_mount`], `fs::trash::register_tests`); until it
/// has, the run stays owed and the next [`service`] pass asks again.
#[cfg(feature = "tests-at-boot")]
static FIRST_MOUNT: crate::sync::Mutex<Option<fn()>> = crate::sync::Mutex::new(None);
#[cfg(feature = "tests-at-boot")]
pub fn on_first_mount(f: fn()) {
    *FIRST_MOUNT.lock() = Some(f);
}

#[cfg(feature = "tests-at-boot")]
fn remtrash_at_mount() {
    static RAN: AtomicBool = AtomicBool::new(false);
    if RAN.load(Ordering::Acquire) || FIRST_MOUNT.lock().is_none() || MOUNTED.lock().is_empty() || RAN.swap(true, Ordering::AcqRel) {
        return;
    }
    fn run(_: usize) {
        let f = *FIRST_MOUNT.lock();
        if let Some(f) = f {
            f();
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    run(0); // aarch64 never mounts a removable card (F8); kept so the build is one shape
    #[cfg(target_arch = "x86_64")]
    match crate::arch::smp::worker_cpu(0) {
        Some(cpu) => {
            serial_println!("[tests] remtrash on=task cpu={} (REMFAT C7: off the main loop)", cpu);
            fn task(a: usize) {
                let _turn = crate::tests::disk_turn("remtrash"); // SR10507: a login fixture signed people in and out under it
                run(a);
                #[cfg(feature = "witness")]
                if let Some((_, high, of)) = crate::arch::sched::current_stack_high() {
                    serial_println!("[remtrash] stack high={} of={}", high, of);
                }
            }
            crate::arch::sched::spawn_stack("remtrash", task, 0, cpu, crate::arch::sched::PRIO_NORMAL, 64 * 1024); // SR10518: it signs in, 32,232 B by itself (SR10335)
        }
        None => {
            serial_println!("[tests] remtrash on=inline reason=no-worker-core");
            run(0);
        }
    }
}

/// SYSDISK (SR10498): the person logs out. What they wrote to a disk that is not the system's is finished as an Eject finishes
/// it: the owed directory entry, then the clean mark. The disk stays listed.
pub fn settle() {
    if fat::dirent_pending() {
        fat::flush_pending_dirent_by("logout"); // of any disk
    }
    let all: Vec<RemVol> = MOUNTED.lock().clone();
    for v in all.iter().filter(|v| (v.st.writes.load(Ordering::Acquire) > 0 || v.st.marked.load(Ordering::Acquire)) && crate::fs::sysdisk::left_out(v.source())) {
        let (n, kept) = flush(v);
        serial_println!("[storage] log out vol={} flushed={} -> {} ::", v.name, n, kept.word());
    }
}

/// F59 (SR10510), after the disks were closed: a disk whose clean mark is still owed gets it from no later Log Out; it is checked
/// at the next sign-in ([`remount_held`]) or by the next computer. How many there are.
pub fn unfinished() -> usize {
    let mut n = 0;
    for v in MOUNTED.lock().iter().filter(|v| v.disk.here() && crate::fs::sysdisk::left_out(v.source())) {
        if v.st.marked.swap(false, Ordering::AcqRel) {
            v.st.came_dirty.store(true, Ordering::Release);
            n += 1;
        }
    }
    n
}

/// F77 (SR10532): space of the volume on `src` is lost until a computer repairs it: it gets no clean mark any more. `false`: the
/// volume has no mark that says so, now or on the disk.
pub fn not_clean(src: BlockSource) -> bool {
    let of = |v: &RemVol| (v.source() == src && v.disk.here() && v.fat1.is_some()).then(|| v.st.clone());
    // F79 (SR10534): one lock at a time. RESOLVING first, as `resolve_task` moves a volume: one on its way is not missed.
    let checked = RESOLVING.lock().iter().find_map(|(v, _, _)| of(v));
    let mounted = MOUNTED.lock().iter().find_map(of);
    let Some(st) = checked.or(mounted) else { return false };
    if !st.marked.load(Ordering::Acquire) && !st.came_dirty.load(Ordering::Acquire) {
        return false;
    }
    st.came_dirty.store(true, Ordering::Release); // first: with neither set a write would mark the disk anew
    st.marked.store(false, Ordering::Release);
    true
}

/// The next [`service`] pass compares the list with the disks again.
pub fn look_again() {
    SEEN_GEN.store(u64::MAX, Ordering::Release);
}

/// SYSDISK (SR10494): a person signed in. A stick that came in dirty while nobody could write to it was mounted without its
/// check (`resolve_task`): it leaves the list here, and the next [`service`] pass mounts it again, with the check.
pub fn remount_held() {
    let again: Vec<RemVol> = {
        let mut m = MOUNTED.lock();
        let (again, keep) = m.drain(..).partition(|v: &RemVol| v.st.came_dirty.load(Ordering::Acquire) && v.disk.here() && crate::fs::sysdisk::left_out(v.source()));
        *m = keep;
        again.iter().for_each(|v: &RemVol| crate::fs::volbind::detach_disk(v.disk)); // in this hold: a listing after it binds anew
        again
    };
    for v in again.iter() {
        serial_println!("[volumes] unmounted /volumes/{} reason=check-owed slot={} ::", v.name, v.slot_id);
    }
    if !again.is_empty() {
        look_again();
    }
}

/// The notice of a disk that is there now; `Open` is Quarry at the volume.
fn say_mounted(name: &str) {
    let at = alloc::format!("{}/{}", crate::fs::bootdisk::VOLUMES, name);
    crate::callout::post(b"quarry", b"Disk mounted", alloc::format!("{} is in Volumes", name).as_bytes(), b"Open", 2, at.as_bytes());
}

/// The notice of a USB disk whose sectors are not 512 bytes (USBSHORT SR10845).
pub fn say_unusable() {
    say(b"Disk not mounted", b"Its sectors are not 512 bytes. UnaOS cannot use it yet.");
}

/// A notice with no button.
fn say(title: &[u8], line: &[u8]) {
    crate::callout::post(b"quarry", title, line, b"", 0, b"");
}
