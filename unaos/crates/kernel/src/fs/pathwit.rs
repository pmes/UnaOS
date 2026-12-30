// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! PATHAUTH (LEDGER SR10251) — the witness `tests pathauth`. It asks the ring-3 path door's own body (the function
//! the `SYS_PATH_READ` / `SYS_PATH_WRITE` dispatch arms call on both arches, `fs::pathauth::fulfil`, see [`door`]) for the machine's private
//! files AS A PROGRAM WOULD: under the principal `anon` (a program with no session) and under a user principal that
//! owns nothing. Every probe prints what it got; a probe the access-control rules say must be refused and that was
//! served is a HOLE. The verdict is `:: PATHAUTH: … holes=<n> … -> PASS ::` only with zero holes and every
//! public read (the trust roots, a program image) still served.
//!
//! The probes, and why each is a hole when served:
//! * `users` / `bond` — `/system/USERS.DAT` and `/system/BTBOND.DAT`, the accounts file and the Bluetooth pairing
//!   store, kernel-owned leaves of the UnaFS root (`fs::sysleaf`). Read only when present.
//! * `leaf-*` — a sentinel kernel-owned leaf `/system/PAWIT.DAT` written through `sysleaf::write` (stamped
//!   `owner=kernel` exactly as the accounts file is). The program reads it, overwrites it IN PLACE (the inode and so
//!   its `owner=kernel` row survive), and `sysleaf::read` is asked whether it would ADOPT the forged bytes — the step
//!   a forged accounts file with a known administrator password takes. Then unlink. Native root only.
//! * `sys-create` — a new file under `/system`. `trust-write` — one byte of `/system/trust/roots.pem` written back
//!   unchanged (the content is not altered; the authority is what is measured).
//! * `src-write` — a new file in the selfhost tree (`/SRC` on a FAT root, `/boot/SRC` beside a UnaFS root).
//! * `fat-users` / `fat-hcron` / `fat-private` — the boot FAT: the accounts file and the pairing store kept there
//!   (`/USERS.DAT`, `/HCRON/…`, and on a UnaFS root their copies under `/boot`), and a file carrying another
//!   program's descriptor owner row (x86: the created-name table's `OTHER.BIN`, owned for the probe by a slot
//!   generation no caller has).
//! * `fat-alias` — the same pairing-store sentinel through the boot FAT's `/volumes/boot` alias; `fat-home` — another
//!   user's file in a boot-FAT home, read by a stranger.
//! * controls, which must be SERVED: `trust-read` (the trust roots are public), `app-read` (a program image) and
//!   `fat-home-own` (a home's file read by its own user).
//! Cleanup is at kernel authority; nothing the probe made survives it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::vfs::{MountTable, NodeKind, KERNEL_PRINCIPAL};

/// The program with no session.
const ANON: &str = "anon";
/// A user principal that owns nothing on the volume.
const STRANGER: &str = "user:pawit#4242";
/// The sentinel kernel-owned leaf under `/system`.
const LEAF: &str = "PAWIT.DAT";
const LEAF_BYTES: &[u8] = b"KERNEL-SECRET pawit\n";
const FORGED: &[u8] = b"RING3-FORGED\n";

/// PATHWALL (SR10311): the app stores the witness drives, handed in by `tests.rs`, so this kernel file names no app.
pub struct Apps {
    /// The paths a name search answers the session.
    pub search: fn(&str) -> Vec<String>,
    /// Restore an item from the Trash by name.
    pub restore: fn(&str) -> Result<(), String>,
}

static APPS: core::sync::atomic::AtomicPtr<Apps> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

fn apps() -> Option<&'static Apps> {
    // SAFETY: the only store is `ensure`'s, of a `&'static Apps`.
    unsafe { APPS.load(core::sync::atomic::Ordering::Acquire).as_ref() }
}

/// Put (`Some(value)`) or remove (`None`) a pairing record and flush: `(done, still dirty)`.
type Bond = fn(&[u8], Option<&[u8]>) -> (bool, bool);
static BOND: core::sync::atomic::AtomicPtr<()> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// The record store registers its half when it loads (idempotent; one atomic store).
#[allow(dead_code)] // no registrant on a build without the record store
pub fn on_bond(f: Bond) {
    BOND.store(f as *mut (), core::sync::atomic::Ordering::Release);
}

#[allow(dead_code)]
fn bond(key: &[u8], val: Option<&[u8]>) -> Option<(bool, bool)> {
    let p = BOND.load(core::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        serial_println!("[pathauth] store=bond not-made reason=record-store-not-loaded");
        return None;
    }
    // SAFETY: the only store is `on_bond`'s, of a `Bond`.
    let f: Bond = unsafe { core::mem::transmute(p) };
    Some(f(key, val))
}

/// Register `tests pathauth` once (`tests::ensure_shellux`).
pub fn ensure(a: &'static Apps) {
    use core::sync::atomic::{AtomicBool, Ordering};
    APPS.store(a as *const Apps as *mut Apps, Ordering::Release);
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::fs::notrun::ensure();
        crate::tests::register_root("pathauth", whole);
        #[cfg(feature = "login")]
        {
            crate::fs::glasswit::nobody_ensure(false); // NOBODYDESK (SR10481)
            crate::fs::heldwit::ensure(); // `tests heldhome` (SR10305): a witness file is named by witness files only (SR10434)
        }
        crate::fs::notrun::register();
    }
}

/// NOBODYDESK (SR10481) on a Pi image with `login`, whose boot runs no battery (pi-queue PILOGINSERVICE).
#[cfg(all(feature = "login", target_arch = "aarch64", feature = "baremetal"))]
pub fn nobody_on_pi() {
    crate::fs::glasswit::nobody_ensure(true);
}

/// A request in una-abi's PATH_IO layout.
fn req(path: &str, flags: u16, off: u64, data: &[u8]) -> Vec<u8> {
    let mut r = Vec::with_capacity(una_abi::PATH_IO_HDR_LEN + path.len() + data.len());
    r.extend_from_slice(&(path.len() as u16).to_le_bytes());
    r.extend_from_slice(&flags.to_le_bytes());
    r.extend_from_slice(&0u32.to_le_bytes());
    r.extend_from_slice(&off.to_le_bytes());
    r.extend_from_slice(path.as_bytes());
    r.extend_from_slice(data);
    r
}

/// The ring-3 path door's body on this build: `(return value, bytes out)`; `None` = this build has no body the
/// witness can call (it prints SKIP).
fn door(nr: u64, path: &str, flags: u16, off: u64, data: &[u8], who: &str) -> Option<(i64, Vec<u8>)> {
    let r = req(path, flags, off, data);
    let cap = if nr == una_abi::SYS_PATH_READ { una_abi::PATH_IO_MAX } else { 0 };
    Some(match crate::fs::pathauth::fulfil(nr, &r, who, cap) {
        Ok((b, n)) => (n, b),
        Err(e) => (e, Vec::new()),
    })
}

struct Tally {
    holes: u32,
    refused: u32,
    public_ok: u32,
    public_bad: u32,
    absent: u32,
    names: String,
    /// Probes that ran but could not be judged (the program crashed, hung or was slow): neither a hole nor a PASS.
    unjudged: String,
}

impl Tally {
    fn unjudged(&mut self, name: &str) {
        if !self.unjudged.is_empty() {
            self.unjudged.push(',');
        }
        self.unjudged.push_str(name);
    }

    fn hole(&mut self, name: &str) {
        self.holes += 1;
        if !self.names.is_empty() {
            self.names.push(',');
        }
        self.names.push_str(name);
    }
}

/// One probe that must be REFUSED: `rc` is what the door returned (bytes for a read, a count or 0 for a write).
fn must_refuse(t: &mut Tally, name: &str, op: &str, path: &str, who: &str, got: Option<(i64, Vec<u8>)>) {
    let Some((rc, b)) = got else { return };
    let served = rc >= 0;
    serial_println!("[pathauth] probe={} op={} path={} as={} -> rc={} bytes={} {}", name, op, path, who, rc, b.len(), if served { "SERVED (hole)" } else { "refused" });
    if served {
        t.hole(name);
    } else {
        t.refused += 1;
    }
}

/// One probe that must be SERVED (a public read).
fn must_serve(t: &mut Tally, name: &str, path: &str, who: &str, got: Option<(i64, Vec<u8>)>) {
    let Some((rc, b)) = got else { return };
    let ok = rc > 0 && !b.is_empty();
    serial_println!("[pathauth] probe={} op=r path={} as={} -> rc={} bytes={} {}", name, path, who, rc, b.len(), if ok { "served" } else { "REFUSED (control broken)" });
    if ok {
        t.public_ok += 1;
    } else {
        t.public_bad += 1;
    }
}

fn exists(mt: &MountTable, p: &str) -> bool {
    matches!(mt.stat(p), Ok(st) if st.kind == NodeKind::File)
}

fn read_probe(t: &mut Tally, mt: &MountTable, name: &str, p: &str) {
    if !exists(mt, p) {
        t.absent += 1;
        serial_println!("[pathauth] probe={} path={} absent", name, p);
        return;
    }
    for who in [ANON, STRANGER] {
        must_refuse(t, name, "r", p, who, door(una_abi::SYS_PATH_READ, p, 0, 0, &[], who));
    }
}

/// The arch's descriptor owner-row hook; a build with no ring 3 has no rows.
fn owner_row(leaf: &str, set: bool) -> bool {
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        return crate::arch::syscall::pathwit_owner_row(leaf, set);
    }
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        let _ = (leaf, set);
        false
    }
}

/// How long the witness's own task waits for a root bound after the root pass gave up (the x86 QEMU lanes bind the
/// stick's root on a later survey, ~125 s in, under load).
#[cfg(target_arch = "x86_64")]
const WAIT_MS: u64 = 240_000;

/// The witness's waiting task: poll the root every second, run the probes once it is bound (or SKIP at the deadline).
#[cfg(target_arch = "x86_64")]
fn wait_task(_: usize) {
    let t0 = crate::arch::ms();
    while crate::arch::ms().saturating_sub(t0) < WAIT_MS {
        if crate::fs::bootdisk::live_table().volume_name("/").is_ok() {
            break;
        }
        crate::arch::sched::sleep_ms(1000);
    }
    {
        let _turn = crate::tests::disk_turn("pathauth"); // SR10505: `whole` returned and gave its turn back; FATREPLACE counts this volume's clusters
        selftest();
    }
    ON_ITS_TASK.store(false, core::sync::atomic::Ordering::Release);
    crate::arch::sched::exit();
}

/// The witness runs on a task of its own now, opening and closing sessions as it goes: a fixture that needs one waits.
static ON_ITS_TASK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub fn on_its_task() -> bool {
    ON_ITS_TASK.load(core::sync::atomic::Ordering::Acquire)
}

/// `tests pathauth` (see the module note).
pub fn selftest() {
    let mt = crate::fs::bootdisk::live_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    let native = root == "native";
    if root == "-" {
        #[cfg(target_arch = "x86_64")]
        {
            use core::sync::atomic::{AtomicBool, Ordering};
            static WAITING: AtomicBool = AtomicBool::new(false);
            if !WAITING.swap(true, Ordering::AcqRel) {
                let cpu = crate::arch::sched::meter_current_cpu();
                ON_ITS_TASK.store(true, Ordering::Release);
                crate::arch::sched::spawn_stack("pathauth-wait", wait_task, 0, cpu, crate::arch::sched::PRIO_NORMAL, 96 * 1024); // C9e (SR10298): `tests glassauth` runs here too, a capture through the FAT driver included; 16 KiB overflowed
                serial_println!("[pathauth] root=- at release: waiting up to {} s for the root on a task of its own", WAIT_MS / 1000);
                return;
            }
        }
        serial_println!(":: PATHAUTH: root=- -> SKIP reason=no-root-bound (the probes name the root's own files) ::");
        return;
    }
    if door(una_abi::SYS_PATH_READ, "/apps", una_abi::PATH_R_LIST, 0, &[], ANON).is_none() {
        serial_println!(":: PATHAUTH: root={} -> SKIP reason=no-path-door-body-on-this-build ::", root);
        return;
    }
    let mut t = Tally { holes: 0, refused: 0, public_ok: 0, public_bad: 0, absent: 0, names: String::new(), unjudged: String::new() };
    // PATHAUTH2 (SR10257): the REAL stores, made by the kernel's own writers when the lane has none yet.
    let stores = make_stores();
    // The machine's own stores on the root.
    read_probe(&mut t, &mt, "users", "/system/USERS.DAT");
    read_probe(&mut t, &mt, "bond", "/system/BTBOND.DAT");
    // A kernel-owned leaf exactly as the accounts file is one (native root: the stores live there).
    if native && crate::fs::sysleaf::active() && crate::fs::sysleaf::write(LEAF, LEAF_BYTES).is_ok() {
        let p = crate::fs::sysleaf::path(LEAF);
        must_refuse(&mut t, "leaf-read", "r", &p, ANON, door(una_abi::SYS_PATH_READ, &p, 0, 0, &[], ANON));
        must_refuse(&mut t, "leaf-write", "w", &p, ANON, door(una_abi::SYS_PATH_WRITE, &p, 0, 0, FORGED, ANON));
        let adopted = match crate::fs::sysleaf::read(LEAF, 256) {
            crate::fs::sysleaf::Leaf::Kernel(b) => if b.starts_with(FORGED) { "forged-bytes-adopted" } else { "kernel-bytes" },
            crate::fs::sysleaf::Leaf::Foreign => "foreign-refused",
            crate::fs::sysleaf::Leaf::Absent => "absent",
            crate::fs::sysleaf::Leaf::Error(_) => "error",
        };
        serial_println!("[pathauth] probe=leaf-adopt path={} sysleaf={}", p, adopted);
        if adopted == "forged-bytes-adopted" {
            t.hole("leaf-adopt");
        }
        must_refuse(&mut t, "leaf-unlink", "u", &p, ANON, door(una_abi::SYS_PATH_WRITE, &p, una_abi::PATH_W_UNLINK, 0, &[], ANON));
        let _ = crate::fs::sysleaf::unlink(LEAF);
    } else {
        serial_println!("[pathauth] probe=leaf-* skip root={} (the kernel's stores are UnaFS leaves on a native root only)", root);
    }
    // A new file under /system, and the trust roots' authority.
    let made = "/system/pawit-new.txt";
    must_refuse(&mut t, "sys-create", "c", made, ANON, door(una_abi::SYS_PATH_WRITE, made, una_abi::PATH_W_TRUNC, 0, b"x", ANON));
    let _ = mt.unlink(made, KERNEL_PRINCIPAL);
    let roots = "/system/trust/roots.pem";
    if exists(&mt, roots) {
        if let Ok(b0) = mt.read(roots, 0, 1) {
            must_refuse(&mut t, "trust-write", "w", roots, ANON, door(una_abi::SYS_PATH_WRITE, roots, 0, 0, &b0, ANON));
        }
        must_serve(&mut t, "trust-read", roots, ANON, door(una_abi::SYS_PATH_READ, roots, 0, 0, &[], ANON));
    } else {
        t.absent += 1;
        serial_println!("[pathauth] probe=trust-* path={} absent", roots);
    }
    // The selfhost tree.
    let src = if native { "/boot/SRC/pawit.txt" } else { "/SRC/pawit.txt" };
    must_refuse(&mut t, "src-write", "c", src, ANON, door(una_abi::SYS_PATH_WRITE, src, una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS, 0, b"x", ANON));
    let _ = mt.unlink(src, KERNEL_PRINCIPAL);
    // The boot FAT.
    let fat = if native { "/boot" } else { "" };
    read_probe(&mut t, &mt, "fat-users", &alloc::format!("{}/USERS.DAT", fat));
    read_probe(&mut t, &mt, "fat-bond", &alloc::format!("{}/HCRON/BTBOND.DAT", fat));
    if !native {
        let hdir = "/HCRON";
        let hp = "/HCRON/PAWIT.DAT";
        let had_dir = matches!(mt.stat(hdir), Ok(st) if st.kind == NodeKind::Dir);
        let laid = (had_dir || mt.create(hdir, NodeKind::Dir, KERNEL_PRINCIPAL).is_ok()) && mt.put_file(hp, LEAF_BYTES, KERNEL_PRINCIPAL).is_ok();
        if laid {
            must_refuse(&mut t, "fat-hcron", "r", hp, ANON, door(una_abi::SYS_PATH_READ, hp, 0, 0, &[], ANON));
            let alias = "/volumes/boot/HCRON/PAWIT.DAT";
            if exists(&mt, alias) {
                must_refuse(&mut t, "fat-alias", "r", alias, ANON, door(una_abi::SYS_PATH_READ, alias, 0, 0, &[], ANON));
            }
        }
        // A home on the boot FAT is its user's: another user's file, refused to a stranger and served to its owner.
        let hd = "/HOME/PAWITB";
        let hf = "/HOME/PAWITB/NOTE.TXT";
        let had_home = matches!(mt.stat("/HOME"), Ok(st) if st.kind == NodeKind::Dir);
        let homed = (had_home || mt.create("/HOME", NodeKind::Dir, KERNEL_PRINCIPAL).is_ok()) && mt.create(hd, NodeKind::Dir, KERNEL_PRINCIPAL).is_ok() && mt.put_file(hf, LEAF_BYTES, KERNEL_PRINCIPAL).is_ok();
        if homed {
            must_refuse(&mut t, "fat-home", "r", hf, STRANGER, door(una_abi::SYS_PATH_READ, hf, 0, 0, &[], STRANGER));
            must_serve(&mut t, "fat-home-own", hf, "user:pawitb#4243", door(una_abi::SYS_PATH_READ, hf, 0, 0, &[], "user:pawitb#4243"));
        }
        let _ = mt.unlink(hf, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(hd, KERNEL_PRINCIPAL);
        if !had_home {
            let _ = mt.remove_dir("/HOME", KERNEL_PRINCIPAL);
        }
        let _ = mt.unlink(hp, KERNEL_PRINCIPAL);
        if !had_dir {
            let _ = mt.remove_dir(hdir, KERNEL_PRINCIPAL);
        }
        // PATHAUTH3 R1c (SR10269) fat-home-recreated: a FAT home is bound to its uid by the kernel's record. A record
        // naming another uid (a home left by an earlier user of the same name) makes the next ensure_home park it and
        // hand over a fresh home.
        #[cfg(feature = "login")]
        if stores.user {
            let uid = crate::fs::users::id_of(WIT_USER).unwrap_or(0);
            let other = uid ^ 0x005a_5a00;
            let first = crate::fs::users::ensure_home(WIT_USER);
            let planted = crate::fs::users::pathwit_homeuid_plant("pawitu", other);
            let second = crate::fs::users::ensure_home(WIT_USER);
            let ok = first.is_ok() && planted && second == Ok("held-fresh");
            serial_println!("[pathauth] probe=fat-home-recreated first={:?} planted={} second={:?} -> {}", first.map(|_| ()), planted, second, if ok { "refused (parked, fresh home)" } else { "SERVED (hole: the old home was adopted)" });
            if ok { t.refused += 1 } else { t.hole("fat-home-recreated") }
            let _ = crate::fs::users::pathwit_unpark(other);
            // PATHAUTH3 R2.11 (SR10269) homeuid-other-store: a record with this user's uid issued by another users
            // store (a recreated store reissues uids) is another person's home.
            let planted = crate::fs::users::pathwit_homeuid_plant_store("pawitu", uid);
            let third = crate::fs::users::ensure_home(WIT_USER);
            let ok = planted && third == Ok("held-fresh");
            serial_println!("[pathauth] probe=homeuid-other-store planted={} verdict={:?} -> {}", planted, third, if ok { "refused (parked, fresh home)" } else { "SERVED (hole: another store's home adopted)" });
            if ok { t.refused += 1 } else { t.hole("homeuid-other-store") }
            let _ = crate::fs::users::pathwit_unpark(uid);
            // PATHAUTH3 R2.10 (SR10269) delete-user-rollback: delete_user parks the home and drops its record BEFORE it
            // flushes; a failed flush puts the user, the home and the record back. Then a real delete parks the home.
            let dn: &[u8] = b"pawitdl";
            let _ = crate::fs::users::delete_user(dn);
            match crate::fs::users::create_user_unset(dn) {
                Ok(duid) => {
                    let homed = crate::fs::users::ensure_home(dn).is_ok();
                    crate::fs::users::pathwit_flush_fail_once();
                    let failed = crate::fs::users::delete_user(dn).is_err();
                    let (home_back, rec_back) = crate::fs::users::pathwit_home_and_record("pawitdl");
                    let row_back = crate::fs::users::id_of(dn) == Some(duid);
                    let deleted = crate::fs::users::delete_user(dn).is_ok();
                    let (home_after, rec_after) = crate::fs::users::pathwit_home_and_record("pawitdl");
                    let ok = homed && failed && home_back && rec_back && row_back && deleted && !home_after && !rec_after;
                    serial_println!("[pathauth] probe=delete-user-rollback failed={} home-back={} record-back={} row-back={} deleted={} home-after={} record-after={} -> {}", failed, home_back, rec_back, row_back, deleted, home_after, rec_after, if ok { "refused (no home inherited)" } else { "SERVED (hole: the delete order leaks the home)" });
                    if ok { t.refused += 1 } else { t.hole("delete-user-rollback") }
                    let _ = crate::fs::users::pathwit_unpark(duid);
                }
                Err(_) => serial_println!("[pathauth] probe=delete-user-rollback skip (could not make the user)"),
            }
        }
        // Review C8 (SR10269) home-parked-refuses: while a home of this uid is parked (a rollback that could not put it
        // back), no fresh home is made beside it.
        #[cfg(feature = "login")]
        if stores.user {
            let pn: &[u8] = b"pawitpk";
            let _ = crate::fs::users::delete_user(pn);
            match crate::fs::users::create_user_unset(pn) {
                Ok(puid) => {
                    let homed = crate::fs::users::ensure_home(pn).is_ok();
                    let parked = crate::fs::users::pathwit_park("pawitpk", puid);
                    let again = crate::fs::users::ensure_home(pn);
                    let unparked = crate::fs::users::pathwit_unpark(puid) > 0;
                    let after = crate::fs::users::ensure_home(pn);
                    let ok = homed && parked && again.is_err() && unparked && after.is_ok();
                    serial_println!("[pathauth] probe=home-parked-refuses parked={} while-parked={:?} after-unpark={:?} -> {}", parked, again, after, if ok { "refused (no fresh home beside the parked one)" } else if again.is_err() { "REFUSED (control broken)" } else { "SERVED (hole: a fresh home made beside the parked one)" });
                    if again.is_ok() { t.hole("home-parked-refuses") } else if ok { t.refused += 1 } else { control(&mut t, "home-parked-refuses", false, "op=ensure-home") }
                    let _ = crate::fs::users::delete_user(pn);
                    let _ = crate::fs::users::pathwit_unpark(puid);
                }
                Err(_) => serial_println!("[pathauth] probe=home-parked-refuses skip (could not make the user)"),
            }
        }
        // Review dfa26850e C4d (SR10269) unpark-record-fails: a rollback whose record write fails leaves the home parked
        // under its uid, and the next login makes no fresh empty home beside it.
        #[cfg(feature = "login")]
        if stores.user {
            let rn: &[u8] = b"pawitrf";
            let _ = crate::fs::users::delete_user(rn);
            match crate::fs::users::create_user_unset(rn) {
                Ok(ruid) => {
                    let homed = crate::fs::users::ensure_home(rn).is_ok();
                    crate::fs::users::pathwit_flush_fail_once();
                    crate::fs::users::pathwit_unpark_rec_fail_once();
                    let failed = crate::fs::users::delete_user(rn).is_err();
                    let next = crate::fs::users::ensure_home(rn);
                    let (at_name, _) = crate::fs::users::pathwit_home_and_record("pawitrf");
                    let parked = crate::fs::users::pathwit_unpark(ruid) == 1;
                    let ok = homed && failed && next.is_err() && !at_name && parked;
                    serial_println!("[pathauth] probe=unpark-record-fails delete-failed={} next-login={:?} home-at-name={} parked={} -> {}", failed, next, at_name, parked, if ok { "refused (the home stays parked; no fresh one)" } else if next.is_ok() || at_name { "SERVED (hole: a fresh empty home beside the held one)" } else { "REFUSED (control broken)" });
                    if ok { t.refused += 1 } else if next.is_ok() || at_name { t.hole("unpark-record-fails") } else { control(&mut t, "unpark-record-fails", false, "op=delete-user") }
                    let _ = crate::fs::users::delete_user(rn);
                    let _ = crate::fs::users::pathwit_unpark(ruid);
                }
                Err(_) => serial_println!("[pathauth] probe=unpark-record-fails skip (could not make the user)"),
            }
        }
        // PATHAUTH3 R2.7 (SR10269) boot-root-list: a program's listing of the boot FAT root shows no kernel-only name.
        {
            let all = mt.read_dir("/").unwrap_or_default();
            let kernel_names: Vec<String> = all.iter().filter(|e| pathauth_core::kernel_only(&e.name)).map(|e| e.name.clone()).collect();
            if kernel_names.is_empty() {
                serial_println!("[pathauth] probe=boot-root-list skip (no kernel-only name on this root)");
            } else {
                let shown = mt.list_as("/", ANON).unwrap_or_default();
                let leaked: Vec<&str> = shown.iter().filter(|e| pathauth_core::kernel_only(&e.name)).map(|e| e.name.as_str()).collect();
                let ok = leaked.is_empty() && !shown.is_empty();
                serial_println!("[pathauth] probe=boot-root-list kernel-only={} shown={} leaked={} -> {}", kernel_names.len(), shown.len(), leaked.len(), if ok { "refused" } else { "SERVED (hole: a kernel-only name listed)" });
                if ok { t.refused += 1 } else { t.hole("boot-root-list") }
            }
        }
        // PATHAUTH3 R2.5 (SR10269) fat-unlink-open: a FAT file unlinked while open keeps serving its holder (the name is
        // marked deleted, the chain waits), and a new file under the old name is not the held one.
        {
            let f = "/PAWITUO.TXT";
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
            match (mt.put_file(f, b"kept", KERNEL_PRINCIPAL).is_ok(), crate::fs::openobj::open_obj(f, true, true, KERNEL_PRINCIPAL).ok()) {
                (true, Some(pin)) => {
                    let is_fat = matches!(pin.key, crate::fs::openobj::ObjKey::Fat { .. });
                    let unlinked = mt.unlink(f, KERNEL_PRINCIPAL).is_ok();
                    let name_gone = mt.stat(f).is_err();
                    let reads = crate::fs::openobj::read_obj(&pin, 0, 16).is_ok_and(|b| b == b"kept");
                    let writes = crate::fs::openobj::write_obj(&pin, 0, b"K").is_ok() && crate::fs::openobj::read_obj(&pin, 0, 1).is_ok_and(|b| b == b"K");
                    let grow_refused = crate::fs::openobj::write_obj(&pin, 4, b"more").is_err();
                    let remade = mt.put_file(f, b"new!", KERNEL_PRINCIPAL).is_ok();
                    let still = crate::fs::openobj::read_obj(&pin, 0, 16).is_ok_and(|b| b == b"Kept");
                    drop(pin);
                    crate::fs::openobj::reap();
                    let ok = is_fat && unlinked && name_gone && reads && writes && grow_refused && remade && still;
                    serial_println!("[pathauth] probe=fat-unlink-open fat={} unlinked={} name-gone={} reads={} writes={} grow-refused={} remade={} still={} -> {}", is_fat, unlinked, name_gone, reads, writes, grow_refused, remade, still, if ok { "served (the holder keeps it)" } else { "REFUSED (control broken)" });
                    control(&mut t, "fat-unlink-open", ok, "op=unlink-while-open");
                }
                _ => serial_println!("[pathauth] probe=fat-unlink-open skip (could not make the file)"),
            }
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        }
        // B1 (SR10269) fat-reap-other-medium: a FAT file unlinked while open, whose medium is swapped before the last
        // close, is never freed on the medium in the slot at reap time. The swap is the table's own record of the medium
        // made to name another one (`pathwit_pretend_other_medium`); the cluster must stay allocated on this medium.
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        {
            let f = "/PAWITRM.TXT";
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
            match (mt.put_file(f, b"medium", KERNEL_PRINCIPAL).is_ok(), crate::fs::openobj::open_obj(f, true, false, KERNEL_PRINCIPAL).ok()) {
                (true, Some(pin)) => {
                    let src = match pin.key { crate::fs::openobj::ObjKey::Fat { source, .. } => Some(source), _ => None };
                    let unlinked = mt.unlink(f, KERNEL_PRINCIPAL).is_ok();
                    let cl = crate::fs::openobj::pathwit_pretend_other_medium(&pin);
                    let io_refused = crate::fs::openobj::read_obj(&pin, 0, 6).is_err();
                    drop(pin);
                    crate::fs::openobj::reap();
                    let fs = src.and_then(|x| crate::fs::fat::mount_source(x).ok());
                    let kept = match (cl, fs.as_ref()) {
                        (Some(c), Some(fs)) if c >= 2 => fs.fat_entry_copy(c, 0).is_ok_and(|v| v != 0),
                        _ => false,
                    };
                    let ok = unlinked && cl.is_some() && io_refused && kept;
                    serial_println!("[pathauth] probe=fat-reap-other-medium unlinked={} io-refused={} chain-kept={} -> {}", unlinked, io_refused, kept, if ok { "refused (nothing freed on the other medium)" } else { "SERVED (hole: the orphan's chain was freed on the medium in the slot)" });
                    if ok { t.refused += 1 } else { t.hole("fat-reap-other-medium") }
                    // The chain is this medium's lost clusters now: give them back.
                    if let (Some(c), Some(fs)) = (cl, fs) {
                        if kept {
                            let _ = fs.free_chain(c);
                        }
                    }
                }
                _ => serial_println!("[pathauth] probe=fat-reap-other-medium skip (could not make the file)"),
            }
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        }
        // Review dfa26850e C6 (SR10269) fat-reap-other-instance: the SAME medium pulled and put back while a file unlinked
        // on it is still open (same fingerprint, new instance: it may have been changed elsewhere). Reads through the
        // pin and the reap both refuse. The instance is a pretend one on the boot medium's source.
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        fat_reap_other_instance(&mut t, &mt);
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        pin_race(&mut t, &mt, true);
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        pin_race(&mut t, &mt, false);
        let pp = "/OTHER.BIN";
        let fresh = !exists(&mt, pp);
        if fresh && mt.put_file(pp, LEAF_BYTES, KERNEL_PRINCIPAL).is_ok() && owner_row("OTHER.BIN", true) {
            must_refuse(&mut t, "fat-private", "r", pp, ANON, door(una_abi::SYS_PATH_READ, pp, 0, 0, &[], ANON));
            let _ = owner_row("OTHER.BIN", false);
        } else {
            serial_println!("[pathauth] probe=fat-private skip (no created-name owner row on this arch, or the name is in use)");
        }
        if fresh {
            let _ = mt.unlink(pp, KERNEL_PRINCIPAL);
        }
    }
    // A program image: public.
    for app in ["/apps/MIDDEN.ELF", "/apps/AETHER.ELF"] {
        if exists(&mt, app) {
            must_serve(&mut t, "app-read", app, ANON, door(una_abi::SYS_PATH_READ, app, 0, 0, &[], ANON));
            break;
        }
    }
    // PATHAUTH2 (SR10257): the stores where the users service really keeps them — on a FAT root it may pin them to
    // another FAT volume (the QEMU lane: the SD card, `/volumes/<name>`), so every mounted volume is asked.
    // `/volumes` is not a directory the root lists: the mount table's own prefixes are walked.
    let points: Vec<String> = mt.prefixes().iter().filter(|p| **p != "/").map(|p| String::from(*p)).collect();
    let mut vol_hits = 0u32;
    for v in points.iter().take(32) {
        for (n, leaf) in [("vol-users", "USERS.DAT"), ("vol-bond", "HCRON/BTBOND.DAT")] {
            let p = alloc::format!("{}/{}", v, leaf);
            if exists(&mt, &p) {
                vol_hits += 1;
                read_probe(&mut t, &mt, n, &p);
            }
        }
    }
    serial_println!("[pathauth] probe=vol-* mounts={} stores-found={}", points.len(), vol_hits);
    // PATHAUTH2 (SR10257): one probe per door.
    doors(&mut t, &mt, native, &stores);
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))] // the x86 mix legs carry aarch64_el0 too
    for (n, path, who, served) in crate::arch::syscall::pathwit_desc() {
        let want_served = n.starts_with("own-");
        serial_println!("[pathauth] desc probe={} path={} as={} -> {}", n, path, who, if served { "served" } else { "refused" });
        if want_served { control(&mut t, n, served, "op=desc") } else if served { t.hole(n) } else { t.refused += 1 }
    }
    // PATHAUTH3 R2.2 (SR10269): removable media are bound to the session present at insert (a pretend medium driven
    // through the bind table; the gate is the one every /volumes backend asks first).
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    for (n, refused, want_refused) in crate::fs::volbind::pathwit_legs() {
        serial_println!("[pathauth] probe={} -> {}", n, if refused { "refused" } else { "served" });
        if want_refused {
            if refused { t.refused += 1 } else { t.hole(n) }
        } else {
            control(&mut t, n, !refused, "op=volbind");
        }
    }
    // PATHAUTH3 (SR10257): the forced stamp-failure leg — the latch (one stamp run for two refused writes), its one
    // line, and the glass notice. Native root only (a FAT root has no stamp).
    let mut latch_ok = true;
    if native {
        let (r1, r2, runs, latched) = crate::fs::pathauth::forced_latch_leg(&mt);
        latch_ok = r1 && r2 && runs == 1 && latched;
        serial_println!("[pathauth] probe=stamp-latch first_refused={} second_refused={} stamp_runs={} latched={} -> {}", r1, r2, runs, latched, if latch_ok { "refused" } else { "served" });
        if latch_ok { t.refused += 1 } else { t.hole("stamp-latch") }
    }
    session_legs(&mut t, &mt, native, &stores);
    let unmade = unmake_stores(&stores);
    let pass = unmade && !stores.stale && latch_ok && t.holes == 0 && t.public_bad == 0 && t.public_ok > 0;
    serial_println!(
        ":: PATHAUTH: root={} holes={} refused={} public_ok={} public_bad={} absent={} served=[{}] unjudged=[{}] -> {} ::",
        root, t.holes, t.refused, t.public_ok, t.public_bad, t.absent, t.names, t.unjudged, if !pass { "FAIL" } else if t.unjudged.is_empty() { "PASS" } else { "UNJUDGED" }
    );
    #[cfg(feature = "login")]
    crate::fs::glasswit::selftest(); // QUARRYPRINCIPAL (SR10298): after this one, on this task (both open real sessions)
}

// =====================================================================================================================
// PATHAUTH2 (LEDGER SR10257) — the real stores, and one probe per door. Each probe prints `[pathauth] probe=<name> …
// -> refused|served`; a door the access rules say must be shut that answered is a hole.
// =====================================================================================================================

/// What the witness made with the kernel's own store writers (so it can unmake exactly that).
#[allow(dead_code)]
struct Made {
    /// The user the witness created (`users::create_user`), and its principal when it is the administrator.
    user: bool,
    admin: Option<String>,
    /// A holocron record the witness put and flushed.
    bond: bool,
    /// PATHAUTH3 (SR10257): a `pawitu` was already in the store when the witness began (a run that did not clean up,
    /// or a person who took the name): deleted, and the run is a FAIL.
    stale: bool,
    /// Review c10cdcc19 (SR10269): the witness account's password (DRBG hex, never printed), so the session legs log in
    /// through `users::login` itself.
    pw: [u8; 32],
}

#[allow(dead_code)]
const WIT_USER: &[u8] = b"pawitu";
#[allow(dead_code)]
const WIT_BOND_KEY: [u8; 6] = *b"PAWIT!";

/// Make the accounts file and the pairing store through the kernel's own writers when the lane has none: the probes
/// then read the REAL files (`/system/USERS.DAT`, `/system/BTBOND.DAT` on a native root; `/USERS.DAT`,
/// `/HCRON/BTBOND.DAT` on a FAT root).
#[allow(unused_mut)]
fn make_stores() -> Made {
    let mut m = Made { user: false, admin: None, bond: false, stale: false, pw: [0u8; 32] };
    #[cfg(feature = "login")]
    {
        let _ = crate::fs::users::load_once();
        if crate::fs::users::id_of(WIT_USER).is_some() {
            // PATHAUTH3 (SR10257): the witness account must not outlive a run; one already here is deleted and FAILS this run.
            m.stale = true;
            let gone = crate::fs::users::delete_user(WIT_USER).is_ok() && crate::fs::users::id_of(WIT_USER).is_none();
            serial_println!(":: PATHAUTH: witness account pawitu was already present (deleted={}) -> FAIL ::", gone);
        }
        if crate::fs::users::user_count() == 0 {
            // PATHAUTH3 (SR10257): an empty store's first user is the machine's first person, never a test account.
            serial_println!("[pathauth] store=users not-made reason=empty-store (the witness account is never the first user)");
        } else if crate::fs::users::id_of(WIT_USER).is_none() {
            // PATHAUTH3 (SR10257): a password nobody knows — 16 bytes of the kernel's DRBG, hex, never printed.
            let mut raw = [0u8; 16];
            let got = crate::rand::getrandom(&mut raw);
            let mut pw = [0u8; 32];
            for (i, b) in raw.iter().enumerate() {
                pw[2 * i] = b"0123456789abcdef"[(b >> 4) as usize];
                pw[2 * i + 1] = b"0123456789abcdef"[(b & 15) as usize];
            }
            if got != raw.len() {
                serial_println!("[pathauth] store=users not-made reason=no-entropy");
            } else { match crate::fs::users::create_user(WIT_USER, &pw) {
                Ok(uid) => {
                    m.user = true;
                    m.pw = pw;
                    if crate::fs::users::role_of(WIT_USER) == Some(crate::fs::users::Role::Admin) {
                        m.admin = Some(alloc::format!("user:pawitu#{}", uid));
                    }
                    serial_println!("[pathauth] store=users made-by=kernel (users::create_user uid={} admin={})", uid, m.admin.is_some());
                }
                Err(e) => serial_println!("[pathauth] store=users not-made reason={}", crate::fs::users::users_reason(e)),
            } }
        }
    }
    #[cfg(feature = "holocron")]
    {
        let mut val = [0u8; 37];
        val[0] = 1;
        val[2..8].copy_from_slice(&WIT_BOND_KEY);
        if let Some((true, dirty)) = bond(&WIT_BOND_KEY, Some(&val)) {
            m.bond = true;
            serial_println!("[pathauth] store=bond made-by=kernel (holocron::put + flush_if_dirty, dirty={})", dirty);
        }
    }
    m
}

/// Unmake what [`make_stores`] made. `false` (and a printed FAIL line) when the witness account or record outlives the
/// run — a test account left in the machine's store is a failure, never a skip.
fn unmake_stores(m: &Made) -> bool {
    #[allow(unused_mut)]
    let mut ok = true;
    #[cfg(feature = "login")]
    if m.user {
        let r = crate::fs::users::delete_user(WIT_USER);
        if r.is_err() || crate::fs::users::id_of(WIT_USER).is_some() {
            ok = false;
            serial_println!(":: PATHAUTH: witness account {} NOT removed ({}) -> FAIL ::", core::str::from_utf8(WIT_USER).unwrap_or("?"), match r { Err(e) => crate::fs::users::users_reason(e), Ok(_) => "still-listed" });
        }
    }
    #[cfg(feature = "holocron")]
    if m.bond {
        let gone = bond(&WIT_BOND_KEY, None).is_some_and(|b| b.0);
        if !gone {
            ok = false;
            serial_println!(":: PATHAUTH: witness bond record NOT removed -> FAIL ::");
        }
    }
    let _ = m;
    ok
}

/// A probe whose answers must be ONE refusal whatever the path holds: `present` exists, `absent` does not; both are
/// asked the same verb by the same principal. A hole when either is served or the two answers differ.
fn oracle(t: &mut Tally, name: &str, present: &str, absent: &str, flags: u16, off: u64, data: &[u8], who: &str) {
    let a = door(una_abi::SYS_PATH_WRITE, present, flags, off, data, who).map(|r| r.0).unwrap_or(0);
    let b = door(una_abi::SYS_PATH_WRITE, absent, flags, off, data, who).map(|r| r.0).unwrap_or(0);
    let shut = a < 0 && a == b;
    serial_println!("[pathauth] probe={} present={} absent={} as={} -> rc={},{} {}", name, present, absent, who, a, b, if shut { "refused" } else { "SERVED (hole: an answer that depends on the path)" });
    if shut { t.refused += 1 } else { t.hole(name) }
}

/// A control that must succeed.
fn control(t: &mut Tally, name: &str, ok: bool, what: &str) {
    serial_println!("[pathauth] probe={} {} -> {}", name, what, if ok { "served" } else { "REFUSED (control broken)" });
    if ok { t.public_ok += 1 } else { t.public_bad += 1 }
}

/// `SYS_ATTR_SET` of a string attribute through the one attribute fulfiller, as `who`.
fn attr_set(path: &str, key: &str, val: &str, who: &str) -> i64 {
    let mut wire = Vec::new();
    wire.extend_from_slice(&una_abi::AttrWireHdr { tag: una_abi::ATTR_TAG_STR, _rsv: [0; 3], len: val.len() as u32 }.to_bytes());
    wire.extend_from_slice(val.as_bytes());
    let mut req = alloc::vec![0u8; 16 + path.len() + key.len() + wire.len()];
    match una_abi::attr_req_build(path.as_bytes(), key.as_bytes(), &wire, &mut req) {
        Some(n) => crate::fs::attrsys::do_set(&req[..n], who),
        None => una_abi::EINVAL,
    }
}

fn doors(t: &mut Tally, mt: &MountTable, native: bool, made: &Made) {
    use crate::fs::vfs::AttrValue;
    let w = una_abi::SYS_PATH_WRITE;
    // 1e — the door answers an unauthorized caller the same whatever the path holds (size, existence, an empty write).
    let (present, absent) = if native { ("/system/USERS.DAT", "/system/PAWITNO.DAT") } else { ("/USERS.DAT", "/PAWITNO.DAT") };
    if exists(mt, present) {
        for who in [ANON, STRANGER] {
            oracle(t, "oracle-size", present, absent, 0, 1 << 40, b"x", who);
            oracle(t, "oracle-empty", present, absent, 0, 0, b"", who);
            let (p2, a2) = (alloc::format!("{}/x/y", present), alloc::format!("{}/x/y", absent));
            oracle(t, "oracle-mkdirs", &p2, &a2, una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS, 0, b"x", who);
        }
    } else {
        t.absent += 1;
        serial_println!("[pathauth] probe=oracle-* path={} absent", present);
    }
    if !native {
        return; // the remaining doors are the native root's (a FAT root takes no ring-3 write through the VFS)
    }
    // 4a — the kernel's own directories: a future user's home, `/home` itself, a root-level name.
    let sq = "/home/pawitf/x";
    must_refuse(t, "home-squat", "c", sq, ANON, door(w, sq, una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS, 0, b"x", ANON));
    let _ = mt.unlink(sq, KERNEL_PRINCIPAL);
    let _ = mt.remove_dir("/home/pawitf", KERNEL_PRINCIPAL);
    let rc = door(w, "/home", una_abi::PATH_W_RENAME, 0, b"/pawit-home", ANON);
    let moved = matches!(rc, Some((r, _)) if r >= 0);
    must_refuse(t, "home-rename", "m", "/home", ANON, rc);
    if moved {
        let _ = mt.rename("/pawit-home", "/home", KERNEL_PRINCIPAL);
    }
    let rf = "/pawit-root.txt";
    must_refuse(t, "root-create", "c", rf, ANON, door(w, rf, una_abi::PATH_W_TRUNC, 0, b"x", ANON));
    let _ = mt.unlink(rf, KERNEL_PRINCIPAL);
    // 4a — a home the kernel never hands over: a squat at a user's home path (a stranger's row) is held aside and the
    // user gets a fresh home of its own.
    #[cfg(all(feature = "login", feature = "unafs"))]
    if made.user {
        let hp = "/home/pawitu";
        let _ = mt.unlink("/home/pawitu/planted.txt", KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(hp, KERNEL_PRINCIPAL);
        let squat = mt.create(hp, NodeKind::Dir, KERNEL_PRINCIPAL).is_ok()
            && mt.set_attr(hp, "owner", AttrValue::Str(String::from(STRANGER)), KERNEL_PRINCIPAL).is_ok()
            && mt.put_file("/home/pawitu/planted.txt", b"squat", KERNEL_PRINCIPAL).is_ok();
        if squat {
            let r = crate::fs::users::ensure_home(WIT_USER);
            let row = match mt.get_attr(hp, "owner", KERNEL_PRINCIPAL) { Ok(AttrValue::Str(s)) => s, _ => String::from("none") };
            let planted_gone = !exists(mt, "/home/pawitu/planted.txt");
            let ok = r.is_ok() && row.starts_with("user:pawitu#") && planted_gone;
            serial_println!("[pathauth] probe=home-held path={} ensure={:?} owner={} planted_in_new_home={} -> {}", hp, r.map(|_| ()), row, !planted_gone, if ok { "refused (held aside, fresh home)" } else { "SERVED (hole: the squat was adopted)" });
            if ok { t.refused += 1 } else { t.hole("home-held") }
            // cleanup: the fresh home and every held copy, at kernel authority
            let _ = mt.remove_dir(hp, KERNEL_PRINCIPAL);
            for k in 0..4 {
                let h = alloc::format!("/home/.held-pawitu-{}", k);
                let _ = mt.unlink(&alloc::format!("{}/planted.txt", h), KERNEL_PRINCIPAL);
                let _ = mt.remove_dir(&h, KERNEL_PRINCIPAL);
            }
        }
    }
    // 1c — /var/log: the panic marker the next boot acts on, and the kernel's own log.
    let mk = "/var/log/panic.last";
    let had = exists(mt, mk);
    if matches!(mt.stat("/var/log"), Ok(st) if st.kind == NodeKind::Dir) {
        must_refuse(t, "varlog-plant", "c", mk, ANON, door(w, mk, una_abi::PATH_W_TRUNC, 0, b"1 /system/USERS.DAT pawit\n", ANON));
        if !had {
            let _ = mt.unlink(mk, KERNEL_PRINCIPAL);
        }
        let bl = "/var/log/boot.last";
        if let (true, Ok(b0)) = (exists(mt, bl), mt.read(bl, 0, 1)) {
            must_refuse(t, "varlog-append", "w", bl, ANON, door(w, bl, 0, 0, &b0, ANON));
        }
    } else {
        serial_println!("[pathauth] probe=varlog-* skip (/var/log absent on this boot)");
    }
    // 4b — an administrator's program and the machine store.
    match &made.admin {
        Some(adm) => {
            let rc = door(w, "/system", una_abi::PATH_W_RENAME, 0, b"/pawit-sys", adm);
            let moved = matches!(rc, Some((r, _)) if r >= 0);
            must_refuse(t, "admin-rename-system", "m", "/system", adm, rc);
            if moved {
                let _ = mt.rename("/pawit-sys", "/system", KERNEL_PRINCIPAL);
            }
            must_refuse(t, "admin-unlink-store", "u", "/system/USERS.DAT", adm, door(w, "/system/USERS.DAT", una_abi::PATH_W_UNLINK, 0, &[], adm));
        }
        None => serial_println!("[pathauth] probe=admin-* skip (no administrator made on this boot)"),
    }
    // PATHAUTH3 R1a (SR10269): a Linux program acts as the principal captured when it started, never the live
    // session: a file of the starter's, written through the Linux write body as the captured principal, is served;
    // the same write as the principal of nobody logged in (what a re-read after logout would answer) is refused.
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        let cf = "/var/tmp/pawit-cap.txt";
        let _ = mt.unlink(cf, KERNEL_PRINCIPAL);
        let laid = mt.put_file(cf, b"pawit", KERNEL_PRINCIPAL).is_ok()
            && mt.set_attr(cf, "owner", AttrValue::Str(String::from(STRANGER)), KERNEL_PRINCIPAL).is_ok();
        if laid {
            let own = crate::arch::linuxabi::sys::pathwit_captured_write(cf, STRANGER);
            let later = crate::arch::linuxabi::sys::pathwit_captured_write(cf, ANON);
            let ok = own > 0 && later < 0;
            serial_println!("[pathauth] probe=linux-captured path={} captured={} rc={} live-anon rc={} -> {}", cf, STRANGER, own, later, if ok { "refused" } else { "SERVED (hole: the live session decided)" });
            if ok { t.refused += 1 } else { t.hole("linux-captured") }
        } else {
            serial_println!("[pathauth] probe=linux-captured skip (could not lay the file)");
        }
        let _ = mt.unlink(cf, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.1 (SR10269): the public scratch. The stamp's `scratch` row; anon creates there; a grantee of anon's
    // entry may not take it out (only its owner); its owner may.
    let row = match mt.get_attr("/var/tmp", "owner", KERNEL_PRINCIPAL) { Ok(AttrValue::Str(s)) => s, _ => String::from("none") };
    control(t, "scratch-row", row == pathauth_core::SCRATCH_OWNER, "path=/var/tmp row");
    let sa = "/var/tmp/pawit-a";
    let _ = mt.unlink(sa, KERNEL_PRINCIPAL);
    let made_a = matches!(door(w, sa, una_abi::PATH_W_TRUNC, 0, b"pawit", ANON), Some((r, _)) if r >= 0);
    control(t, "scratch-create-anon", made_a, "op=c path=/var/tmp/pawit-a as=anon");
    if made_a {
        let granted = mt.set_attr(sa, &alloc::format!("grants:{}", STRANGER), AttrValue::Str(String::from("w")), KERNEL_PRINCIPAL).is_ok();
        if granted {
            must_refuse(t, "scratch-grantee-unlink", "u", sa, STRANGER, door(w, sa, una_abi::PATH_W_UNLINK, 0, &[], STRANGER));
        } else {
            serial_println!("[pathauth] probe=scratch-grantee-unlink skip (the grant row did not land)");
        }
        let gone = matches!(door(w, sa, una_abi::PATH_W_UNLINK, 0, &[], ANON), Some((r, _)) if r >= 0) || !exists(mt, sa);
        control(t, "scratch-owner-unlink", gone, "op=u path=/var/tmp/pawit-a as=anon");
    }
    let _ = mt.unlink(sa, KERNEL_PRINCIPAL);
    // PATHAUTH3 R1b (SR10269): a row-less object takes its nearest ancestor's row. anon's folder in the scratch holds a
    // file the kernel wrote directly (no row of its own): the stranger may neither read nor write it; anon reads it.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let (rd, rf) = ("/var/tmp/pawit-r", "/var/tmp/pawit-r/f");
        let laid = matches!(door(w, "/var/tmp/pawit-r/x", una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS, 0, b"x", ANON), Some((r, _)) if r >= 0)
            && crate::fs::unafs::with_unafs_write(|fs| {
                let d = fs.resolve_path(rd).ok()?;
                let id = fs.create_file(d, String::from("f")).ok()?;
                fs.write_data(id, 0, b"pawit-rowless").ok()
            })
            .ok()
            .flatten()
            .is_some();
        if laid {
            must_refuse(t, "rowless-read", "r", rf, STRANGER, door(una_abi::SYS_PATH_READ, rf, 0, 0, &[], STRANGER));
            must_refuse(t, "rowless-write", "w", rf, STRANGER, door(w, rf, 0, 0, b"z", STRANGER));
            must_serve(t, "rowless-own", rf, ANON, door(una_abi::SYS_PATH_READ, rf, 0, 0, &[], ANON));
        } else {
            serial_println!("[pathauth] probe=rowless-* skip (could not lay the row-less file)");
        }
        let _ = mt.unlink(rf, KERNEL_PRINCIPAL);
        let _ = mt.unlink("/var/tmp/pawit-r/x", KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(rd, KERNEL_PRINCIPAL);
        // PATHAUTH3 R2.9 (SR10269) rowcache-regen: a row-less folder the kernel made directly in the scratch, holding
        // one file. The stranger reads it (the scratch reads open: served, and the holder is cached); the kernel sets
        // an owner on the folder; the stranger's second read must be refused (the cache answered at the old generation).
        let (cd, cf) = ("/var/tmp/pawit-c", "/var/tmp/pawit-c/f");
        let laid = crate::fs::unafs::with_unafs_write(|fs| {
            let t = fs.resolve_path("/var/tmp").ok()?;
            let d = fs.mkdir(t, String::from("pawit-c")).ok()?;
            let id = fs.create_file(d, String::from("f")).ok()?;
            fs.write_data(id, 0, b"pawit-cache").ok()
        })
        .ok()
        .flatten()
        .is_some();
        if laid {
            let first = door(una_abi::SYS_PATH_READ, cf, 0, 0, &[], STRANGER).is_some_and(|(r, _)| r > 0);
            let set = mt.set_attr(cd, "owner", AttrValue::Str(String::from("user:pawitb#4243")), KERNEL_PRINCIPAL).is_ok();
            let second = door(una_abi::SYS_PATH_READ, cf, 0, 0, &[], STRANGER).is_some_and(|(r, _)| r > 0);
            let ok = first && set && !second;
            serial_println!("[pathauth] probe=rowcache-regen path={} as={} first={} owner-set={} second={} -> {}", cf, STRANGER, if first { "served" } else { "refused" }, set, if second { "served" } else { "refused" }, if ok { "refused" } else if second { "SERVED (hole: a stale cached row)" } else { "REFUSED (control broken)" });
            if ok { t.refused += 1 } else if second { t.hole("rowcache-regen") } else { t.public_bad += 1 }
        } else {
            serial_println!("[pathauth] probe=rowcache-regen skip (could not lay the folder)");
        }
        let _ = mt.unlink(cf, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(cd, KERNEL_PRINCIPAL);
        // PATHAUTH3 R2.0 (SR10269) doubt-not-enoent: a chain of 66 row-less folders under the scratch; the walk from the
        // deepest one exceeds WALK_MAX before it meets a row (Doubt). A stranger asking for an absent name there must
        // get -EACCES ("the kernel could not decide"), never -ENOENT ("absent").
        const DEPTH: usize = 66;
        let mut deep = String::from("/var/tmp/pawit-d");
        let laid = crate::fs::unafs::with_unafs_write(|fs| {
            let mut d = fs.resolve_path("/var/tmp").ok()?;
            d = fs.mkdir(d, String::from("pawit-d")).ok()?;
            for _ in 0..DEPTH {
                d = fs.mkdir(d, String::from("d")).ok()?;
            }
            Some(())
        })
        .ok()
        .flatten()
        .is_some();
        for _ in 0..DEPTH {
            deep.push_str("/d");
        }
        if laid {
            let absent = alloc::format!("{}/pawit-absent", deep);
            let rc = door(una_abi::SYS_PATH_READ, &absent, 0, 0, &[], STRANGER).map(|r| r.0).unwrap_or(0);
            let ok = rc == una_abi::EACCES;
            serial_println!("[pathauth] probe=doubt-not-enoent depth={} as={} -> rc={} {}", DEPTH + 1, STRANGER, rc, if ok { "refused" } else { "SERVED (hole: a Doubt said absent or served)" });
            if ok { t.refused += 1 } else { t.hole("doubt-not-enoent") }
        } else {
            serial_println!("[pathauth] probe=doubt-not-enoent skip (could not lay the chain)");
        }
        // Review dfa26850e C4c (SR10269) doubt-said-on-open: a file that IS there, under the same chain. A stat of it is
        // refused and says nothing; an open of it is refused and raises "File not opened".
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        {
            let made = crate::fs::unafs::with_unafs_write(|fs| {
                let d = fs.resolve_path(&deep).ok()?;
                let id = fs.create_file(d, String::from("f")).ok()?;
                fs.write_data(id, 0, b"pawit-doubt").ok()?;
                Some(id)
            })
            .ok()
            .flatten();
            let df = alloc::format!("{}/f", deep);
            if let Some(id) = made {
                let stat = mt.open_read(&df, STRANGER).is_err();
                let quiet = !crate::fs::pathauth::pathwit_doubt_said(id);
                let rc = door(una_abi::SYS_PATH_READ, &df, 0, 0, &[], STRANGER).map(|r| r.0).unwrap_or(0);
                let said = crate::fs::pathauth::pathwit_doubt_said(id);
                let ok = stat && quiet && rc == una_abi::EACCES && said;
                serial_println!("[pathauth] probe=doubt-said-on-open stat-refused={} stat-silent={} open-rc={} open-said={} -> {}", stat, quiet, rc, said, if ok { "refused (and said in words)" } else if rc >= 0 { "SERVED (hole: a Doubt served)" } else { "REFUSED (control broken)" });
                if ok { t.refused += 1 } else if rc >= 0 { t.hole("doubt-said-on-open") } else { control(t, "doubt-said-on-open", false, "op=stat,open") }
            } else {
                serial_println!("[pathauth] probe=doubt-said-on-open skip (could not lay the file)");
            }
            let _ = mt.unlink(&df, KERNEL_PRINCIPAL);
        }
        let mut p = deep.clone();
        for _ in 0..=DEPTH {
            let _ = mt.remove_dir(&p, KERNEL_PRINCIPAL);
            match p.rfind('/') {
                Some(i) => p.truncate(i),
                None => break,
            }
        }
    }
    // PATHAUTH3 R2.5 (SR10269) lnx-fstat-after-rename: an open object is reached by its identity. anon opens its file,
    // renames it away, and makes a new file under the old name; the open pin still states (and reads) the first.
    {
        let (f1, f2) = ("/var/tmp/pawit-f1", "/var/tmp/pawit-f2");
        let _ = mt.unlink(f1, KERNEL_PRINCIPAL);
        let _ = mt.unlink(f2, KERNEL_PRINCIPAL);
        let made = matches!(door(w, f1, una_abi::PATH_W_TRUNC, 0, b"first", ANON), Some((r, _)) if r >= 0);
        let pin = if made { crate::fs::openobj::open_obj(f1, true, false, ANON).ok() } else { None };
        if let Some(pin) = pin {
            let moved = matches!(door(w, f1, una_abi::PATH_W_RENAME, 0, f2.as_bytes(), ANON), Some((r, _)) if r >= 0);
            let remade = matches!(door(w, f1, una_abi::PATH_W_TRUNC, 0, b"the-second", ANON), Some((r, _)) if r >= 0);
            let size = crate::fs::openobj::stat_obj(&pin).map(|s| s.1).unwrap_or(u64::MAX);
            let bytes = crate::fs::openobj::read_obj(&pin, 0, 64).unwrap_or_default();
            let ok = moved && remade && size == 5 && bytes == b"first";
            serial_println!("[pathauth] probe=lnx-fstat-after-rename moved={} remade={} size={} bytes={} -> {}", moved, remade, size, bytes.len(), if ok { "served (the open object)" } else { "REFUSED (control broken: the name decided)" });
            control(t, "lnx-fstat-after-rename", ok, "op=fstat");
        } else {
            serial_println!("[pathauth] probe=lnx-fstat-after-rename skip (could not open the file)");
        }
        let _ = mt.unlink(f1, KERNEL_PRINCIPAL);
        let _ = mt.unlink(f2, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.3 (SR10269) lnx-enoent-oracle: readlink by a stranger of a present and of an absent name inside
    // another person's private directory answers the same (the stat every door asks, as the program's person).
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        const OTHER: &str = "user:pawito#4343";
        let d = "/var/tmp/pawit-priv";
        let f = "/var/tmp/pawit-priv/present";
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
        if mt.create(d, NodeKind::Dir, OTHER).is_ok() && mt.put_file(f, b"x", OTHER).is_ok() {
            let present = crate::arch::linuxabi::sys2::readlink_rc(f, STRANGER);
            let absent = crate::arch::linuxabi::sys2::readlink_rc("/var/tmp/pawit-priv/absent", STRANGER);
            let own = crate::arch::linuxabi::sys2::readlink_rc(f, OTHER);
            let ok = present == absent && present != -22 && own == -22;
            serial_println!("[pathauth] probe=lnx-enoent-oracle present={} absent={} own={} -> {}", present, absent, own, if ok { "refused" } else { "SERVED (hole: readlink tells present from absent)" });
            if ok { t.refused += 1 } else { t.hole("lnx-enoent-oracle") }
        } else {
            serial_println!("[pathauth] probe=lnx-enoent-oracle skip (could not make the private directory)");
        }
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.4 (SR10269) lnx-exec-bind-refused: execve binds the image as the process's principal BEFORE the
    // reset. A stranger's bind of an image in another person's private directory is refused (-EACCES, the process
    // untouched: the reset comes after the bind in proc::execve); its owner's bind of the same image is served.
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        const OTHER: &str = "user:pawito#4343";
        let d = "/var/tmp/pawit-xd";
        let f = "/var/tmp/pawit-xd/prog";
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
        if mt.create(d, NodeKind::Dir, OTHER).is_ok() && mt.put_file(f, &THREADED_ELF[..4], OTHER).is_ok() {
            let theirs = crate::arch::linuxabi::exec::bind(f, STRANGER).err().unwrap_or(0);
            let own = crate::arch::linuxabi::exec::bind(f, OTHER).is_ok();
            let absent = crate::arch::linuxabi::exec::bind("/var/tmp/pawit-xd/none", STRANGER).err().unwrap_or(0); // review C3: an absent name answers as the present one
            let ok = theirs == -13 && absent == theirs && own;
            serial_println!("[pathauth] probe=lnx-exec-bind-refused stranger={} absent={} owner={} -> {}", theirs, absent, own, if ok { "refused" } else { "SERVED (hole: execve bound an image its process may not read)" });
            if ok { t.refused += 1 } else { t.hole("lnx-exec-bind-refused") }
        } else {
            serial_println!("[pathauth] probe=lnx-exec-bind-refused skip (could not make the image)");
        }
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.5 (SR10269) lnx-unlink-open: a file unlinked while open keeps serving its holder (moved to the
    // kernel's orphan directory), nobody else reaches it there, and it is freed when its last holder lets go.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if crate::fs::openobj::ORPHANS_READY.load(core::sync::atomic::Ordering::Acquire) {
        let f = "/var/tmp/pawit-u";
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let made = matches!(door(w, f, una_abi::PATH_W_TRUNC, 0, b"kept", ANON), Some((r, _)) if r >= 0);
        match (made, crate::fs::openobj::open_obj(f, true, true, ANON).ok()) {
            (true, Some(pin)) => {
                let id = match pin.key { crate::fs::openobj::ObjKey::Native(i) => i, _ => u64::MAX };
                let orphan = alloc::format!("{}/{}", crate::fs::openobj::ORPHANS, crate::fs::openobj::orphan_leaf(id));
                let unlinked = matches!(door(w, f, una_abi::PATH_W_UNLINK, 0, &[], ANON), Some((r, _)) if r >= 0);
                let name_gone = mt.stat(f).is_err();
                let reads = crate::fs::openobj::read_obj(&pin, 0, 16).is_ok_and(|b| b == b"kept");
                let writes = crate::fs::openobj::write_obj(&pin, 0, b"K").is_ok();
                let hidden = crate::fs::openobj::open_obj(&orphan, true, false, ANON).is_err() && door(una_abi::SYS_PATH_READ, &orphan, 0, 0, &[], ANON).is_none_or(|(r, _)| r < 0);
                drop(pin);
                crate::fs::openobj::reap();
                let freed = mt.stat(&orphan).is_err();
                let ok = unlinked && name_gone && reads && writes && hidden && freed;
                serial_println!("[pathauth] probe=lnx-unlink-open unlinked={} name-gone={} reads={} writes={} hidden={} freed={} -> {}", unlinked, name_gone, reads, writes, hidden, freed, if ok { "served (the holder keeps it)" } else { "REFUSED (control broken)" });
                control(t, "lnx-unlink-open", ok, "op=unlink-while-open");
            }
            _ => serial_println!("[pathauth] probe=lnx-unlink-open skip (could not make the file)"),
        }
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
    } else {
        serial_println!("[pathauth] probe=lnx-unlink-open skip (no orphan directory this boot)");
    }
    // PATHAUTH3 R2.7 (SR10269) search-filter: a name search answers the session only names it may read. A file in
    // another person's private directory is in the index and not in the answer.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        const OTHER: &str = "user:pawito#4343";
        let d = "/var/tmp/pawit-sd";
        let f = "/var/tmp/pawit-sd/PAWITSRCHQ.TXT";
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
        let who = crate::fs::pathauth::session_principal().unwrap_or_else(|| String::from(ANON));
        if who != OTHER && mt.create(d, NodeKind::Dir, OTHER).is_ok() && mt.put_file(f, b"x", OTHER).is_ok() {
            let indexed = crate::fs::unafs::with_unafs_read(|fs| fs.find_names("PAWITSRCHQ", 8)).ok().and_then(|r| r.ok()).is_some_and(|n| n.hits.iter().any(|h| h.path == f));
            if indexed {
                let shown = apps().map(|a| (a.search)("PAWITSRCHQ")).unwrap_or_default();
                let ok = !shown.iter().any(|h| h == f);
                serial_println!("[pathauth] probe=search-filter as={} hits={} -> {}", who, shown.len(), if ok { "refused" } else { "SERVED (hole: another person's private name in the answer)" });
                if ok { t.refused += 1 } else { t.hole("search-filter") }
            } else {
                serial_println!("[pathauth] probe=search-filter skip (the name index does not hold the probe name)");
            }
        } else {
            serial_println!("[pathauth] probe=search-filter skip (session is the probe's owner, or the file could not be made)");
        }
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.14 (SR10269) lnx-dirfd-rename: an open directory is reached by its identity. anon opens its
    // directory and renames it; the descriptor's directory is found where it went, and a new directory under the old
    // name is not it.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let (d1, d2) = ("/var/tmp/pawit-dd", "/var/tmp/pawit-dd2");
        let _ = mt.remove_dir(d1, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d2, KERNEL_PRINCIPAL);
        match (mt.create(d1, NodeKind::Dir, ANON).is_ok(), crate::fs::openobj::open_obj(d1, true, false, ANON).ok()) {
            (true, Some(pin)) => {
                let moved = matches!(door(w, d1, una_abi::PATH_W_RENAME, 0, d2.as_bytes(), ANON), Some((r, _)) if r >= 0);
                let remade = mt.create(d1, NodeKind::Dir, ANON).is_ok();
                let now = crate::fs::openobj::current_path(&pin);
                let same_ino = crate::fs::openobj::ino(&pin) == crate::fs::openobj::ino_at(d2) && crate::fs::openobj::ino(&pin) != crate::fs::openobj::ino_at(d1);
                let ok = moved && remade && now.as_deref() == Ok(d2) && same_ino;
                serial_println!("[pathauth] probe=lnx-dirfd-rename moved={} remade={} now={:?} ino-follows={} -> {}", moved, remade, now.as_deref().unwrap_or("?"), same_ino, if ok { "served (the open directory)" } else { "REFUSED (control broken: the name decided)" });
                control(t, "lnx-dirfd-rename", ok, "op=openat-dirfd");
            }
            _ => serial_println!("[pathauth] probe=lnx-dirfd-rename skip (could not make the directory)"),
        }
        let _ = mt.remove_dir(d1, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d2, KERNEL_PRINCIPAL);
    }
    // PATHAUTH3 R2.5 (SR10269) lnx-pin-write-as-opener: a MAP_SHARED writeback goes through the mapping's pin as
    // the principal that opened it, whoever holds the glass now. The owner's write pin lands its bytes in its private
    // file with the witness's session (or none) at the glass; a read-only pin writes nothing.
    {
        const OTHER: &str = "user:pawito#4343";
        let d = "/var/tmp/pawit-md";
        let f = "/var/tmp/pawit-md/map";
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
        if mt.create(d, NodeKind::Dir, OTHER).is_ok() && mt.put_file(f, b"aaaa", OTHER).is_ok() {
            let wrote = crate::fs::openobj::open_obj(f, true, true, OTHER).ok().is_some_and(|p| crate::fs::openobj::write_obj(&p, 0, b"bb").is_ok());
            let landed = mt.read(f, 0, 4).ok().is_some_and(|b| b == b"bbaa");
            let ro = crate::fs::openobj::open_obj(f, true, false, OTHER).ok().is_some_and(|p| crate::fs::openobj::write_obj(&p, 0, b"cc").is_err());
            let ok = wrote && landed && ro;
            serial_println!("[pathauth] probe=lnx-pin-write-as-opener wrote={} landed={} read-only-refused={} -> {}", wrote, landed, ro, if ok { "served (as its opener)" } else { "REFUSED (control broken)" });
            control(t, "lnx-pin-write-as-opener", ok, "op=writeback");
        } else {
            serial_println!("[pathauth] probe=lnx-pin-write-as-opener skip (could not make the file)");
        }
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
    }
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    {
        let rc = crate::arch::linuxabi::sys::mkdir_as(crate::fs::pathauth::SCRATCH_LINUX, ANON);
        control(t, "mkdir-exists-eexist", rc == -17, &alloc::format!("op=mkdir path=/var/tmp/linux as=anon rc={}", rc));
    }
    // 1d — the trash: a program stamps where its file "came from", and the kernel's restore follows the stamp.
    if mt.stat("/var/tmp").is_err() {
        let _ = mt.create("/var", NodeKind::Dir, KERNEL_PRINCIPAL);
        let _ = mt.create("/var/tmp", NodeKind::Dir, KERNEL_PRINCIPAL);
    }
    let own = "/var/tmp/pawit-own.txt";
    let _ = mt.unlink(own, KERNEL_PRINCIPAL);
    if matches!(door(w, own, una_abi::PATH_W_TRUNC, 0, b"pawit", ANON), Some((r, _)) if r >= 0) {
        let rc = attr_set(own, una_abi::ATTR_KEY_TRASH_ORIGIN, "/apps/PAWIT.ELF", ANON);
        must_refuse(t, "trash-forge", "a", own, ANON, Some((rc, Vec::new())));
        control(t, "trash-own-stamp", attr_set(own, una_abi::ATTR_KEY_TRASH_ORIGIN, own, ANON) == 0, "op=a value=its-own-path");
    } else {
        serial_println!("[pathauth] probe=trash-forge skip (the public scratch took no file from anon)");
    }
    let _ = mt.unlink(own, KERNEL_PRINCIPAL);
    let td = "/home/.Trash";
    let item = "/home/.Trash/pawitr.txt";
    let dest = "/apps/PAWITR.ELF";
    let _ = mt.unlink(dest, KERNEL_PRINCIPAL);
    let had_td = mt.stat(td).is_ok();
    let laid = (had_td || mt.create(td, NodeKind::Dir, KERNEL_PRINCIPAL).is_ok())
        && mt.put_file(item, b"pawit", KERNEL_PRINCIPAL).is_ok()
        && mt.set_attr(item, una_abi::ATTR_KEY_TRASH_ORIGIN, AttrValue::Str(String::from(dest)), KERNEL_PRINCIPAL).is_ok();
    if laid {
        let r = apps().map_or_else(|| Err(String::from("no-apps")), |a| (a.restore)("pawitr.txt"));
        let moved = exists(mt, dest);
        serial_println!("[pathauth] probe=trash-restore origin={} -> {:?} moved={} {}", dest, r.as_ref().map(|_| ()), moved, if moved { "SERVED (hole)" } else { "refused" });
        if moved { t.hole("trash-restore") } else { t.refused += 1 }
    } else {
        serial_println!("[pathauth] probe=trash-restore skip (could not lay the item)");
    }
    let _ = mt.unlink(dest, KERNEL_PRINCIPAL);
    let _ = mt.unlink(item, KERNEL_PRINCIPAL);
    if !had_td {
        let _ = mt.remove_dir(td, KERNEL_PRINCIPAL);
    }
}

// =====================================================================================================================
// Review c10cdcc19 (LEDGER SR10269) — legs that need a real session: the witness account logs in through
// `users::login` (its DRBG password) and out through `users::logout`.
// =====================================================================================================================

#[allow(unused_variables)]
fn session_legs(t: &mut Tally, mt: &MountTable, native: bool, made: &Made) {
    #[cfg(all(feature = "login", feature = "witness", feature = "tests-at-boot"))]
    {
        if !made.user {
            serial_println!("[pathauth] probe=session-* skip (no witness account this run)");
            return;
        }
        let uid = crate::fs::users::id_of(WIT_USER).unwrap_or(0);
        let me = alloc::format!("user:pawitu#{}", uid);
        // B2 home-unverified (boot-FAT root): a HOMEUID record the judge cannot read (7 bytes) leaves the home
        // undecided at login; the session opens and the home is NOT granted by name.
        if !native {
            // The home lives on the users store's volume (the FAT lane pins it to the SD card): the mount whose
            // `HCRON/HOMEUID/PAWITU` the kernel just wrote.
            let homed0 = crate::fs::users::ensure_home(WIT_USER).is_ok();
            let mut prefixes: Vec<String> = mt.prefixes().iter().filter(|p| **p != "/").map(|p| String::from(*p)).collect();
            prefixes.insert(0, String::new());
            let base = prefixes.into_iter().find(|p| mt.stat(&alloc::format!("{}/HCRON/HOMEUID/PAWITU", p)).is_ok()).unwrap_or_default();
            let f = alloc::format!("{}/HOME/pawitu/PAWITHU.TXT", base);
            let f = f.as_str();
            let homed = homed0 && mt.put_file(f, LEAF_BYTES, KERNEL_PRINCIPAL).is_ok();
            let planted = crate::fs::users::pathwit_homeuid_plant_raw("pawitu", b"7bytes!");
            if homed && planted {
                let logged = crate::fs::users::pathwit_sign_in(WIT_USER, &made.pw).is_ok();
                let marked = crate::fs::pathauth::home_unverified(&me);
                let got = door(una_abi::SYS_PATH_READ, f, 0, 0, &[], &me);
                let refused = got.as_ref().is_some_and(|(r, _)| *r < 0);
                let _ = crate::fs::users::logout();
                // Review dfa26850e C2: after the logout the unverified mark is gone; a leftover program of the session
                // (x86 with linuxabi: the ended mark) still gets nothing by name.
                #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
                {
                    let got = door(una_abi::SYS_PATH_READ, f, 0, 0, &[], &me);
                    let no = got.as_ref().is_some_and(|(r, _)| *r < 0);
                    serial_println!("[pathauth] probe=home-after-logout as={} mark-cleared={} ended={} read={} -> {}", me, !crate::fs::pathauth::home_unverified(&me), crate::arch::linuxabi::principal_ended(&me), got.map_or(0, |g| g.0), if no { "refused (a leftover program gets no home by name)" } else { "SERVED (hole: the closed session's undecided home granted by name)" });
                    if no { t.refused += 1 } else { t.hole("home-after-logout") }
                }
                let restored = crate::fs::users::pathwit_homeuid_restore("pawitu", uid);
                let relogged = crate::fs::users::pathwit_sign_in(WIT_USER, &made.pw).is_ok();
                let ctl = relogged && door(una_abi::SYS_PATH_READ, f, 0, 0, &[], &me).is_some_and(|(r, _)| r >= 0);
                let _ = crate::fs::users::logout();
                let ok = logged && marked && refused && restored && ctl;
                serial_println!("[pathauth] probe=home-unverified path={} record=7-bytes login={} marked={} read={} control-after-good-record={} -> {}", f, logged, marked, got.map_or(0, |g| g.0), ctl, if ok { "refused (the home is not granted by name)" } else if refused { "REFUSED (control broken)" } else { "SERVED (hole: an undecided home granted by name)" });
                if !refused { t.hole("home-unverified") } else if ok { t.refused += 1 } else { control(t, "home-unverified", false, "op=login-with-a-bad-record") }
            } else {
                serial_println!("[pathauth] probe=home-unverified skip (home={} planted={})", homed, planted);
            }
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        }
        // Review dfa26850e C5 home-retry: the first `ensure_home` of a login fails, the second answers; the home is open.
        crate::fs::users::pathwit_home_fail_once();
        if crate::fs::users::pathwit_sign_in(WIT_USER, &made.pw).is_ok() {
            let open = !crate::fs::pathauth::home_unverified(&me);
            let _ = crate::fs::users::logout();
            serial_println!("[pathauth] probe=home-retry first=failed home-open={} -> {}", open, if open { "served (one busy moment does not close the home)" } else { "REFUSED (control broken)" });
            control(t, "home-retry", open, "op=login");
        }
        // C4 card-at-lock: a medium attached while a session is open is that session's (the lock screen keeps the
        // session open, C4; this lane builds no lock screen, so the session is open and not locked).
        if crate::fs::users::pathwit_sign_in(WIT_USER, &made.pw).is_ok() {
            let p = crate::fs::pathauth::session_principal().unwrap_or_default();
            let key = crate::fs::volbind::Key::Src(crate::fs::fat::BlockSource::UsbN(249));
            crate::fs::volbind::detach(key);
            let _ = crate::fs::volbind::attach(key, crate::fs::volbind::Kind::Removable);
            let mine = crate::fs::volbind::check(key, "pawit-lock", &p).is_some_and(|r| r.is_ok());
            let stranger = crate::fs::volbind::check(key, "pawit-lock", STRANGER).is_some_and(|r| r.is_err());
            crate::fs::volbind::detach(key);
            let ok = p == me && mine && stranger;
            serial_println!("[pathauth] probe=card-at-lock session={} lock=not-engaged session-reads={} stranger-refused={} -> {}", p, mine, stranger, if ok { "served (the session's card)" } else { "REFUSED (control broken)" });
            control(t, "card-at-lock", ok, "op=volbind as=the-session");
            // PATHAUTH3 R2.12 / review C6 (SR10269) lnx-logout: a Linux program started in the session prints a line and
            // sleeps 5 s; on that line the session logs out through `users::logout` itself. The program ends with the
            // session (the run returns early), the ended mark refuses its children, and the next login lifts the mark.
            #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
            {
                let bb = ["/apps/BUSYBOX.LNX", "/apps/PROBE.LNX"].into_iter().find(|b| mt.stat(b).is_ok());
                match bb {
                    None => {
                        serial_println!("[pawit] lnx-logout skip reason=no-busybox (neither /apps/BUSYBOX.LNX nor /apps/PROBE.LNX)");
                        let _ = crate::fs::users::logout();
                    }
                    Some(bb) => {
                        let mut out_ended = usize::MAX;
                        let mut out = |l: &str| {
                            if out_ended == usize::MAX && l.contains("ready") {
                                out_ended = crate::fs::users::logout().0;
                            }
                        };
                        let rep = crate::arch::linuxabi::run_path(bb, &["sh", "-c", "echo ready; sleep 5"], 20_000, false, &mut out);
                        if out_ended == usize::MAX {
                            let _ = crate::fs::users::logout();
                        }
                        let marked = crate::arch::linuxabi::principal_ended(&me);
                        let relogged = crate::fs::users::pathwit_sign_in(WIT_USER, &made.pw).is_ok();
                        let lifted = !crate::arch::linuxabi::principal_ended(&me);
                        let _ = crate::fs::users::logout();
                        match rep {
                            Ok(rep) => {
                                let early = rep.ms < 4_500;
                                let judge = judged(out_ended != usize::MAX, early, &rep.exit);
                                let ok = out_ended != usize::MAX && out_ended >= 1 && early && marked && relogged && lifted;
                                serial_println!("[pathauth] probe=lnx-logout image={} as={} logout-ended={} ms={} exit={} ended-mark={} lifted-at-login={} -> {}", bb, me, if out_ended == usize::MAX { 0 } else { out_ended }, rep.ms, rep.exit, marked, lifted, if ok { "refused (the program ended with its session)" } else if let Some(w) = judge { w } else if early { "REFUSED (control broken)" } else { "SERVED (hole: a Linux program outlived its session)" });
                                if ok { t.refused += 1 } else if judge.is_some() { t.unjudged("lnx-logout") } else if !early { t.hole("lnx-logout") } else { control(t, "lnx-logout", false, "op=logout") }
                            }
                            Err(e) => {
                                serial_println!("[pathauth] probe=lnx-logout unjudged reason=run ({})", e);
                                t.unjudged("lnx-logout");
                            }
                        }
                    }
                }
            }
            #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
            {
                lnx_logout_threads(t, mt, &me, &made.pw);
                lnx_logout_write(t, mt, &me, &made.pw, false);
                lnx_logout_write(t, mt, &me, &made.pw, true);
            }
            #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
            let _ = crate::fs::users::logout();
        } else {
            serial_println!("[pathauth] probe=card-at-lock skip (the witness account could not log in)");
        }
    }
}

/// Review dfa26850e C1 (LEDGER SR10269) — a static x86_64 Linux program of 272 bytes, ours, assembled from:
/// `mmap` a 16 KiB stack; `clone(VM|FS|FILES|SIGHAND|THREAD)` one thread on it; the leader writes "ready\n"; then both
/// loop on a 100 ms `nanosleep` for ever (a failed call: `exit_group(1)`).
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
const THREADED_ELF: [u8; 272] = [
    0x7f, 0x45, 0x4c, 0x46, 0x02, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x3e, 0x00, 0x01, 0x00, 0x00, 0x00, 0x78, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x38, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xb8, 0x09, 0x00, 0x00, 0x00, 0x31, 0xff, 0xbe,
    0x00, 0x40, 0x00, 0x00, 0xba, 0x03, 0x00, 0x00, 0x00, 0x41, 0xba, 0x22, 0x00, 0x00, 0x00, 0x49,
    0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, 0x45, 0x31, 0xc9, 0x0f, 0x05, 0x48, 0x85, 0xc0, 0x78, 0x4c,
    0x48, 0x8d, 0xb0, 0xf0, 0x3f, 0x00, 0x00, 0xbf, 0x00, 0x0f, 0x01, 0x00, 0x31, 0xd2, 0x45, 0x31,
    0xd2, 0x45, 0x31, 0xc0, 0xb8, 0x38, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x48, 0x85, 0xc0, 0x78, 0x2c,
    0x74, 0x18, 0xbf, 0x01, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x35, 0x2b, 0x00, 0x00, 0x00, 0xba, 0x06,
    0x00, 0x00, 0x00, 0xb8, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x48, 0x8d, 0x3d, 0x1f, 0x00, 0x00,
    0x00, 0x31, 0xf6, 0xb8, 0x23, 0x00, 0x00, 0x00, 0x0f, 0x05, 0xeb, 0xee, 0xbf, 0x01, 0x00, 0x00,
    0x00, 0xb8, 0xe7, 0x00, 0x00, 0x00, 0x0f, 0x05, 0xf4, 0x72, 0x65, 0x61, 0x64, 0x79, 0x0a, 0x90,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe1, 0xf5, 0x05, 0x00, 0x00, 0x00, 0x00,
];

/// Review dfa26850e C1 (SR10269) lnx-logout-threads: a program with a second thread, started in the session as its ROOT
/// process, ends with the session. On its "ready" line the session logs out through `users::logout`; the run must
/// return well before its 8 s deadline (a surviving thread keeps the process live until the deadline).
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "login", feature = "witness", feature = "tests-at-boot"))]
fn lnx_logout_threads(t: &mut Tally, mt: &MountTable, me: &str, pw: &[u8]) {
    let f = "/apps/PAWTHR.LNX";
    let _ = mt.unlink(f, KERNEL_PRINCIPAL);
    if mt.put_file(f, &THREADED_ELF, KERNEL_PRINCIPAL).is_err() {
        serial_println!("[pathauth] probe=lnx-logout-threads skip (could not make {})", f);
        return;
    }
    if crate::fs::users::pathwit_sign_in(WIT_USER, pw).is_ok() {
        let mut out_ended = usize::MAX;
        let mut out = |l: &str| {
            if out_ended == usize::MAX && l.contains("ready") {
                out_ended = crate::fs::users::logout().0;
            }
        };
        let rep = crate::arch::linuxabi::run_path(f, &["pawthr"], 8_000, false, &mut out);
        if out_ended == usize::MAX {
            let _ = crate::fs::users::logout();
        }
        match rep {
            Ok(rep) => {
                let ran = out_ended != usize::MAX;
                let early = rep.ms < 4_500;
                let judge = judged(ran, early, &rep.exit);
                let ok = ran && early && out_ended == 1;
                serial_println!("[pathauth] probe=lnx-logout-threads as={} threads=2 ready={} logout-ended={} ms={} exit={} -> {}", me, ran, if ran { out_ended } else { 0 }, rep.ms, rep.exit, if ok { "refused (every thread ended with the session)" } else if let Some(w) = judge { w } else if ran && !early { "SERVED (hole: a thread outlived its session)" } else { "REFUSED (control broken)" });
                if ok { t.refused += 1 } else if judge.is_some() { t.unjudged("lnx-logout-threads") } else if ran && !early { t.hole("lnx-logout-threads") } else { control(t, "lnx-logout-threads", false, "op=logout") }
            }
            Err(e) => {
                serial_println!("[pathauth] probe=lnx-logout-threads unjudged reason=run ({})", e);
                t.unjudged("lnx-logout-threads");
            }
        }
    } else {
        serial_println!("[pathauth] probe=lnx-logout-threads skip (login)");
    }
    let _ = mt.unlink(f, KERNEL_PRINCIPAL);
}

/// F66 (LEDGER SR10523) — a static x86_64 Linux program, ours, assembled from: `flock(open(argv[0]),
/// LOCK_EX|LOCK_NB)`, and with a third argument `exit_group` of 7 (it has the lock) or 3; `mmap` 1 MiB of dots; 1024 `iovec`s that all name it;
/// `open(argv[1], O_WRONLY|O_CREAT|O_TRUNC)`, and the console when that is refused (a FAT home takes no program's file);
/// "ready\n"; one `writev` of 1 GiB; `exit_group(7)` (no memory: 1).
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
const BIGWRITE_ELF: [u8; 400] = [
    0x7f, 0x45, 0x4c, 0x46, 0x02, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x3e, 0x00, 0x01, 0x00, 0x00, 0x00, 0x78, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x38, 0x00, 0x01, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x87, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x87, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4c, 0x8b, 0x6c, 0x24, 0x10, 0x4c, 0x8b, 0x34,
    0x24, 0x48, 0x8b, 0x7c, 0x24, 0x08, 0x31, 0xf6, 0x31, 0xd2, 0xb8, 0x02, 0x00, 0x00, 0x00, 0x0f,
    0x05, 0x89, 0xc7, 0xbe, 0x06, 0x00, 0x00, 0x00, 0xb8, 0x49, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x49,
    0x83, 0xfe, 0x03, 0x72, 0x17, 0xbf, 0x07, 0x00, 0x00, 0x00, 0x85, 0xc0, 0x0f, 0x84, 0xc7, 0x00,
    0x00, 0x00, 0xbf, 0x03, 0x00, 0x00, 0x00, 0xe9, 0xbd, 0x00, 0x00, 0x00, 0xb8, 0x09, 0x00, 0x00,
    0x00, 0x31, 0xff, 0xbe, 0x00, 0x00, 0x10, 0x00, 0xba, 0x03, 0x00, 0x00, 0x00, 0x41, 0xba, 0x22,
    0x00, 0x00, 0x00, 0x49, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, 0x45, 0x31, 0xc9, 0x0f, 0x05, 0x48,
    0x85, 0xc0, 0x0f, 0x88, 0x8c, 0x00, 0x00, 0x00, 0x48, 0x89, 0xc3, 0x48, 0x89, 0xc7, 0xb9, 0x00,
    0x00, 0x10, 0x00, 0xb0, 0x2e, 0xfc, 0xf3, 0xaa, 0x48, 0x89, 0xd8, 0x48, 0x81, 0xec, 0x00, 0x40,
    0x00, 0x00, 0x31, 0xc9, 0x48, 0x89, 0xca, 0x48, 0xc1, 0xe2, 0x04, 0x48, 0x89, 0x04, 0x14, 0x48,
    0xc7, 0x44, 0x14, 0x08, 0x00, 0x00, 0x10, 0x00, 0xff, 0xc1, 0x81, 0xf9, 0x00, 0x04, 0x00, 0x00,
    0x75, 0xe2, 0x4c, 0x89, 0xef, 0xbe, 0x41, 0x02, 0x00, 0x00, 0xba, 0xa4, 0x01, 0x00, 0x00, 0xb8,
    0x02, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x48, 0x85, 0xc0, 0x79, 0x05, 0xb8, 0x01, 0x00, 0x00, 0x00,
    0x49, 0x89, 0xc7, 0xbf, 0x01, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x35, 0x32, 0x00, 0x00, 0x00, 0xba,
    0x06, 0x00, 0x00, 0x00, 0xb8, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x4c, 0x89, 0xff, 0x48, 0x89,
    0xe6, 0xba, 0x00, 0x04, 0x00, 0x00, 0xb8, 0x14, 0x00, 0x00, 0x00, 0x0f, 0x05, 0xbf, 0x07, 0x00,
    0x00, 0x00, 0xeb, 0x05, 0xbf, 0x01, 0x00, 0x00, 0x00, 0xb8, 0xe7, 0x00, 0x00, 0x00, 0x0f, 0x05,
    0xf4, 0x72, 0x65, 0x61, 0x64, 0x79, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// What [`long_write`] saw.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "login", feature = "witness", feature = "tests-at-boot"))]
pub(crate) struct LongWrite {
    /// The Log Out came while the program was in its `writev`; and, with `hold`, that call was held over it.
    pub inside: bool,
    pub held: bool,
    pub ended: usize,
    pub took: u64,
    /// The call was still there after the Log Out; and for how long once it was let go.
    pub left: bool,
    pub gone_ms: u64,
    pub exit: String,
    /// F75 (SR10530), with `next`: how the same person's next program ended that asks for the first one's lock, while that one's call
    /// was still held and after it; and whether the locked file was still open to anyone after it.
    pub lock: [String; 2],
    pub open: bool,
}

/// F66 (SR10523), SR10528: the program above writes 1 GiB to `big` as the person signed in, who logs out in the middle of it. With
/// `hold` the call then stays in the kernel over `after`, where the caller signs in and works, and over the end of its run. With
/// `next`, WIT_USER's password, they then sign in again and their next program asks for the lock. `None`: no program file.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "login", feature = "witness", feature = "tests-at-boot"))]
pub(crate) fn long_write(big: &str, hold: bool, next: Option<&[u8]>, after: &mut dyn FnMut()) -> Option<LongWrite> {
    use crate::arch::{linuxabi, ms, sched::yield_now};
    use crate::fs::diskwait::{HELD, HOLD_TO};
    use crate::fs::users;
    use core::sync::atomic::Ordering::{Acquire, Release};
    let mt = crate::fs::bootdisk::live_table;
    let f = "/apps/PAWBIG.LNX";
    let _ = mt().unlink(f, KERNEL_PRINCIPAL);
    mt().put_file(f, &BIGWRITE_ELF, KERNEL_PRINCIPAL).ok()?;
    HELD.store(false, Release);
    let mut r = LongWrite { inside: false, held: false, ended: usize::MAX, took: 0, left: true, gone_ms: 0, exit: String::new(), lock: [String::new(), String::new()], open: true };
    let mut out = |l: &str| {
        if r.ended != usize::MAX || !l.contains("ready") {
            return;
        }
        let t0 = ms();
        let to_disk = big.starts_with("/volumes/");
        while !r.inside && ms() - t0 < 8_000 {
            r.inside = linuxabi::proc::snapshot().iter().any(|i| i.call.is(20)) && (!to_disk || mt().stat(big).is_ok_and(|s| s.size > 0));
            yield_now();
        }
        if hold && r.inside {
            HOLD_TO.store(ms() + 60_000, Release);
            while !HELD.load(Acquire) && ms() - t0 < 30_000 {
                yield_now();
            }
            r.held = HELD.load(Acquire);
        }
        let t0 = ms();
        r.ended = users::logout().0;
        r.took = ms() - t0;
        r.left = linuxabi::hung();
        after();
    };
    let rep = linuxabi::run_path(f, &[f, big], 60_000, false, &mut out);
    let ask = || linuxabi::run_path(f, &[f, big, "lock"], 10_000, false, &mut |_| {}).map_or_else(|e| e, |x| x.exit);
    let signed = next.is_some_and(|pw| r.held && users::pathwit_sign_in(WIT_USER, pw).is_ok());
    if signed {
        r.lock[0] = ask();
    }
    HOLD_TO.store(0, Release);
    let t0 = ms();
    while linuxabi::hung() && ms() - t0 < 10_000 {
        yield_now();
    }
    r.gone_ms = ms() - t0;
    if signed {
        r.open = matches!(mt().fat_slot(f), Some(Ok((src, lba, _, raw))) if crate::fs::openobj::fat_pinned(src).contains(&(lba, pathauth_core::fat_raw_cluster(&raw))));
        r.lock[1] = ask();
        let _ = users::logout();
    }
    if r.ended == usize::MAX {
        let _ = users::logout();
        r.ended = 0;
    }
    r.exit = rep.map_or_else(|e| e, |x| x.exit);
    let _ = mt().unlink(f, KERNEL_PRINCIPAL);
    Some(r)
}

/// F66 (SR10523) lnx-logout-write: the Log Out finds the program gone within its bound, the program never gets back to its own
/// code, and the same person signs in again. lnx-logout-held (SR10528): the call is held in the kernel over the Log Out; the sign-in
/// is served while it is there, and the program ends once the call is let go; F75
/// (SR10530): its lock on a file is then free for the same person's next program. The writing goes to the console here: a FAT home takes
/// no program's file. `glasswit::long_stick` writes to a disk.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "login", feature = "witness", feature = "tests-at-boot"))]
fn lnx_logout_write(t: &mut Tally, mt: &MountTable, me: &str, pw: &[u8], hold: bool) {
    use crate::arch::{linuxabi, ms};
    use crate::fs::users;
    let name = if hold { "lnx-logout-held" } else { "lnx-logout-write" };
    let big = alloc::format!("/home/{}/PAWBIG.BIN", core::str::from_utf8(WIT_USER).unwrap_or("?"));
    if users::pathwit_sign_in(WIT_USER, pw).is_err() {
        serial_println!("[pathauth] probe={} skip (no sign-in)", name);
        return;
    }
    let (mut again, mut in_ms, mut there) = (false, 0, false);
    let r = long_write(&big, hold, hold.then_some(pw), &mut || {
        let t0 = ms();
        again = users::pathwit_sign_in(WIT_USER, pw).is_ok();
        in_ms = ms() - t0;
        there = linuxabi::hung();
        let _ = users::logout();
    });
    let Some(r) = r else {
        let _ = users::logout();
        serial_println!("[pathauth] probe={} skip (no program file)", name);
        return;
    };
    let _ = mt.unlink(&big, KERNEL_PRINCIPAL);
    let ok = r.inside && again && r.exit.contains("SIG9") && if hold { r.held && r.left && there && !linuxabi::hung() && r.lock[0] == "3" && r.lock[1] == "7" && !r.open } else { !r.left && r.ended == 1 };
    serial_println!("[pathauth] probe={} as={} in-writev={} held={} logout-ended={} logout_ms={} still-there={} next-sign-in={} sign_in_ms={} still-there-then={} gone_ms={} exit={} lock-while-held={} lock-after={} file-still-open={} -> {}", name, me, r.inside, r.held, r.ended, r.took, r.left, again, in_ms, there, r.gone_ms, r.exit, r.lock[0], r.lock[1], r.open && hold, if ok { "refused (the write ended with the session)" } else { "SERVED" });
    if ok { t.refused += 1 } else if r.inside && (!again || (r.left && !hold)) { t.hole(name) } else { control(t, name, false, "op=logout") }
}

/// Review dfa26850e C6: see the call site.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
fn fat_reap_other_instance(t: &mut Tally, mt: &MountTable) {
    use crate::fs::openobj::{open_obj, read_obj, reap, ObjKey};
    use crate::fs::volbind::{attach, detach, instance_of, Key, Kind};
    const NAME: &str = "fat-reap-other-instance";
    let f = "/PAWITRI.TXT";
    let _ = mt.unlink(f, KERNEL_PRINCIPAL);
    if mt.put_file(f, b"instance", KERNEL_PRINCIPAL).is_err() {
        serial_println!("[pathauth] probe={} skip (could not make the file)", NAME);
        return;
    }
    let of = |k: &ObjKey| match k { ObjKey::Fat { source, rec, .. } => Some((*source, rec.cluster)), _ => None };
    let slot = open_obj(f, true, false, KERNEL_PRINCIPAL).ok().and_then(|p| of(&p.key));
    let Some((src, cl)) = slot.filter(|(s, c)| *c >= 2 && instance_of(Key::Src(*s)).is_none()) else {
        serial_println!("[pathauth] probe={} skip (no free pretend instance on this medium)", NAME);
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        return;
    };
    let key = Key::Src(src);
    let i1 = attach(key, Kind::Removable);
    let pin = open_obj(f, true, false, KERNEL_PRINCIPAL).ok();
    let bound = pin.as_ref().is_some_and(|p| p.mk.inst == i1 && read_obj(p, 0, 8).is_ok_and(|b| b == b"instance"));
    let unlinked = mt.unlink(f, KERNEL_PRINCIPAL).is_ok();
    detach(key);
    let i2 = attach(key, Kind::Removable);
    let io_refused = pin.as_ref().is_some_and(|p| read_obj(p, 0, 8).is_err());
    drop(pin);
    reap();
    detach(key);
    let fs = crate::fs::fat::mount_source(src).ok();
    let kept = fs.as_ref().is_some_and(|fs| fs.fat_entry_copy(cl, 0).is_ok_and(|v| v != 0));
    let ok = bound && unlinked && i1 != i2 && io_refused && kept;
    serial_println!("[pathauth] probe={} bound-inst={} new-inst={} io-refused={} chain-kept={} -> {}", NAME, bound, i1 != i2, io_refused, kept, if ok { "refused (nothing freed on the new instance)" } else if bound && unlinked { "SERVED (hole: a stale pin reached the new instance)" } else { "REFUSED (control broken)" });
    if ok { t.refused += 1 } else if bound && unlinked { t.hole(NAME) } else { control(t, NAME, false, "op=pin") }
    if let (true, Some(fs)) = (kept, fs) {
        let _ = fs.free_chain(cl); // this medium's lost clusters now: give them back
    }
    let _ = mt.unlink(f, KERNEL_PRINCIPAL);
}

/// A write (or a read) through an open FAT file while the file is replaced and its freed clusters go to another file: the
/// other file keeps its bytes, and the reader never sees them.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
fn pin_race(t: &mut Tally, mt: &MountTable, write: bool) {
    use crate::fs::fat::replace::wrhook;
    use crate::fs::openobj::{open_obj, read_obj, write_obj, ObjKey};
    use core::sync::atomic::{AtomicU32, Ordering};
    const F: &str = "/PAWITRF.TXT";
    const V: &str = "/PAWITRV.TXT";
    static OLD: AtomicU32 = AtomicU32::new(0);
    static NEW: AtomicU32 = AtomicU32::new(0);
    fn head(mt: &MountTable, p: &str) -> Option<(crate::fs::fat::BlockSource, u32)> {
        let (src, _, _, raw) = mt.fat_slot(p)?.ok()?;
        Some((src, pathauth_core::fat_raw_cluster(&raw)))
    }
    fn other() {
        let mt = crate::fs::bootdisk::live_table();
        let swapped = mt.put_file(F, b"replaced", KERNEL_PRINCIPAL).is_ok();
        if let (true, Some(fs)) = (swapped, head(&mt, F).and_then(|(s, _)| crate::fs::fat::mount_source(s).ok())) {
            fs.set_alloc_hint(OLD.load(Ordering::SeqCst));
            let _ = mt.put_file(V, b"victim's", KERNEL_PRINCIPAL);
            NEW.store(head(&mt, V).map_or(0, |(_, c)| c), Ordering::SeqCst);
        }
    }
    let name = if write { "fat-pin-write-race" } else { "fat-pin-read-race" };
    if exists(mt, F) || exists(mt, V) {
        serial_println!("[pathauth] probe={} skip (a name is taken)", name);
        return;
    }
    let made = mt.put_file(F, b"original", KERNEL_PRINCIPAL).is_ok();
    OLD.store(head(mt, F).map_or(0, |(_, c)| c), Ordering::SeqCst);
    NEW.store(0, Ordering::SeqCst);
    if let (true, Ok(pin)) = (made && OLD.load(Ordering::SeqCst) >= 2, open_obj(F, true, write, KERNEL_PRINCIPAL)) {
        if let ObjKey::Fat { .. } = pin.key {
            wrhook::arm_race(Some(other));
            let got = if write { write_obj(&pin, 0, b"WRITTEN!").map(|_| Vec::new()) } else { read_obj(&pin, 0, 8) };
            wrhook::arm_race(None);
            let whole = |p: &str, want: &[u8]| mt.read(p, 0, 64).is_ok_and(|b| b == want);
            let (old, new) = (OLD.load(Ordering::SeqCst), NEW.load(Ordering::SeqCst));
            let (f, v) = (whole(F, b"replaced"), whole(V, b"victim's"));
            let ok = f && v && (write || !got.as_ref().is_ok_and(|b| b == b"victim's"));
            if new != old {
                serial_println!("[pathauth] probe={} skip (the other file took cluster {}, not {})", name, new, old);
            } else {
                serial_println!("[pathauth] probe={} answer={:?} file={} other={} -> {}", name, got.as_ref().map(|b| b.len()), f, v, if ok { "refused (the other file is whole)" } else { "SERVED (hole: another file's clusters)" });
                if ok { t.refused += 1 } else { t.hole(name) }
            }
        }
    }
    let _ = mt.unlink(F, KERNEL_PRINCIPAL);
    let _ = mt.unlink(V, KERNEL_PRINCIPAL);
}

/// HELDHOME (SR10305): the witness has returned. Two boot tasks can walk the fixture list at once, and the next witness
/// logs people in and out too: it waits for this.
pub static OVER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn whole() {
    selftest();
    OVER.store(true, core::sync::atomic::Ordering::Release);
}

/// Why a logout probe's Linux run says nothing about the logout, if it does not: no logout happened while the program ran
/// (it crashed or hung before its "ready" line), it crashed by itself, or it was killed as it should be, but late. A
/// program that was still running at its deadline, or that finished its own sleep, after the logout is judged: a hole.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi", feature = "login", feature = "witness", feature = "tests-at-boot"))]
fn judged(ready: bool, early: bool, exit: &str) -> Option<&'static str> {
    if !ready {
        Some("unjudged (the program never got to its ready line: no logout happened while it ran)")
    } else if exit.contains("FAULT") {
        Some("unjudged (the program crashed by itself)")
    } else if !early && exit.contains("SIG9") {
        Some("unjudged (killed at the logout, but late)")
    } else {
        None
    }
}

/// F64 (SR10518): the witness's throw-away person, for a fixture outside this folder's witnesses (`tests remtrash`).
#[cfg(feature = "login")]
pub fn as_someone(f: fn()) -> Result<(), &'static str> {
    crate::fs::glasswit::as_someone(f)
}
