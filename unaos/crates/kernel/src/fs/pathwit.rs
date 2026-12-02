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

/// Register `tests pathauth` once (`tests::ensure_shellux`).
pub fn ensure() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register_root("pathauth", selftest);
    }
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
}

impl Tally {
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
        if crate::shell::vfs_mount_table().volume_name("/").is_ok() {
            break;
        }
        crate::arch::sched::sleep_ms(1000);
    }
    selftest();
    crate::arch::sched::exit();
}

/// `tests pathauth` (see the module note).
pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    let native = root == "native";
    if root == "-" {
        #[cfg(target_arch = "x86_64")]
        {
            use core::sync::atomic::{AtomicBool, Ordering};
            static WAITING: AtomicBool = AtomicBool::new(false);
            if !WAITING.swap(true, Ordering::AcqRel) {
                let cpu = crate::arch::sched::meter_current_cpu();
                crate::arch::sched::spawn("pathauth-wait", wait_task, 0, cpu, crate::arch::sched::PRIO_NORMAL);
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
    let mut t = Tally { holes: 0, refused: 0, public_ok: 0, public_bad: 0, absent: 0, names: String::new() };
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
    let pass = t.holes == 0 && t.public_bad == 0 && t.public_ok > 0;
    serial_println!(
        ":: PATHAUTH: root={} holes={} refused={} public_ok={} public_bad={} absent={} served=[{}] -> {} ::",
        root, t.holes, t.refused, t.public_ok, t.public_bad, t.absent, t.names, if pass { "PASS" } else { "FAIL" }
    );
}
