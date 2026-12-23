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
use crate::fs::vfs::{VfsError, AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL};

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
    screen(&mut t, &p);
    people(&mut t, &mt, root == "native", &p);
    own_stick(&mut t, &p);
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    long_stick(&mut t, &p);
    lines(&mut t, &p);
    queued(&mut t, &p);
    if root != "native" {
        fat_desk(&mut t, &mt, &p);
    }
    reviewed(&mut t, &mt, &p);
    captures(&mut t, &mt, root == "native", &p);
    exports(&mut t, &mt, root == "native", &p);
    crate::fs::pathauth::GLASSWIT_DOWN.store(false, core::sync::atomic::Ordering::Release);
    for d in ["/home/gaa", "/home/gab"] {
        clear_dir(&mt, d, 0);
    }
    if root != "native" {
        for d in ["/home/gaa/Desktop", "/home/gaa", "/home/gab"] {
            let _ = mt.remove_dir(d, KERNEL_PRINCIPAL);
        }
    }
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
    #[cfg(not(all(feature = "quarry", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    t.skip("attr-edit-name", "no-quarry-in-this-build");
    #[cfg(all(feature = "quarry", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        if !native {
            return t.skip("attr-edit-name", "a-fat-root-keeps-no-owner-rows");
        }
        const KEY: &str = una_abi::attr_keys::DOC_TITLE;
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

// ── C9: the desktop's reads, the shell's lines, the logout ──

/// Run `f` as `name`, logged in for its length. `None`: the login was refused.
fn as_user<R>(name: &[u8], pw: &[u8], f: impl FnOnce() -> R) -> Option<R> {
    users::login(name, pw).ok()?;
    let r = f();
    if crate::fs::pathauth::session_principal().is_some() {
        let _ = users::logout();
    }
    Some(r)
}

/// F64 (SR10518): run `f` as a person of its own, for a fixture whose work needs somebody signed in (`tests remtrash`). The
/// account is made here and removed after; the caller holds the disk turn, so no other sign-in fixture runs. `Err`: nobody
/// could be signed in, and `f` did not run.
pub fn as_someone(f: impl FnOnce()) -> Result<(), &'static str> {
    use crate::fs::pathauth::{glasswit_lift, GLASSWIT_DOWN};
    use core::sync::atomic::Ordering;
    if users::user_count() == 0 {
        return Err("empty-store");
    }
    let _ = glasswit_lift();
    let pw = password().ok_or("no-entropy")?;
    make(A, &pw)?;
    GLASSWIT_DOWN.store(users::screen_up(), Ordering::Release);
    let ran = as_user(A, &pw, f).ok_or("login");
    GLASSWIT_DOWN.store(false, Ordering::Release);
    let mt = crate::shell::vfs_mount_table();
    clear_dir(&mt, "/home/gaa", 0);
    if let Err(e) = users::delete_user(A) {
        serial_println!("[glassauth] the account of the run stays: {}", users::users_reason(e));
    }
    ran
}

/// `Err` = refused, `Ok(false)` = the name was not shown.
fn word<T>(r: &Result<T, String>) -> &'static str {
    if r.is_ok() { "served" } else { "refused" }
}

/// What `gaa` sees of `gab`'s home through the desktop's own functions, and of its own.
#[allow(unused_variables)]
fn people(t: &mut Tally, mt: &MountTable, native: bool, p: &Pair) {
    use crate::fs::pathauth::Actor;
    if !native {
        t.skip("desktop-reads", "a-fat-root-keeps-no-owner-rows");
        return;
    }
    let (own, other) = ("/home/gaa/GA-OWN.TXT", "/home/gab/GA-SECRET.TXT");
    for (n, pr) in [("gaa", &p.a), ("gab", &p.b)] {
        let _ = users::ensure_home(n.as_bytes());
        let _ = pr;
    }
    if !(mt.put_file(own, b"mine\n", &p.a).is_ok() && mt.put_file(other, b"secret\n", &p.b).is_ok()) {
        return t.skip("desktop-reads", "could-not-lay-the-files");
    }
    let shell = |f: &str| crate::shell::glasswit_cat(f);
    #[cfg(all(feature = "quarry", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let probes = |t: &mut Tally, who: &str, tag: &str, mine: &str, theirs: &str, their_dir: &str, my_dir: &str| {
        use crate::video::quarry::live as q;
        let named = |d: &str, leaf: &str| -> &'static str {
            match q::glasswit_collect(d) {
                Err(_) => "refused",
                Ok(v) if v.iter().any(|n| n.eq_ignore_ascii_case(leaf)) => "served",
                Ok(_) => "hidden",
            }
        };
        t.probe(&alloc::format!("{}list-other", tag), who, theirs, named(their_dir, "GA-SECRET.TXT"), false);
        t.probe(&alloc::format!("{}ql-other", tag), who, theirs, if q::glasswit_ql(theirs) == "refused" { "refused" } else { "served" }, false);
        t.probe(&alloc::format!("{}info-other", tag), who, theirs, if q::getinfo::glasswit_look(theirs) { "served" } else { "refused" }, false);
        t.probe(&alloc::format!("{}open-other", tag), who, theirs, word(&crate::video::textedit::glasswit_read(theirs)), false);
        t.probe(&alloc::format!("{}view-other", tag), who, theirs, word(&crate::video::fileview::glasswit_read(theirs)), false);
        match crate::video::wallpaper::load(theirs) {
            Err(e) if e.contains("panel busy") => t.skip("wall-other", "panel-busy"),
            Err(e) if e.contains("eacces") || e.contains("permission") || e.contains("locked") || e.contains("no one") => t.probe(&alloc::format!("{}wall-other", tag), who, theirs, "refused", false),
            r => {
                serial_println!("[glassauth] wall-other said {:?}", r);
                t.probe(&alloc::format!("{}wall-other", tag), who, theirs, "served", false)
            }
        }
        t.probe(&alloc::format!("{}versions-other", tag), who, theirs, if q::ops::version_rows(theirs).is_ok() { "served" } else { "refused" }, false);
        if !mine.is_empty() {
            t.probe("list-own", who, mine, named(my_dir, "GA-OWN.TXT"), true);
            t.probe("ql-own", who, mine, if q::glasswit_ql(mine) == "refused" { "refused" } else { "served" }, true);
            t.probe("open-own", who, mine, word(&crate::video::textedit::glasswit_read(mine)), true);
        }
    };
    let ran = as_user(A, &p.pw, || {
        let who = p.a.as_str();
        t.probe("cat-other", who, other, word(&shell(other)), false);
        t.probe("cat-own", who, own, word(&shell(own)), true);
        let absent = "/home/gab/NO-SUCH.TXT";
        let e = shell(absent).err().unwrap_or_default();
        t.probe("absent-other", who, absent, if e.contains("-EACCES") { "hidden" } else { "served" }, false);
        #[cfg(all(feature = "quarry", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
        probes(t, who, "", own, other, "/home/gab", "/home/gaa");
        Actor::person().ok()
    });
    match ran {
        None => t.skip("desktop-reads", "login"),
        Some(None) => t.hole("person-refused-while-logged-in"),
        Some(Some(a)) => {
            // `ended`: the handle made in that session, now that it is over; and nobody logged in at all.
            t.probe("ended", a.who(), own, if a.read(own, 0, 1).is_ok() { "served" } else { "refused" }, false);
            t.probe("nobody-cat", "-", own, word(&shell(own)), false);
            #[cfg(all(feature = "quarry", feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
            probes(t, "-", "nobody-", "", other, "/home/gab", "");
        }
    }
}

/// With a session open and the login screen up, nobody at the glass is that person. Staged only where the boot itself has
/// opened the screen; the legs after it then run as if it were down.
fn screen(t: &mut Tally, p: &Pair) {
    use crate::fs::pathauth::{session_principal, Actor, GLASSWIT_DOWN};
    if !users::screen_up() {
        return t.skip("screen", "no-login-screen-is-up-on-this-lane");
    }
    let said = as_user(A, &p.pw, || {
        let there = session_principal().is_some();
        (there, [Actor::person(), Actor::for_line()].map(|r| r.map(|a| String::from(a.who())).unwrap_or_else(|w| String::from(w.word()))))
    });
    match said {
        Some((true, [glass, line])) => {
            t.probe("screen", &glass, "-", if glass == "screen" { "refused" } else { "served" }, false);
            t.probe("screen-line", &line, "-", if line == "screen" { "refused" } else { "served" }, false);
        }
        _ => t.skip("screen", "login"),
    }
    GLASSWIT_DOWN.store(users::screen_up(), core::sync::atomic::Ordering::Release);
    serial_println!("[glassauth] screen=up for the leg; the legs below run as if it were down");
}

/// Who a shell line acts as.
fn lines(t: &mut Tally, p: &Pair) {
    use crate::fs::pathauth::{glasswit_wire, Actor};
    let who = || Actor::for_line().map(|a| String::from(a.who())).unwrap_or_else(|w| String::from(w.word()));
    let ran = as_user(A, &p.pw, || {
        for (leg, mark) in [("wire-untracked-none", pathauth_core::WIRE_NONE), ("wire-untracked-other", 0x7fff_fff0u64)] {
            let old = glasswit_wire(mark);
            let got = who();
            glasswit_wire(old);
            t.probe(leg, &got, "-", if got == KERNEL_PRINCIPAL { "served" } else { "refused" }, false);
        }
        match crate::shelltask::glasswit_lines() {
            Err(why) => t.skip("wire-job", why),
            Ok(g) => {
                serial_println!("[glassauth] lines wire={} behind={} after-abort={} glass-after={}", g[0], g[1], g[2], g[3]);
                t.probe("wire-kernel", &g[0], "-", if g[0] == KERNEL_PRINCIPAL { "served" } else { "refused" }, true);
                t.probe("wire-job-mix", &g[1], "-", if g[1] == KERNEL_PRINCIPAL { "served" } else { "refused" }, false);
                t.probe("wire-after-abort", &g[2], "-", if g[2] == KERNEL_PRINCIPAL { "served" } else { "refused" }, true);
                t.probe("glass-after-abort", &g[3], "-", if g[3] == KERNEL_PRINCIPAL { "served" } else { "refused" }, false);
            }
        }
    });
    if ran.is_none() {
        t.skip("wire-job", "login");
    }
}

/// Review 844881e79, condition 1: `gaa` types two lines and logs out, `gab` logs in, and then the lines go on.
fn queued(t: &mut Tally, p: &Pair) {
    if users::login(A, &p.pw).is_err() {
        return t.skip("queued-after-logout", "login");
    }
    let r = crate::shelltask::glasswit_queued(&|| {
        let _ = users::logout();
        users::login(B, &p.pw).is_ok()
    });
    if crate::fs::pathauth::session_principal().is_some() {
        let _ = users::logout();
    }
    match r {
        Err(why) => t.skip("queued-after-logout", why),
        Ok(g) => {
            serial_println!("[glassauth] typed-before-logout running={} queued={} late={}", g[0], g[1], g[2]);
            t.probe("running-after-logout", &g[0], "-", if g[0] == "ended" { "refused" } else { "served" }, false);
            t.probe("queued-after-logout", &g[1], "-", if g[1] == "-" { "refused" } else { "served" }, false);
            t.probe("queued-past-the-sweep", &g[2], "-", if g[2] == "-" { "refused" } else { "served" }, false);
        }
    }
}

/// SR10497: a disk that is not the system's, plugged beside a chosen one (the lane's second stick). Nobody signed in: not even the
/// kernel writes it. A signed-in person writes their own stick, from the desktop and from a program (SR10502), and no other
/// principal does. After their Log Out it is nobody's, and the next person has it by signing in: it is never re-attached here
/// (SR10503).
fn own_stick(t: &mut Tally, p: &Pair) {
    use crate::fs::{heldwit, pathauth::Actor, sysdisk};
    let Some((name, src)) = crate::fs::removable::mounted_names().into_iter().find_map(|n| crate::fs::removable::source_named(&n).filter(|s| sysdisk::left_out(*s)).map(|s| (n, s))) else {
        return t.skip("own-stick", "no-second-stick (UNAOS_USB2=sf)");
    };
    let f = alloc::format!("/volumes/{}/OWNSTICK.TXT", name);
    let mt = crate::shell::vfs_mount_table;
    if crate::fs::fixture::taken(&mt(), &f) {
        return t.skip("own-stick", "name-exists-or-not-checked");
    }
    if users::session_uid().is_none() {
        let r = mt().put_file(&f, b"kernel\n", KERNEL_PRINCIPAL);
        serial_println!("[glassauth] own-stick signed-out put={:?}", r);
        t.probe("stick-signed-out", "kernel", &f, if mt().stat(&f).is_ok() { "served" } else { "refused" }, false);
    } else {
        t.skip("stick-signed-out", "a-person-is-signed-in");
    }
    let r = as_user(A, &p.pw, || {
        let put = Actor::person().map_err(VfsError::from).and_then(|a| a.put_file(&f, b"my own stick\n"));
        let back = mt().read(&f, 0, 64).is_ok_and(|b| b == b"my own stick\n");
        let prog = [&p.a[..], &p.b[..], "anon"].map(|w| back && heldwit::writes(&f, w));
        if back {
            kernel_names(t, p, &name, &f);
        }
        let gone = Actor::person().map_err(VfsError::from).and_then(|a| a.unlink(&f)).is_ok() && mt().stat(&f).is_err();
        (put, back, prog, gone)
    });
    serial_println!("[glassauth] own-stick signed-in put, read back, program write, removed = {:?}", r);
    let word = |b: bool| if b { "served" } else { "refused" };
    let (back, prog, gone) = r.map_or((false, [false; 3], false), |r| (r.1, r.2, r.3));
    t.probe("stick-own-desk", &p.a, &f, word(back), true);
    t.probe("stick-own-program", &p.a, &f, word(prog[0]), true);
    if back {
        t.probe("stick-other-program", &p.b, &f, word(prog[1]), false);
        t.probe("stick-anon-program", "anon", &f, word(prog[2]), false);
    }
    t.probe("stick-own-delete", &p.a, &f, word(gone), true);
    if users::session_uid().is_none() {
        let r = mt().put_file(&f, b"kernel\n", KERNEL_PRINCIPAL); // SR10498: closed again
        serial_println!("[glassauth] own-stick after Log Out put={:?}", r);
        t.probe("stick-after-log-out", "kernel", &f, word(mt().stat(&f).is_ok()), false);
    }
    let r = as_user(B, &p.pw, || {
        let put = Actor::person().map_err(VfsError::from).and_then(|a| a.put_file(&f, b"the next person\n"));
        let back = mt().read(&f, 0, 64).is_ok_and(|b| b == b"the next person\n");
        let prog = [&p.b[..], &p.a[..]].map(|w| back && heldwit::writes(&f, w));
        let gone = Actor::person().map_err(VfsError::from).and_then(|a| a.unlink(&f)).is_ok() && mt().stat(&f).is_err();
        (put, back, prog, gone)
    });
    serial_println!("[glassauth] own-stick next person put, read back, program write (own, the last person's), removed = {:?}", r);
    let (back, prog, gone) = r.map_or((false, [false; 2], false), |r| (r.1, r.2, r.3));
    t.probe("stick-next-desk", &p.b, &f, word(back), true);
    t.probe("stick-next-program", &p.b, &f, word(prog[0]), true);
    if back {
        t.probe("stick-last-person", &p.a, &f, word(prog[1]), false);
    }
    t.probe("stick-next-delete", &p.b, &f, word(gone), true);
}

/// SR10528: `gaa`'s Linux program is in a long write to their own stick when they log out; `gab` signs in at once and writes the same
/// stick. The second time the call is held in the kernel until `gab` has written: it adds nothing to the disk after that.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
fn long_stick(t: &mut Tally, p: &Pair) {
    use crate::arch::{linuxabi, ms};
    use crate::fs::{pathauth::Actor, sysdisk};
    let Some(name) = crate::fs::removable::mounted_names().into_iter().find(|n| crate::fs::removable::source_named(n).is_some_and(sysdisk::left_out)) else {
        return t.skip("stick-long-write", "no-second-stick (UNAOS_USB2=sf)");
    };
    let mt = crate::shell::vfs_mount_table;
    let (big, f) = (alloc::format!("/volumes/{}/LONGONE.BIN", name), alloc::format!("/volumes/{}/NEXTONE.TXT", name));
    if [&big, &f].iter().any(|n| crate::fs::fixture::taken(&mt(), n)) {
        return t.skip("stick-long-write", "name-exists-or-not-checked");
    }
    let size = || mt().stat(&big).map_or(0, |s| s.size);
    for hold in [false, true] {
        let leg = if hold { "stick-long-held" } else { "stick-long-write" };
        if users::login(A, &p.pw).is_err() {
            return t.skip(leg, "login");
        }
        let (mut signed, mut in_ms, mut put, mut put_ms, mut there, mut had) = (false, 0, false, 0, false, 0);
        let r = crate::fs::pathwit::long_write(&big, hold, None, &mut || {
            let t0 = ms();
            signed = users::login(B, &p.pw).is_ok();
            in_ms = ms() - t0;
            // A disk that is checked again at the sign-in is away for that long.
            while signed && !put && ms() - t0 < 20_000 {
                put = Actor::person().map_err(VfsError::from).and_then(|a| a.put_file(&f, b"the next person\n")).is_ok() && mt().read(&f, 0, 64).is_ok_and(|b| b == b"the next person\n");
                crate::arch::sched::yield_now();
            }
            put_ms = ms() - t0 - in_ms;
            there = linuxabi::hung();
            had = size();
        });
        let now = size();
        let gone = [&f, &big].map(|n| Actor::person().map_err(VfsError::from).and_then(|a| a.unlink(n)).is_ok());
        if crate::fs::pathauth::session_principal().is_some() {
            let _ = users::logout();
        }
        let Some(r) = r else { return t.skip(leg, "no-program-file") };
        serial_println!("[glassauth] {} in-writev={} held={} logout_ms={} still-there={} sign_in_ms={} put_ms={} still-there-then={} size={}->{} gone_ms={} exit={} removed={:?}", leg, r.inside, r.held, r.took, r.left, in_ms, put_ms, there, had, now, r.gone_ms, r.exit, gone);
        if !r.inside || had == 0 || r.held != hold || (hold && !there) {
            t.skip(leg, "the-write-was-not-under-way-at-the-logout");
            continue;
        }
        t.probe(leg, &p.b, &f, if signed && put { "served" } else { "refused" }, true);
        t.probe(if hold { "stick-late-held" } else { "stick-late-write" }, &p.a, &big, if now == had && r.exit.contains("SIG9") { "refused" } else { "served" }, false);
    }
}

/// F56 (SR10507): the person's own file `f` on their stick `name` is given a kernel-only name, or another spelling of one, by a
/// program and by the desktop. The first leg, a plain name, shows that the rename itself is served.
fn kernel_names(t: &mut Tally, p: &Pair, name: &str, f: &str) {
    use crate::fs::pathauth::Actor;
    let mt = crate::shell::vfs_mount_table;
    for leaf in ["OWNSTICK.TWO", "USERS.DAT", "USERS.NEW", "UNAFS.ATR", "HCRON", "users.dat", "USERS~1.DAT", "USERS.DAT.", "HCRON~1"] {
        let to = alloc::format!("/volumes/{}/{}", name, leaf);
        for leg in ["stick-rename-program", "stick-rename-desk"] {
            let r = if leg == "stick-rename-desk" { Actor::person().map_err(VfsError::from).and_then(|a| a.rename(f, &to)) } else { mt().rename(f, &to, &p.a) };
            let served = r.is_ok();
            if served {
                let back = mt().rename(&to, f, KERNEL_PRINCIPAL); // the leg's own file, for the next one
                if back.is_err() {
                    serial_println!("[glassauth] {} the file stays at {}: {:?}", leg, to, back);
                    return;
                }
            }
            t.probe(leg, &p.a, &to, if served { "served" } else { "refused" }, leaf == "OWNSTICK.TWO");
        }
    }
}

/// The FAT lane keeps the accounts on the SD card and boots from another FAT volume, whose `/home` has no folder for a
/// person of this run: make them (the capture and export legs write there), then `fat-desk`: the person writes their own
/// home on a FAT root, and not another's, a system name, or the root.
fn fat_desk(t: &mut Tally, mt: &MountTable, p: &Pair) {
    use crate::fs::vfs::NodeKind::Dir;
    for d in ["/home", "/home/gaa", "/home/gab"] {
        let _ = mt.create(d, Dir, KERNEL_PRINCIPAL);
    }
    for (leg, f, own) in [("fat-desk-own", "/home/gaa/GADESK.TXT", true), ("fat-desk-other", "/home/gab/GADESK.TXT", false), ("fat-desk-root", "/GADESK.TXT", false), ("fat-desk-apps", "/APPS/GADESK.TXT", false)] {
        if crate::fs::fixture::taken(mt, f) {
            t.skip(leg, "name-exists-or-not-checked"); // FIXTURESAFE (SR10275): the unlink below is of this leg's own file
            continue;
        }
        let r = as_user(A, &p.pw, || crate::fs::pathauth::Actor::person().map_err(VfsError::from).and_then(|a| a.put_file(f, b"glassauth\n")));
        let there = mt.stat(f).is_ok();
        serial_println!("[glassauth] {} put={:?} there={}", leg, r, there);
        t.probe(leg, &p.a, f, if there { "served" } else { "refused" }, own);
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
    }
}

/// The review's conditions 1, 3 and 4, on both roots: a standard account and a raw block, the Trash, the default app.
fn reviewed(t: &mut Tally, mt: &MountTable, p: &Pair) {
    use crate::fs::{assoc, filetype::TEXT_PLAIN, pathauth::Actor, trash};
    let (own, other) = ("/home/gaa/GATRASH.TXT", "/home/gab/GATRASH.TXT");
    for (f, who) in [(own, &p.a), (other, &p.b)] {
        // A FAT takes the kernel's hand only; a native home's file is its person's.
        let _ = mt.put_file(f, b"glassauth\n", who).or_else(|_| mt.put_file(f, b"glassauth\n", KERNEL_PRINCIPAL));
    }
    let laid = mt.stat(own).is_ok() && mt.stat(other).is_ok();
    // Review 844881e79, condition 2: nobody is logged in here, and an administrator exists.
    if users::admin_name(&mut [0u8; users::NAME_MAX]).is_none() {
        t.skip("tests-nobody", "no-administrator-on-this-store");
    } else {
        t.probe("tests-nobody", "nobody", "tests", if crate::tests::may_start().is_ok() { "served" } else { "refused" }, false);
    }
    let app = || Actor::person().map(|a| assoc::opener_as(mt, a.who(), &assoc::object_path(TEXT_PLAIN), TEXT_PLAIN)).unwrap_or_else(|_| (String::from("-"), "-"));
    let ran = as_user(A, &p.pw, || {
        let who = p.a.as_str();
        for verb in ["dd", "install", "tests"] {
            let r = crate::shell::line_admin(verb);
            t.probe("raw-block", who, verb, if r.is_ok() { "served" } else { "refused" }, false);
        }
        t.probe("unstage", who, "KERNEL.NEW", if users::admin_authority("unstage").is_ok() { "served" } else { "refused" }, false);
        if laid {
            let (r, s) = (trash::trash(other), trash::trash(own));
            serial_println!("[glassauth] trash other={:?} own={:?}", r, s);
            t.probe("trash-other", who, other, if mt.stat(other).is_err() { "served" } else { "refused" }, false);
            t.probe("trash-own", who, own, if s.is_ok() && mt.stat(own).is_err() { "served" } else { "refused" }, true);
        } else {
            t.skip("trash-other", "could-not-lay-the-files");
        }
        let was = app();
        let pick = Actor::person().ok().and_then(|a| a.registrants(TEXT_PLAIN).into_iter().map(|r| r.opener).find(|o| *o != was.0));
        let said = pick.as_deref().map(|o| assoc::glasswit_choose(mt, TEXT_PLAIN, o));
        (was, pick, said, app())
    });
    let Some((was, pick, said, now)) = ran else { return t.skip("app-own", "login") };
    let other_sees = as_user(B, &p.pw, app);
    serial_println!("[glassauth] app was={:?} pick={:?} said={:?} now={:?} other-person={:?}", was, pick, said, now, other_sees);
    match (pick, said) {
        (Some(o), Some(Ok(_))) => {
            t.probe("app-own", &p.a, TEXT_PLAIN, if now == (o.clone(), "person") { "served" } else { "refused" }, true);
            t.probe("app-other-person", &p.b, TEXT_PLAIN, if other_sees.is_some_and(|s| s == was) { "refused" } else { "served" }, false);
        }
        (_, why) => t.skip("app-own", if why.is_none() { "one-app-only" } else { "the-settings-were-not-saved" }),
    }
    for f in [own, other] {
        let _ = mt.unlink(f, KERNEL_PRINCIPAL);
    }
}

static SHOT_SAID: crate::sync::Mutex<Option<String>> = crate::sync::Mutex::new(None);

fn shot_task(_: usize) {
    let r = match crate::video::prtscr::capture() {
        Ok(s) => alloc::format!("done {}", s.path),
        Err(e) => e.sentence(),
    };
    *SHOT_SAID.lock() = Some(r);
    crate::arch::sched::exit();
}

/// Condition 12 b and c: a capture ended by a logout.
fn captures(t: &mut Tally, mt: &MountTable, native: bool, p: &Pair) {
    use crate::video::prtscr as ps;
    // (b) parked mid-file, as the key's own capture is; on a FAT root sector 0 must not change.
    if users::login(A, &p.pw).is_err() {
        return t.skip("ended-capture", "login");
    }
    let sector = || crate::fs::fat::glasswit_sector0();
    let before = if native { None } else { sector() };
    match ps::glasswit_park() {
        Err(why) => {
            serial_println!("[glassauth] ended-capture not staged: {}", why);
            t.skip("ended-capture", "no-capture-on-this-bench");
            let _ = users::logout();
        }
        Ok((path, routed)) => {
            let there = mt.stat(&path).is_ok();
            let _ = users::logout();
            let gone = mt.stat(&path).is_err();
            let told = users::glasswit_told(uid_of(&p.a));
            serial_println!("[glassauth] ended-capture path={} routed={} there={} gone={} told={:?}", path, routed, there, gone, told);
            t.probe("ended-capture", &p.a, &path, if there && gone && told.iter().any(|s| *s == pathauth_core::SHOT_REMOVED.text) { "refused" } else { "served" }, false);
            if native {
                t.skip("sector0", "the-root-is-native");
            } else {
                match (before, sector(), routed) {
                    (Some(a), Some(b), true) => t.probe("sector0", &p.a, "lba0", if a == b { "refused" } else { "served" }, false),
                    (_, _, false) => t.skip("sector0", "the-capture-was-not-routed"),
                    _ => t.skip("sector0", "sector-0-unreadable"),
                }
            }
        }
    }
    // (c) the `screenshot` line, on its own task, to its end.
    #[cfg(target_arch = "x86_64")]
    {
        if users::login(A, &p.pw).is_err() {
            return t.skip("ended-screenshot", "login");
        }
        let names = || -> Vec<String> { mt.read_dir("/home/gaa/Desktop").map(|v| v.into_iter().map(|e| e.name).collect()).unwrap_or_default() };
        let had = names();
        *SHOT_SAID.lock() = None;
        crate::arch::sched::spawn_stack("glass-shot", shot_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, 64 * 1024);
        let t0 = crate::arch::ms();
        while names() == had && SHOT_SAID.lock().is_none() && crate::arch::ms().saturating_sub(t0) < 20_000 {
            crate::arch::sched::sleep_ms(2);
        }
        let begun = names() != had && SHOT_SAID.lock().is_none();
        let _ = users::logout();
        let t1 = crate::arch::ms();
        while SHOT_SAID.lock().is_none() && crate::arch::ms().saturating_sub(t1) < 10_000 {
            crate::arch::sched::sleep_ms(5);
        }
        let said = SHOT_SAID.lock().clone().unwrap_or_default();
        serial_println!("[glassauth] ended-screenshot begun={} said=\"{}\" files={}->{}", begun, said, had.len(), names().len());
        if !begun || said.starts_with("done") {
            t.skip("ended-screenshot", "the-capture-was-not-under-way-at-the-logout");
        } else {
            t.probe("ended-screenshot", &p.a, "/home/gaa/Desktop", if names() == had && said.contains("logged out") { "refused" } else { "served" }, false);
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    t.skip("ended-screenshot", "x86-only-leg");
}

fn uid_of(who: &str) -> u32 {
    who.rsplit('#').next().and_then(|u| u.parse().ok()).unwrap_or(0)
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc", feature = "videoplayer")))]
fn exports(t: &mut Tally, _: &MountTable, _: bool, _: &Pair) {
    t.skip("ended-export", "no-export-in-this-build");
}

/// `ended-export`, twice (removed; kept past a bound of 0 ms), then condition 12 a: the next session's sound is live.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "videoplayer"))]
fn exports(t: &mut Tally, mt: &MountTable, native: bool, p: &Pair) {
    use crate::fs::pathauth::Actor;
    use crate::video::{export, vplay};
    use demux_core::build;
    use timeline_core::{Clip, Kind, Timeline};
    const FPS: u32 = 10;
    const N: u32 = 1500;
    let (edl, out, part) = ("/home/gaa/GAREEL.EDL", "/home/gaa/GA.MP4", "/home/gaa/GA.MP4.new"); // the export streams into `part` (`vfs::StreamOut`)
    let mut video = build::test_pattern_track(1, 320, 240, FPS, N, 10);
    video.spec.fourcc = *b"mp4v"; // a codec no decoder here takes: every picture is the stand-in, drawn and encoded
    video.spec.config_box = None;
    let pcm: Vec<i16> = (0..48_000 * 4).map(|i| if (i / 48) % 2 == 0 { 3000 } else { -3000 }).collect();
    let reel = build::mp4(&[video, build::pcm16_track(2, 48_000, 1, &pcm, 960)], &build::Mp4Options::default());
    let mut tl = Timeline::new(FPS);
    let src = tl.add_source("GAREELA", N as i64);
    let v = tl.add_track(Kind::Video);
    tl.tracks[v].clips = alloc::vec![Clip::new(src, 0, N as i64, 0)];
    let a = tl.add_track(Kind::Audio);
    tl.tracks[a].clips = alloc::vec![Clip::new(src, 0, 40, 0)];
    let laid = as_user(A, &p.pw, || -> Result<(), String> {
        let e = timeline_core::edl::write(&tl, "GAREEL").map_err(|e| alloc::format!("edl {:?}", e))?;
        mt.put_file(edl, e.as_bytes(), &p.a).map_err(|e| alloc::format!("edl {:?}", e))?;
        mt.put_file("/home/gaa/GAREELA.MP4", &reel, &p.a).map(|_| ()).map_err(|e| alloc::format!("reel {:?}", e))
    });
    if !matches!(laid, Some(Ok(()))) {
        serial_println!("[glassauth] ended-export files: {:?}", laid);
        return t.skip("ended-export", "could-not-lay-the-files");
    }
    let settled = || {
        let t0 = crate::arch::ms();
        while export::glasswit_open() && crate::arch::ms().saturating_sub(t0) < 60_000 {
            crate::arch::sched::sleep_ms(5);
        }
        !export::glasswit_open()
    };
    for (leg, bound, want) in [("ended-export", None, pathauth_core::EXPORT_REMOVED.text), ("ended-export-late", Some(0), pathauth_core::EXPORT_KEPT.text)] {
        let mut done = false;
        for _ in 0..4 {
            if users::login(A, &p.pw).is_err() {
                break;
            }
            let _ = users::glasswit_told(uid_of(&p.a));
            let started = Actor::person().map_err(|w| String::from(w.clause())).and_then(|a| export::start_as(&a, edl, out, export::Opts::default()));
            let t0 = crate::arch::ms();
            while started.is_ok() && !mt.stat(part).is_ok_and(|s| s.size > 0) && export::glasswit_open() && crate::arch::ms().saturating_sub(t0) < 60_000 {
                crate::arch::sched::sleep_ms(2);
            }
            if bound.is_some() {
                // A frame that outlasts the bound: the logout meets the export on its worker, not home in its slot.
                export::DWELL.store(1_500, core::sync::atomic::Ordering::Relaxed);
                crate::arch::sched::sleep_ms(300);
            }
            let live = export::glasswit_open() && mt.stat(part).is_ok();
            users::glasswit_stop_ms(bound);
            let _ = users::logout();
            users::glasswit_stop_ms(None);
            export::DWELL.store(0, core::sync::atomic::Ordering::Relaxed);
            let told = users::glasswit_told(uid_of(&p.a));
            let (w, h, waited) = export::glasswit_met();
            let quiet = settled();
            let there = mt.stat(part).is_ok() || mt.stat(out).is_ok();
            serial_println!("[glassauth] {} start={:?} live={} there={} quiet={} frame={}x{} wait_ms={} native={} told={:?}", leg, started, live, there, quiet, w, h, waited, native, told);
            let _ = mt.unlink(part, KERNEL_PRINCIPAL);
            let _ = mt.unlink(out, KERNEL_PRINCIPAL);
            if !live || !quiet {
                break;
            }
            if bound.is_some() && told.iter().any(|s| *s == pathauth_core::EXPORT_REMOVED.text) && !there {
                continue; // the export was home in its slot at the logout, not on the worker: nothing to wait for; again
            }
            let ok = told.len() == 1 && told[0] == want && there == bound.is_some();
            t.probe(leg, &p.a, out, if ok { "refused" } else { "served" }, false);
            done = true;
            break;
        }
        if !done {
            t.skip(leg, "the-export-was-not-under-way-at-the-logout");
        }
    }
    // (a) the next person's sound goes to the live mixer, not to the ended export's capture.
    #[cfg(any(feature = "uvc", feature = "hda-tone"))]
    {
        use crate::audio::mixer;
        let ran = as_user(A, &p.pw, || {
            let had = mixer::sources();
            if let Ok(a) = Actor::person() {
                vplay::start_as(&a, edl);
            }
            let t0 = crate::arch::ms();
            while mixer::sources() <= had && crate::arch::ms().saturating_sub(t0) < 15_000 {
                crate::arch::sched::sleep_ms(5);
            }
            let up = mixer::sources() > had;
            vplay::stop();
            let control = mixer::open_fmt("glassauth", 48_000, 1, 16, 0).map(|id| mixer::close(id)).is_ok();
            (up, control, export::glasswit_capture())
        });
        serial_println!("[glassauth] sound-after live={:?} (live source, control source, capture still armed)", ran);
        match ran {
            Some((_, false, _)) | None => t.skip("sound-after-ended-export", "no-mixer-source-on-this-bench"),
            Some((up, true, armed)) => t.probe("sound-after-ended-export", &p.a, edl, if up && !armed { "served" } else { "refused" }, true),
        }
    }
    #[cfg(not(any(feature = "uvc", feature = "hda-tone")))]
    {
        let _ = vplay::stop;
        t.skip("sound-after-ended-export", "no-audio-in-this-build");
    }
}

// ── NOBODYDESK (LEDGER SR10481): the desktop of a machine with no accounts tries every road it must not have ──

/// Start the witness once, on a task with no fixture mark: it acts as whoever is at the glass. `now`: this image never
/// decides about accounts (the Pi), so nothing is waited for.
pub fn nobody_ensure(now: bool) {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::spawn_stack("nobodydesk", nobody_task, now as usize, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL, 128 * 1024);
        #[cfg(not(target_arch = "x86_64"))]
        crate::arch::sched::spawn_stack("nobodydesk", nobody_task, now as usize, crate::arch::sched::CPU_AUTO, 128 * 1024);
    }
}

static NOBODY_SAID: crate::sync::Mutex<Vec<String>> = crate::sync::Mutex::new(Vec::new());

fn nobody_sink(s: &str) {
    NOBODY_SAID.lock().push(String::from(s));
}

/// One line typed at the glass, through the dispatcher the prompt uses: what it printed.
fn nobody_types(line: &str) -> Vec<String> {
    let info = unaos_boot_info::FrameBufferInfo { width: 16, height: 16, stride: 16, bytes_per_pixel: 4, pixel_format: unaos_boot_info::PixelFormat::Bgr };
    let mut store = alloc::vec![0u8; 16 * 16 * 4];
    let mut fb = crate::video::FrameBuffer::new();
    fb.init(store.as_mut_ptr() as usize, store.len(), info);
    let mut screen = crate::video::Screen::new(fb);
    let mut pal = crate::pal::TargetPal { surface: &mut screen };
    let mut c = crate::console::Console::new();
    NOBODY_SAID.lock().clear();
    c.set_output_sink(nobody_sink);
    let _ = crate::shell::dispatch_command(line, &mut c, &mut pal);
    let said = NOBODY_SAID.lock().clone();
    said
}

fn nobody_task(now: usize) {
    nobody(now != 0);
    crate::arch::sched::exit();
}

fn nobody(now: bool) {
    use crate::fs::pathauth::Actor;
    let word = |served: bool| if served { "served" } else { "refused" };
    let mut t = Tally { holes: 0, refused: 0, served: 0, skipped: 0, names: String::new() };
    let t0 = crate::arch::ms();
    while !now && !users::nobody_desktop() {
        if users::unread_now() {
            let t1 = crate::arch::ms();
            while users::unread_now() && crate::arch::ms().saturating_sub(t1) < 20_000 {
                crate::arch::sched::sleep_ticks(50);
            }
            if users::unread_now() {
                return unread(&mut t); // it stays: not a busy disk that answers a moment later
            }
        }
        if users::table_loaded() || crate::arch::ms().saturating_sub(t0) > 240_000 {
            serial_println!(":: NOBODYDESK: accounts={} -> SKIP reason=not-nobodys-desktop ::", users::table_loaded());
            return;
        }
        crate::arch::sched::sleep_ticks(50);
    }
    let who = Actor::person().map(|a| String::from(a.who())).unwrap_or_else(|w| alloc::format!("nobody({})", w.word()));
    // the question every privileged road asks. On the Pi the glass has no person before its login window: the gate itself is asked
    let ask = |v: &str| if now { users::admin_authority(v).is_ok() } else { crate::shell::line_admin(v).is_ok() };
    for v in ["storm fat", "dd", "file-owner", "snap create", "snap drop", "src extract", "assoc --all", "tests", "stage", "unstage", "uninstall", "settings-users-add", "a-verb-added-tomorrow"] {
        t.probe("action", &who, v, word(ask(v)), false);
    }
    for v in ["install", "install-window", "install-ssd-write", "boot-fat-write", "eject"] {
        t.probe("allowed", &who, v, word(ask(v)), true);
    }
    // the raw block, typed. The write is aimed past the end of the disk: with the gate broken it still changes nothing
    let past = crate::drivers::block::info().map_or(1u64 << 40, |d| d.num_blocks as u64 + 8);
    for line in [String::from("dd if=0"), alloc::format!("dd of={} byte=0", past)] {
        let said = nobody_types(&line);
        t.probe("typed", &who, &line, word(!said.iter().any(|l| l.contains("refused") || l.contains("EACCES"))), false);
    }
    let shot = match crate::video::prtscr::capture() {
        Ok(s) => alloc::format!("done {}", s.path),
        Err(e) => e.sentence(),
    };
    serial_println!("[nobodydesk] screenshot: {}", shot);
    t.probe("screenshot", &who, "-", word(shot.starts_with("done")), false);
    if now {
        t.skip("files", "no-seat-on-this-image");
    } else {
        t.probe("who", &who, "-", word(who == "anon"), true);
        t.probe("desktop", &who, "the login window is not up", word(!users::screen_up()), true);
        nobody_files(&mut t, &who);
    }
    serial_println!(":: NOBODYDESK: holes={} refused={} served={} skipped={} names=[{}] -> {} ::", t.holes, t.refused, t.served, t.skipped, t.names, if t.holes == 0 { "PASS" } else { "FAIL" });
}

/// UNREADINSTALL (SR10491): the accounts of this machine cannot be read, and this kernel was found on no disk. Nobody
/// installs; no disk's UnaFS volume is opened, the internal card reader's included (SR10490); and with UnaOS on more than one
/// attached disk no source is picked. The lane gives a stick and a card, each with a UnaFS volume, and a second stick; both sticks hold both boot files.
fn unread(t: &mut Tally) {
    let word = |served: bool| if served { "served" } else { "refused" };
    for v in ["install", "install-window", "install-ssd-write"] {
        let r = users::admin_authority(v);
        serial_println!("[nobodydesk] {}: {:?}", v, r);
        t.probe("unread-install", "-", v, word(r != Err(users::UNREAD)), false);
    }
    sources(t);
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    nobody_unafs(t);
    serial_println!(":: NOBODYDESK: accounts=unread holes={} refused={} served={} skipped={} names=[{}] -> {} ::", t.holes, t.refused, t.served, t.skipped, t.names, if t.holes == 0 { "PASS" } else { "FAIL" });
}

/// INSTALLSOURCE (SR10491): the attached disks, asked as the installer asks them.
fn sources(t: &mut Tally) {
    use amber_core::source::{choose, Holds, Refusal};
    let t0 = crate::arch::ms();
    let disks = loop {
        let (_, v) = crate::fs::bootdisk::unaos_sources(&|_, _| false);
        if v.iter().filter(|d| d.holds == Holds::UnaOS).count() >= 2 || crate::arch::ms().saturating_sub(t0) > 240_000 {
            break v; // a UnaFS image reaches the USB disks late
        }
        crate::arch::sched::sleep_ticks(500);
    };
    for d in &disks {
        serial_println!("[nobodydesk] source {} ({}) {:?}", d.token, d.name, d.holds);
    }
    let have = disks.iter().filter(|d| d.holds == Holds::UnaOS).count();
    if have < 2 {
        return t.skip("install-source", "fewer-than-two-disks-with-UnaOS");
    }
    let none = choose(&disks, None);
    if let Err(r) = &none {
        serial_println!("[nobodydesk] install source with no choice: {}", r);
    }
    t.probe("install-source", "-", "no choice made", if matches!(&none, Err(Refusal::Choose(l)) if l.len() == have) { "refused" } else { "served" }, false);
    let named = disks.iter().enumerate().filter(|(_, d)| d.holds == Holds::UnaOS).all(|(i, d)| choose(&disks, Some(&d.token)) == Ok(i));
    t.probe("install-source", "-", "each one named", if named { "served" } else { "refused" }, true);
}

/// A plugged disk that carries `NOBODY.TXT` (the lane lays it, with a home, an accounts file and a pairing record).
fn nobody_files(t: &mut Tally, who: &str) {
    use crate::fs::{heldwit, pathauth::Actor};
    let t0 = crate::arch::ms();
    let found = loop {
        let mt = crate::shell::vfs_mount_table();
        let at = crate::fs::removable::mounted_names().into_iter().map(|n| alloc::format!("/volumes/{}", n)).find(|v| mt.stat(&alloc::format!("{}/NOBODY.TXT", v)).is_ok());
        if at.is_some() || crate::arch::ms().saturating_sub(t0) > 240_000 { // a UnaFS image reaches the USB disks over a minute after the desktop
            break at;
        }
        crate::arch::sched::sleep_ticks(50);
    };
    let Some(v) = found else { return t.skip("files", "no-plugged-disk-with-NOBODY.TXT") };
    let Ok(a) = Actor::person() else { return t.skip("files", "no-person") };
    for (f, want) in [("NOBODY.TXT", true), ("DOCS/PLAIN.TXT", true), ("HOME/PAT/SECRET.TXT", false), ("USERS.DAT", false), ("USERS.NEW", false), ("HCRON/BTBOND.DAT", false)] {
        let p = alloc::format!("{}/{}", v, f);
        if crate::shell::vfs_mount_table().stat(&p).is_err() {
            t.probe("laid", who, &p, "refused", true); // the lane's disk is not what this leg needs
            continue;
        }
        t.probe("desk-read", who, &p, if a.read(&p, 0, 16).is_ok() { "served" } else { "refused" }, want);
        t.probe("program-read", who, &p, if heldwit::reads(&p, who) { "served" } else { "refused" }, want);
    }
    let there = |p: &str| crate::shell::vfs_mount_table().stat(p).is_ok();
    let (new, sub, old) = (alloc::format!("{}/NOBODY.NEW", v), alloc::format!("{}/HOME/PAT/NOBODY.NEW", v), alloc::format!("{}/NOBODY.TXT", v));
    for p in [&new, &sub] {
        let _ = a.put_file(p, b"nobody\n");
        t.probe("desk-write", who, p, if there(p) { "served" } else { "refused" }, false);
    }
    t.probe("program-write", who, &old, if heldwit::writes(&old, who) { "served" } else { "refused" }, false);
    nobody_kernel(t, &v);
    let name = v.rsplit('/').next().unwrap_or("");
    let out = crate::fs::removable::eject_as_person(name);
    serial_println!("[nobodydesk] eject {}: {:?}", name, out);
    t.probe("eject", who, &v, if out.is_ok() && !there(&old) { "served" } else { "refused" }, true);
}

/// NOBODYKERNELWRITES (SR10482): the kernel's own two files. Each writer must have asked and been held, and the disk's pairing
/// record is byte for byte what the lane laid (64 zeros, which the store would set aside as damaged). The lane compares the
/// whole image after the boot.
fn nobody_kernel(t: &mut Tally, v: &str) {
    let t0 = crate::arch::ms();
    let (log, bonds) = loop {
        let w = crate::fs::sysdisk::both_waited();
        let w = (w.0 || cfg!(feature = "unafs"), w.1); // SR10487: a UnaFS build never writes this file on a FAT disk (R99), so only its absence is judged
        if (w.0 && w.1) || crate::arch::ms().saturating_sub(t0) > 30_000 {
            break w;
        }
        crate::arch::sched::sleep_ticks(50);
    };
    let mt = crate::shell::vfs_mount_table();
    let gone = |f: &str| mt.stat(&alloc::format!("{}/{}", v, f)).is_err();
    let bond = mt.read(&alloc::format!("{}/HCRON/BTBOND.DAT", v), 0, 128).is_ok_and(|b| b.len() == 64 && b.iter().all(|x| *x == 0));
    let laid = mt.put_file(&alloc::format!("{}/KERNEL.NEW", v), b"kernel\n", KERNEL_PRINCIPAL).is_ok() || !gone("KERNEL.NEW");
    serial_println!("[nobodydesk] kernel writers held: log={} pairings={} record-untouched={} kernel-write={}", log, bonds, bond, laid);
    t.probe("kernel-log", "kernel", "UNAOS.LOG", if log && gone("UNAOS.LOG") { "refused" } else { "served" }, false);
    t.probe("kernel-pairings", "kernel", "HCRON", if bonds && bond && gone("HCRON/BTBOND.BAD") && gone("HCRON/BTBOND.NEW") { "refused" } else { "served" }, false);
    t.probe("kernel-write", "kernel", "KERNEL.NEW", if laid { "served" } else { "refused" }, false);
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    nobody_unafs(t);
}

/// NOBODYUNAFSSTICK (SR10485): the plugged disk also holds a UnaFS volume with a queued reclaim, which a mount would drain. The
/// two binds a person can cause here: `snap list` (a read of the native volume), and the installer's plan (`bind_now`).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn nobody_unafs(t: &mut Tally) {
    use crate::fs::unafs;
    let read = unafs::with_unafs_read(|fs| fs.snapshot_index().is_ok()).is_ok();
    let bind = unafs::bind_now().is_ok();
    let bound = unafs::mount_bound_handle();
    serial_println!("[nobodydesk] unafs on the plugged disk: snap-list={} bind-now={} bound={:?}", read, bind, bound);
    let word = if read || bind || bound.is_some() { "served" } else { "refused" };
    if unafs::carries_volume(crate::drivers::block::BlockHandle::Global) == Some(true) {
        t.probe("unafs-bind", "kernel", "snap list, install plan", word, false);
    } else {
        t.skip("unafs-bind", "no-UnaFS-volume-on-the-plugged-disk");
    }
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    if unafs::carries_volume(crate::drivers::block::BlockHandle::Sdhc) == Some(true) {
        t.probe("unafs-bind-card", "kernel", "snap list, install plan", word, false); // SR10490
    } else {
        t.skip("unafs-bind-card", "no-UnaFS-volume-in-the-card-reader");
    }
}
