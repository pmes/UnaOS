// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NATIVEFILE — the folder for a program's temporary files: `/var/tmp/<name>.<uid>` for a person, `/var/tmp/anon` for nobody. The
//! uid keeps apart two accounts that had one name after another. The kernel makes it and it is that principal's: nobody else lists,
//! reads or changes anything in it. At every boot, before a program can write, each of them is moved out of its name and a fresh one
//! made; what was in the old ones is removed after that. A program asks for its own with `SYS_START_INFO` `START_TEMP`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::fs::vfs::{is_busy, AttrValue, MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL as K, NATIVE_VOL};
use pathauth_core::PUBLIC_SCRATCH;

/// An old folder on its way out has this name and a number, and is the kernel's.
const GONE: &str = ".gone-";

/// The leaf of `who`'s folder. `None`: a principal that has none (the kernel, the desktop's own).
fn leaf(who: &str) -> Option<String> {
    if who == "anon" {
        return Some(String::from(who));
    }
    let (name, uid) = who.strip_prefix("user:")?.rsplit_once('#')?;
    Some(format!("{}.{}", name, uid))
}

/// Is `n`, straight in `/var/tmp`, the folder of the principal that its name says? (A program's own `log.1` there is not.)
fn is_theirs(mt: &MountTable, n: &str) -> bool {
    let who = if n == "anon" { String::from(n) } else { n.rsplit_once('.').map_or_else(String::new, |(name, uid)| format!("user:{}#{}", name, uid)) };
    matches!(mt.get_attr(&format!("{}/{}", PUBLIC_SCRATCH, n), "owner", K), Ok(AttrValue::Str(s)) if s == who)
}

fn native(mt: &MountTable) -> bool {
    mt.volume_id(PUBLIC_SCRATCH).ok().flatten() == Some(NATIVE_VOL)
}

/// `who`'s folder, made if it is not there. `NoSuchPath`: there can be none.
pub fn of(mt: &MountTable, who: &str) -> Result<String, VfsError> {
    let leaf = leaf(who).filter(|_| native(mt)).ok_or(VfsError::NoSuchPath)?;
    if crate::fs::pathauth::unstamped_refuses(mt) {
        return Err(VfsError::Denied);
    }
    made(mt, &format!("{}/{}", PUBLIC_SCRATCH, leaf), who)
}

fn made(mt: &MountTable, p: &str, who: &str) -> Result<String, VfsError> {
    // Another caller may make or remove it between two of these steps.
    for _ in 0..8 {
        let row = match mt.stat(p) {
            Ok(st) if st.kind == NodeKind::Dir => match mt.get_attr(p, "owner", K) {
                Ok(AttrValue::Str(s)) => Some(s),
                Ok(_) | Err(VfsError::Backend("no-attr")) => None,
                Err(VfsError::NoSuchPath) => continue,
                Err(e) => return Err(e),
            },
            Ok(_) => None,
            Err(VfsError::NoSuchPath) => match mt.create(p, NodeKind::Dir, K) {
                Ok(_) | Err(VfsError::Backend("exists")) => continue,
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        };
        match row.as_deref() {
            Some(r) if r == who => return Ok(String::from(p)),
            // The kernel's own, made a moment ago (or before a power cut).
            Some(pathauth_core::MACHINE_OWNER) => mt.set_attr(p, "owner", AttrValue::Str(String::from(who)), K)?,
            // Somebody else took the name: what they have there is kept, sealed.
            _ => {
                let to = (0..100).map(|k| format!("{}/.held-tmp-{}", PUBLIC_SCRATCH, k)).find(|t| mt.stat(t) == Err(VfsError::NoSuchPath)).ok_or(VfsError::Backend("io"))?;
                crate::fs::pathauth::hold_move(mt, p, &to)?;
                serial_println!("[tempdir] {} was not {}'s: held as {}", p, who, to);
            }
        }
    }
    Err(VfsError::Backend("io"))
}

/// A person signed in: their folder is there before their first program.
pub fn signed_in(who: &str) {
    match of(&crate::fs::bootdisk::live_table(), who) {
        Ok(_) | Err(VfsError::NoSuchPath) => {}
        Err(e) => serial_println!("[tempdir] none for {} yet err={:?}: made when a program asks", who, e),
    }
}

/// The boot's step, part of the stamp of the kernel's folders (nobody can write yet): the old folders leave their names, one commit
/// each, and nobody's is made. `only`: a test's one name.
pub fn boot_step(mt: &MountTable, only: Option<&str>) {
    if !native(mt) {
        return;
    }
    let Ok(ents) = mt.read_dir(PUBLIC_SCRATCH) else {
        serial_println!("[tempdir] {} could not be listed: nothing emptied", PUBLIC_SCRATCH);
        return;
    };
    let mut k = 0;
    for e in ents.iter().filter(|e| e.kind == NodeKind::Dir && only.map_or(true, |o| o == e.name) && is_theirs(mt, &e.name)) {
        let from = format!("{}/{}", PUBLIC_SCRATCH, e.name);
        while ents.iter().any(|e| e.name == format!("{}{}", GONE, k)) {
            k += 1;
        }
        let row = [(String::from("owner"), Some(::unafs::inode::AttributeValue::String(String::from(K))))];
        if let Err(why) = crate::fs::unafs::relabel_move(&from, Some(&format!("{}/{}{}", PUBLIC_SCRATCH, GONE, k)), &row) {
            serial_println!("[tempdir] {} not emptied reason={}", from, why);
        }
        k += 1;
    }
    if only.is_none() {
        if let Err(e) = made(mt, &format!("{}/anon", PUBLIC_SCRATCH), "anon") {
            serial_println!("[tempdir] none for anon yet err={:?}: made when a program asks", e);
        }
    }
}

/// After the stamp, when no write waits for it: what the old folders held is removed. What cannot be removed is said and left for
/// the next boot. The number of names that went.
pub fn drop_old(mt: &MountTable) -> usize {
    if !native(mt) {
        return 0;
    }
    let (mut gone, mut left) = (0, 0);
    let t0 = crate::arch::ms();
    let olds = mt.read_dir(PUBLIC_SCRATCH).unwrap_or_default();
    for old in olds.iter().filter(|e| e.name.starts_with(GONE)) {
        let mut out = |r: Result<(), VfsError>, p: &str| match r {
            Ok(()) => gone += 1,
            Err(e) => {
                left += 1;
                if left <= 8 {
                    serial_println!("[tempdir] {} not removed err={:?}", p, e);
                }
            }
        };
        let top = format!("{}/{}", PUBLIC_SCRATCH, old.name);
        if old.kind != NodeKind::Dir {
            out(asked(|| mt.unlink(&top, K)), &top);
            continue;
        }
        // Each folder after the one it is in; removed the other way round.
        let (mut folders, mut i) = (vec![top], 0);
        while i < folders.len() {
            let d = folders[i].clone();
            i += 1;
            let ents = asked(|| mt.read_dir(&d)).unwrap_or_default(); // not listed: then not empty, and said below
            let (dirs, files): (Vec<_>, Vec<_>) = ents.into_iter().filter(|e| e.name != "." && e.name != "..").partition(|e| e.kind == NodeKind::Dir);
            folders.extend(dirs.iter().map(|e| format!("{}/{}", d, e.name)));
            for e in files {
                let p = format!("{}/{}", d, e.name);
                out(asked(|| mt.unlink(&p, K)), &p);
            }
        }
        for d in folders.iter().rev() {
            out(asked(|| mt.remove_dir(d, K)), d);
        }
    }
    if gone + left > 0 {
        serial_println!("[tempdir] emptied names={} left={} ms={}", gone, left, crate::arch::ms() - t0);
    }
    gone
}

/// `f`, asked again for a while where the disk is busy.
fn asked<R>(f: impl Fn() -> Result<R, VfsError>) -> Result<R, VfsError> {
    let t0 = crate::arch::ms();
    loop {
        match f() {
            Err(e) if is_busy(&e) && crate::arch::ms().saturating_sub(t0) < 2_000 => crate::arch::sched::yield_now(),
            r => return r,
        }
    }
}
