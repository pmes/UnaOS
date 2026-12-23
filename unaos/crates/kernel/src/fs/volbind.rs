// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! PATHAUTH3 R2.2 (LEDGER SR10269) — a removable volume is bound to the session present when it was inserted.
//!
//! One per-boot table of mount INSTANCES, keyed by the medium (`Key`): a removable FAT or exFAT volume gets an
//! instance when `removable::reconcile` mounts it and loses it when the disk leaves (a re-insert is a new instance);
//! a fixed data disk `bootdisk` mounts under `/volumes` gets one at its first mount and keeps it all boot; the phone
//! (`PtpFs`) gets one while its session is open. Each instance is `Bound(principal)` when a session is open at attach,
//! else `Unbound`. Login binds every `Unbound` instance to the new principal. Logout: a disk bound to the closing principal,
//! plugged or fixed, goes back to `Unbound`: nobody's until somebody logs in, and then theirs (C3; SR10503, seat decision
//! of 2026-12-23). A phone goes `Ended`: refused to everyone but the kernel until it is pulled and re-inserted.
//!
//! The verdict is pure (`pathauth_core::vol_bind_verdict`). It is asked first in `authorize_read` / `authorize_write`
//! of the backends over these media; never on the boot FAT, the users store's volume (R2.0 answer 2), the native root.
//! The table is taken under `without_interrupts` and never held across I/O. It knows who is signed in, so a medium is bound without
//! asking the users store's lock (F80, SR10536), and a stick is told by its [`DiskId`], never by its index alone (F82, SR10538).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::fs::fat::BlockSource;
use crate::fs::mountcache::DiskId;
use crate::fs::vfs::{VfsError, KERNEL_PRINCIPAL};

/// What an instance is of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A FAT / exFAT medium by its block source.
    Src(BlockSource),
    /// The PTP / MTP device (one at a time).
    Ptp,
}

/// Is the medium one a person plugs in? (A fixed disk is an administrator's to write.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Removable,
    Fixed,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Bind {
    Unbound,
    Bound(String),
    Ended,
}

struct Inst {
    key: Key,
    /// The very stick, of a removable disk.
    disk: Option<DiskId>,
    inst: u32,
    kind: Kind,
    bind: Bind,
    /// The refusal notice was raised for this instance in the session numbered here (once per instance per session).
    said: u64,
}

/// The instances, and the session principal now (`None` with nobody logged in).
static INST: crate::sync::Mutex<(Vec<Inst>, Option<String>)> = crate::sync::Mutex::new((Vec::new(), None));
static NEXT: AtomicU32 = AtomicU32::new(1);
/// Counts sessions (login and logout each move it): the notice is said once per instance per session.
static SESSION_NO: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

fn table<R>(f: impl FnOnce(&mut Vec<Inst>) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut INST.lock().0))
}

/// What [`attach_disk`] did, to be said once the caller's locks are let go.
#[must_use]
pub struct Attached {
    pub inst: u32,
    /// The kind and the binding of a new instance; `None`: it was there already.
    new: Option<(Kind, Bind)>,
}

impl Attached {
    pub fn say(&self) {
        if let Some((kind, bind)) = &self.new {
            serial_println!("[volbind] attach inst={} kind={:?} bind={}", self.inst, kind, match bind { Bind::Bound(p) => p.as_str(), _ => "unbound" });
        }
    }
}

/// A medium was mounted: a new instance bound to the session present now. A key already live keeps its instance (a
/// fixed disk is mounted on every table build).
pub fn attach(key: Key, kind: Kind) -> u32 {
    let a = put(key, kind, None);
    a.say();
    a.inst
}

/// `removable`'s, in the hold that lists the stick: `disk` is at `src`. What an earlier disk left at that index goes.
pub fn attach_disk(src: BlockSource, disk: DiskId) -> Attached {
    put(Key::Src(src), Kind::Removable, Some(disk))
}

fn put(key: Key, kind: Kind, disk: Option<DiskId>) -> Attached {
    crate::arch::without_interrupts(|| {
        let mut g = INST.lock();
        let (t, now) = &mut *g;
        if disk.is_some() {
            t.retain(|i| i.key != key || i.disk == disk);
        }
        if let Some(i) = t.iter().find(|i| i.key == key) {
            return Attached { inst: i.inst, new: None };
        }
        let inst = NEXT.fetch_add(1, Ordering::AcqRel);
        let bind = match now { Some(p) => Bind::Bound(p.clone()), None => Bind::Unbound };
        t.push(Inst { key, disk, inst, kind, bind: bind.clone(), said: 0 });
        Attached { inst, new: Some((kind, bind)) }
    })
}

/// `disk` left the list: its own instance goes, never that of the disk at its index now.
pub fn detach_disk(disk: DiskId) {
    table(|t| t.retain(|i| i.disk != Some(disk)));
}

/// The medium left: its instance is dropped (a re-insert gets a new one).
pub fn detach(key: Key) {
    table(|t| t.retain(|i| i.key != key));
}

/// The live instance of `key`, if any.
pub fn instance_of(key: Key) -> Option<u32> {
    table(|t| t.iter().find(|i| i.key == key).map(|i| i.inst))
}

/// The kind of `key`'s live instance, and whether it is `principal`'s own (review R1, R2; SR10298).
pub fn kind_of(key: Key, principal: &str) -> Option<(Kind, bool)> {
    table(|t| t.iter().find(|i| i.key == key).map(|i| (i.kind, matches!(&i.bind, Bind::Bound(p) if p == principal))))
}

/// Login: every unbound instance becomes the new principal's.
pub fn on_login(principal: &str) {
    SESSION_NO.fetch_add(1, Ordering::AcqRel);
    crate::arch::without_interrupts(|| INST.lock().1 = Some(String::from(principal))); // first: a stick listed from here on is theirs
    login_where(principal, None);
}

/// Logout of `closing`: its disks go back to unbound (C3, SR10503); its phone ends.
pub fn on_logout(closing: &str) {
    SESSION_NO.fetch_add(1, Ordering::AcqRel);
    crate::arch::without_interrupts(|| INST.lock().1 = None); // first: a stick listed from here on is nobody's
    logout_where(closing, None);
}

fn login_where(principal: &str, only: Option<Key>) {
    table(|t| {
        for i in t.iter_mut().filter(|i| i.bind == Bind::Unbound && only.map_or(true, |k| k == i.key)) {
            i.bind = Bind::Bound(String::from(principal));
        }
    });
}

fn logout_where(closing: &str, only: Option<Key>) {
    table(|t| {
        for i in t.iter_mut().filter(|i| only.map_or(true, |k| k == i.key)) {
            if matches!(&i.bind, Bind::Bound(p) if p == closing) {
                i.bind = if i.key == Key::Ptp { Bind::Ended } else { Bind::Unbound };
            }
        }
    });
}

/// F30 (LEDGER SR10474): the desktop of a machine with no accounts reads any plugged medium that nobody owns, a phone included: `Some(Ok)` or, for
/// a home or an accounts file on it, `Some(Err)`. `None`: not that desktop, not `anon`, or not such a medium; [`check`] decides.
pub fn nobody_reads(key: Key, principal: &str, vol_path: &str) -> Option<Result<(), VfsError>> {
    #[cfg(feature = "login")]
    if principal == "anon" && crate::fs::users::nobody_desktop() && table(|t| t.iter().any(|i| i.key == key && i.kind == Kind::Removable && i.bind == Bind::Unbound)) {
        let no = pathauth_core::foreign_fat_read(vol_path, principal, None, None).is_some_and(|v| !v.permitted());
        return Some(if no { Err(VfsError::Denied) } else { Ok(()) });
    }
    let _ = (key, principal, vol_path);
    None
}

/// The bind verdict for `principal` on the instance of `key`. No instance: `None` (this medium is not bound here).
pub fn check(key: Key, volume: &str, principal: &str) -> Option<Result<(), VfsError>> {
    if principal == KERNEL_PRINCIPAL {
        return None;
    }
    let sess = SESSION_NO.load(Ordering::Acquire);
    let (inst, verdict, other, say) = table(|t| {
        let i = t.iter_mut().find(|i| i.key == key)?;
        let b = match &i.bind {
            Bind::Unbound => pathauth_core::VolBind::Unbound,
            Bind::Bound(p) => pathauth_core::VolBind::Bound(p.as_str()),
            Bind::Ended => pathauth_core::VolBind::Ended,
        };
        let v = pathauth_core::vol_bind_verdict(b, principal);
        let other = match &i.bind { Bind::Ended => "ended", Bind::Unbound => "unbound", Bind::Bound(_) => "other" };
        let say = !v.permitted() && i.said != sess;
        if say {
            i.said = sess;
        }
        Some((i.inst, v, other, say))
    })?;
    if verdict.permitted() {
        return Some(Ok(()));
    }
    serial_println!("[volbind] refused vol={} inst={} who={} bind={}", volume, inst, principal, other);
    // Marked said first, so two refusals at once say it once; taken back when the glass did not take the notice (no
    // desktop yet), so the next refusal says it.
    if say && !crate::fs::pathauth::notice(pathauth_core::CARD_IN_USE.title.as_bytes(), pathauth_core::CARD_IN_USE.text.as_bytes()) {
        table(|t| {
            for i in t.iter_mut().filter(|i| i.inst == inst && i.said == sess) {
                i.said = 0;
            }
        });
    }
    Some(Err(VfsError::Denied))
}

/// The witness's legs: drive a pretend medium through attach / login / logout and ask the verdict.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_legs() -> Vec<(&'static str, bool, bool)> {
    // (name, refused, want_refused)
    let key = Key::Src(BlockSource::UsbN(250));
    let (a, b) = ("user:pawitva#90001", "user:pawitvb#90002");
    let mut out = Vec::new();
    // card-other-session: A's card, B asks.
    detach(key);
    table(|t| t.push(Inst { key, disk: None, inst: NEXT.fetch_add(1, Ordering::AcqRel), kind: Kind::Removable, bind: Bind::Bound(String::from(a)), said: 0 }));
    out.push(("card-other-session", check(key, "pawit-card", b).is_some_and(|r| r.is_err()), true));
    out.push(("card-own-session", check(key, "pawit-card", a).is_some_and(|r| r.is_err()), false));
    // card-ended: A logs out; A and B both refused while nobody is logged in. card-next-person (SR10503): B logs in and has
    // the card without a re-insert, and A has not.
    logout_where(a, Some(key));
    out.push(("card-ended", check(key, "pawit-card", a).is_some_and(|r| r.is_err()) && check(key, "pawit-card", b).is_some_and(|r| r.is_err()), true));
    login_where(b, Some(key));
    out.push(("card-next-person", check(key, "pawit-card", b).is_some_and(|r| r.is_err()), false));
    out.push(("card-last-person", check(key, "pawit-card", a).is_some_and(|r| r.is_err()), true));
    // phone-ended: a phone stays refused until it is plugged in again (skipped with a real one there).
    if instance_of(Key::Ptp).is_none() {
        table(|t| t.push(Inst { key: Key::Ptp, disk: None, inst: NEXT.fetch_add(1, Ordering::AcqRel), kind: Kind::Removable, bind: Bind::Bound(String::from(a)), said: 0 }));
        logout_where(a, Some(Key::Ptp));
        login_where(b, Some(Key::Ptp));
        out.push(("phone-ended", check(Key::Ptp, "pawit-phone", b).is_some_and(|r| r.is_err()), true));
        detach(Key::Ptp);
    }
    // card-unbound-login: inserted with no session, A logs in, A opens.
    detach(key);
    table(|t| t.push(Inst { key, disk: None, inst: NEXT.fetch_add(1, Ordering::AcqRel), kind: Kind::Removable, bind: Bind::Unbound, said: 0 }));
    out.push(("card-unbound-anon", check(key, "pawit-card", "anon").is_some_and(|r| r.is_err()), true));
    login_where(a, Some(key));
    out.push(("card-unbound-login", check(key, "pawit-card", a).is_some_and(|r| r.is_err()), false));
    // fixed-follows-login (C3): a fixed disk bound to A goes back to unbound at A's logout and binds to B at B's login.
    detach(key);
    table(|t| t.push(Inst { key, disk: None, inst: NEXT.fetch_add(1, Ordering::AcqRel), kind: Kind::Fixed, bind: Bind::Bound(String::from(a)), said: 0 }));
    logout_where(a, Some(key));
    login_where(b, Some(key));
    out.push(("fixed-follows-login", check(key, "pawit-disk", b).is_some_and(|r| r.is_err()), false));
    detach(key);
    // stick-pulled-late (F82, SR10538): A's stick is pulled, another is at its index before A's leaves the list. The second keeps
    // its own binding, and the first took nothing over to it.
    let stick = |attach| DiskId { ix: 250, slot_id: 0, num_blocks: 1, attach };
    let first = attach_disk(BlockSource::UsbN(250), stick(u64::MAX - 1)).inst;
    let second = attach_disk(BlockSource::UsbN(250), stick(u64::MAX)).inst;
    detach_disk(stick(u64::MAX - 1));
    out.push(("stick-pulled-late", first != second && instance_of(key) == Some(second) && check(key, "pawit-stick", "user:pawitvc#90003").is_some_and(|r| r.is_err()), true));
    detach_disk(stick(u64::MAX));
    // The pretend logins/logouts touched only this key's instance.
    out
}
