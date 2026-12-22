// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! GLASSAUTH / QUARRYPRINCIPAL (LEDGER SR10298) — the witness `tests glassauth`: the desktop's own file surfaces act as
//! the person logged in. It runs after `tests pathauth` (that witness's last step), on the same task, because both open
//! and close real sessions through `users::login` / `users::logout`. Two throw-away accounts, `gaa` and `gab`, with DRBG
//! passwords; every probe prints `[glassauth] probe=<name> as=<who> path=<p> -> refused|hidden|served`; a probe that
//! must be refused and was served is a hole, and so is a control that was refused. A leg the bench cannot stage prints
//! `skip(<reason>)` and is counted apart. Verdict `:: GLASSAUTH: … -> PASS ::`. Clean-up is at kernel authority.

use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::users;
#[allow(unused_imports)]
use crate::fs::vfs::{AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL};

const A: &[u8] = b"gaa";
const B: &[u8] = b"gab";

pub(crate) struct Tally {
    holes: u32,
    refused: u32,
    served: u32,
    skipped: u32,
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

    /// `out`: what happened (`refused`, `hidden`, `served`); `want_served`: what must happen.
    pub(crate) fn probe(&mut self, name: &str, who: &str, path: &str, out: &str, want_served: bool) {
        let served = out == "served";
        let ok = served == want_served;
        serial_println!("[glassauth] probe={} as={} path={} -> {}{}", name, who, path, out, if ok { "" } else if served { " (hole)" } else { " (control broken)" });
        if !ok {
            self.hole(name);
        } else if served {
            self.served += 1;
        } else {
            self.refused += 1;
        }
    }

    pub(crate) fn skip(&mut self, name: &str, why: &str) {
        self.skipped += 1;
        serial_println!("[glassauth] probe={} -> skip({})", name, why);
    }
}

/// The two accounts of a run.
struct Pair {
    pw: [u8; 32],
    /// `user:gaa#<uid>` / `user:gab#<uid>`.
    a: String,
    b: String,
}

/// 16 DRBG bytes as hex (never printed); `None` when the generator gave fewer.
fn password() -> Option<[u8; 32]> {
    let mut raw = [0u8; 16];
    if crate::rand::getrandom(&mut raw) != raw.len() {
        return None;
    }
    let mut pw = [0u8; 32];
    for (i, b) in raw.iter().enumerate() {
        pw[2 * i] = b"0123456789abcdef"[(b >> 4) as usize];
        pw[2 * i + 1] = b"0123456789abcdef"[(b & 15) as usize];
    }
    Some(pw)
}

fn make(name: &[u8], pw: &[u8]) -> Result<String, &'static str> {
    if users::id_of(name).is_some() {
        let _ = users::delete_user(name); // a run that did not clean up
    }
    let uid = users::create_user(name, pw).map_err(users::users_reason)?;
    let _ = users::ensure_home(name);
    Ok(alloc::format!("user:{}#{}", core::str::from_utf8(name).unwrap_or("?"), uid))
}

/// The witness (see the module note). Called at the end of `pathwit::selftest`.
pub fn selftest() {
    let _ = crate::fs::pathauth::glasswit_lift(); // these legs act as real people, never as a fixture
    let mt = crate::shell::vfs_mount_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    if users::user_count() == 0 {
        serial_println!(":: GLASSAUTH: root={} -> SKIP reason=empty-store (a test account is never the first user) ::", root);
        return;
    }
    let made = password().ok_or("no-entropy").and_then(|pw| {
        let a = make(A, &pw)?;
        let b = make(B, &pw)?;
        Ok(Pair { pw, a, b })
    });
    let p = match made {
        Ok(p) => p,
        Err(why) => {
            for n in [A, B] {
                let _ = users::delete_user(n);
            }
            serial_println!(":: GLASSAUTH: root={} -> SKIP reason=no-accounts({}) ::", root, why);
            return;
        }
    };
    let mut t = Tally { holes: 0, refused: 0, served: 0, skipped: 0, names: String::new() };
    reserved_create(&mut t);
    attr_edit(&mut t, &mt, root == "native", &p);
    let cleaned = [A, B].iter().all(|n| users::delete_user(n).is_ok() && users::id_of(n).is_none());
    let pass = t.holes == 0 && t.served > 0 && cleaned;
    serial_println!(
        ":: GLASSAUTH: root={} holes={} refused={} served={} skipped={} cleaned={} open=[{}] -> {} ::",
        root, t.holes, t.refused, t.served, t.skipped, cleaned as u8, t.names, if pass { "PASS" } else { "FAIL" }
    );
}

/// C1 `reserved-create`: no road that makes an account takes a principal's name.
fn reserved_create(t: &mut Tally) {
    for n in pathauth_core::RESERVED_NAMES {
        let made = users::create_user_unset(n.as_bytes());
        let said = made.as_ref().err().map(|e| users::users_reason(*e)).unwrap_or("-");
        serial_println!("[glassauth] reserved-create name={} made={} reason={}", n, made.is_ok(), said);
        if made.is_ok() {
            let _ = users::delete_user(n.as_bytes());
        }
        t.probe("reserved-create", "kernel", n, if made.is_ok() { "served" } else { "refused" }, false);
    }
}

/// C1 `attr-edit-name`: an attribute edit in Quarry is made as the person's full principal. `gaa` edits its own file's
/// attribute (served) and `gab`'s (refused); then an account that ALREADY carries the name `kernel` (made here past the
/// name rule, as a machine that had one before this change) edits `gab`'s: refused, where the bare name was the kernel.
#[allow(unused_variables)]
fn attr_edit(t: &mut Tally, mt: &MountTable, native: bool, p: &Pair) {
    #[cfg(not(feature = "quarry"))]
    t.skip("attr-edit-name", "no-quarry-in-this-build");
    #[cfg(feature = "quarry")]
    {
        if !native {
            return t.skip("attr-edit-name", "a-fat-root-keeps-no-owner-rows");
        }
        const KEY: &str = "doc:title";
        let own = "/home/gaa/GA-OWN.TXT";
        let other = "/home/gab/GA-SECRET.TXT";
        let laid = mt.put_file(own, b"mine\n", &p.a).is_ok() && mt.put_file(other, b"secret\n", &p.b).is_ok();
        if !laid {
            t.skip("attr-edit-name", "could-not-lay-the-files");
        } else {
            let holds = |f: &str, v: &str| matches!(mt.get_attr(f, KEY, KERNEL_PRINCIPAL), Ok(AttrValue::Str(s)) if s == v);
            let edit = |t: &mut Tally, leg: &str, f: &str, v: &str, want: bool| {
                let who = crate::video::quarry::live::ops::attr_editor().unwrap_or_else(|| String::from("-"));
                crate::video::quarry::live::ops::glasswit_attr_edit(f, KEY, v);
                t.probe(leg, &who, f, if holds(f, v) { "served" } else { "refused" }, want);
            };
            if users::login(A, &p.pw).is_ok() {
                edit(t, "attr-edit-own", own, "by-gaa", true);
                edit(t, "attr-edit-name", other, "by-gaa", false);
                let _ = users::logout();
            } else {
                t.skip("attr-edit-name", "login");
            }
            edit(t, "attr-edit-nobody", other, "by-nobody", false);
            match users::glasswit_create_reserved(b"kernel", &p.pw) {
                Ok(_) => {
                    if users::login(b"kernel", &p.pw).is_ok() {
                        edit(t, "attr-edit-kernel-account", other, "by-kernel", false);
                        let _ = users::logout();
                    } else {
                        t.hole("reserved-account-locked-out");
                    }
                    let _ = mt.remove_dir("/home/kernel", KERNEL_PRINCIPAL);
                    let _ = users::delete_user(b"kernel");
                }
                Err(e) => t.skip("attr-edit-kernel-account", users::users_reason(e)),
            }
        }
        for f in [own, other] {
            let _ = mt.unlink(f, KERNEL_PRINCIPAL);
        }
        for d in ["/home/gaa", "/home/gab"] {
            clear_dir(mt, d, 0);
        }
    }
}

/// Remove a throw-away home and what is in it, at kernel authority.
#[allow(dead_code)]
fn clear_dir(mt: &MountTable, d: &str, depth: usize) {
    let names: Vec<(String, bool)> = mt.read_dir(d).map(|v| v.into_iter().filter(|e| e.name != "." && e.name != "..").map(|e| (e.name.clone(), e.kind == NodeKind::Dir)).collect()).unwrap_or_default();
    for (n, dir) in names {
        let p = alloc::format!("{}/{}", d, n);
        if dir && depth < 4 {
            clear_dir(mt, &p, depth + 1);
        } else {
            let _ = mt.unlink(&p, KERNEL_PRINCIPAL);
        }
    }
    let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
}
